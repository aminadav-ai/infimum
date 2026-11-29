// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial
//
// C ABI for embedding `infimum-rt` from Python (`ctypes`), Node.js, Go (`cgo`), C/C#, etc.

use crate::engine::CapsuleEngine;
use crate::policy::ExecutionPolicy;
use crate::vault::SecretVault;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr, CString};
use std::slice;

#[derive(Debug, Default, Deserialize)]
struct FfiSecretSpec {
    value: String,
    #[serde(default = "default_header_name")]
    header_name: String,
    #[serde(default = "default_header_prefix")]
    header_prefix: String,
}

fn default_header_name() -> String {
    "Authorization".to_string()
}

fn default_header_prefix() -> String {
    "Bearer ".to_string()
}

#[derive(Debug, Default, Deserialize)]
struct FfiPolicySpec {
    max_fuel: Option<u64>,
    max_memory_bytes: Option<usize>,
    require_signature: Option<bool>,
    require_z3_proved: Option<bool>,
    #[serde(default)]
    trusted_pubkeys: Vec<String>,
    #[serde(default)]
    allowed_net_domains: Vec<String>,
    max_http_requests: Option<u32>,
    http_timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
struct FfiErrorEnvelope {
    ok: bool,
    error: String,
}

fn cstr_to_string(ptr: *const c_char) -> Result<Option<String>, String> {
    if ptr.is_null() {
        return Ok(None);
    }
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str()
        .map(|s| Some(s.to_string()))
        .map_err(|e| format!("Invalid UTF-8 in C string: {e}"))
}

fn to_owned_c_json(json: String) -> *mut c_char {
    let clean = json.replace('\0', " ");
    match CString::new(clean) {
        Ok(c) => c.into_raw(),
        Err(_) => CString::new("{\"ok\":false,\"error\":\"FFI string encoding failed\"}")
            .map(|c| c.into_raw())
            .unwrap_or(std::ptr::null_mut()),
    }
}

fn error_c_json(msg: impl Into<String>) -> *mut c_char {
    let env = FfiErrorEnvelope {
        ok: false,
        error: msg.into(),
    };
    let s = serde_json::to_string(&env)
        .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"serialization error\"}".to_string());
    to_owned_c_json(s)
}

/// Execute an Infimum `.ifw` capsule from C/Python/Node/Go via C ABI.
///
/// - `ifw_ptr`, `ifw_len`: raw `.ifw` capsule bytes.
/// - `input_json`: NUL-terminated UTF-8 JSON string passed into `CapsuleIo.input_buf`.
/// - `secrets_json`: optional NUL-terminated UTF-8 JSON object mapping secret/domain names
///   to `{ "value": "...", "header_name": "Authorization", "header_prefix": "Bearer " }`
///   (may be NULL or empty).
/// - `policy_json`: optional NUL-terminated UTF-8 JSON object overriding `ExecutionPolicy`
///   fields (may be NULL or empty).
///
/// Returns a newly allocated NUL-terminated JSON string containing either `ExecuteResult`
/// (with `audit` trail) or `{"ok":false,"error":"..."}`. Caller MUST free the returned
/// pointer with `infimum_rt_free_string`.
///
/// # Safety
/// - `ifw_ptr` must be valid for reads of `ifw_len` bytes when non-null.
/// - `input_json`, `secrets_json`, and `policy_json` must each be either null or a valid
///   pointer to a NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn infimum_rt_execute_json(
    ifw_ptr: *const u8,
    ifw_len: usize,
    input_json: *const c_char,
    secrets_json: *const c_char,
    policy_json: *const c_char,
) -> *mut c_char {
    if ifw_ptr.is_null() || ifw_len == 0 {
        return error_c_json("ifw_ptr is null or ifw_len is 0");
    }
    let ifw_bytes = unsafe { slice::from_raw_parts(ifw_ptr, ifw_len) }.to_vec();

    let input_str = match cstr_to_string(input_json) {
        Ok(Some(s)) => s,
        Ok(None) => "{}".to_string(),
        Err(e) => return error_c_json(e),
    };

    let mut policy = ExecutionPolicy::default();
    if let Ok(Some(p_str)) = cstr_to_string(policy_json) {
        let trimmed = p_str.trim();
        if !trimmed.is_empty() {
            match serde_json::from_str::<FfiPolicySpec>(trimmed) {
                Ok(spec) => {
                    if let Some(v) = spec.max_fuel {
                        policy.fuel_limit = v;
                    }
                    if let Some(v) = spec.max_memory_bytes {
                        policy.max_memory_bytes = v;
                    }
                    if let Some(v) = spec.require_signature {
                        policy.require_signature = v;
                    }
                    if let Some(v) = spec.require_z3_proved {
                        policy.require_z3_proved = v;
                    }
                    for pk in spec.trusted_pubkeys {
                        match crate::policy::parse_hex_pubkey32(&pk) {
                            Ok(bytes) => policy.trusted_pubkeys.push(bytes),
                            Err(e) => return error_c_json(e),
                        }
                    }
                    for d in spec.allowed_net_domains {
                        policy.allowed_net_domains.insert(d.to_ascii_lowercase());
                    }
                    if let Some(v) = spec.max_http_requests {
                        policy.max_http_requests = v;
                    }
                    if let Some(v) = spec.http_timeout_ms {
                        policy.http_timeout_ms = v;
                    }
                }
                Err(e) => return error_c_json(format!("Invalid policy_json: {e}")),
            }
        }
    }

    let mut vault = SecretVault::empty();
    if let Ok(Some(s_str)) = cstr_to_string(secrets_json) {
        let trimmed = s_str.trim();
        if !trimmed.is_empty() {
            match serde_json::from_str::<BTreeMap<String, FfiSecretSpec>>(trimmed) {
                Ok(map) => {
                    for (name, spec) in map {
                        vault.insert_header(
                            name,
                            spec.header_name,
                            spec.header_prefix,
                            spec.value,
                        );
                    }
                }
                Err(e) => return error_c_json(format!("Invalid secrets_json: {e}")),
            }
        }
    }

    let capsule = match CapsuleEngine::load_ifw(ifw_bytes, &policy) {
        Ok(c) => c,
        Err(e) => return error_c_json(e.to_string()),
    };

    match CapsuleEngine::execute(&capsule, &input_str, vault, &policy) {
        Ok(res) => match serde_json::to_string(&res) {
            Ok(json) => to_owned_c_json(json),
            Err(e) => error_c_json(format!("Failed to serialize ExecuteResult: {e}")),
        },
        Err(e) => error_c_json(e.to_string()),
    }
}

/// Free a string previously returned by `infimum_rt_execute_json`.
///
/// # Safety
/// `ptr` must be either null or a pointer previously returned by `infimum_rt_execute_json`
/// that has not yet been freed.
#[no_mangle]
pub unsafe extern "C" fn infimum_rt_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = unsafe { CString::from_raw(ptr) };
    }
}
