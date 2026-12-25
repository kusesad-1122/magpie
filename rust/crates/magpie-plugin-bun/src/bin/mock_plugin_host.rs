//! Minimal JSON-Lines plugin host used by offline integration tests.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn b64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn send(stdout: &Arc<Mutex<std::io::Stdout>>, value: &Value) {
    let mut out = stdout.lock().unwrap_or_else(|error| error.into_inner());
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

struct FetchState {
    remaining: usize,
    chunk_size: usize,
    available: i64,
    delay: Duration,
    next_send: Instant,
}

fn main() {
    let stdout = Arc::new(Mutex::new(std::io::stdout()));
    let (tx, rx) = channel::<Value>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            if line.trim().is_empty() {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && tx.send(value).is_err()
            {
                break;
            }
        }
    });

    let mut fetches: HashMap<u64, FetchState> = HashMap::new();
    let mut gc: u64 = 0;
    let mut fetches_started: u64 = 0;
    let mut aborted: u64 = 0;
    let mut sent_chunks: u64 = 0;
    let mut unacked: u64 = 0;
    let mut max_unacked: u64 = 0;

    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(msg) => {
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").and_then(Value::as_u64);
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                if method == "gc" {
                    gc += 1;
                    continue;
                }
                if method == "abort" {
                    if let Some(target) = params.get("id").and_then(Value::as_u64)
                        && fetches.remove(&target).is_some()
                    {
                        aborted += 1;
                    }
                    continue;
                }
                if method == "credit" {
                    if let (Some(target), Some(n)) = (
                        params.get("id").and_then(Value::as_u64),
                        params.get("n").and_then(Value::as_u64),
                    ) && let Some(fetch) = fetches.get_mut(&target)
                    {
                        fetch.available = fetch.available.saturating_add(n as i64);
                        unacked = unacked.saturating_sub(n);
                    }
                    continue;
                }
                let Some(id) = id else {
                    continue;
                };
                match method {
                    "init" => send(&stdout, &json!({"id": id, "result": {"plugins": []}})),
                    "echo" => send(&stdout, &json!({"id": id, "result": params})),
                    "fail" => send(
                        &stdout,
                        &json!({"id": id, "error": {"code": -1, "message": "boom"}}),
                    ),
                    "stats" => send(
                        &stdout,
                        &json!({"id": id, "result": {
                            "gc": gc,
                            "fetches": fetches_started,
                            "aborted": aborted,
                            "sent_chunks": sent_chunks,
                            "max_unacked": max_unacked,
                            "active_fetches": fetches.len()
                        }}),
                    ),
                    "emit" => {
                        send(&stdout, &params);
                        send(&stdout, &json!({"id": id, "result": null}));
                    }
                    "sleep" => {
                        let ms = params.get("ms").and_then(Value::as_u64).unwrap_or(0);
                        let out = stdout.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(ms));
                            send(&out, &json!({"id": id, "result": {"slept": ms}}));
                        });
                    }
                    "gatewayRequest" => {
                        let op = params
                            .get("operation")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let result = if op == "begin" {
                            json!({"id": "mock-run", "token": "mock-token", "unchanged": true, "quiet": true})
                        } else {
                            Value::Null
                        };
                        send(&stdout, &json!({"id": id, "result": result}));
                    }
                    "fetch" => {
                        let chunks =
                            params.get("chunks").and_then(Value::as_u64).unwrap_or(1) as usize;
                        let size =
                            params.get("size").and_then(Value::as_u64).unwrap_or(100) as usize;
                        let window = params
                            .get("window")
                            .and_then(Value::as_i64)
                            .unwrap_or(65536);
                        let delay_ms = params.get("delay_ms").and_then(Value::as_u64).unwrap_or(0);
                        send(
                            &stdout,
                            &json!({"id": id, "event": "head", "status": 200, "headers": {"content-type": "text/plain"}}),
                        );
                        fetches_started += 1;
                        fetches.insert(
                            id,
                            FetchState {
                                remaining: chunks,
                                chunk_size: size.max(1),
                                available: window,
                                delay: Duration::from_millis(delay_ms),
                                next_send: Instant::now(),
                            },
                        );
                    }
                    other => send(
                        &stdout,
                        &json!({"id": id, "error": {"code": -32601, "message": format!("no method {other}")}}),
                    ),
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        let mut finished = Vec::new();
        for (id, fetch) in fetches.iter_mut() {
            while fetch.remaining > 0
                && fetch.available >= fetch.chunk_size as i64
                && Instant::now() >= fetch.next_send
            {
                let payload = vec![b'A'; fetch.chunk_size];
                let data = b64(&payload);
                fetch.available -= fetch.chunk_size as i64;
                fetch.remaining -= 1;
                sent_chunks += 1;
                unacked = unacked.saturating_add(fetch.chunk_size as u64);
                if unacked > max_unacked {
                    max_unacked = unacked;
                }
                send(&stdout, &json!({"id": id, "event": "chunk", "data": data}));
                fetch.next_send = Instant::now() + fetch.delay;
                if !fetch.delay.is_zero() {
                    break;
                }
            }
            if fetch.remaining == 0 {
                finished.push(*id);
            }
        }
        for id in finished {
            fetches.remove(&id);
            send(&stdout, &json!({"id": id, "result": null}));
        }
    }
}
