use std::time::Duration;

use rand::Rng;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use zest_to_you::managers::netplay::{mclink, webrtc_link, ws_signal, NetplayState};

async fn spawn_echo(port: u16) -> tokio::task::JoinHandle<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                loop {
                    match socket.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if socket.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
    })
}

fn random_room() -> String {
    let mut rng = rand::thread_rng();
    (0..8)
        .map(|_| "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".as_bytes()[rng.gen_range(0..32)] as char)
        .collect()
}

async fn echo_roundtrip(port: u16) -> bool {
    let Ok(Ok(mut stream)) =
        tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(("127.0.0.1", port))).await
    else {
        return false;
    };
    if tokio::time::timeout(Duration::from_secs(5), stream.write_all(b"ZTY-PING"))
        .await
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 16];
    match tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf)).await {
        Ok(Ok(n)) if n >= 8 => &buf[..n] == b"ZTY-PING",
        _ => false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mclink_end_to_end() {
    let mc_port = 25791;
    let local_port = 25792;
    let _echo = spawn_echo(mc_port).await;
    let room = random_room();
    let host_state = NetplayState::new();
    let guest_state = NetplayState::new();
    let (_host_tx, host_rx) = watch::channel(false);
    let (_guest_tx, guest_rx) = watch::channel(false);

    mclink::start_host(
        host_state.clone(),
        mc_port,
        room.clone(),
        "host".into(),
        host_rx,
    )
    .await
    .expect("host start");
    mclink::start_guest(
        guest_state.clone(),
        room,
        local_port,
        "guest".into(),
        guest_rx,
    )
    .await
    .expect("guest start");

    let mut connected = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if echo_roundtrip(local_port).await {
            connected = true;
            break;
        }
    }
    assert!(connected, "MCLink 隧道未能转发数据");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn webrtc_tls_end_to_end() {
    let tls_port = 25966;
    let mc_port = 25967;
    let local_port = 25968;
    let _echo = spawn_echo(mc_port).await;
    let room = random_room();
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (ws_tx, ws_rx) = watch::channel(false);
    let (acceptor, fingerprint) = ws_signal::ensure_server_tls().expect("tls setup");
    let server = tokio::spawn(ws_signal::run_server(
        tls_port,
        Some(acceptor),
        counter,
        ws_rx,
    ));
    let url = format!("wss://127.0.0.1:{}", tls_port);

    let host_state = NetplayState::new();
    let guest_state = NetplayState::new();
    let (_host_tx, host_rx) = watch::channel(false);
    let (_guest_tx, guest_rx) = watch::channel(false);

    webrtc_link::start_host(
        host_state.clone(),
        mc_port,
        room.clone(),
        "host".into(),
        url.clone(),
        Some(fingerprint.clone()),
        host_rx,
    )
    .await
    .expect("webrtc tls host start");
    webrtc_link::start_guest(
        guest_state.clone(),
        room,
        local_port,
        "guest".into(),
        url,
        Some(fingerprint),
        guest_rx,
    )
    .await
    .expect("webrtc tls guest start");

    let mut connected = false;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if echo_roundtrip(local_port).await {
            connected = true;
            break;
        }
    }
    let _ = ws_tx.send(true);
    server.abort();
    assert!(connected, "WebRTC TLS 数据通道未能转发数据");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn webrtc_end_to_end() {
    let ws_port = 25865;
    let mc_port = 25866;
    let local_port = 25867;
    let _echo = spawn_echo(mc_port).await;
    let room = random_room();
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (ws_tx, ws_rx) = watch::channel(false);
    let server = tokio::spawn(ws_signal::run_server(ws_port, None, counter, ws_rx));
    let url = format!("ws://127.0.0.1:{}", ws_port);

    let host_state = NetplayState::new();
    let guest_state = NetplayState::new();
    let (_host_tx, host_rx) = watch::channel(false);
    let (_guest_tx, guest_rx) = watch::channel(false);

    webrtc_link::start_host(
        host_state.clone(),
        mc_port,
        room.clone(),
        "host".into(),
        url.clone(),
        None,
        host_rx,
    )
    .await
    .expect("webrtc host start");
    webrtc_link::start_guest(
        guest_state.clone(),
        room,
        local_port,
        "guest".into(),
        url,
        None,
        guest_rx,
    )
    .await
    .expect("webrtc guest start");

    let mut connected = false;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if echo_roundtrip(local_port).await {
            connected = true;
            break;
        }
    }
    let _ = ws_tx.send(true);
    server.abort();
    assert!(connected, "WebRTC 数据通道未能转发数据");
}
