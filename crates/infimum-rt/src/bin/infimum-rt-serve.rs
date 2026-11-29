// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial
//
// `infimum-rt-serve`: Lightweight Zero-GPU HTTP/1.1 Sidecar Server for running
// pre-verified, Ed25519-signed Infimum `.ifw` business-logic capsules from any
// backend stack (Python, Node.js, Go, Java, C#, Ruby).
//
// Endpoints:
//   GET  /healthz                  -> {"status":"ok","capsules":[...]}
//   GET  /v1/capsules              -> Metadata + BLAKE3 + Z3 obligations of loaded capsules
//   POST /v1/execute/<name>        -> Execute capsule with JSON body; returns ExecuteResult + audit
//   GET  /metrics                  -> Prometheus-compatible telemetry

use infimum_rt::{
    CapsuleEngine, CompiledCapsule, EnvSecretProvider, ExecutionPolicy, JsonlAuditSink,
    SecretProvider, SecretVault,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const MAX_HTTP_BODY_BYTES: usize = 64 * 1024;
const MAX_HTTP_HEADERS: usize = 64;

#[derive(Serialize)]
struct CapsuleInfo {
    name: String,
    capsule_blake3: String,
    passport_root_hash: String,
    passport_key_id: Option<String>,
    signature_verified: bool,
    z3_obligations_proved: u64,
    allowed_net_domains: Vec<String>,
}

struct ServerMetrics {
    executions_total: AtomicU64,
    executions_ok: AtomicU64,
    executions_err: AtomicU64,
    fuel_consumed_total: AtomicU64,
}

struct ServerState {
    capsules: BTreeMap<String, CompiledCapsule>,
    policy: ExecutionPolicy,
    vault_template: SecretVault,
    audit_sink: Option<JsonlAuditSink>,
    metrics: ServerMetrics,
}

fn usage() -> ! {
    eprintln!(
        "Usage: infimum-rt-serve --capsules-dir <dir> [options]\n\
         \n\
         Options:\n\
           --capsules-dir <dir>                  Directory containing pre-compiled .ifw capsules (required)\n\
           --bind <addr:port>                    Listen address (default: 127.0.0.1:8080)\n\
           --fuel <u64>                          Max Wasm instruction fuel per call (default: 5000000)\n\
           --max-mem-bytes <usize>               Max linear memory bytes per call (default: 2097152)\n\
           --require-signature                   Require valid Ed25519 signatures on all capsules\n\
           --allow-unproved                      Allow capsules with z3_obligations_proved=0 (dev only)\n\
           --pubkey <hex>                        Trusted Ed25519 public key (repeatable)\n\
           --allow-net <domain>                  Allow HTTPS egress domain (repeatable)\n\
           --secret-env <ENV_VAR>                Load default Bearer secret from ENV_VAR\n\
           --secret-header <domain=Hdr:Prefix=ENV_VAR>\n\
                                                 Bind domain-scoped secret & custom header from ENV_VAR\n\
           --audit-log <path.jsonl>              Append structured JSONL audit records to file"
    );
    process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        usage();
    }

    let mut capsules_dir: Option<PathBuf> = None;
    let mut bind_addr = "127.0.0.1:8080".to_string();
    let mut policy = ExecutionPolicy::default();
    let mut vault = SecretVault::empty();
    let mut audit_sink: Option<JsonlAuditSink> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--capsules-dir" => {
                i += 1;
                capsules_dir = args.get(i).map(PathBuf::from);
            }
            "--bind" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    bind_addr = v.clone();
                }
            }
            "--fuel" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    policy.fuel_limit = v.parse().unwrap_or_else(|_| {
                        eprintln!("Invalid --fuel: {v}");
                        process::exit(2);
                    });
                }
            }
            "--max-mem-bytes" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    policy.max_memory_bytes = v.parse().unwrap_or_else(|_| {
                        eprintln!("Invalid --max-mem-bytes: {v}");
                        process::exit(2);
                    });
                }
            }
            "--require-signature" => policy.require_signature = true,
            "--allow-unproved" => policy.require_z3_proved = false,
            "--pubkey" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    match infimum_rt::policy::parse_hex_pubkey32(v) {
                        Ok(pk) => policy.trusted_pubkeys.push(pk),
                        Err(e) => {
                            eprintln!("Invalid --pubkey: {e}");
                            process::exit(2);
                        }
                    }
                }
            }
            "--allow-net" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    policy.allowed_net_domains.insert(v.to_ascii_lowercase());
                }
            }
            "--secret-env" => {
                i += 1;
                if let Some(env_var) = args.get(i) {
                    let provider = EnvSecretProvider::new("");
                    if let Some(val) = provider.resolve(env_var) {
                        vault.insert_bearer("default", val);
                    }
                }
            }
            "--secret-header" => {
                i += 1;
                if let Some(spec) = args.get(i) {
                    let parts: Vec<&str> = spec.splitn(3, '=').collect();
                    if parts.len() != 3 {
                        eprintln!(
                            "Invalid --secret-header '{spec}'; expected domain=HeaderName:Prefix=ENV_VAR"
                        );
                        process::exit(2);
                    }
                    let (hdr_name, hdr_prefix) = match parts[1].split_once(':') {
                        Some((h, p)) => (h, p),
                        None => (parts[1], ""),
                    };
                    let provider = EnvSecretProvider::new("");
                    if let Some(val) = provider.resolve(parts[2]) {
                        vault.insert_header(parts[0], hdr_name, hdr_prefix, val);
                    }
                }
            }
            "--audit-log" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    audit_sink = Some(JsonlAuditSink::new(PathBuf::from(p)));
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                usage();
            }
        }
        i += 1;
    }

    let dir = capsules_dir.unwrap_or_else(|| usage());
    let mut capsules = BTreeMap::new();

    let entries = fs::read_dir(&dir).unwrap_or_else(|e| {
        eprintln!("Failed to read --capsules-dir '{}': {e}", dir.display());
        process::exit(1);
    });
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("ifw") {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Skipping '{}': read error: {e}", path.display());
                    continue;
                }
            };
            match CapsuleEngine::load_ifw(bytes, &policy) {
                Ok(compiled) => {
                    eprintln!(
                        "[infimum-rt-serve] Loaded capsule '{}' (blake3={}, z3_proved={}, signed={})",
                        stem,
                        &compiled.capsule_blake3[..16],
                        compiled.passport.z3_obligations_proved,
                        compiled.verified_signature
                    );
                    capsules.insert(stem.to_string(), compiled);
                }
                Err(e) => {
                    eprintln!(
                        "[infimum-rt-serve] REJECTED capsule '{}': {e}",
                        path.display()
                    );
                }
            }
        }
    }

    let listener = TcpListener::bind(&bind_addr).unwrap_or_else(|e| {
        eprintln!("Failed to bind '{bind_addr}': {e}");
        process::exit(1);
    });
    eprintln!(
        "[infimum-rt-serve] Listening on http://{bind_addr} with {} verified capsule(s)",
        capsules.len()
    );

    let state = Arc::new(ServerState {
        capsules,
        policy,
        vault_template: vault,
        audit_sink,
        metrics: ServerMetrics {
            executions_total: AtomicU64::new(0),
            executions_ok: AtomicU64::new(0),
            executions_err: AtomicU64::new(0),
            fuel_consumed_total: AtomicU64::new(0),
        },
    });

    for stream in listener.incoming() {
        match stream {
            Ok(sock) => {
                let st = Arc::clone(&state);
                thread::spawn(move || {
                    handle_connection(sock, &st);
                });
            }
            Err(e) => {
                eprintln!("[infimum-rt-serve] accept error: {e}");
            }
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: &ServerState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_json_response(&mut stream, 400, r#"{"ok":false,"error":"Malformed HTTP request"}"#);
        return;
    }
    let method = parts[0];
    let raw_path = parts[1].split('?').next().unwrap_or(parts[1]);

    let mut content_length: usize = 0;
    for _ in 0..MAX_HTTP_HEADERS {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    if content_length > MAX_HTTP_BODY_BYTES {
        write_json_response(
            &mut stream,
            413,
            r#"{"ok":false,"error":"Request payload too large"}"#,
        );
        return;
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        write_json_response(
            &mut stream,
            400,
            r#"{"ok":false,"error":"Incomplete request body"}"#,
        );
        return;
    }

    match (method, raw_path) {
        ("GET", "/healthz") => {
            let names: Vec<&String> = state.capsules.keys().collect();
            let resp = serde_json::json!({
                "status": "ok",
                "runtime": "infimum-rt",
                "version": env!("CARGO_PKG_VERSION"),
                "capsules": names,
            });
            write_json_response(&mut stream, 200, &resp.to_string());
        }
        ("GET", "/v1/capsules") => {
            let list: Vec<CapsuleInfo> = state
                .capsules
                .iter()
                .map(|(name, cap)| CapsuleInfo {
                    name: name.clone(),
                    capsule_blake3: cap.capsule_blake3.clone(),
                    passport_root_hash: cap.passport.root_hash.clone(),
                    passport_key_id: cap.passport_signer_pubkey.clone(),
                    signature_verified: cap.verified_signature,
                    z3_obligations_proved: cap.passport.z3_obligations_proved as u64,
                    allowed_net_domains: cap.passport_net_domains.iter().cloned().collect(),
                })
                .collect();
            let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
            write_json_response(&mut stream, 200, &json);
        }
        ("GET", "/metrics") => {
            let body = format!(
                "# TYPE infimum_rt_capsules_loaded gauge\n\
                 infimum_rt_capsules_loaded {}\n\
                 # TYPE infimum_rt_executions_total counter\n\
                 infimum_rt_executions_total {}\n\
                 # TYPE infimum_rt_executions_ok counter\n\
                 infimum_rt_executions_ok {}\n\
                 # TYPE infimum_rt_executions_err counter\n\
                 infimum_rt_executions_err {}\n\
                 # TYPE infimum_rt_fuel_consumed_total counter\n\
                 infimum_rt_fuel_consumed_total {}\n",
                state.capsules.len(),
                state.metrics.executions_total.load(Ordering::Relaxed),
                state.metrics.executions_ok.load(Ordering::Relaxed),
                state.metrics.executions_err.load(Ordering::Relaxed),
                state.metrics.fuel_consumed_total.load(Ordering::Relaxed),
            );
            write_text_response(&mut stream, 200, "text/plain; version=0.0.4", &body);
        }
        ("POST", path) if path.starts_with("/v1/execute/") => {
            let capsule_name = &path["/v1/execute/".len()..];
            let Some(capsule) = state.capsules.get(capsule_name) else {
                let err = serde_json::json!({
                    "ok": false,
                    "error": format!("Capsule '{}' not found", capsule_name)
                });
                write_json_response(&mut stream, 404, &err.to_string());
                return;
            };
            let input_json = if body.is_empty() {
                "{}".to_string()
            } else {
                String::from_utf8_lossy(&body).into_owned()
            };

            state.metrics.executions_total.fetch_add(1, Ordering::Relaxed);
            match CapsuleEngine::execute(
                capsule,
                &input_json,
                state.vault_template.clone(),
                &state.policy,
            ) {
                Ok(res) => {
                    state
                        .metrics
                        .fuel_consumed_total
                        .fetch_add(res.fuel_consumed, Ordering::Relaxed);
                    if res.ok {
                        state.metrics.executions_ok.fetch_add(1, Ordering::Relaxed);
                    } else {
                        state.metrics.executions_err.fetch_add(1, Ordering::Relaxed);
                    }
                    if let Some(sink) = &state.audit_sink {
                        let _ = sink.record(&res.audit);
                    }
                    let json = serde_json::to_string(&res).unwrap_or_else(|_| {
                        r#"{"ok":false,"error":"Serialization failed"}"#.to_string()
                    });
                    write_json_response(&mut stream, 200, &json);
                }
                Err(e) => {
                    state.metrics.executions_err.fetch_add(1, Ordering::Relaxed);
                    let err = serde_json::json!({
                        "ok": false,
                        "error": e.to_string()
                    });
                    write_json_response(&mut stream, 422, &err.to_string());
                }
            }
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                r#"{"ok":false,"error":"Not found. Use GET /healthz, GET /v1/capsules, POST /v1/execute/<name>, or GET /metrics"}"#,
            );
        }
    }
}

fn write_json_response(stream: &mut TcpStream, status: u16, json: &str) {
    write_text_response(stream, status, "application/json; charset=utf-8", json);
}

fn write_text_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         X-Content-Type-Options: nosniff\r\n\r\n\
         {body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}
