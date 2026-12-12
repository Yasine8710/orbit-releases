//! Phase 0 spike for ADR-003: reqwest + rustls streaming of a Gemini-style SSE response from a local mock,
//! timing first token. Chunks are split mid-event on purpose to test the parser.
use futures_util::StreamExt;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Pulls `text` parts out of complete `data:` lines; keeps a partial tail in `buf`.
fn drain(buf: &mut String, out: &mut String) {
    while let Some(i) = buf.find("\n\n") {
        let ev: String = buf.drain(..i + 2).collect();
        for line in ev.lines() {
            if let Some(d) = line.strip_prefix("data: ") {
                let v: serde_json::Value = serde_json::from_str(d).unwrap();
                if let Some(t) = v["candidates"][0]["content"]["parts"][0]["text"].as_str() {
                    out.push_str(t);
                }
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let mut b = [0u8; 2048];
        let _ = s.read(&mut b).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n").await.unwrap();
        let ev = ["data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Bonjour \"}]}}]}\n\n",
                  "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"\u{645}\u{631}\u{62d}\u{628}\u{627}\"}]}}]}\n\n"];
        let all = ev.concat();
        let (a, c) = all.as_bytes().split_at(30); // split inside the first event
        for part in [a, c] {
            s.write_all(format!("{:x}\r\n", part.len()).as_bytes())
                .await
                .unwrap();
            s.write_all(part).await.unwrap();
            s.write_all(b"\r\n").await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        s.write_all(b"0\r\n\r\n").await.unwrap();
    });
    let t = Instant::now();
    let r = reqwest::get(format!("http://{addr}/stream")).await.unwrap();
    let mut st = r.bytes_stream();
    let (mut buf, mut out, mut first) = (String::new(), String::new(), None);
    while let Some(c) = st.next().await {
        buf.push_str(&String::from_utf8_lossy(&c.unwrap()));
        drain(&mut buf, &mut out);
        if first.is_none() && !out.is_empty() {
            first = Some(t.elapsed());
        }
    }
    println!(
        "text = {out:?}; first token after {:?}; total {:?}",
        first,
        t.elapsed()
    );
    assert_eq!(out, "Bonjour \u{645}\u{631}\u{62d}\u{628}\u{627}");
}
