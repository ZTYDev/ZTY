use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, connect_async_tls_with_config, Connector, WebSocketStream};

struct Conn {
    id: String,
    username: String,
    room: String,
    tx: mpsc::UnboundedSender<String>,
}

#[derive(Default)]
struct Rooms {
    conns: HashMap<String, Conn>,
}

impl Rooms {
    fn room_count(&self) -> u64 {
        let mut rooms: Vec<&str> = self.conns.values().map(|c| c.room.as_str()).collect();
        rooms.sort_unstable();
        rooms.dedup();
        rooms.len() as u64
    }
}

fn send_to(tx: &mpsc::UnboundedSender<String>, value: &Value) {
    let _ = tx.send(value.to_string());
}

async fn handle_conn<S>(
    ws: WebSocketStream<S>,
    rooms: Arc<Mutex<Rooms>>,
    counter: Arc<AtomicU64>,
    mut shutdown: watch::Receiver<bool>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut source) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sink.send(Message::Text(text)).await.is_err() {
                break;
            }
        }
    });

    let first = tokio::time::timeout(Duration::from_secs(10), source.next()).await;
    let join = match first {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Value>(&text).ok(),
        _ => None,
    };
    let Some(join) = join else {
        writer.abort();
        return;
    };
    if join.get("type").and_then(|v| v.as_str()) != Some("join") {
        writer.abort();
        return;
    }
    let room = join
        .get("room_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let username = join
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("玩家")
        .to_string();
    if room.is_empty() {
        writer.abort();
        return;
    }
    let client_id = uuid::Uuid::new_v4().to_string();

    let existing: Vec<Value> = {
        let mut state = rooms.lock();
        let existing: Vec<Value> = state
            .conns
            .values()
            .filter(|c| c.room == room && c.id != client_id)
            .map(|c| json!({"client_id": c.id, "username": c.username}))
            .collect();
        state.conns.insert(
            client_id.clone(),
            Conn {
                id: client_id.clone(),
                username: username.clone(),
                room: room.clone(),
                tx: tx.clone(),
            },
        );
        counter.store(state.room_count(), Ordering::Relaxed);
        existing
    };

    send_to(
        &tx,
        &json!({
            "type": "joined",
            "room_id": room,
            "client_id": client_id,
            "peers": existing.len(),
            "existing_peers": existing,
        }),
    );

    {
        let targets: Vec<mpsc::UnboundedSender<String>> = {
            let state = rooms.lock();
            state
                .conns
                .values()
                .filter(|c| c.room == room && c.id != client_id)
                .map(|c| c.tx.clone())
                .collect()
        };
        for target in targets {
            send_to(
                &target,
                &json!({
                    "type": "user_joined",
                    "username": username,
                    "client_id": client_id,
                }),
            );
        }
    }

    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
            message = source.next() => {
                let Some(Ok(Message::Text(text))) = message else { break };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if !matches!(kind, "offer" | "answer" | "ice_candidate" | "get_room_clients") {
                    continue;
                }
                let mut outgoing = value.clone();
                outgoing["sender_id"] = Value::String(client_id.clone());
                if kind == "get_room_clients" {
                    let clients: Vec<Value> = {
                        let state = rooms.lock();
                        state
                            .conns
                            .values()
                            .filter(|c| c.room == room)
                            .map(|c| json!({"client_id": c.id, "username": c.username}))
                            .collect()
                    };
                    send_to(&tx, &json!({"type": "room_clients", "clients": clients}));
                    continue;
                }
                let target = value.get("target_id").and_then(|v| v.as_str()).unwrap_or("");
                let targets: Vec<mpsc::UnboundedSender<String>> = {
                    let state = rooms.lock();
                    if !target.is_empty() {
                        state
                            .conns
                            .values()
                            .filter(|c| c.id == target)
                            .map(|c| c.tx.clone())
                            .collect()
                    } else {
                        state
                            .conns
                            .values()
                            .filter(|c| c.room == room && c.id != client_id)
                            .map(|c| c.tx.clone())
                            .collect()
                    }
                };
                for target in targets {
                    send_to(&target, &outgoing);
                }
            }
        }
    }

    {
        let mut state = rooms.lock();
        state.conns.remove(&client_id);
        counter.store(state.room_count(), Ordering::Relaxed);
    }
    {
        let targets: Vec<mpsc::UnboundedSender<String>> = {
            let state = rooms.lock();
            state
                .conns
                .values()
                .filter(|c| c.room == room)
                .map(|c| c.tx.clone())
                .collect()
        };
        for target in targets {
            send_to(
                &target,
                &json!({
                    "type": "user_left",
                    "username": username,
                    "client_id": client_id,
                }),
            );
        }
    }
    writer.abort();
}

