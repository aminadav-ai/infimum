// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial

use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Single outbound network attempt recorded for SOC2 / ISO 27001 / FinTech audit compliance.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EgressAuditEvent {
    pub domain: String,
    pub method: String,
    pub allowed: bool,
    pub secret_injected: bool,
    pub header_name: Option<String>,
    pub status_code: Option<u16>,
    pub response_bytes: usize,
    pub reason: Option<String>,
}

/// Structured JSON audit record emitted for every `.ifw` capsule execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub timestamp_unix_ms: u64,
    pub capsule_blake3: String,
    pub passport_root_hash: String,
    pub passport_verified: bool,
    pub passport_signer_pubkey: Option<String>,
    pub z3_obligations_proved: u64,
    pub fuel_budget: u64,
    pub fuel_consumed: u64,
    pub memory_limit_bytes: usize,
    pub peak_memory_bytes: usize,
    pub duration_us: u64,
    pub egress_events: Vec<EgressAuditEvent>,
    pub status: String,
    pub error: Option<String>,
}

impl AuditRecord {
    pub fn now_unix_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    pub fn to_json_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

/// Thread-safe append-only JSONL audit sink for enterprise deployments.
pub struct JsonlAuditSink {
    path: PathBuf,
    lock: Mutex<()>,
}

impl JsonlAuditSink {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            lock: Mutex::new(()),
        }
    }

    /// Convenience alias for `write_record`.
    pub fn record(&self, record: &AuditRecord) -> std::io::Result<()> {
        self.write_record(record)
    }

    pub fn write_record(&self, record: &AuditRecord) -> std::io::Result<()> {
        let line = record
            .to_json_line()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let _guard = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")?;
        Ok(())
    }
}
