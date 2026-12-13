use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    tauri_build::build();
    build_seed_map_engine();
}

/// 收集 cubiomes 引擎需要的 C 源文件（排除测试文件）。
fn collect_engine_sources(path: &Path, sources: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(path).expect("读取 cubiomes 源目录失败") {
        let entry = entry.expect("读取 cubiomes 目录项失败");
        let path = entry.path();
        if path.is_dir() {
            if matches!(
                entry.file_name().to_str(),
                Some(
                    "features" | "loot" | "loot_tables" | "barrels" | "chests" | "trial_chambers"
                        | "cjson"
                )
            ) {
                collect_engine_sources(&path, sources);
            }
        } else if path.extension().is_some_and(|extension| extension == "c")
            && path.file_name().is_some_and(|name| name != "tests.c")
        {
            sources.push(path);
        }
    }
}

/// 用 MinGW gcc 把 cubiomes + 桥接层编译成 DLL（Windows）。
/// 非 Windows 平台退回 cc 静态编译。
fn build_seed_map_engine() {
    let source = Path::new("vendor/cubiomes");
    if !source.is_dir() {
        panic!("缺少 vendor/cubiomes，种子地图引擎无法编译");
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let compatibility_header = out.join("cubiomes-loot-functions.h");
    let header = std::fs::read_to_string(source.join("loot/loot_functions.h"))
        .expect("读取 loot 头文件失败");
    let rng = std::fs::canonicalize(source.join("rng.h")).expect("定位 rng.h 失败");
    let header = header
        .replace(
            "RandomSource*, const int min",
            "RandomSource *unused_rnd, const int min",
        )
        .replace(
            "\"../rng.h\"",
            &format!("\"{}\"", rng.display().to_string().replace('\\', "/")),
        );
    std::fs::write(&compatibility_header, header).expect("写入兼容头文件失败");

    let mut sources = vec![
        PathBuf::from("src/seed_map/cubiomes_bridge.c"),
        PathBuf::from("src/seed_map/cubiomes_details.c"),
        PathBuf::from("src/seed_map/underground_volume.c"),
        PathBuf::from("src/seed_map/ancient_city_layout.c"),
    ];
    collect_engine_sources(source, &mut sources);
    sources.sort();

    for file in [
        "src/seed_map/cubiomes_bridge.c",
        "src/seed_map/cubiomes_details.c",
        "src/seed_map/underground_volume.c",
        "src/seed_map/ancient_city_layout.c",
        "src/seed_map/ancient_city_layout.h",
        "src/seed_map/cubiomes_bridge.h",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-changed=vendor/cubiomes");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-env-changed=ZTY_CUBIOMES_CC");
        let compiler = std::env::var_os("ZTY_CUBIOMES_CC")
            .or_else(|| std::env::var_os("AXOLOTL_CUBIOMES_CC"))
            .or_else(|| {
                // 本地自带的 MinGW 工具链（见 tools/README），避免用户手动配置 PATH。
                let local = std::path::PathBuf::from(
                    std::env::var_os("LOCALAPPDATA").unwrap_or_default(),
                )
                .join("zty-toolchain/mingw64/bin/gcc.exe");
                local.is_file().then(|| local.into_os_string())
            })
            .unwrap_or_else(|| "gcc".into());
        let dll = out.join("zty-cubiomes.dll");
        let architecture = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let target = Command::new(&compiler)
            .arg("-dumpmachine")
            .output()
            .unwrap_or_else(|error| panic!("无法运行种子地图 C 编译器 {:?}: {error}", compiler));
        let machine = String::from_utf8_lossy(&target.stdout);
        let prefix = if architecture == "x86_64" {
            "x86_64"
        } else if architecture == "aarch64" {
            "aarch64"
        } else {
            panic!("不支持的 Windows 架构: {architecture}")
        };
        assert!(
            target.status.success() && machine.starts_with(prefix),
            "种子地图编译器架构与 Rust 目标不一致: {machine}"
        );

        let status = Command::new(&compiler)
            .args([
                "-shared",
                "-O2",
                "-std=gnu11",
                "-fwrapv",
                "-static-libgcc",
                "-Wl,--export-all-symbols",
                "-Wl,--no-insert-timestamp",
                "-Ivendor/cubiomes",
            ])
            .arg("-include")
            .arg(&compatibility_header)
            .args(&sources)
            .arg("-o")
            .arg(&dll)
            .status()
            .expect("启动种子地图 C 编译器失败");
        assert!(status.success(), "种子地图引擎编译失败");

        println!("cargo:rustc-env=ZTY_CUBIOMES_BUILD_DLL={}", dll.display());

        // 把 DLL 放到可执行文件同级的 resources/seed-map，便于非 debug 场景加载。
        // OUT_DIR = target/<profile>/build/<pkg>-<hash>/out
        let mut profile_dir = out.clone();
        for _ in 0..3 {
            if let Some(parent) = profile_dir.parent() {
                profile_dir = parent.to_path_buf();
            }
        }
        let resources = profile_dir.join("resources/seed-map");
        if std::fs::create_dir_all(&resources).is_ok() {
            let _ = std::fs::copy(&dll, resources.join("zty-cubiomes.dll"));
        }
    } else {
        cc::Build::new()
            .flag("-include")
            .flag(compatibility_header.to_str().unwrap())
            .include(source)
            .files(&sources)
            .opt_level(3)
            .flag_if_supported("-fwrapv")
            .flag_if_supported("-std=gnu11")
            .warnings(false)
            .compile("zty-cubiomes");
        println!("cargo:rustc-link-lib=m");
    }
}
