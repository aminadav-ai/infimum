// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{compiler_fence, Ordering};

/// Zero-Trust secret provider trait (implemented by ENV, in-memory map, AWS Secrets Manager,
/// HashiCorp Vault, etc.).
pub trait SecretProvider: Send + Sync {
    fn resolve(&self, secret_name: &str) -> Option<String>;
}

/// In-memory map-backed `SecretProvider` for tests and local sandboxes.
#[derive(Default, Clone)]
pub struct MapSecretProvider {
    secrets: HashMap<String, String>,
}

impl MapSecretProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.secrets.insert(name.into(), value.into());
    }
}

impl SecretProvider for MapSecretProvider {
    fn resolve(&self, secret_name: &str) -> Option<String> {
        self.secrets.get(secret_name).cloned()
    }
}

/// Environment-variable-backed `SecretProvider` with optional prefix (e.g. `"INFIMUM_SECRET_"`).
#[derive(Clone)]
pub struct EnvSecretProvider {
    prefix: String,
}

impl EnvSecretProvider {
    pub fn new(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
        }
    }
}

impl SecretProvider for EnvSecretProvider {
    fn resolve(&self, secret_name: &str) -> Option<String> {
        let key = format!("{}{}", self.prefix, secret_name);
        std::env::var(key).ok()
    }
}

/// Single secret entry inside a `SecretVault`, specifying the target HTTP header name
/// (e.g. `"Authorization"`, `"X-API-Key"`) and optional prefix (e.g. `"Bearer "`, `""`).
///
/// The raw secret bytes are wiped with `write_volatile` on drop.
#[derive(Clone, Serialize, Deserialize)]
pub struct SecretEntry {
    pub value: String,
    #[serde(default = "default_header_name")]
    pub header_name: String,
    #[serde(default = "default_header_prefix")]
    pub header_prefix: String,
}

fn default_header_name() -> String {
    "Authorization".to_string()
}

fn default_header_prefix() -> String {
    "Bearer ".to_string()
}

impl SecretEntry {
    /// Create a Bearer token secret (`Authorization: Bearer <value>`).
    pub fn bearer(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            header_name: "Authorization".to_string(),
            header_prefix: "Bearer ".to_string(),
        }
    }

    /// Create a custom header secret (e.g. `X-API-Key: <value>` with empty prefix,
    /// or `Authorization: Token <value>` with `"Token "` prefix).
    pub fn custom_header(
        header_name: impl Into<String>,
        header_prefix: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            value: value.into(),
            header_name: header_name.into(),
            header_prefix: header_prefix.into(),
        }
    }

    /// Format the full header value (`<prefix><value>`).
    pub fn formatted_header_value(&self) -> String {
        format!("{}{}", self.header_prefix, self.value)
    }
}

impl Drop for SecretEntry {
    fn drop(&mut self) {
        // SAFETY: writing 0x00 bytes leaves valid UTF-8 before String deallocation.
        unsafe { zeroize_bytes(self.value.as_bytes_mut()) };
    }
}

/// Multi-secret Zero-Trust vault supporting named / domain-scoped secrets and custom HTTP headers.
///
/// When a capsule performs a domain-pinned `Net.call` to `host_lc` (which must be in both
/// `passport.secret_pipes` and `ExecutionPolicy.allowed_net_domains`), `resolve_for_domain`
/// looks up an entry matching `host_lc` first and falls back to `"default"`.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct SecretVault {
    entries: BTreeMap<String, SecretEntry>,
}

impl SecretVault {
    pub fn empty() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Insert a Bearer secret scoped to a domain or key name (use `"default"` for fallback).
    pub fn insert_bearer(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key_lc = key.into().trim().to_ascii_lowercase();
        self.entries.insert(key_lc, SecretEntry::bearer(value));
    }

    /// Insert a custom-header secret (e.g. `X-API-Key`) scoped to a domain or key name.
    pub fn insert_header(
        &mut self,
        key: impl Into<String>,
        header_name: impl Into<String>,
        header_prefix: impl Into<String>,
        value: impl Into<String>,
    ) {
        let key_lc = key.into().trim().to_ascii_lowercase();
        self.entries.insert(
            key_lc,
            SecretEntry::custom_header(header_name, header_prefix, value),
        );
    }

    pub fn insert_entry(&mut self, key: impl Into<String>, entry: SecretEntry) {
        let key_lc = key.into().trim().to_ascii_lowercase();
        self.entries.insert(key_lc, entry);
    }

    /// Return raw bytes of the `"default"` secret entry, if present.
    pub fn default_value_bytes(&self) -> Option<&[u8]> {
        self.entries.get("default").map(|e| e.value.as_bytes())
    }

    /// Resolve secret for an authorized `host_lc` (domain-specific entry first, then `"default"`).
    pub fn resolve_for_domain(&self, host_lc: &str) -> Option<&SecretEntry> {
        let domain = host_lc.trim().to_ascii_lowercase();
        self.entries
            .get(&domain)
            .or_else(|| self.entries.get("default"))
            .filter(|e| !e.value.is_empty())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Volatile zeroization of a byte slice (prevents compiler dead-store elimination after `cap_execute`).
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned, mutable reference to a `u8` inside `buf`.
        unsafe {
            std::ptr::write_volatile(b, 0u8);
        }
    }
    compiler_fence(Ordering::SeqCst);
}
