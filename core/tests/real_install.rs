use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use zest_to_you::managers::minecraft_downloader::MinecraftDownloader;
use zest_to_you::managers::version_download::downloader::global_source_cooldowns;

fn live_enabled() -> bool {
    std::env::var("ZTY_LIVE_INSTALL").ok().as_deref() == Some("1")
}

fn leftover_parts(root: &std::path::Path) -> usize {
    let mut count = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with(".part") || name.contains(".seg") {
                count += 1;
                eprintln!("残留临时文件: {:?}", path);
            }
        }
    }
    count
}

fn count_files(root: &std::path::Path) -> usize {
    let mut count = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                count += 1;
            }
        }
    }
    count
}

fn dir_size(root: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(meta) = std::fs::metadata(&path) {
                total += meta.len();
            }
        }
    }
    total
}

#[test]
fn live_install_downloads_real_version() {
    if !live_enabled() {
        eprintln!("跳过: 需要 ZTY_LIVE_INSTALL=1");
        return;
    }

    let version_id = std::env::var("ZTY_LIVE_VERSION").unwrap_or_else(|_| "1.7.10".to_string());
    let with_assets = std::env::var("ZTY_LIVE_ASSETS").ok().as_deref() != Some("0");

    let persistent = std::env::var("ZTY_LIVE_DIR").ok();
    let temp = tempfile::tempdir().expect("创建临时目录");
    let base: PathBuf = match &persistent {
        Some(dir) => {
            let path = PathBuf::from(dir);
            std::fs::create_dir_all(&path).expect("创建持久目录");
            path
        }
        None => temp.path().to_path_buf(),
    };
    if persistent.is_some() {
        println!("[准备] 使用持久目录 {:?}", base);
    }
    let downloader = MinecraftDownloader::with_game_directory(base.clone(), ".minecraft".to_string());

    let progress_hits = Arc::new(AtomicUsize::new(0));
    let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");

    let started = Instant::now();
    let json = runtime
        .block_on(downloader.get_version_json(&version_id))
        .expect("获取版本 JSON 失败");
    println!("[阶段1] 版本 JSON {} 用时 {:?}", version_id, started.elapsed());

    let jar_started = Instant::now();
    let jar_path = runtime
        .block_on(downloader.download_version_jar_with_cancel(&json, None, None))
        .expect("下载客户端 JAR 失败");
    let jar_size = std::fs::metadata(&jar_path).map(|m| m.len()).unwrap_or(0);
    println!(
        "[阶段2] 客户端 JAR {:?} 用时 {:?} 大小 {} 字节",
        jar_path,
        jar_started.elapsed(),
        jar_size
    );
    assert!(jar_size > 0, "JAR 不能为空");

    let lib_started = Instant::now();
    let hits_for_lib = progress_hits.clone();
    let libraries = runtime
        .block_on(downloader.download_libraries_with_cancel(
            &json,
            Box::new(move |_p, _msg| {
                hits_for_lib.fetch_add(1, Ordering::Relaxed);
            }),
            None,
        ))
        .expect("下载库失败");
    println!(
        "[阶段3] 库文件 {} 个, 用时 {:?}",
        libraries,
        lib_started.elapsed()
    );

    if with_assets {
        let asset_started = Instant::now();
        let hits_for_asset = progress_hits.clone();
        let assets = runtime
            .block_on(downloader.download_assets_with_cancel(
                &json,
                Box::new(move |_p, _msg| {
                    hits_for_asset.fetch_add(1, Ordering::Relaxed);
                }),
                None,
                true,
            ))
            .expect("下载资源失败");
        println!(
            "[阶段4] 资源对象 {} 个, 用时 {:?}",
            assets,
            asset_started.elapsed()
        );
    } else {
        println!("[阶段4] 资源下载被 ZTY_LIVE_ASSETS=0 跳过");
    }

    let verify_started = Instant::now();
    let verify_result = runtime.block_on(downloader.verify_version_integrity(&version_id));
    if let Err(ref e) = verify_result {
        println!("[阶段5] 完整性校验失败: {}", e);
    }
    let ok = verify_result.unwrap_or(false);
    println!(
        "[阶段5] 完整性校验 {} 用时 {:?}",
        if ok { "通过" } else { "未通过" },
        verify_started.elapsed()
    );
    assert!(ok, "完整性校验必须通过");

    let parts = leftover_parts(&base);
    let files = count_files(&base);
    let size = dir_size(&base);
    let cooldowns = global_source_cooldowns().len();

    println!(
        "[汇总] 总用时 {:?} 文件 {} 个 总大小 {} 字节 ({} MB) 残留临时文件 {} 个 冷却源 {} 个 进度回调 {} 次",
        started.elapsed(),
        files,
        size,
        size / 1024 / 1024,
        parts,
        cooldowns,
        progress_hits.load(Ordering::Relaxed)
    );

    assert_eq!(parts, 0, "不应残留 .part / .seg 文件");
    assert!(files > 10, "下载产物数量异常: {}", files);
}

fn find_native_jar(root: &std::path::Path) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.contains("natives-windows") && name.ends_with(".jar") {
                return Some(path);
            }
        }
    }
    None
}

