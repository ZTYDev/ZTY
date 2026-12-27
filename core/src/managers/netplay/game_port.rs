use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const READY_CACHE: Duration = Duration::from_secs(15);
const MAX_LOG_FILES: usize = 12;
const MAX_LOG_TAIL: u64 = 384 * 1024;

#[derive(Debug, Clone)]
pub struct GamePortStatus {
    pub port: u16,
    pub listening: bool,
}

#[derive(Clone)]
pub struct GameTarget {
    preferred: u16,
    last: Arc<AtomicU16>,
    ready_at: Arc<Mutex<Option<Instant>>>,
}

impl GameTarget {
    pub fn new(preferred: u16) -> Self {
        Self {
            preferred,
            last: Arc::new(AtomicU16::new(preferred)),
            ready_at: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn resolve_cached(&self) -> GamePortStatus {
        let cached = self
            .ready_at
            .lock()
            .as_ref()
            .filter(|at| at.elapsed() < READY_CACHE)
            .is_some();
        if cached {
            return GamePortStatus {
                port: self.last.load(Ordering::Relaxed),
                listening: true,
            };
        }
        self.resolve().await
    }

    pub async fn resolve(&self) -> GamePortStatus {
        let status = self.resolve_uncached().await;
        *self.ready_at.lock() = status.listening.then(Instant::now);
        status
    }

    async fn resolve_uncached(&self) -> GamePortStatus {
        if is_listening(self.preferred).await {
            self.last.store(self.preferred, Ordering::Relaxed);
            return GamePortStatus {
                port: self.preferred,
                listening: true,
            };
        }

        let last = self.last.load(Ordering::Relaxed);
        if last != 0 && last != self.preferred && is_listening(last).await {
            return GamePortStatus {
                port: last,
                listening: true,
            };
        }

        let candidates = tokio::task::spawn_blocking(recent_game_ports)
            .await
            .unwrap_or_default();
        for port in &candidates {
            if *port == 0 {
                continue;
            }
            if is_listening(*port).await {
                self.last.store(*port, Ordering::Relaxed);
                return GamePortStatus {
                    port: *port,
                    listening: true,
                };
            }
        }

        let port = candidates
            .first()
            .copied()
            .filter(|port| *port != 0)
            .unwrap_or(last);
        self.last.store(port, Ordering::Relaxed);
        GamePortStatus {
            port,
            listening: false,
        }
    }
}

pub async fn is_listening(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect(("127.0.0.1", port)))
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false)
}

pub async fn start_dynamic_forwarder(
    preferred: u16,
) -> std::io::Result<(u16, JoinHandle<()>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let target = GameTarget::new(preferred);
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut downstream, _)) = listener.accept().await else {
                break;
            };
            let target = target.clone();
            tokio::spawn(async move {
                let status = target.resolve().await;
                if !status.listening {
                    return;
                }
                let Ok(mut upstream) = TcpStream::connect(("127.0.0.1", status.port)).await else {
                    return;
                };
                let _ = tokio::io::copy_bidirectional(&mut downstream, &mut upstream).await;
            });
        }
    });
    Ok((port, handle))
}

fn log_directories() -> Vec<PathBuf> {
    let base = crate::utils::get_app_base_dir();
    let mut dirs = HashSet::new();
    dirs.insert(base.join("logs"));
    dirs.insert(crate::utils::configured_game_dir().join("logs"));

    let instances = base.join("instances");
    if let Ok(entries) = std::fs::read_dir(instances) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.insert(path.join("logs"));
            }
        }
    }
    dirs.into_iter().collect()
}

fn recent_game_ports() -> Vec<u16> {
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    for dir in log_directories() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file()
                || path
                    .extension()
                    .and_then(|value| value.to_str())
                    .map(|value| !value.eq_ignore_ascii_case("log"))
                    .unwrap_or(true)
            {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((modified, path));
        }
    }
    files.sort_by(|left, right| right.0.cmp(&left.0));
    files.truncate(MAX_LOG_FILES);

    let mut ports = Vec::new();
    for (_, path) in files {
        let Some(content) = read_tail(&path) else {
            continue;
        };
        for line in content.lines().rev() {
            if let Some(port) = parse_game_port(line) {
                if !ports.contains(&port) {
                    ports.push(port);
                }
            }
        }
    }
    ports
}

fn read_tail(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let offset = length.saturating_sub(MAX_LOG_TAIL);
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_LOG_TAIL).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_game_port(line: &str) -> Option<u16> {
    for marker in ["Local game hosted on port", "本地游戏已在端口", "本地遊戲已在端口"] {
        if let Some(port) = port_after_marker(line, marker) {
            return Some(port);
        }
    }
    parse_server_port(line)
}

fn port_after_marker(line: &str, marker: &str) -> Option<u16> {
    let rest = line.split(marker).nth(1)?;
    let digits: String = rest
        .chars()
        .skip_while(|ch| !ch.is_ascii_digit())
        .take_while(|ch| ch.is_ascii_digit())
        .take(5)
        .collect();
    parse_port(&digits)
}

fn parse_server_port(line: &str) -> Option<u16> {
    const MARKER: &str = "Starting Minecraft server on";
    let rest = line.split(MARKER).nth(1)?.trim();
    let endpoint = rest.split_whitespace().next()?;
    let digits = endpoint.rsplit(':').next().unwrap_or(endpoint);
    parse_port(digits)
}

fn parse_port(value: &str) -> Option<u16> {
    value.parse::<u16>().ok().filter(|port| *port > 0)
}

#[cfg(test)]
mod tests {
    use super::parse_game_port;

    #[test]
    fn parses_lan_port_messages() {
        assert_eq!(
            parse_game_port("[12:00:00] [Server thread/INFO]: Local game hosted on port 52341"),
            Some(52341)
        );
        assert_eq!(
            parse_game_port("[12:00:00] [Server thread/INFO]: 本地游戏已在端口 49152 上开放"),
            Some(49152)
        );
    }

    #[test]
    fn parses_dedicated_server_endpoints() {
        assert_eq!(
            parse_game_port("Starting Minecraft server on *:25566"),
            Some(25566)
        );
        assert_eq!(
            parse_game_port("Starting Minecraft server on 0.0.0.0:25567"),
            Some(25567)
        );
    }
}
