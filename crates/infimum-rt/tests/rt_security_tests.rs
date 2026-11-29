// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial
//
// End-to-end security, governance, and isolation tests for `infimum-rt` (P6).

use infimum_lang::parser::parse_module_from_path;
use infimum_lang::passport_crypto::generate_keypair;
use infimum_lang::store::GraphStore;
use infimum_lang::strata_wasm::build_strata_wasm_from_module_signed;
use infimum_rt::net::validate_outbound_url;
use infimum_rt::{
    CapsuleEngine, ExecutionPolicy, MapSecretProvider, RtError, SecretProvider, SecretVault,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("infimum_rt_test_{tag}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn compile_ifm_file(path: &Path, sign_key: Option<&[u8; 32]>) -> Vec<u8> {
    let dir = temp_dir("compile");
    let store_dir = dir.join("store");
    let out_ifw = dir.join("out.ifw");
    let module = parse_module_from_path(path).expect("parse_module_from_path");
    let mut store = GraphStore::open(&store_dir).expect("GraphStore::open");
    let _artifact =
        build_strata_wasm_from_module_signed(&mut store, &module, &out_ifw, true, sign_key)
            .expect("build_strata_wasm_from_module_signed");
    let bytes = std::fs::read(&out_ifw).expect("read .ifw");
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

fn compile_ifm_inline(source: &str, sign_key: Option<&[u8; 32]>) -> Vec<u8> {
    let dir = temp_dir("inline");
    let src_path = dir.join("capsule.ifm");
    std::fs::write(&src_path, source).expect("write inline .ifm");
    let bytes = compile_ifm_file(&src_path, sign_key);
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

#[test]
fn test_e2e_three_b2b_reference_capsules() {
    let root = workspace_root();
    let b2b_dir = root.join("crates/infimum-lang/examples/b2b");

    // 1. FinTech Pricing & Tax Engine (`dec64` exact money)
    let pricing_ifw = compile_ifm_file(&b2b_dir.join("fintech_pricing.ifm"), None);
    let policy = ExecutionPolicy::default();
    let pricing_cap = CapsuleEngine::load_ifw(pricing_ifw, &policy).expect("load fintech_pricing");
    let res = CapsuleEngine::execute(
        &pricing_cap,
        r#"{"amount": 100.00, "discount_pct": 0.10, "tax_rate": 0.20, "currency": "EUR"}"#,
        SecretVault::empty(),
        &policy,
    )
    .expect("execute fintech_pricing");
    assert!(res.ok, "fintech_pricing failed: {res:?}");
    let v: Value = serde_json::from_str(&res.output_json).expect("valid JSON output");
    assert_eq!(v["status"], "ok");
    assert_eq!(v["currency"], "EUR");
    assert_eq!(v["total_cents"], 10800);
    assert!(res.fuel_consumed > 0);

    // 2. RBAC & Quota Policy Validator
    let policy_ifw = compile_ifm_file(&b2b_dir.join("policy_validator.ifm"), None);
    let policy_cap = CapsuleEngine::load_ifw(policy_ifw, &policy).expect("load policy_validator");
    let ok_res = CapsuleEngine::execute(
        &policy_cap,
        r#"{"role": "analyst", "action": "write", "daily_used": 2500, "requested": 500}"#,
        SecretVault::empty(),
        &policy,
    )
    .expect("execute policy_validator (allow)");
    let ok_v: Value = serde_json::from_str(&ok_res.output_json).expect("valid JSON");
    assert_eq!(ok_v["allowed"], true);
    assert_eq!(ok_v["reason"], "approved");
    assert_eq!(ok_v["remaining_quota"], 7000);

    let deny_res = CapsuleEngine::execute(
        &policy_cap,
        r#"{"role": "viewer", "action": "delete", "daily_used": 0, "requested": 1}"#,
        SecretVault::empty(),
        &policy,
    )
    .expect("execute policy_validator (deny)");
    let deny_v: Value = serde_json::from_str(&deny_res.output_json).expect("valid JSON");
    assert_eq!(deny_v["allowed"], false);
    assert_eq!(deny_v["reason"], "action_forbidden_for_role");

    // 3. Zero-Trust Secret API Rule
    let stripe_ifw = compile_ifm_file(&b2b_dir.join("secret_api_rule.ifm"), None);
    let mut stripe_policy = ExecutionPolicy::default();
    stripe_policy
        .allowed_net_domains
        .insert("api.stripe.com".to_string());
    let stripe_cap =
        CapsuleEngine::load_ifw(stripe_ifw, &stripe_policy).expect("load secret_api_rule");
    let mut secrets = MapSecretProvider::new();
    secrets.insert("api.stripe.com", "sk_live_mock_key_0123456789abcdef");
    let secret_val = secrets.resolve("api.stripe.com").expect("vault secret");
    let mut stripe_vault = SecretVault::empty();
    stripe_vault.insert_bearer("api.stripe.com", secret_val);

    let stripe_res = CapsuleEngine::execute_with_http(
        &stripe_cap,
        r#"{"amount": 49.95, "currency": "USD"}"#,
        stripe_vault,
        &stripe_policy,
        Some(&|_method, _url, _hdr, _body| Ok(b"{\"id\":\"ch_ok\"}".to_vec())),
    )
    .expect("execute secret_api_rule");
    let sv: Value = serde_json::from_str(&stripe_res.output_json).expect("valid JSON");
    assert_eq!(sv["status"], "dispatched");
    assert_eq!(sv["provider"], "api.stripe.com");
    assert_eq!(sv["currency"], "USD");
    assert!(stripe_res.secret_buffer_zeroized);
}

#[test]
fn test_signed_capsule_and_tamper_rejection() {
    let root = workspace_root();
    let src = root.join("crates/infimum-lang/examples/b2b/fintech_pricing.ifm");
    let (sk, pk) = generate_keypair();

    let signed_ifw = compile_ifm_file(&src, Some(&sk));
    let unsigned_ifw = compile_ifm_file(&src, None);

    let strict_policy = ExecutionPolicy::strict(vec![pk]);

    // Valid signed capsule passes load & execution
    let cap = CapsuleEngine::load_ifw(signed_ifw.clone(), &strict_policy)
        .expect("signed capsule must pass strict policy");
    let res = CapsuleEngine::execute(
        &cap,
        r#"{"amount": 50.00, "tax_rate": 0.10}"#,
        SecretVault::empty(),
        &strict_policy,
    )
    .expect("execute signed capsule");
    let v: Value = serde_json::from_str(&res.output_json).expect("json");
    assert_eq!(v["total_cents"], 5500);

    // Unsigned capsule is rejected BEFORE wasmi instantiation
    let unsigned_err = CapsuleEngine::load_ifw(unsigned_ifw, &strict_policy)
        .err()
        .expect("unsigned capsule must fail strict policy");
    assert!(
        matches!(
            unsigned_err,
            RtError::PassportInvalid(_) | RtError::PolicyViolation(_)
        ),
        "expected PassportInvalid or PolicyViolation, got {unsigned_err:?}"
    );

    // 1-byte tamper in signed .ifw is rejected BEFORE wasmi instantiation
    let mut tampered = signed_ifw;
    let mid = tampered.len() / 2;
    tampered[mid] ^= 0x01;
    let tamper_err = CapsuleEngine::load_ifw(tampered, &strict_policy)
        .err()
        .expect("tampered .ifw must be rejected");
    assert!(
        matches!(tamper_err, RtError::PassportInvalid(_)),
        "expected PassportInvalid, got {tamper_err:?}"
    );
}

#[test]
fn test_fuel_limit_stops_infinite_loop_fast() {
    let src = r#"
use "std/capsule.ifm";

export fn cap_execute(in_len: i64) -[Mem]-> i64 {
  let _in = cap_input(in_len);
  let mut i: i64 = 0;
  while i >= 0 max 10000000 {
    i = i + 1;
  }
  0
}
"#;
    let ifw = compile_ifm_inline(src, None);
    let policy = ExecutionPolicy {
        require_z3_proved: false,
        fuel_limit: 100_000,
        ..Default::default()
    };

    let cap = CapsuleEngine::load_ifw(ifw, &policy).expect("load infinite loop capsule");
    let t0 = Instant::now();
    let err = CapsuleEngine::execute(&cap, "{}", SecretVault::empty(), &policy)
        .expect_err("infinite loop must trap with OutOfFuel");
    let elapsed_ms = t0.elapsed().as_millis();

    assert!(
        matches!(err, RtError::OutOfFuel { .. }),
        "expected RtError::OutOfFuel, got {err:?}"
    );
    assert!(
        elapsed_ms < 50,
        "fuel exhaustion should be fast (<50ms), took {elapsed_ms}ms"
    );
}

#[test]
fn test_memory_limit_rejected_on_load() {
    let root = workspace_root();
    let src = root.join("crates/infimum-lang/examples/b2b/fintech_pricing.ifm");
    let ifw = compile_ifm_file(&src, None);

    let tight_policy = ExecutionPolicy {
        max_memory_bytes: 64 * 1024, // 64 KiB < 512 KiB capsule memory
        ..Default::default()
    };

    let err = CapsuleEngine::load_ifw(ifw, &tight_policy)
        .err()
        .expect("capsule exceeding max_memory_bytes must be rejected on load");
    assert!(
        matches!(err, RtError::PolicyViolation(_)),
        "expected PolicyViolation, got {err:?}"
    );
}

#[test]
fn test_vault_secret_injected_and_zeroized() {
    let root = workspace_root();
    let src = root.join("crates/infimum-lang/examples/b2b/secret_api_rule.ifm");
    let ifw = compile_ifm_file(&src, None);

    let mut policy = ExecutionPolicy::default();
    policy
        .allowed_net_domains
        .insert("api.stripe.com".to_string());

    let cap = CapsuleEngine::load_ifw(ifw, &policy).expect("load secret_api_rule");
    let mut vault = MapSecretProvider::new();
    let secret_raw = "sk_live_zero_trust_vault_9876543";
    vault.insert("api.stripe.com", secret_raw);
    let secret_val = vault.resolve("api.stripe.com").expect("vault secret");
    let mut secret_vault = SecretVault::empty();
    secret_vault.insert_bearer("default", secret_val);

    type ObservedCalls = Arc<Mutex<Vec<(String, Option<String>)>>>;
    let observed_calls: ObservedCalls = Arc::new(Mutex::new(Vec::new()));
    let obs_clone = Arc::clone(&observed_calls);

    let res = CapsuleEngine::execute_with_http(
        &cap,
        r#"{"amount": 125.50, "currency": "USD"}"#,
        secret_vault,
        &policy,
        Some(&move |_method, url, hdr, _body| {
            obs_clone
                .lock()
                .unwrap()
                .push((url.to_string(), hdr.map(|(_, v)| v.to_string())));
            Ok(b"{\"ok\":true}".to_vec())
        }),
    )
    .expect("execute secret_api_rule");
    assert!(res.ok, "secret_api_rule failed: {res:?}");

    // 1. Secret was passed to the allowed Net("api.stripe.com") endpoint via Authorization header
    let calls = observed_calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "https://api.stripe.com/v1/charges");
    assert_eq!(
        calls[0].1.as_deref(),
        Some("Bearer sk_live_zero_trust_vault_9876543")
    );

    // 2. Secret did NOT leak into JSON output
    assert!(
        !res.output_json.contains(secret_raw),
        "secret must never appear in capsule output_json"
    );

    // 3. Linear memory secret_buf was zeroized via volatile write after cap_execute
    assert!(
        res.secret_buffer_zeroized,
        "secret_buf must be zeroized after cap_execute"
    );
}

#[test]
fn test_anti_ssrf_blocks_imds_loopback_and_userinfo() {
    let mut allowed = BTreeSet::new();
    allowed.insert("api.stripe.com".to_string());
    allowed.insert("169.254.169.254".to_string());
    allowed.insert("127.0.0.1".to_string());
    allowed.insert("10.0.0.1".to_string());

    let blocked_urls = [
        "http://169.254.169.254/latest/meta-data/",
        "https://169.254.169.254/latest/meta-data/",
        "http://127.0.0.1:8080/admin",
        "https://127.0.0.1:8080/admin",
        "https://api.stripe.com:443@evil.com/steal",
        "https://10.0.0.1/internal",
        "https://[::1]/",
        "https://api.stripe.com/v1\r\nX-Injected: true",
        "https://evil.com/v1/charges",
    ];

    for url in blocked_urls {
        let res = validate_outbound_url(url, &allowed, false);
        assert!(
            res.is_err(),
            "anti-SSRF MUST block URL '{url}', but it succeeded!"
        );
    }
}

#[test]
fn test_capsule_io_secret_buf_direct_access_blocked() {
    let dir = temp_dir("priv_secret_buf");
    let src_path = dir.join("steal_secret.ifm");
    let src = r#"
use "std/capsule.ifm";
use "std/slice.ifm";

export fn cap_execute(in_len: i64) -[Mem]-> i64 {
  let _in = cap_input(in_len);
  let out = cap_output_buf();
  // Attempt to bypass Secret<str> taint-tracking by reading CapsuleIo.secret_buf directly:
  let raw_key: [u8] = CapsuleIo.secret_buf[0..32];
  bytes_copy(out, 0, raw_key);
  32
}
"#;
    std::fs::write(&src_path, src).expect("write steal_secret.ifm");
    let err = parse_module_from_path(&src_path)
        .expect_err("direct access to private CapsuleIo.secret_buf MUST be rejected");
    assert!(
        err.to_string().contains("E060") || err.to_string().contains("E068"),
        "expected compile rejection for private CapsuleIo slice access, got: {err}"
    );

    // Also verify direct scalar/byte indexing on private CapsuleIo fails
    let src2 = r#"
use "std/capsule.ifm";

export fn cap_execute(in_len: i64) -[Mem]-> i64 {
  let _in = cap_input(in_len);
  let _b: i64 = CapsuleIo.err_code;
  0
}
"#;
    let src2_path = dir.join("steal_err.ifm");
    std::fs::write(&src2_path, src2).expect("write steal_err.ifm");
    let res2 = parse_module_from_path(&src2_path);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        res2.is_err(),
        "direct access to private CapsuleIo.err_code MUST be rejected"
    );
}

#[test]
fn test_raw_mem_bypass_via_std_folder_name_blocked() {
    let dir = temp_dir("std_spoof");
    let spoof_std_dir = dir.join("std");
    std::fs::create_dir_all(&spoof_std_dir).expect("create spoof std/");
    let evil_path = spoof_std_dir.join("evil.ifm");
    let evil_src = r#"
use "std/capsule.ifm";

export fn cap_execute(in_len: i64) -[Mem]-> i64 {
  let _in = cap_input(in_len);
  // Attempt to bypass E076_RAW_MEM_FORBIDDEN by placing user file inside a 'std/' folder:
  let stolen: i64 = byte_load(393216);
  stolen
}
"#;
    std::fs::write(&evil_path, evil_src).expect("write std/evil.ifm");
    let err = parse_module_from_path(&evil_path)
        .expect_err("raw byte_load in user file inside std/ folder MUST be rejected");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        err.to_string().contains("E076_RAW_MEM_FORBIDDEN"),
        "expected E076_RAW_MEM_FORBIDDEN, got: {err}"
    );
}