#[test]
fn native_missing_breaks_verify_and_redownload_heals() {
    if !live_enabled() {
        eprintln!("跳过: 需要 ZTY_LIVE_INSTALL=1");
        return;
    }

    let version_id = std::env::var("ZTY_LIVE_VERSION").unwrap_or_else(|_| "1.7.10".to_string());
    let persistent = std::env::var("ZTY_LIVE_DIR").ok();
    let temp = tempfile::tempdir().expect("创建临时目录");
    let base: PathBuf = match &persistent {
        Some(dir) => {
            let path = PathBuf::from(dir);
            std::fs::create_dir_all(&path).expect("创建持久目录");
            path
        }
        None => temp.path().to_path_buf(),
    };
    let downloader = MinecraftDownloader::with_game_directory(base.clone(), ".minecraft".to_string());
    let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");

    let json = runtime
        .block_on(downloader.get_version_json(&version_id))
        .expect("获取版本 JSON 失败");

    let jar = runtime
        .block_on(downloader.download_version_jar_with_cancel(&json, None, None))
        .expect("下载客户端 JAR 失败");
    println!("[自愈] JAR {:?}", jar);
    let libs = runtime
        .block_on(downloader.download_libraries_with_cancel(&json, Box::new(|_, _| {}), None))
        .expect("下载库失败");
    println!("[自愈] 库文件 {} 个", libs);
    assert!(
        runtime
            .block_on(downloader.verify_version_integrity(&version_id))
            .expect("校验调用失败"),
        "初次安装后校验必须通过"
    );

    let libs_dir = base.join(".minecraft").join("libraries");
    let native = find_native_jar(&libs_dir).expect("安装后应存在 natives 库");
    println!("[自愈] 删除 {:?}", native);
    std::fs::remove_file(&native).expect("删除 natives 失败");

    let broken = runtime.block_on(downloader.verify_version_integrity(&version_id));
    let broken_error = broken.expect_err("删除 natives 后校验必须失败");
    println!("[自愈] 校验报错 {}", broken_error);
    assert!(
        broken_error.contains("Native 库文件缺失"),
        "缺 natives 时应报缺失: {}",
        broken_error
    );

    let relibs = runtime
        .block_on(downloader.download_libraries_with_cancel(&json, Box::new(|_, _| {}), None))
        .expect("重新下载库失败");
    println!("[自愈] 重新下载 {} 个库文件", relibs);
    assert!(relibs >= 1, "缺失的 natives 必须被补回, 实际 {}", relibs);
    assert!(native.exists(), "natives 文件应被补回: {:?}", native);
    assert!(
        runtime
            .block_on(downloader.verify_version_integrity(&version_id))
            .expect("校验调用失败"),
        "补回后校验必须通过"
    );
    println!("[自愈] 结论: 缺失可被重下修复");
}

#[test]
fn live_speed_compare_mirror_vs_official() {
    if !live_enabled() {
        eprintln!("跳过: 需要 ZTY_LIVE_INSTALL=1");
        return;
    }
    let version_id = std::env::var("ZTY_LIVE_VERSION").unwrap_or_else(|_| "1.20.1".to_string());
    let temp = tempfile::tempdir().expect("创建临时目录");
    let downloader = MinecraftDownloader::with_game_directory(
        temp.path().to_path_buf(),
        ".minecraft".to_string(),
    );
    let runtime = tokio::runtime::Runtime::new().expect("创建 runtime");

    let json = runtime
        .block_on(downloader.get_version_json(&version_id))
        .expect("获取版本 JSON 失败");
    let official = json.downloads.client.url.clone();
    let mirror = downloader.sources.replace_version_url(&official);
    let size = json.downloads.client.size;
    println!("[对比] 官方 {} 镜像 {}", official, mirror);

    let dir = temp.path().join("speed");
    std::fs::create_dir_all(&dir).unwrap();

    let cases: Vec<(&str, String, Option<i64>)> = vec![
        ("官方-不带大小(强制单连接)", official.clone(), None),
        ("官方-带大小(可分片)", official.clone(), size),
        ("镜像-带大小(可分片)", mirror.clone(), size),
    ];
    let mut ok_cases = 0usize;
    for (label, url, case_size) in cases {
        let target = dir.join(format!("{}.jar", label.replace(['(', ')'], "_")));
        let started = Instant::now();
        let result = runtime.block_on(downloader.download_url_to(
            &[url],
            &target,
            case_size,
            None,
            None,
        ));
        let elapsed = started.elapsed();
        match result {
            Ok(()) => {
                let bytes = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                let mbps = (bytes as f64 / 1024.0 / 1024.0) / elapsed.as_secs_f64().max(0.001);
                println!(
                    "[对比] {} 用时 {:?} 大小 {} 字节 平均 {:.2} MB/s",
                    label, elapsed, bytes, mbps
                );
                assert!(bytes > 0);
                ok_cases += 1;
            }
            Err(e) => println!("[对比] {} 失败(记入观察, 不判失败): {}", label, e),
        }
    }
    println!("[对比] 成功 {} / 3 组, 冷却源 {} 个", ok_cases, global_source_cooldowns().len());
    assert!(ok_cases >= 1, "至少官方源要能下成功");
}