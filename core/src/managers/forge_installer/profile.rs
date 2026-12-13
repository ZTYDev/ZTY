//! `install_profile.json` 的结构定义与读取.
//!
//! Forge 1.13+ / NeoForge 的 installer.jar 内都带有一份 install_profile.json,
//! 其中 `data` 描述 processor 需要的变量, `processors` 描述补丁步骤,
//! `libraries` 描述 processor 运行所需的依赖.
//!
//! 旧版 Forge (1.12.2 及更早) 没有 processors, 只有 `install.filePath`,
//! 由 `legacy_install` 分支处理.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;

/// installer.jar 中的安装配置
#[derive(Debug, Clone, Deserialize)]
pub struct InstallProfile {
    /// 加载器版本 ID (如 "1.20.1-forge-47.4.10", "neoforge-21.1.80")
    #[serde(default)]
    pub version: Option<String>,
    /// data 变量表: 每个变量分别给出 client / server 侧取值
    #[serde(default)]
    pub data: HashMap<String, SideValue>,
    /// 补丁步骤, 按数组顺序执行
    #[serde(default)]
    pub processors: Vec<ProcessorProfile>,
    /// processor 所需的库文件
    #[serde(default)]
    pub libraries: Vec<ProfileLibrary>,
    /// 旧版 installer 的安装信息 (无 processors 时使用)
    #[serde(default)]
    pub install: Option<LegacyInstall>,
}

/// data 变量的客户端取值
#[derive(Debug, Clone, Deserialize)]
pub struct SideValue {
    #[serde(default)]
    pub client: Option<String>,
}

/// 单个 processor 定义
#[derive(Debug, Clone, Deserialize)]
pub struct ProcessorProfile {
    /// 适用的端; 为空表示通用
    #[serde(default)]
    pub sides: Vec<String>,
    /// processor 主 jar 的 maven 坐标
    pub jar: String,
    /// 额外 classpath (maven 坐标)
    #[serde(default)]
    pub classpath: Vec<String>,
    /// 传给 main class 的参数, 含 `{VAR}` 与 `[maven:coord]` 占位符
    #[serde(default)]
    pub args: Vec<String>,
    /// 输出产物: 左值为产物路径占位符, 右值为期望的 SHA1 占位符
    #[serde(default)]
    pub outputs: HashMap<String, String>,
}

/// install_profile 中的库条目
#[derive(Debug, Clone, Deserialize)]
pub struct ProfileLibrary {
    /// maven 坐标, 可能带 `@zip` / `@jar` 后缀
    pub name: String,
    #[serde(default)]
    pub downloads: Option<ProfileDownloads>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileDownloads {
    #[serde(default)]
    pub artifact: Option<ProfileArtifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileArtifact {
    /// libraries 目录下的相对路径
    pub path: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<i64>,
}

/// 旧版 installer 的 install 字段
#[derive(Debug, Clone, Deserialize)]
pub struct LegacyInstall {
    /// installer.jar 内部的文件名 (如 forge-1.12.2-...-universal.jar)
    #[serde(rename = "filePath", default)]
    pub file_path: Option<String>,
    /// 目标 maven 坐标
    #[serde(default)]
    pub path: Option<String>,
}

impl InstallProfile {
    /// 从 installer.jar 中读取 install_profile.json
    pub fn read_from_jar(installer_path: &Path) -> Result<Self, String> {
        let file = File::open(installer_path)
            .map_err(|e| format!("打开 installer 失败 ({:?}): {}", installer_path, e))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| format!("installer 不是有效的 jar ({:?}): {}", installer_path, e))?;

        let mut entry = archive
            .by_name("install_profile.json")
            .map_err(|e| format!("installer 内缺少 install_profile.json: {}", e))?;

        let mut content = String::new();
        entry
            .read_to_string(&mut content)
            .map_err(|e| format!("读取 install_profile.json 失败: {}", e))?;

        serde_json::from_str(&content).map_err(|e| format!("解析 install_profile.json 失败: {}", e))
    }

    /// 取出 client 侧的 data 原始值
    pub fn client_data(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for (key, value) in &self.data {
            if let Some(raw) = &value.client {
                map.insert(key.clone(), raw.clone());
            }
        }
        map
    }

    /// 是否为旧版无 processors 的 installer
    pub fn is_legacy(&self) -> bool {
        self.processors.is_empty()
    }
}
