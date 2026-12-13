//! 模组翻译原生后端。
//!
//! 直接处理模组 JAR 内的语言文件，使用启动器现有的在线翻译客户端生成
//! `zh_cn.json` 并写回新的 JAR。任务通过 `mod-translation-task-event`
//! 事件持续向 Axolotl 模组翻译页面推送进度。

use std::collections::{BTreeMap, HashMap};
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use chrono::{SecondsFormat, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{command, AppHandle, Emitter};
use zip::write::SimpleFileOptions;

use crate::managers::mod_platform::translate::TranslateClient;

/* --------------------------------------------------------------- 数据类型 */

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageSourceSummary {
    pub kind: String,
    pub namespace: String,
    pub source_path: String,
    pub target_path: String,
    pub entries: u64,
    pub characters: u64,
    pub required: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub estimated_input_tokens: u64,
    pub estimated_output_tokens: u64,
    pub estimated_tokens: u64,
    pub estimated_calls: u64,
    pub language_batches: u64,
    pub class_batches: u64,
    pub points: u64,
    pub characters: u64,
    pub entries: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub analysis_id: String,
    pub input_hash: String,
    pub loader: String,
    pub mod_ids: Vec<String>,
    pub project_names: Vec<String>,
    pub mod_version: Option<String>,
    pub minecraft_version_range: Option<String>,
    pub signed: bool,
    pub warnings: Vec<String>,
    pub language_sources: Vec<LanguageSourceSummary>,
    pub language_entries: u64,
    pub language_characters: u64,
    pub required_entries: u64,
    pub class_candidates: Vec<serde_json::Value>,
    pub quote: Quote,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub task_id: String,
    pub phase: String,
    pub message: String,
    pub completed: u64,
    pub total: u64,
    pub weight_verified: f64,
    pub weight_total: f64,
    pub sample: Option<Sample>,
    pub level: String,
    pub finished: bool,
    pub ok: bool,
    pub report: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub source: String,
    pub translation: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModName {
    pub name: Option<String>,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub task_id: String,
    pub ok: bool,
    pub output_path: String,
    pub mod_name: Option<ModName>,
    pub language_attempted: u64,
    pub language_accepted: u64,
    pub class_resolved: u64,
    pub class_total: u64,
    pub class_changed_files: Vec<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: String,
    pub message: String,
    pub details: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEvent {
    pub event_id: String,
    pub task_id: String,
    pub sequence: u64,
    pub occurred_at: String,
    pub event_type: String,
    pub status: String,
    pub progress: Option<Progress>,
    pub activity: Option<serde_json::Value>,
    pub report: Option<Report>,
    pub error: Option<Failure>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshot {
    pub task_id: String,
    pub input_path: String,
    pub output_path: String,
    pub input_hash: String,
    pub started_at: String,
    pub updated_at: String,
    pub status: String,
    pub sequence: u64,
    pub progress: Option<Progress>,
    pub activities: Vec<serde_json::Value>,
    pub report: Option<Report>,
    pub error: Option<Failure>,
    pub events: Vec<TaskEvent>,
}

struct TaskRecord {
    cancel: Arc<AtomicBool>,
    snapshot: TaskSnapshot,
}

static TASKS: OnceLock<Mutex<HashMap<String, TaskRecord>>> = OnceLock::new();

fn tasks() -> &'static Mutex<HashMap<String, TaskRecord>> {
    TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/* --------------------------------------------------------------- 语言文件 */

struct LangSource {
    namespace: String,
    entry_path: String,
    entries: BTreeMap<String, String>,
}

fn read_jar_lang_sources(path: &PathBuf) -> Result<(Vec<LangSource>, bool), String> {
    let file = std::fs::File::open(path).map_err(|error| format!("打开模组文件失败: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(BufReader::new(file)).map_err(|error| format!("读取模组 JAR 失败: {error}"))?;

    let mut sources = Vec::new();
    let mut signed = false;
    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let name = entry.name().to_string();
        let upper = name.to_ascii_uppercase();
        if upper.starts_with("META-INF/") && (upper.ends_with(".SF") || upper.ends_with(".RSA") || upper.ends_with(".DSA")) {
            signed = true;
        }
        if !name.starts_with("assets/") || !name.ends_with("/lang/en_us.json") {
            continue;
        }
        let namespace = name
            .strip_prefix("assets/")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("minecraft")
            .to_string();
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_err() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(object) = value.as_object() else {
            continue;
        };
        let mut entries = BTreeMap::new();
        for (key, value) in object {
            if let Some(text) = value.as_str() {
                entries.insert(key.clone(), text.to_string());
            }
        }
        if entries.is_empty() {
            continue;
        }
        sources.push(LangSource {
            namespace,
            entry_path: name,
            entries,
        });
    }
    Ok((sources, signed))
}

fn detect_metadata(path: &PathBuf) -> (String, Vec<String>, Vec<String>, Option<String>, Option<String>) {
    let mut loader = "unknown".to_string();
    let mut mod_ids = Vec::new();
    let mut names = Vec::new();
    let mut version = None;
    let mut minecraft_range = None;

    let Ok(file) = std::fs::File::open(path) else {
        return (loader, mod_ids, names, version, minecraft_range);
    };
    let Ok(mut archive) = zip::ZipArchive::new(BufReader::new(file)) else {
        return (loader, mod_ids, names, version, minecraft_range);
    };

    if let Ok(mut entry) = archive.by_name("fabric.mod.json") {
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_ok() {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                loader = "fabric".to_string();
                if let Some(id) = value.get("id").and_then(|value| value.as_str()) {
                    mod_ids.push(id.to_string());
                }
                if let Some(name) = value.get("name").and_then(|value| value.as_str()) {
                    names.push(name.to_string());
                }
                version = value.get("version").and_then(|value| value.as_str()).map(str::to_string);
                minecraft_range = value
                    .get("depends")
                    .and_then(|depends| depends.get("minecraft"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
            }
        }
    }

    if mod_ids.is_empty() {
        for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Ok(mut entry) = archive.by_name(toml_path) {
                let mut text = String::new();
                if entry.read_to_string(&mut text).is_ok() {
                    loader = if toml_path.contains("neoforge") {
                        "neoforge".to_string()
                    } else {
                        "forge".to_string()
                    };
                    for capture in Regex::new(r#"modId\s*=\s*"([^"]+)""#)
                        .unwrap()
                        .captures_iter(&text)
                    {
                        mod_ids.push(capture[1].to_string());
                    }
                    for capture in Regex::new(r#"displayName\s*=\s*"([^"]+)""#)
                        .unwrap()
                        .captures_iter(&text)
                    {
                        names.push(capture[1].to_string());
                    }
                    if version.is_none() {
                        version = Regex::new(r#"version\s*=\s*"([^"]+)""#)
                            .unwrap()
                            .captures(&text)
                            .map(|capture| capture[1].to_string());
                    }
                }
                break;
            }
        }
    }

    (loader, mod_ids, names, version, minecraft_range)
}

fn file_hash(path: &PathBuf) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|error| format!("读取模组失败: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| format!("读取模组失败: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn build_analysis(path: &PathBuf) -> Result<Analysis, String> {
    let (sources, signed) = read_jar_lang_sources(path)?;
    let (loader, mod_ids, project_names, mod_version, minecraft_version_range) = detect_metadata(path);
    let input_hash = file_hash(path)?;

    let mut language_sources = Vec::new();
    let mut total_entries = 0u64;
    let mut total_characters = 0u64;
    for source in &sources {
        let entries = source.entries.len() as u64;
        let characters = source
            .entries
            .values()
            .map(|value| value.chars().count() as u64)
            .sum::<u64>();
        total_entries += entries;
        total_characters += characters;
        language_sources.push(LanguageSourceSummary {
            kind: "lang".to_string(),
            namespace: source.namespace.clone(),
            source_path: source.entry_path.clone(),
            target_path: source
                .entry_path
                .replace("/en_us.json", "/zh_cn.json"),
            entries,
            characters,
            required: entries,
        });
    }

    let mut warnings = Vec::new();
    if sources.is_empty() {
        warnings.push("未在模组内找到 assets/<namespace>/lang/en_us.json 语言文件。".to_string());
    }
    if signed {
        warnings.push("该模组带有签名文件，翻译后输出仍保留原始签名文件。".to_string());
    }

    let batches = ((total_entries as f64) / 40.0).ceil() as u64;
    Ok(Analysis {
        analysis_id: uuid::Uuid::new_v4().to_string(),
        input_hash,
        loader,
        mod_ids,
        project_names,
        mod_version,
        minecraft_version_range,
        signed,
        warnings,
        language_sources,
        language_entries: total_entries,
        language_characters: total_characters,
        required_entries: total_entries,
        class_candidates: Vec::new(),
        quote: Quote {
            estimated_input_tokens: total_characters / 2,
            estimated_output_tokens: total_characters / 2,
            estimated_tokens: total_characters,
            estimated_calls: batches.max(1),
            language_batches: batches.max(1),
            class_batches: 0,
            points: total_characters,
            characters: total_characters,
            entries: total_entries,
        },
    })
}

/* --------------------------------------------------------------- 命令实现 */

#[command]
pub async fn mod_translation_analyze(input_path: String, request_id: String) -> Result<Analysis, String> {
    let _ = request_id;
    let path = PathBuf::from(input_path);
    if !path.is_file() {
        return Err("模组文件不存在".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || build_analysis(&path))
        .await
        .map_err(|error| format!("分析任务失败: {error}"))?
}

#[command]
pub async fn mod_translation_cancel_analysis(request_id: String) -> Result<(), String> {
    let _ = request_id;
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateOptions {
    #[serde(default = "default_batch")]
    pub batch_size: u64,
    #[serde(default)]
    pub deep_batch_size: u64,
    #[serde(default)]
    pub generate_mod_name: bool,
    #[serde(default)]
    pub repair_enabled: bool,
    #[serde(default)]
    pub class_text_enabled: bool,
    #[serde(default)]
    pub max_class_batch: u64,
}

fn default_batch() -> u64 {
    40
}

#[command]
pub async fn mod_translation_translate(
    app: AppHandle,
    input_path: String,
    output_path: String,
    provider_id: String,
    model_id: String,
    analysis_id: Option<String>,
    input_hash: Option<String>,
    options: TranslateOptions,
) -> Result<TaskSnapshot, String> {
    let _ = (&provider_id, &model_id, &analysis_id);
    let input = PathBuf::from(&input_path);
    if !input.is_file() {
        return Err("模组文件不存在".to_string());
    }
    let hash = match input_hash {
        Some(value) if !value.is_empty() => value,
        _ => file_hash(&input)?,
    };

    let task_id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let timestamp = now();
    let snapshot = TaskSnapshot {
        task_id: task_id.clone(),
        input_path: input_path.clone(),
        output_path: output_path.clone(),
        input_hash: hash.clone(),
        started_at: timestamp.clone(),
        updated_at: timestamp,
        status: "running".to_string(),
        sequence: 0,
        progress: None,
        activities: Vec::new(),
        report: None,
        error: None,
        events: Vec::new(),
    };
    tasks()
        .lock()
        .map_err(|_| "任务状态不可用".to_string())?
        .insert(
            task_id.clone(),
            TaskRecord {
                cancel: Arc::clone(&cancel),
                snapshot: snapshot.clone(),
            },
        );

    let task_for_run = task_id.clone();
    let batch_size = options.batch_size.clamp(5, 120);
    tauri::async_runtime::spawn(async move {
        run_translation(app, task_for_run, input, PathBuf::from(output_path), hash, batch_size, cancel).await;
    });

    Ok(snapshot)
}

#[command]
pub async fn mod_translation_cancel(task_id: String) -> Result<(), String> {
    if let Ok(store) = tasks().lock() {
        if let Some(record) = store.get(&task_id) {
            record.cancel.store(true, Ordering::Relaxed);
        }
    }
    Ok(())
}

#[command]
pub async fn mod_translation_list_tasks() -> Result<Vec<TaskSnapshot>, String> {
    let store = tasks().lock().map_err(|_| "任务状态不可用".to_string())?;
    let mut snapshots: Vec<TaskSnapshot> = store
        .values()
        .map(|record| record.snapshot.clone())
        .collect();
    snapshots.sort_by(|left, right| right.started_at.cmp(&left.started_at));
    Ok(snapshots)
}

#[command]
pub async fn mod_translation_get_task(task_id: String) -> Result<Option<TaskSnapshot>, String> {
    let store = tasks().lock().map_err(|_| "任务状态不可用".to_string())?;
    Ok(store.get(&task_id).map(|record| record.snapshot.clone()))
}

#[command]
pub async fn mod_translation_dismiss_task(task_id: String) -> Result<(), String> {
    tasks()
        .lock()
        .map_err(|_| "任务状态不可用".to_string())?
        .remove(&task_id);
    Ok(())
}

/// 查询某个实例模组目录内的 JAR 路径，供在线浏览页安装后直接发起翻译。
#[command]
pub async fn mod_jar_path(instance_id: String, file_name: String) -> Result<String, String> {
    let file_name = std::path::Path::new(&file_name)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .ok_or_else(|| "文件名无效".to_string())?;
    let dir = crate::managers::mod_manager::ModManager::get_mods_dir(&instance_id);
    let path = dir.join(file_name);
    if path.is_file() {
        Ok(path.display().to_string())
    } else {
        Err(format!("未在该实例的模组目录中找到此文件：{}", path.display()))
    }
}

/* --------------------------------------------------------------- 任务执行 */

fn emit_event(app: &AppHandle, task_id: &str, event: TaskEvent) {
    if let Ok(mut store) = tasks().lock() {
        if let Some(record) = store.get_mut(task_id) {
            record.snapshot.sequence = event.sequence;
            record.snapshot.updated_at = event.occurred_at.clone();
            record.snapshot.status = event.status.clone();
            if event.progress.is_some() {
                record.snapshot.progress = event.progress.clone();
            }
            if event.report.is_some() {
                record.snapshot.report = event.report.clone();
            }
            if event.error.is_some() {
                record.snapshot.error = event.error.clone();
            }
            record.snapshot.events.push(event.clone());
            if record.snapshot.events.len() > 400 {
                record.snapshot.events.remove(0);
            }
        }
    }
    let _ = app.emit("mod-translation-task-event", &event);
}

struct Sequence {
    task_id: String,
    value: u64,
}

impl Sequence {
    fn next(&mut self) -> u64 {
        self.value += 1;
        self.value
    }
}

fn make_event(
    sequence: &mut Sequence,
    event_type: &str,
    status: &str,
    progress: Option<Progress>,
    report: Option<Report>,
    error: Option<Failure>,
) -> TaskEvent {
    TaskEvent {
        event_id: uuid::Uuid::new_v4().to_string(),
        task_id: sequence.task_id.clone(),
        sequence: sequence.next(),
        occurred_at: now(),
        event_type: event_type.to_string(),
        status: status.to_string(),
        progress,
        activity: None,
        report,
        error,
    }
}

fn progress(
    task_id: &str,
    phase: &str,
    message: &str,
    completed: u64,
    total: u64,
    sample: Option<Sample>,
) -> Progress {
    Progress {
        task_id: task_id.to_string(),
        phase: phase.to_string(),
        message: message.to_string(),
        completed,
        total,
        weight_verified: completed as f64,
        weight_total: total as f64,
        sample,
        level: "info".to_string(),
        finished: false,
        ok: false,
        report: None,
    }
}

fn protect_placeholders(text: &str) -> (String, Vec<String>) {
    let regex = Regex::new(r"%(\d+\$)?[sdf]|§.").unwrap();
    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    let mut output = String::new();
    for capture in regex.find_iter(text) {
        output.push_str(&text[cursor..capture.start()]);
        let token = format!("__ZTY_PH_{}__", tokens.len());
        tokens.push(capture.as_str().to_string());
        output.push_str(&token);
        cursor = capture.end();
    }
    output.push_str(&text[cursor..]);
    (output, tokens)
}

fn restore_placeholders(text: &str, tokens: &[String]) -> String {
    let mut output = text.to_string();
    for (index, token) in tokens.iter().enumerate() {
        output = output.replace(&format!("__ZTY_PH_{index}__"), token);
    }
    output
}

async fn run_translation(
    app: AppHandle,
    task_id: String,
    input: PathBuf,
    output: PathBuf,
    _hash: String,
    batch_size: u64,
    cancel: Arc<AtomicBool>,
) {
    let mut sequence = Sequence {
        task_id: task_id.clone(),
        value: 0,
    };

    let start_event = make_event(
        &mut sequence,
        "progress",
        "running",
        Some(progress(&task_id, "prepare", "正在读取模组语言文件", 0, 1, None)),
        None,
        None,
    );
    emit_event(&app, &task_id, start_event);

    let result = translate_job(
        &app,
        &task_id,
        &input,
        &output,
        batch_size,
        &cancel,
        &mut sequence,
    )
    .await;

    match result {
        Ok(report) => {
            let finished = make_event(
                &mut sequence,
                "finished",
                if report.ok { "completed" } else { "failed" },
                Some(Progress {
                    task_id: task_id.clone(),
                    phase: "packaging".to_string(),
                    message: if report.ok {
                        "翻译完成".to_string()
                    } else {
                        "翻译失败".to_string()
                    },
                    completed: 1,
                    total: 1,
                    weight_verified: 1.0,
                    weight_total: 1.0,
                    sample: None,
                    level: if report.ok { "info" } else { "error" }.to_string(),
                    finished: true,
                    ok: report.ok,
                    report: report.error.clone(),
                }),
                Some(report.clone()),
                if report.ok {
                    None
                } else {
                    Some(Failure {
                        code: "translation-failed".to_string(),
                        message: report.error.clone().unwrap_or_else(|| "翻译失败".to_string()),
                        details: None,
                    })
                },
            );
            emit_event(&app, &task_id, finished);
        }
        Err(error) => {
            let failure = make_event(
                &mut sequence,
                "finished",
                "failed",
                Some(Progress {
                    task_id: task_id.clone(),
                    phase: "packaging".to_string(),
                    message: error.clone(),
                    completed: 0,
                    total: 1,
                    weight_verified: 0.0,
                    weight_total: 1.0,
                    sample: None,
                    level: "error".to_string(),
                    finished: true,
                    ok: false,
                    report: Some(error.clone()),
                }),
                None,
                Some(Failure {
                    code: if cancel.load(Ordering::Relaxed) {
                        "canceled".to_string()
                    } else {
                        "translation-failed".to_string()
                    },
                    message: error,
                    details: None,
                }),
            );
            emit_event(&app, &task_id, failure);
        }
    }
}

async fn translate_job(
    app: &AppHandle,
    task_id: &str,
    input: &PathBuf,
    output: &PathBuf,
    batch_size: u64,
    cancel: &Arc<AtomicBool>,
    sequence: &mut Sequence,
) -> Result<Report, String> {
    let (sources, _signed) = read_jar_lang_sources(input)?;
    if sources.is_empty() {
        return Err("未找到可翻译的语言文件".to_string());
    }
    let total_entries: u64 = sources.iter().map(|source| source.entries.len() as u64).sum();
    let client = TranslateClient::new();
    let mut translated: Vec<(String, serde_json::Value)> = Vec::new();
    let mut done = 0u64;
    let mut accepted = 0u64;
    let mut attempted = 0u64;
    let mut warnings = Vec::new();

    for source in &sources {
        let mut target_map = serde_json::Map::new();
        let entries: Vec<(&String, &String)> = source.entries.iter().collect();
        for chunk in entries.chunks(batch_size as usize) {
            if cancel.load(Ordering::Relaxed) {
                return Err("翻译已取消".to_string());
            }

            let mut batch_texts = Vec::new();
            let mut batch_meta = Vec::new();
            for (key, value) in chunk {
                target_map.insert((*key).clone(), serde_json::Value::String((*value).clone()));
                if value.trim().is_empty() || TranslateClient::contains_chinese(value) {
                    continue;
                }
                let text = value.replace('\n', " ");
                let (protected, tokens) = protect_placeholders(&text);
                batch_texts.push(protected);
                batch_meta.push(((*key).clone(), (*value).clone(), tokens));
            }

            if !batch_texts.is_empty() {
                attempted += batch_texts.len() as u64;
                let results = client.translate_batch(&batch_texts, "zh").await;
                let mut sample = None;
                for (index, (key, original, tokens)) in batch_meta.iter().enumerate() {
                    let result = results.get(index).cloned().unwrap_or_default();
                    let restored = restore_placeholders(&result, tokens);
                    if !restored.trim().is_empty() && restored != *original {
                        target_map.insert(key.clone(), serde_json::Value::String(restored.clone()));
                        accepted += 1;
                        if sample.is_none() {
                            sample = Some(Sample {
                                source: original.clone(),
                                translation: restored,
                            });
                        }
                    }
                }
                done += batch_texts.len() as u64;
                let event = make_event(
                    sequence,
                    "progress",
                    "running",
                    Some(progress(
                        task_id,
                        "language",
                        "正在翻译语言条目",
                        done,
                        total_entries,
                        sample,
                    )),
                    None,
                    None,
                );
                emit_event(app, task_id, event);
            }
        }

        let target_path = source.entry_path.replace("/en_us.json", "/zh_cn.json");
        translated.push((target_path, serde_json::Value::Object(target_map)));
        if source
            .entries
            .values()
            .any(|value| value.trim().is_empty())
        {
            warnings.push(format!(
                "{} 中存在空文本条目，已原样保留。",
                source.namespace
            ));
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("翻译已取消".to_string());
    }

    let packaging = make_event(
        sequence,
        "progress",
        "running",
        Some(progress(task_id, "packaging", "正在写入翻译后的模组", done, total_entries, None)),
        None,
        None,
    );
    emit_event(app, task_id, packaging);

    write_output_jar(input, output, &translated)?;

    Ok(Report {
        task_id: task_id.to_string(),
        ok: true,
        output_path: output.display().to_string(),
        mod_name: None,
        language_attempted: attempted,
        language_accepted: accepted,
        class_resolved: 0,
        class_total: 0,
        class_changed_files: Vec::new(),
        warnings,
        error: None,
    })
}

fn write_output_jar(
    input: &PathBuf,
    output: &PathBuf,
    translated: &[(String, serde_json::Value)],
) -> Result<(), String> {
    let file = std::fs::File::open(input).map_err(|error| format!("读取原模组失败: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(BufReader::new(file)).map_err(|error| format!("解析原模组失败: {error}"))?;
    let replacements: BTreeMap<&str, &serde_json::Value> = translated
        .iter()
        .map(|(path, value)| (path.as_str(), value))
        .collect();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let out_file =
        std::fs::File::create(output).map_err(|error| format!("创建输出模组失败: {error}"))?;
    let mut writer = zip::ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let name = entry.name().to_string();
        if entry.is_dir() || replacements.contains_key(name.as_str()) {
            continue;
        }
        let mut buffer = Vec::new();
        if entry.read_to_end(&mut buffer).is_err() {
            continue;
        }
        writer
            .start_file(name, options)
            .map_err(|error| format!("写入模组条目失败: {error}"))?;
        writer
            .write_all(&buffer)
            .map_err(|error| format!("写入模组条目失败: {error}"))?;
    }

    for (path, value) in translated {
        let bytes = serde_json::to_vec_pretty(value)
            .map_err(|error| format!("序列化语言文件失败: {error}"))?;
        writer
            .start_file(path.clone(), options)
            .map_err(|error| format!("写入语言文件失败: {error}"))?;
        writer
            .write_all(&bytes)
            .map_err(|error| format!("写入语言文件失败: {error}"))?;
    }

    writer
        .finish()
        .map_err(|error| format!("完成输出模组失败: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "zty-mod-translation-test-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        ))
    }

    fn create_sample_jar(path: &PathBuf) {
        let file = std::fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer.start_file("fabric.mod.json", options).unwrap();
        writer
            .write_all(br#"{"id":"sample","name":"Sample","version":"1.0.0"}"#)
            .unwrap();
        writer
            .start_file("assets/sample/lang/en_us.json", options)
            .unwrap();
        writer
            .write_all(br#"{"item.sample":"Sample Item","item.other":"Other"}"#)
            .unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn jar_analysis_and_writeback() {
        let input = temp_path("jar");
        let output = temp_path("jar");
        create_sample_jar(&input);

        let analysis = build_analysis(&input).unwrap();
        assert_eq!(analysis.language_entries, 2);
        assert_eq!(analysis.mod_ids, vec!["sample".to_string()]);

        let translated = vec![(
            "assets/sample/lang/zh_cn.json".to_string(),
            serde_json::json!({ "item.sample": "示例物品", "item.other": "其他" }),
        )];
        write_output_jar(&input, &output, &translated).unwrap();

        let (sources, _) = read_jar_lang_sources(&output).unwrap();
        assert!(!sources.is_empty(), "输出 JAR 应保留原始英文语言源");
        let file = std::fs::File::open(&output).unwrap();
        let mut archive = zip::ZipArchive::new(BufReader::new(file)).unwrap();
        let mut entry = archive.by_name("assets/sample/lang/zh_cn.json").unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        assert!(text.contains("示例物品"));
        drop(entry);

        let _ = std::fs::remove_file(&input);
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn placeholder_protection() {
        let (protected, tokens) = protect_placeholders("Hello %s, you have %1$d items §a!");
        assert!(protected.contains("__ZTY_PH_0__"));
        assert_eq!(
            restore_placeholders(&protected, &tokens),
            "Hello %s, you have %1$d items §a!"
        );
    }
}
