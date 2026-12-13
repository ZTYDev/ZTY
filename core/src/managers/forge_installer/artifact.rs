//! maven 坐标解析与库文件路径/下载地址推导.
//!
//! processor 的 jar、classpath、data 变量以及 args 中出现的 `[group:artifact:version]`
//! 都通过这里统一解析为 libraries 目录下的真实路径与候选下载地址.

use std::path::{Path, PathBuf};

use super::profile::{InstallProfile, ProfileArtifact};

/// 解析后的库文件信息
pub struct ResolvedArtifact {
    /// 目标文件路径
    pub path: PathBuf,
    /// 候选下载地址 (镜像优先); 产物型 token 为空
    pub urls: Vec<String>,
    pub sha1: Option<String>,
    pub size: Option<i64>,
}

/// maven 坐标
#[derive(Debug, Clone)]
pub struct Coordinate {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
    pub extension: String,
}

impl Coordinate {
    /// 解析 `group:artifact:version[:classifier][@ext]`
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim().trim_start_matches('[').trim_end_matches(']');
        if raw.is_empty() {
            return Err("maven 坐标为空".to_string());
        }

        // `@ext` 后缀优先; 若同时存在第 5 段扩展名, 第 5 段优先
        let (body, at_ext) = match raw.rsplit_once('@') {
            Some((body, ext)) if !ext.contains(':') => (body, Some(ext.to_string())),
            _ => (raw, None),
        };

        let parts: Vec<&str> = body.split(':').collect();
        if parts.len() < 3 {
            return Err(format!("无法解析的 maven 坐标: {}", raw));
        }

        let mut extension = at_ext.unwrap_or_else(|| "jar".to_string());
        let classifier = match parts.len() {
            3 => None,
            4 => Some(parts[3].to_string()),
            _ => {
                // group:artifact:version:classifier:ext
                if let Some(ext) = parts.get(4) {
                    if !ext.is_empty() {
                        extension = ext.to_string();
                    }
                }
                Some(parts[3].to_string())
            }
        };

        Ok(Coordinate {
            group: parts[0].to_string(),
            artifact: parts[1].to_string(),
            version: parts[2].to_string(),
            classifier,
            extension,
        })
    }

    /// libraries 目录下的相对路径, 如 net/minecraftforge/forge/1.20.1-47.4.10/xxx.jar
    pub fn maven_path(&self) -> String {
        let group_path = self.group.replace('.', "/");
        let file_name = match &self.classifier {
            Some(classifier) if !classifier.is_empty() => {
                format!("{}-{}-{}.{}", self.artifact, self.version, classifier, self.extension)
            }
            _ => format!("{}-{}.{}", self.artifact, self.version, self.extension),
        };
        format!(
            "{}/{}/{}/{}",
            group_path, self.artifact, self.version, file_name
        )
    }

    /// 去掉扩展名的比较用名称
    pub fn comparable_name(&self) -> String {
        match &self.classifier {
            Some(classifier) if !classifier.is_empty() => {
                format!("{}:{}:{}:{}", self.group, self.artifact, self.version, classifier)
            }
            _ => format!("{}:{}:{}", self.group, self.artifact, self.version),
        }
    }

    /// 去掉 `@ext` 后的库名 (用于与 install_profile.libraries 匹配)
    pub fn normalize_library_name(name: &str) -> String {
        match name.rsplit_once('@') {
            Some((body, ext)) if !ext.contains(':') => body.to_string(),
            _ => name.to_string(),
        }
    }
}

/// 坐标 -> 路径 + 下载地址解析器
pub struct ArtifactResolver<'a> {
    pub profile: &'a InstallProfile,
    pub libraries_dir: &'a Path,
    /// 原版客户端 jar ({MINECRAFT_JAR})
    pub mc_jar: &'a Path,
    /// 原版 client_mappings 的落盘路径 (若可获得)
    pub mappings_path: Option<&'a Path>,
}