pub async fn run_server(
    port: u16,
    tls: Option<TlsAcceptor>,
    counter: Arc<AtomicU64>,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    let rooms: Arc<Mutex<Rooms>> = Arc::new(Mutex::new(Rooms::default()));
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    return Ok(());
                }
            }
            result = listener.accept() => {
                let Ok((stream, _)) = result else { continue };
                let rooms = rooms.clone();
                let counter = counter.clone();
                let shutdown = shutdown.clone();
                let acceptor = tls.clone();
                tokio::spawn(async move {
                    match acceptor {
                        Some(acceptor) => {
                            if let Ok(tls_stream) = acceptor.accept(stream).await {
                                if let Ok(ws) = accept_async(tls_stream).await {
                                    handle_conn(ws, rooms, counter, shutdown).await;
                                }
                            }
                        }
                        None => {
                            if let Ok(ws) = accept_async(stream).await {
                                handle_conn(ws, rooms, counter, shutdown).await;
                            }
                        }
                    }
                });
            }
        }
    }
}

fn tls_dir() -> std::path::PathBuf {
    crate::utils::get_app_base_dir().join("netplay-tls")
}

fn fingerprint_bytes(cert: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(cert);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub fn format_fingerprint(cert: &[u8]) -> String {
    hex::encode(fingerprint_bytes(cert))
}

fn normalize_fingerprint(text: &str) -> Option<[u8; 32]> {
    let cleaned: String = text
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.len() != 64 {
        return None;
    }
    let bytes = hex::decode(cleaned).ok()?;
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Some(out)
}

fn load_or_create_cert() -> Result<(Vec<u8>, Vec<u8>), String> {
    let dir = tls_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 TLS 目录失败: {}", e))?;
    let cert_path = dir.join("cert.der");
    let key_path = dir.join("key.der");
    if cert_path.exists() && key_path.exists() {
        if let (Ok(cert), Ok(key)) = (std::fs::read(&cert_path), std::fs::read(&key_path)) {
            if !cert.is_empty() && !key.is_empty() {
                return Ok((cert, key));
            }
        }
    }
    let mut names = vec!["localhost".to_string(), "zty.local".to_string()];
    for addr in super::get_local_addrs() {
        names.push(addr);
    }
    let certified = rcgen::generate_simple_self_signed(names).map_err(|e| format!("生成 TLS 证书失败: {}", e))?;
    let cert = certified.cert.der().to_vec();
    let key = certified.key_pair.serialize_der();
    std::fs::write(&cert_path, &cert).map_err(|e| format!("保存证书失败: {}", e))?;
    std::fs::write(&key_path, &key).map_err(|e| format!("保存私钥失败: {}", e))?;
    Ok((cert, key))
}

pub fn ensure_server_tls() -> Result<(TlsAcceptor, String), String> {
    let (cert, key) = load_or_create_cert()?;
    let cert_der = rustls::pki_types::CertificateDer::from(cert.clone());
    let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(
        rustls::pki_types::PrivatePkcs8KeyDer::from(key),
    );
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .map_err(|e| format!("配置 TLS 失败: {}", e))?;
    Ok((TlsAcceptor::from(Arc::new(config)), format_fingerprint(&cert)))
}

#[derive(Debug)]
struct PinnedVerifier {
    expected: [u8; 32],
}

impl rustls::client::danger::ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if fingerprint_bytes(end_entity.as_ref()) == self.expected {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("TLS 证书指纹不匹配".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn build_client_config(fingerprint: Option<&str>) -> Result<rustls::ClientConfig, String> {
    if let Some(text) = fingerprint {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return build_native_config();
        }
        let expected = normalize_fingerprint(trimmed)
            .ok_or_else(|| "TLS 指纹格式无效（应为 64 位十六进制）".to_string())?;
        return Ok(rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedVerifier { expected }))
            .with_no_client_auth());
    }
    build_native_config()
}

