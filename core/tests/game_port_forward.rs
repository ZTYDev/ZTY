use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use zest_to_you::managers::netplay::game_port;

async fn unused_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn start_echo(port: u16) {
    let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 || stream.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
}

#[tokio::test]
async fn forwarder_recovers_when_game_port_opens_later() {
    let game_port = unused_port().await;
    let (forward_port, task) = game_port::start_dynamic_forwarder(game_port)
        .await
        .unwrap();

    assert!(!game_port::is_listening(game_port).await);
    start_echo(game_port).await;

    let mut client = tokio::time::timeout(
        Duration::from_secs(3),
        TcpStream::connect(("127.0.0.1", forward_port)),
    )
    .await
    .expect("connect timeout")
    .expect("connect failed");
    client.write_all(b"zty").await.unwrap();
    let mut buf = [0u8; 3];
    tokio::time::timeout(Duration::from_secs(3), client.read_exact(&mut buf))
        .await
        .expect("read timeout")
        .unwrap();
    assert_eq!(&buf, b"zty");
    task.abort();
}