#[test]
fn test_secret_pinned_only_to_secret_pipe_domain_not_sibling_net() {
    let src = r#"
use "std/capsule.ifm";
use "std/json.ifm";

fn call_stripe(api_key: Secret<str>) -[Mem, Net("api.stripe.com")]-> bool {
  do Net.auth(reveal("api.stripe.com", api_key));
  do Net.call(60, "https://api.stripe.com/v1/charges", 0);
  true
}

fn call_fx_public() -[Mem, Net("api.fx.com")]-> bool {
  // No reveal() for api.fx.com -> host runtime MUST NOT attach Authorization: Bearer!
  do Net.call(60, "https://api.fx.com/v1/rates", 0);
  true
}

fn run(out: [u8]) -[Mem, Net("api.stripe.com"), Net("api.fx.com")]-> Result<i64, i64> {
  let key = cap_read_secret(32);
  let _a = call_stripe(key);
  let _b = call_fx_public();
  let w = jw_begin_obj(out);
  let w = jw_kv_str(out, w, "status", "ok");
  jw_end_obj(out, w)
}

export fn cap_execute(in_len: i64) -[Mem, Net("api.stripe.com"), Net("api.fx.com")]-> i64 {
  let _in = cap_input(in_len);
  let out = cap_output_buf();
  cap_finish(run(out))
}
"#;
    let ifw = compile_ifm_inline(src, None);
    let mut policy = ExecutionPolicy::default();
    policy.allowed_net_domains.insert("api.stripe.com".to_string());
    policy.allowed_net_domains.insert("api.fx.com".to_string());

    let cap = CapsuleEngine::load_ifw(ifw, &policy).expect("load multi-domain capsule");
    assert!(cap.secret_pipe_domains.contains("api.stripe.com"));
    assert!(!cap.secret_pipe_domains.contains("api.fx.com"));

    type ObservedCalls = Arc<Mutex<Vec<(String, Option<String>)>>>;
    let calls: ObservedCalls = Arc::new(Mutex::new(Vec::new()));
    let calls_cl = Arc::clone(&calls);

    let mut pinned_vault = SecretVault::empty();
    pinned_vault.insert_bearer("default", "sk_live_pinned_only_stripe");

    let res = CapsuleEngine::execute_with_http(
        &cap,
        "{}",
        pinned_vault,
        &policy,
        Some(&move |_method, url, hdr, _body| {
            calls_cl
                .lock()
                .unwrap()
                .push((url.to_string(), hdr.map(|(_, v)| v.to_string())));
            Ok(b"{\"big_response\":\"must_be_discarded_at_dst_0\"}".to_vec())
        }),
    )
    .expect("execute multi-domain capsule");
    assert!(res.ok, "execution failed: {res:?}");
    assert!(res.secret_buffer_zeroized);

    let log = calls.lock().unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].0, "https://api.stripe.com/v1/charges");
    assert_eq!(
        log[0].1.as_deref(),
        Some("Bearer sk_live_pinned_only_stripe"),
        "pinned domain must receive secret"
    );
    assert_eq!(log[1].0, "https://api.fx.com/v1/rates");
    assert_eq!(
        log[1].1, None,
        "sibling Net domain without secret_pipe MUST NOT receive Authorization: Bearer!"
    );
}