fn build_native_config() -> Result<rustls::ClientConfig, String> {
    let certs = rustls_native_certs::load_native_certs()
        .map_err(|e| format!("加载系统根证书失败: {}", e))?;
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(certs);
    Ok(rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

#[derive(Clone)]
pub struct WsSender {
    tx: mpsc::UnboundedSender<String>,
}

impl WsSender {
    pub fn send(&self, value: &Value) {
        let _ = self.tx.send(value.to_string());
    }
}

pub struct WsSignalClient {
    tx: mpsc::UnboundedSender<String>,
    rx: mpsc::UnboundedReceiver<Value>,
    pub client_id: String,
    writer: tokio::task::JoinHandle<()>,
    reader: tokio::task::JoinHandle<()>,
}

impl Drop for WsSignalClient {
    fn drop(&mut self) {
        self.writer.abort();
        self.reader.abort();
    }
}

impl WsSignalClient {
    pub async fn connect(
        url: &str,
        room: &str,
        username: &str,
        tls_fingerprint: Option<&str>,
    ) -> anyhow::Result<Self> {
        let request = url
            .into_client_request()
            .map_err(|e| anyhow::anyhow!("信令地址无效: {}", e))?;
        let connector = if url.starts_with("wss://") {
            let config = build_client_config(tls_fingerprint).map_err(anyhow::Error::msg)?;
            Some(Connector::Rustls(Arc::new(config)))
        } else {
            None
        };
        let (mut ws, _) = tokio::time::timeout(
            Duration::from_secs(10),
            connect_async_tls_with_config(request, None, false, connector),
        )
        .await
        .map_err(|_| anyhow::anyhow!("连接信令服务器超时"))?
        .map_err(|e| anyhow::anyhow!("连接信令服务器失败: {}", e))?;
        let join = json!({
            "type": "join",
            "room_id": room,
            "username": username,
        });
        ws.send(Message::Text(join.to_string())).await?;

        let joined = tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(message) = ws.next().await {
                let Ok(Message::Text(text)) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if value.get("type").and_then(|v| v.as_str()) == Some("joined") {
                    return Some(value);
                }
            }
            None
        })
        .await
        .map_err(|_| anyhow::anyhow!("等待加入房间响应超时"))?;
        let Some(joined) = joined else {
            return Err(anyhow::anyhow!("信令服务器拒绝加入房间"));
        };
        let client_id = joined
            .get("client_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let (mut sink, mut source) = ws.split();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<String>();
        let (msg_tx, msg_rx) = mpsc::unbounded_channel::<Value>();

        if let Some(first) = joined.get("existing_peers").cloned() {
            let value = json!({"type": "existing_peers", "peers": first});
            let _ = msg_tx.send(value);
        }

        let writer = tokio::spawn(async move {
            while let Some(text) = cmd_rx.recv().await {
                if sink.send(Message::Text(text)).await.is_err() {
                    break;
                }
            }
        });
        let reader = tokio::spawn(async move {
            while let Some(message) = source.next().await {
                let Ok(Message::Text(text)) = message else {
                    continue;
                };
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if msg_tx.send(value).is_err() {
                        break;
                    }
                }
            }
        });

        Ok(Self {
            tx: cmd_tx,
            rx: msg_rx,
            client_id,
            writer,
            reader,
        })
    }

    pub fn send(&self, value: &Value) {
        let _ = self.tx.send(value.to_string());
    }

    pub fn sender(&self) -> WsSender {
        WsSender {
            tx: self.tx.clone(),
        }
    }

    pub async fn next(&mut self, timeout: Duration) -> Option<Value> {
        tokio::time::timeout(timeout, self.rx.recv())
            .await
            .ok()
            .flatten()
    }
}
