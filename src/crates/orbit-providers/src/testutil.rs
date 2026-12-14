//! Test helpers: a local HTTP server that replays canned responses.
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// One-shot HTTP server: answers every connection with `status` and `body` (chunked, split at `split`).
pub async fn serve(status: &'static str, body: Vec<u8>, split: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let body = body.clone();
            tokio::spawn(async move {
                let mut b = [0u8; 4096];
                let _ = s.read(&mut b).await;
                let head = format!("HTTP/1.1 {status}\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n");
                s.write_all(head.as_bytes()).await.unwrap();
                let (a, c) = body.split_at(split.min(body.len()));
                for part in [a, c] {
                    if part.is_empty() {
                        continue;
                    }
                    s.write_all(format!("{:x}\r\n", part.len()).as_bytes())
                        .await
                        .unwrap();
                    s.write_all(part).await.unwrap();
                    s.write_all(b"\r\n").await.unwrap();
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                s.write_all(b"0\r\n\r\n").await.unwrap();
            });
        }
    });
    format!("http://{addr}")
}

/// Like `serve`, and also keeps each raw request (head and body) so a test can check the path, headers and JSON sent.
pub async fn serve_capture(
    status: &'static str,
    body: Vec<u8>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (body, log) = (body.clone(), log.clone());
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut b = [0u8; 4096];
                // Read until the head is complete and the body has its Content-Length.
                loop {
                    let n = s.read(&mut b).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&b[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if raw.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&raw).to_string());
                let head = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                s.write_all(head.as_bytes()).await.unwrap();
                s.write_all(&body).await.unwrap();
            });
        }
    });
    (format!("http://{addr}"), seen)
}