impl<'a> ArtifactResolver<'a> {
    pub fn resolve(&self, raw_coord: &str) -> Result<ResolvedArtifact, String> {
        let coord = Coordinate::parse(raw_coord)?;

        // net.minecraft:client 等原版 token 不在 install_profile.libraries 中
        if coord.group == "net.minecraft" && coord.artifact == "client" {
            return Ok(self.resolve_minecraft_client(&coord));
        }

        // 1) install_profile.libraries 里有明确下载信息时优先使用
        if let Some(lib) = self.find_library(&coord) {
            if let Some(artifact) = lib {
                let mut relative = artifact.path.clone();
                // 坐标显式声明了不同的扩展名时以坐标为准 (如 @zip)
                if coord.extension != "jar" {
                    if let Some(dot) = relative.rfind('.') {
                        if dot > relative.rfind('/').unwrap_or(0) {
                            relative.truncate(dot);
                            relative.push('.');
                            relative.push_str(&coord.extension);
                        }
                    }
                }
                return Ok(ResolvedArtifact {
                    path: self.libraries_dir.join(relative),
                    urls: url_candidates(&artifact.url, &artifact.path),
                    sha1: artifact.sha1.clone(),
                    size: artifact.size,
                });
            }
        }

        // 2) 没有下载信息: 产物型 token (由 processor 生成) 或缺失依赖, 交给调用方处理
        let maven_path = coord.maven_path();
        let urls = default_repo_urls(&coord.group, &maven_path);
        Ok(ResolvedArtifact {
            path: self.libraries_dir.join(maven_path),
            urls,
            sha1: None,
            size: None,
        })
    }

    /// 在 install_profile.libraries 中查找坐标对应的 artifact
    fn find_library(&self, coord: &Coordinate) -> Option<Option<&ProfileArtifact>> {
        let wanted = coord.comparable_name();
        for lib in &self.profile.libraries {
            let normalized = Coordinate::normalize_library_name(&lib.name);
            if normalized != wanted {
                continue;
            }
            let artifact = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref());
            return Some(artifact);
        }
        None
    }

    fn resolve_minecraft_client(&self, coord: &Coordinate) -> ResolvedArtifact {
        // net.minecraft:client:<version> 不带 classifier 即原版客户端 jar
        let classifier = coord.classifier.as_deref();
        if classifier.is_none() || classifier == Some("") {
            return ResolvedArtifact {
                path: self.mc_jar.to_path_buf(),
                urls: Vec::new(),
                sha1: None,
                size: None,
            };
        }

        if classifier == Some("mappings") && coord.extension == "txt" {
            let path = match self.mappings_path {
                Some(path) => path.to_path_buf(),
                None => self.libraries_dir.join(format!(
                    "net/minecraft/client/{0}/client-{0}-mappings.txt",
                    coord.version
                )),
            };
            return ResolvedArtifact {
                path,
                urls: Vec::new(),
                sha1: None,
                size: None,
            };
        }

        // slim / extra / srg / unpacked 等由 processor 生成的产物
        ResolvedArtifact {
            path: self.libraries_dir.join(coord.maven_path()),
            urls: Vec::new(),
            sha1: None,
            size: None,
        }
    }
}

/// 官方地址 -> BMCLAPI 镜像 + 官方回退
pub fn url_candidates(original_url: &str, maven_path: &str) -> Vec<String> {
    let mirror = format!("https://bmclapi2.bangbang93.com/maven/{}", maven_path);
    let mut urls = Vec::new();

    let mirrored_host = original_url.starts_with("https://maven.minecraftforge.net/")
        || original_url.starts_with("https://files.minecraftforge.net/maven/")
        || original_url.starts_with("https://maven.neoforged.net/releases/")
        || original_url.starts_with("https://libraries.minecraft.net/");

    if mirrored_host {
        urls.push(mirror);
    }
    if !urls.iter().any(|u| u == original_url) {
        urls.push(original_url.to_string());
    }
    urls
}

/// 根据 group 推导候选 maven 地址
pub fn default_repo_urls(group: &str, maven_path: &str) -> Vec<String> {
    let mirror = format!("https://bmclapi2.bangbang93.com/maven/{}", maven_path);

    let official: Vec<String> = if group.starts_with("net.neoforged") {
        vec![format!("https://maven.neoforged.net/releases/{}", maven_path)]
    } else if group.starts_with("net.minecraftforge")
        || group.starts_with("de.oceanlabs.mcp")
        || group.starts_with("cpw.mods")
    {
        vec![
            format!("https://maven.minecraftforge.net/{}", maven_path),
            format!("https://libraries.minecraft.net/{}", maven_path),
        ]
    } else {
        vec![
            format!("https://repo1.maven.org/maven2/{}", maven_path),
            format!("https://libraries.minecraft.net/{}", maven_path),
        ]
    };

    let mut urls = vec![mirror];
    for url in official {
        if !urls.iter().any(|u| u == &url) {
            urls.push(url);
        }
    }
    urls
}

/// 是否为 40 位十六进制 SHA1
pub fn is_sha1(value: &str) -> bool {
    value.len() == 40 && value.chars().all(|c| c.is_ascii_hexdigit())
}
