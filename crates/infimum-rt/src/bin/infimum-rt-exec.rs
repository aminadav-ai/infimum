// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial
//
// CLI runner for executing Z3-verified `.ifw` business-logic capsules in the zero-GPU
// headless B2B sandbox (`infimum-rt`).

use infimum_rt::net::parse_url_authority;
use infimum_rt::{
    CapsuleEngine, EnvSecretProvider, ExecutionPolicy, JsonlAuditSink, SecretProvider, SecretVault,
};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        eprintln!(
            "Usage: infimum-rt-exec <capsule.ifw> --input <json|@path> [options]\n\
             Options:\n\
               --secret-env <ENV_VAR>                Read default Bearer secret from ENV_VAR\n\
               --secret-header <domain=Hdr:Prefix=ENV_VAR>\n\
                                                     Domain-scoped secret & custom header from ENV_VAR\n\
               --fuel <n>                            Max Wasm fuel (default: 5000000)\n\
               --max-mem-bytes <n>                   Max linear memory bytes (default: 2097152)\n\
               --pubkey <hex|path>                   Trusted Ed25519 public key (enables --require-signature)\n\
               --require-signature                   Require valid Ed25519 signature\n\
               --allow-unproved                      Allow z3_obligations_proved=0 (dev only)\n\
               --allow-net <domain>                  Allow HTTPS egress domain (repeatable)\n\
               --audit-log <path.jsonl>              Append structured JSON audit record to JSONL file\n\
               --mock-net                            Deterministic mock egress transport for tests"
        );
        return ExitCode::FAILURE;
    }

    let ifw_path = &args[0];
    let mut input_json = String::from("{}");
    let mut vault = SecretVault::empty();
    let mut mock_net = false;
    let mut audit_log_path: Option<PathBuf> = None;
    let mut policy = ExecutionPolicy::default();

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--input" if i + 1 < args.len() => {
                let raw = &args[i + 1];
                input_json = if let Some(path) = raw.strip_prefix('@') {
                    match fs::read_to_string(path) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("Failed to read input file '{path}': {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                } else {
                    raw.clone()
                };
                i += 2;
            }
            "--secret-env" if i + 1 < args.len() => {
                let provider = EnvSecretProvider::new("");
                if let Some(val) = provider.resolve(&args[i + 1]) {
                    vault.insert_bearer("default", val);
                }
                i += 2;
            }
            "--secret-header" if i + 1 < args.len() => {
                let spec = &args[i + 1];
                let parts: Vec<&str> = spec.splitn(3, '=').collect();
                if parts.len() == 3 {
                    let domain = parts[0];
                    let (hdr_name, hdr_prefix) = match parts[1].split_once(':') {
                        Some((h, p)) => (h, p),
                        None => (parts[1], ""),
                    };
                    let provider = EnvSecretProvider::new("");
                    if let Some(val) = provider.resolve(parts[2]) {
                        vault.insert_header(domain, hdr_name, hdr_prefix, val);
                    }
                }
                i += 2;
            }
            "--fuel" if i + 1 < args.len() => {
                if let Ok(f) = args[i + 1].parse::<u64>() {
                    policy.fuel_limit = f;
                }
                i += 2;
            }
            "--max-mem-bytes" if i + 1 < args.len() => {
                if let Ok(m) = args[i + 1].parse::<usize>() {
                    policy.max_memory_bytes = m;
                }
                i += 2;
            }
            "--pubkey" if i + 1 < args.len() => {
                let raw = fs::read_to_string(&args[i + 1]).unwrap_or_else(|_| args[i + 1].clone());
                if let Ok(k) = infimum_lang::passport_crypto::decode_key_32(raw.trim()) {
                    policy.trusted_pubkeys.push(k);
                    policy.require_signature = true;
                }
                i += 2;
            }
            "--require-signature" => {
                policy.require_signature = true;
                i += 1;
            }
            "--allow-unproved" => {
                policy.require_z3_proved = false;
                i += 1;
            }
            "--allow-net" if i + 1 < args.len() => {
                policy
                    .allowed_net_domains
                    .insert(args[i + 1].to_ascii_lowercase());
                i += 2;
            }
            "--audit-log" if i + 1 < args.len() => {
                audit_log_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--mock-net" => {
                mock_net = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    let ifw_bytes = match fs::read(ifw_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Failed to read '{ifw_path}': {e}");
            return ExitCode::FAILURE;
        }
    };

    let capsule = match CapsuleEngine::load_ifw(ifw_bytes, &policy) {
        Ok(c) => c,
        Err(e) => {
            println!(
                "{}",
                serde_json::json!({ "ok": false, "error": e.to_string() })
            );
            return ExitCode::FAILURE;
        }
    };

    let observed_calls: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let exec_res = if mock_net {
        let obs = Arc::clone(&observed_calls);
        let verify_vault = vault.clone();
        CapsuleEngine::execute_with_http(
            &capsule,
            &input_json,
            vault,
            &policy,
            Some(&move |method, url, hdr, _body| {
                let expected_hdr = parse_url_authority(url)
                    .and_then(|(_, host, _)| {
                        verify_vault.resolve_for_domain(&host.to_ascii_lowercase())
                    })
                    .map(|entry| (entry.header_name.clone(), entry.formatted_header_value()));
                let auth_matches_secret = match (&expected_hdr, hdr) {
                    (Some((ek, ev)), Some((gk, gv))) => ek.eq_ignore_ascii_case(gk) && ev == gv,
                    _ => false,
                };
                if let Ok(mut g) = obs.lock() {
                    g.push(serde_json::json!({
                        "method": method,
                        "url": url,
                        "has_auth": hdr.is_some(),
                        "header_name": hdr.map(|(k, _)| k),
                        "auth_matches_secret": auth_matches_secret,
                    }));
                }
                Ok(b"{\"mock\":true}".to_vec())
            }),
        )
    } else {
        CapsuleEngine::execute(&capsule, &input_json, vault, &policy)
    };

    match exec_res {
        Ok(res) => {
            if let Some(path) = audit_log_path {
                let sink = JsonlAuditSink::new(path);
                let _ = sink.write_record(&res.audit);
            }
            let mut v = serde_json::to_value(&res).unwrap_or_default();
            if mock_net {
                if let Some(obj) = v.as_object_mut() {
                    let calls = observed_calls
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    obj.insert("mock_net_calls".to_string(), serde_json::Value::Array(calls));
                }
            }
            println!("{}", serde_json::to_string(&v).unwrap_or_default());
            if res.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            println!(
                "{}",
                serde_json::json!({ "ok": false, "error": e.to_string() })
            );
            ExitCode::FAILURE
        }
    }
}
