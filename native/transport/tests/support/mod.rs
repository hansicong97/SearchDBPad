//! HTTP fixtures shared by the read-only and desktop feature tests.
use serde_json::Value;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};
pub const WAIT: Duration = Duration::from_secs(5);

pub async fn request(listener: &TcpListener, expected: &str) -> (TcpStream, Vec<u8>) {
    let (socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert_eq!(line, format!("{expected} HTTP/1.1\r\n"));
    let mut length = 0usize;
    loop {
        line.clear();
        assert!(socket.read_line(&mut line).await.unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            length = len.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    socket.read_exact(&mut body).await.unwrap();
    (socket.into_inner(), body)
}

pub async fn reply(socket: &mut TcpStream, status: u16, body: Value) {
    let text = body.to_string();
    let response = format!(
        "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{text}",
        text.len()
    );
    socket.write_all(response.as_bytes()).await.unwrap();
}
