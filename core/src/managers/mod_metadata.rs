//! 模组元数据解析器
//! 支持解析 Fabric (fabric.mod.json), Forge/NeoForge (mods.toml), 旧版 Forge (mcmod.info)
//! 和 Rift/其他格式的模组 JAR 元数据

use serde::{Deserialize, Serialize};
use std::path::Path;
use tracing::{debug, warn, info};
use zip::ZipArchive;
use std::io::Read;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModMetadata {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
    pub description: String,
    pub mod_loader: ModLoaderType,
    pub dependencies: Vec<ModDependencyInfo>,
    pub source_path: Option<String>,
    pub file_size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModLoaderType {
    Fabric,
    Forge,
    NeoForge,
    Quilt,
    Unknown,
}

impl std::fmt::Display for ModLoaderType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModLoaderType::Fabric => write!(f, "Fabric"),
            ModLoaderType::Forge => write!(f, "Forge"),
            ModLoaderType::NeoForge => write!(f, "NeoForge"),
            ModLoaderType::Quilt => write!(f, "Quilt"),
            ModLoaderType::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModDependencyInfo {
    pub mod_id: String,
    pub required_version: Option<String>,
    pub is_optional: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("ZIP error: {0}")]
    ZipError(#[from] zip::result::ZipError),
    #[error("JSON parse error: {0}")]
    JsonError(#[from] serde_json::Error),
    #[error("TOML parse error: {0}")]
    TomlError(#[from] toml::de::Error),
    #[error("No mod metadata found in JAR")]
    NoMetadataFound,
}

impl ModMetadata {
    pub fn from_jar(jar_path: &Path) -> Result<Self, MetadataError> {
        let file_size = std::fs::metadata(jar_path)?.len();
        let file = std::fs::File::open(jar_path)?;
        let mut archive = ZipArchive::new(file)?;

        if let Ok(meta) = Self::try_parse_fabric(&mut archive) {
            info!("解析到 Fabric 模组: {}@{}", meta.mod_id, meta.version);
            return Ok(Self {
                source_path: Some(jar_path.to_string_lossy().to_string()),
                file_size,
                ..meta
            });
        }

        if let Ok(meta) = Self::try_parse_forge(&mut archive) {
            info!("解析到 Forge/NeoForge 模组: {}@{}", meta.mod_id, meta.version);
            return Ok(Self {
                source_path: Some(jar_path.to_string_lossy().to_string()),
                file_size,
                ..meta
            });
        }

        if let Ok(meta) = Self::try_parse_mcmod_info(&mut archive) {
            info!("解析到 mcmod.info 模组: {}@{}", meta.mod_id, meta.version);
            return Ok(Self {
                source_path: Some(jar_path.to_string_lossy().to_string()),
                file_size,
                ..meta
            });
        }

        if let Ok(meta) = Self::try_parse_quilt(&mut archive) {
            info!("解析到 Quilt 模组: {}@{}", meta.mod_id, meta.version);
            return Ok(Self {
                source_path: Some(jar_path.to_string_lossy().to_string()),
                file_size,
                ..meta
            });
        }

        warn!("在 JAR 中未找到模组元数据: {:?}", jar_path);
        Err(MetadataError::NoMetadataFound)
    }

    fn try_parse_fabric<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<Self, MetadataError> {
        let mut file = archive.by_name("fabric.mod.json")?;
        let mut content = String::new();
        file.read_to_string(&mut content)?;
        // 部分 JAR 的 JSON 带 UTF-8 BOM, 直接反序列化会失败
        let content = content.trim_start_matches('\u{feff}');

        #[derive(Debug, Deserialize)]
        struct FabricModJson {
            id: String,
            name: Option<String>,
            version: String,
            description: Option<String>,
            // authors 既可能是 [{"name": "..."}] 也可能是 ["..."]
            authors: Option<Vec<serde_json::Value>>,
            depends: Option<std::collections::HashMap<String, serde_json::Value>>,
            suggests: Option<std::collections::HashMap<String, serde_json::Value>>,
        }

        let parsed: FabricModJson = serde_json::from_str(content)?;

        let authors = parsed.authors
            .unwrap_or_default()
            .into_iter()
            .filter_map(|a| match a {
                serde_json::Value::String(name) => Some(name),
                serde_json::Value::Object(map) => map
                    .get("name")
                    .and_then(|value| value.as_str())
                    .map(|name| name.to_string()),
                _ => None,
            })
            .filter(|name| !name.trim().is_empty())
            .collect();

        let mut dependencies = Vec::new();
        if let Some(depends) = parsed.depends {
            for (mod_id, version) in depends {
                if mod_id == "minecraft" || mod_id == "fabricloader" || mod_id == "fabric" || mod_id == "java" {
                    continue;
                }
                let version_str = match version {
                    serde_json::Value::String(s) => Some(s),
                    serde_json::Value::Array(arr) => arr.first().and_then(|v| v.as_str().map(|s| s.to_string())),
                    _ => None,
                };
                dependencies.push(ModDependencyInfo {
                    mod_id,
                    required_version: version_str,
                    is_optional: false,
                });
            }
        }
        if let Some(suggests) = parsed.suggests {
            for (mod_id, version) in suggests {
                let version_str = match version {
                    serde_json::Value::String(s) => Some(s),
                    _ => None,
                };
                dependencies.push(ModDependencyInfo {
                    mod_id,
                    required_version: version_str,
                    is_optional: true,
                });
            }
        }

        Ok(ModMetadata {
            mod_id: parsed.id.clone(),
            name: parsed.name.unwrap_or(parsed.id),
            version: parsed.version,
            authors,
            description: parsed.description.unwrap_or_default(),
            mod_loader: ModLoaderType::Fabric,
            dependencies,
            source_path: None,
            file_size: 0,
        })
    }

    fn try_parse_quilt<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<Self, MetadataError> {
        let mut file = archive.by_name("quilt.mod.json")?;
        let mut content = String::new();
        file.read_to_string(&mut content)?;
        let content = content.trim_start_matches('\u{feff}');

        #[derive(Debug, Deserialize)]
        struct QuiltModJson {
            #[serde(rename = "quilt_loader")]
            quilt_loader: QuiltLoader,
        }

        #[derive(Debug, Deserialize)]
        struct QuiltLoader {
            id: String,
            name: Option<String>,
            version: String,
            description: Option<String>,
            // 与 Fabric 一致: 既支持对象也支持纯字符串
            authors: Option<Vec<serde_json::Value>>,
            depends: Option<Vec<QuiltDep>>,
        }

        #[derive(Debug, Deserialize)]
        struct QuiltDep {
            id: String,
            versions: Option<serde_json::Value>,
            optional: Option<bool>,
        }

        let parsed: QuiltModJson = serde_json::from_str(content)?;
        let loader = parsed.quilt_loader;

        let authors = loader.authors
            .unwrap_or_default()
            .into_iter()
            .filter_map(|a| match a {
                serde_json::Value::String(name) => Some(name),
                serde_json::Value::Object(map) => map
                    .get("name")
                    .and_then(|value| value.as_str())
                    .map(|name| name.to_string()),
                _ => None,
            })
            .filter(|name| !name.trim().is_empty())
            .collect();

        let mut dependencies = Vec::new();
        if let Some(depends) = loader.depends {
            for dep in depends {
                if dep.id == "minecraft" || dep.id == "quilt_loader" || dep.id == "java" {
                    continue;
                }
                let version_str = dep.versions.and_then(|v| {
                    match v {
                        serde_json::Value::String(s) => Some(s),
                        serde_json::Value::Array(arr) => arr.first().and_then(|x| x.as_str().map(|s| s.to_string())),
                        _ => None,
                    }
                });
                dependencies.push(ModDependencyInfo {
                    mod_id: dep.id,
                    required_version: version_str,
                    is_optional: dep.optional.unwrap_or(false),
                });
            }
        }

        Ok(ModMetadata {
            mod_id: loader.id.clone(),
            name: loader.name.unwrap_or(loader.id),
            version: loader.version,
            authors,
            description: loader.description.unwrap_or_default(),
            mod_loader: ModLoaderType::Quilt,
            dependencies,
            source_path: None,
            file_size: 0,
        })
    }

    fn try_parse_forge<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<Self, MetadataError> {
        // NeoForge 1.20.5+ 使用 META-INF/neoforge.mods.toml, 旧版 Forge/NeoForge 使用 META-INF/mods.toml
        let (content, is_neoforge_entry) =
            if let Ok(content) = read_zip_text(archive, "META-INF/neoforge.mods.toml") {
                (content, true)
            } else {
                (read_zip_text(archive, "META-INF/mods.toml")?, false)
            };
        let content = content.trim_start_matches('\u{feff}').to_string();

        #[derive(Debug, Deserialize)]
        struct ForgeModsToml {
            mods: Option<Vec<ForgeMod>>,
            dependencies: Option<std::collections::HashMap<String, Vec<ForgeDep>>>,
        }

        #[derive(Debug, Deserialize)]
        struct ForgeMod {
            modId: String,
            displayName: Option<String>,
            version: Option<String>,
            description: Option<String>,
            authors: Option<String>,
        }

        #[derive(Debug, Deserialize)]
        struct ForgeDep {
            modId: String,
            mandatory: Option<bool>,
            versionRange: Option<String>,
        }

        let parsed: ForgeModsToml = toml::from_str(&content)?;
        let mods = parsed.mods.unwrap_or_default();
        let first_mod = mods.first().ok_or(MetadataError::NoMetadataFound)?;

        // Forge/NeoForge 常用 ${file.jarVersion} 占位符, 需要回退到 MANIFEST.MF
        let resolved_version = first_mod
            .version
            .clone()
            .filter(|v| !v.is_empty() && !v.contains("${file.jarVersion}"));
        let version = match resolved_version {
            Some(version) => version,
            None => read_manifest_implementation_version(archive)
                .unwrap_or_else(|| "unknown".to_string()),
        };

        let authors: Vec<String> = first_mod.authors
            .as_ref()
            .map(|s| s.split(',').map(|a| a.trim().to_string()).collect())
            .unwrap_or_default();

        let mut dependencies = Vec::new();
        if let Some(deps_map) = parsed.dependencies {
            if let Some(deps) = deps_map.get(&first_mod.modId) {
                for dep in deps {
                    if dep.modId == "minecraft" || dep.modId == "forge" || dep.modId == "neoforge" || dep.modId == "fml" {
                        continue;
                    }
                    dependencies.push(ModDependencyInfo {
                        mod_id: dep.modId.clone(),
                        required_version: dep.versionRange.clone(),
                        is_optional: !dep.mandatory.unwrap_or(true),
                    });
                }
            }
        }

        let mod_loader = if is_neoforge_entry || content.to_ascii_lowercase().contains("neoforge") {
            ModLoaderType::NeoForge
        } else {
            ModLoaderType::Forge
        };

        Ok(ModMetadata {
            mod_id: first_mod.modId.clone(),
            name: first_mod.displayName.clone().unwrap_or(first_mod.modId.clone()),
            version,
            authors,
            description: first_mod.description.clone().unwrap_or_default(),
            mod_loader,
            dependencies,
            source_path: None,
            file_size: 0,
        })
    }

    fn try_parse_mcmod_info<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<Self, MetadataError> {
        let mut file = archive.by_name("mcmod.info")?;
        let mut content = String::new();
        file.read_to_string(&mut content)?;

        let content = content.trim_start_matches('\u{feff}');

        #[derive(Debug, Deserialize)]
        struct McModInfoEntry {
            modid: String,
            name: Option<String>,
            version: Option<String>,
            description: Option<String>,
            authorList: Option<Vec<String>>,
            authors: Option<Vec<String>>,
            required: Option<Vec<String>>,
        }

        let entries: Vec<McModInfoEntry> = if content.trim_start().starts_with('[') {
            serde_json::from_str(content)?
        } else {
            vec![serde_json::from_str(content)?]
        };

        let first = entries.first().ok_or(MetadataError::NoMetadataFound)?;

        let authors = first.authorList
            .clone()
            .or_else(|| first.authors.clone())
            .unwrap_or_default();

        let dependencies = first.required
            .as_ref()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|dep| ModDependencyInfo {
                mod_id: dep.clone(),
                required_version: None,
                is_optional: false,
            })
            .collect();

        Ok(ModMetadata {
            mod_id: first.modid.clone(),
            name: first.name.clone().unwrap_or(first.modid.clone()),
            version: first.version.clone().unwrap_or_else(|| "unknown".to_string()),
            authors,
            description: first.description.clone().unwrap_or_default(),
            mod_loader: ModLoaderType::Forge,
            dependencies,
            source_path: None,
            file_size: 0,
        })
    }
}

/// 读取 JAR 内文本条目; 不存在或读取失败时返回错误。
fn read_zip_text<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
) -> Result<String, MetadataError> {
    let mut file = archive.by_name(name)?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    Ok(content)
}

/// 从 META-INF/MANIFEST.MF 读取 Implementation-Version,
/// 用于解析 Forge/NeoForge 的 `${file.jarVersion}` 版本占位符。
fn read_manifest_implementation_version<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
) -> Option<String> {
    let mut file = archive.by_name("META-INF/MANIFEST.MF").ok()?;
    let mut content = String::new();
    file.read_to_string(&mut content).ok()?;
    for line in content.lines() {
        if let Some(value) = line.trim_end_matches('\r').strip_prefix("Implementation-Version:") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub fn is_mod_jar(path: &Path) -> bool {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if ext.eq_ignore_ascii_case("jar") || ext.eq_ignore_ascii_case("disabled") {
            return ModMetadata::from_jar(path).is_ok();
        }
    }
    false
}

/// P1-8: 从模组 JAR 中提取图标, 写入 dest_path
/// 提取规则:
/// - Fabric: fabric.mod.json 的 icon 字段指向 JAR 内图片 (通常为 assets/...)
/// - Quilt: quilt.mod.json 的 quilt_loader.metadata.icon 字段
/// - Forge/NeoForge: 尝试 pack.png / logo.png / META-INF/logo.png
/// 返回 true 表示成功提取, false 表示未找到图标
pub fn extract_mod_icon(jar_path: &Path, dest_path: &Path) -> bool {
    let file = match std::fs::File::open(jar_path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut archive = match ZipArchive::new(file) {
        Ok(a) => a,
        Err(_) => return false,
    };

    // 1. Fabric: 从 fabric.mod.json 读取 icon 路径
    if let Ok(icon_inner_path) = read_fabric_icon_path(&mut archive) {
        if !icon_inner_path.is_empty() {
            if let Ok(bytes) = read_zip_entry(&mut archive, &icon_inner_path) {
                if write_bytes_to_file(&bytes, dest_path) {
                    return true;
                }
            }
        }
    }

    // 2. Quilt: 从 quilt.mod.json 读取 icon 路径
    if let Ok(icon_inner_path) = read_quilt_icon_path(&mut archive) {
        if !icon_inner_path.is_empty() {
            if let Ok(bytes) = read_zip_entry(&mut archive, &icon_inner_path) {
                if write_bytes_to_file(&bytes, dest_path) {
                    return true;
                }
            }
        }
    }

    // 3. Forge/NeoForge: 尝试常见图标路径
    let fallback_icons = [
        "pack.png",
        "logo.png",
        "META-INF/logo.png",
        "META-INF/mods.png",
        "assets/icon.png",
    ];
    for icon_path in &fallback_icons {
        if let Ok(bytes) = read_zip_entry(&mut archive, icon_path) {
            if !bytes.is_empty() && write_bytes_to_file(&bytes, dest_path) {
                return true;
            }
        }
    }

    false
}

fn read_fabric_icon_path<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<String, ()> {
    let mut file = archive.by_name("fabric.mod.json").map_err(|_| ())?;
    let mut content = String::new();
    file.read_to_string(&mut content).map_err(|_| ())?;

    #[derive(Debug, Deserialize)]
    struct FabricModJson {
        icon: Option<serde_json::Value>,
    }

    let parsed: FabricModJson = serde_json::from_str(&content).map_err(|_| ())?;
    match parsed.icon {
        Some(serde_json::Value::String(s)) => Ok(s),
        Some(serde_json::Value::Object(map)) => {
            // icon 可能是 { "32": "path", "64": "path" }, 取最大尺寸
            let mut best: Option<(u32, String)> = None;
            for (k, v) in map {
                if let Some(size) = k.parse::<u32>().ok() {
                    if let Some(s) = v.as_str() {
                        match &best {
                            Some((bs, _)) if *bs >= size => {}
                            _ => best = Some((size, s.to_string())),
                        }
                    }
                }
            }
            Ok(best.map(|(_, s)| s).unwrap_or_default())
        }
        _ => Ok(String::new()),
    }
}

fn read_quilt_icon_path<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Result<String, ()> {
    let mut file = archive.by_name("quilt.mod.json").map_err(|_| ())?;
    let mut content = String::new();
    file.read_to_string(&mut content).map_err(|_| ())?;

    // quilt.mod.json 结构: { "quilt_loader": { "metadata": { "icon": "path" } } }
    let v: serde_json::Value = serde_json::from_str(&content).map_err(|_| ())?;
    let icon = v
        .get("quilt_loader")
        .and_then(|q| q.get("metadata"))
        .and_then(|m| m.get("icon"))
        .and_then(|i| i.as_str())
        .map(|s| s.to_string())
        .unwrap_or_default();
    Ok(icon)
}

fn read_zip_entry<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, ()> {
    let mut file = archive.by_name(name).map_err(|_| ())?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).map_err(|_| ())?;
    Ok(buf)
}

fn write_bytes_to_file(bytes: &[u8], dest: &Path) -> bool {
    if bytes.is_empty() {
        return false;
    }
    // 简单校验是图片 (PNG/JPG/WEBP/GIF/ICO 魔数)
    let is_image = bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"RIFF")
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(b"\x00\x00\x01\x00");
    if !is_image {
        return false;
    }
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(dest, bytes).is_ok()
}

pub fn guess_mod_from_filename(file_name: &str) -> (String, String) {
    let name = file_name
        .replace(".jar.disabled", "")
        .replace(".jar", "");
    
    let parts: Vec<&str> = name.rsplitn(2, '-').collect();
    if parts.len() == 2 {
        (parts[1].to_string(), parts[0].to_string())
    } else {
        (name, "unknown".to_string())
    }
}