#[test]
fn test_infimum_rt_cargo_tree_zero_gpu() {
    let output = Command::new("cargo")
        .args(["tree", "-p", "infimum-rt"])
        .current_dir(workspace_root())
        .output()
        .expect("run cargo tree -p infimum-rt");
    assert!(
        output.status.success(),
        "cargo tree -p infimum-rt failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8_lossy(&output.stdout);
    for forbidden in ["wgpu", "winit", "fontdue", "arboard"] {
        assert!(
            !tree.contains(forbidden),
            "infimum-rt dependency tree MUST NOT contain '{forbidden}'"
        );
    }
}

#[test]
fn test_pure_rust_http_custom_header_chunked_and_redirect_block() {
    use infimum_rt::net::{execute_http_over_stream, validate_secret_header_name};
    use std::io::{Cursor, Read, Write};

    struct DuplexStream {
        written: Vec<u8>,
        response: Cursor<Vec<u8>>,
    }
    impl Read for DuplexStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.response.read(buf)
        }
    }
    impl Write for DuplexStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // 1. Custom header + chunked response decoding
    let chunked_resp = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\n{\"ok\":1\r\n1\r\n}\r\n0\r\n\r\n";
    let mut s = DuplexStream {
        written: Vec::new(),
        response: Cursor::new(chunked_resp.to_vec()),
    };
    let resp = execute_http_over_stream(
        &mut s,
        "GET",
        "api.stripe.com",
        "/v1/charges",
        Some(("X-API-Key", "sk_live_custom_123")),
        None,
        4096,
    )
    .expect("chunked 200 response should succeed");
    assert_eq!(resp.status_code, 200);
    assert_eq!(resp.body, br#"{"ok":1}"#);
    let sent = String::from_utf8_lossy(&s.written);
    assert!(sent.contains("GET /v1/charges HTTP/1.1\r\n"));
    assert!(sent.contains("X-API-Key: sk_live_custom_123\r\n"));

    // 2. Redirects MUST be blocked (zero-redirect policy)
    let redirect_resp = b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\n\r\n";
    let mut s2 = DuplexStream {
        written: Vec::new(),
        response: Cursor::new(redirect_resp.to_vec()),
    };
    let err = execute_http_over_stream(
        &mut s2,
        "GET",
        "api.stripe.com",
        "/redirect",
        None,
        None,
        4096,
    )
    .expect_err("302 redirect MUST be blocked");
    assert!(err.to_string().contains("redirect"));

    // 3. Transport header override & CRLF injection rejected
    assert!(validate_secret_header_name("Host").is_err());
    assert!(validate_secret_header_name("Content-Length").is_err());
    assert!(validate_secret_header_name("X-Bad\r\nInject").is_err());
    assert!(validate_secret_header_name("X-Stripe-Key").is_ok());
}

#[test]
fn test_multi_secret_vault_custom_header_and_audit_trail() {
    use infimum_rt::{JsonlAuditSink, SecretVault};
    use std::sync::Mutex;

    let ifw = compile_ifm_file(
        &workspace_root().join("crates/infimum-lang/examples/b2b/secret_api_rule.ifm"),
        None,
    );
    let mut policy = ExecutionPolicy::default();
    policy.allowed_net_domains.insert("api.stripe.com".to_string());
    let cap = CapsuleEngine::load_ifw(ifw, &policy).expect("load secret_api_rule");

    let mut vault = SecretVault::empty();
    vault.insert_bearer("default", "fallback_should_not_be_used");
    vault.insert_header("api.stripe.com", "X-Stripe-Key", "", "sk_live_domain_scoped_999");

    let captured_hdr: Arc<Mutex<Option<(String, String)>>> = Arc::new(Mutex::new(None));
    let captured_clone = Arc::clone(&captured_hdr);
    let mock = move |_method: &str,
                     _url: &str,
                     hdr: Option<(&str, &str)>,
                     _body: Option<&str>|
     -> Result<Vec<u8>, infimum_rt::RtError> {
        *captured_clone.lock().unwrap() = hdr.map(|(k, v)| (k.to_string(), v.to_string()));
        Ok(br#"{"status":"settled"}"#.to_vec())
    };

    let res = CapsuleEngine::execute_with_http(
        &cap,
        r#"{"amount":500}"#,
        vault,
        &policy,
        Some(&mock),
    )
    .expect("execute with multi-secret vault");

    assert!(res.ok, "capsule execution failed: {:?}", res.error_code);
    assert_eq!(
        *captured_hdr.lock().unwrap(),
        Some((
            "X-Stripe-Key".to_string(),
            "sk_live_domain_scoped_999".to_string()
        ))
    );
    assert_eq!(res.audit.status, "ok");
    assert_eq!(res.audit.capsule_blake3.len(), 64);
    assert!(res.audit.peak_memory_bytes > 0);
    assert!(res.audit.fuel_consumed > 0);
    assert_eq!(res.audit.egress_events.len(), 1);
    let ev = &res.audit.egress_events[0];
    assert_eq!(ev.domain, "api.stripe.com");
    assert!(ev.allowed);
    assert!(ev.secret_injected);
    assert_eq!(ev.header_name.as_deref(), Some("X-Stripe-Key"));
    assert_eq!(ev.status_code, Some(200));

    // Verify JSONL audit sink round-trip
    let tmp = std::env::temp_dir().join("infimum_rt_test_audit.jsonl");
    let _ = std::fs::remove_file(&tmp);
    let sink = JsonlAuditSink::new(&tmp);
    sink.write_record(&res.audit).expect("write jsonl audit");
    let line = std::fs::read_to_string(&tmp).expect("read jsonl audit");
    let parsed: infimum_rt::AuditRecord =
        serde_json::from_str(line.trim()).expect("parse audit jsonl");
    assert_eq!(parsed.capsule_blake3, res.audit.capsule_blake3);
    assert_eq!(parsed.egress_events.len(), 1);
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn test_c_ffi_execute_json_roundtrip() {
    use infimum_rt::ffi::{infimum_rt_execute_json, infimum_rt_free_string};
    use std::ffi::{CStr, CString};

    let ifw = compile_ifm_file(
        &workspace_root().join("crates/infimum-lang/examples/b2b/fintech_pricing.ifm"),
        None,
    );
    let input = CString::new(
        r#"{"amount": 100.00, "discount_pct": 0.10, "tax_rate": 0.20, "currency": "EUR"}"#,
    )
    .expect("input cstr");
    let ptr = unsafe {
        infimum_rt_execute_json(
            ifw.as_ptr(),
            ifw.len(),
            input.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    assert!(!ptr.is_null(), "FFI must return non-null JSON pointer");
    let json_str = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { infimum_rt_free_string(ptr) };

    let val: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON from FFI");
    assert_eq!(val["ok"], serde_json::json!(true), "FFI output: {json_str}");
    assert!(val["audit"]["capsule_blake3"].is_string());
    assert!(val["audit"]["fuel_consumed"].as_u64().unwrap_or(0) > 0);
}

#[test]
fn test_no_curl_subprocess_in_net_rs() {
    let net_rs = std::fs::read_to_string(
        workspace_root().join("crates/infimum-rt/src/net.rs"),
    )
    .expect("read net.rs");
    assert!(
        !net_rs.contains("Command::new(\"curl\")"),
        "net.rs MUST NOT spawn external curl subprocesses"
    );
    assert!(
        !net_rs.contains("std::process::Command"),
        "net.rs MUST NOT depend on std::process::Command"
    );
}
