//! Local parity driver. Never include this binary in a desktop package.
//! Read from stdin only; no connection secrets in argv or logs.
#![forbid(unsafe_code)]
use searchdbpad_transport::{parse_input, Reply, Session};
use serde_json::json;
use std::{
    io::{self, BufRead},
    sync::Arc,
};
use tokio::{sync::mpsc, task::JoinSet};

async fn dispatch(session: &Session, line: &str) -> Reply {
    let input = parse_input(line)?;
    let invalid = || json!({"version":1,"kind":"error","payload":{"code":"invalid_request","operation":"wire.decode","message":"请求参数无效，请检查输入"}});
    if input["version"] != 1 || input.as_object().is_none_or(|o| o.len() != 3) {
        return Err(invalid());
    }
    let payload = &input["payload"];
    let n = payload.as_object().ok_or_else(invalid)?.len();
    let id = || payload["connectionId"].as_str().ok_or_else(invalid);
    match input["kind"].as_str() {
        Some("connect") => session.connect(&payload.to_string()).await,
        Some("resources") if n == 1 => session.resources(id()?).await,
        Some("schema") if n == 2 => {
            session
                .schema(id()?, payload["resourceName"].as_str().ok_or_else(invalid)?)
                .await
        }
        Some("query") => session.query(line).await,
        Some("cancel") => session.cancel(line),
        _ => Err(invalid()),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let session = Arc::new(Session::default());
    let (tx, mut input) = mpsc::channel(8);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    let mut tasks = JoinSet::new();
    while let Some(line) = input.recv().await {
        while tasks.try_join_next().is_some() {}
        if parse_input(&line).is_ok_and(|m| m["kind"] == "query") {
            let session = session.clone();
            tasks.spawn(async move {
                println!("{}", dispatch(&session, &line).await.unwrap_or_else(|e| e));
            });
            tokio::task::yield_now().await;
        } else {
            println!("{}", dispatch(&session, &line).await.unwrap_or_else(|e| e));
        }
    }
    while tasks.join_next().await.is_some() {}
}
