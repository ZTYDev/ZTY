use std::sync::Arc;

use parking_lot::Mutex;
use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::mpsc;

const MAX_PENDING: usize = 64;

struct Queue {
    tx: Option<mpsc::UnboundedSender<Vec<u8>>>,
    pending: Vec<Vec<u8>>,
}

pub struct Stream {
    queue: Mutex<Queue>,
}

impl Stream {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::new(Queue {
                tx: None,
                pending: Vec::new(),
            }),
        })
    }

    pub fn write(&self, data: Vec<u8>) {
        let mut queue = self.queue.lock();
        if let Some(tx) = queue.tx.as_ref() {
            let _ = tx.send(data);
        } else if queue.pending.len() < MAX_PENDING {
            queue.pending.push(data);
        }
    }

    pub fn attach(self: &Arc<Self>, writer: OwnedWriteHalf) {
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        {
            let mut queue = self.queue.lock();
            for item in queue.pending.drain(..) {
                let _ = tx.send(item);
            }
            queue.tx = Some(tx);
        }
        tokio::spawn(async move {
            let mut writer = writer;
            while let Some(data) = rx.recv().await {
                if writer.write_all(&data).await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });
    }
}
