"""Zero-dependency Python SDK for Infimum RT (HTTP Sidecar + Native C ABI)."""

from __future__ import annotations

import ctypes
import json
import os
import platform
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Union


class InfimumRtError(RuntimeError):
    """Raised when capsule loading, policy enforcement, or execution fails."""


@dataclass
class EgressAuditEvent:
    domain: str
    method: str
    allowed: bool
    secret_injected: bool
    header_name: Optional[str] = None
    status_code: Optional[int] = None
    response_bytes: int = 0
    reason: Optional[str] = None

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "EgressAuditEvent":
        return cls(
            domain=str(data.get("domain", "")),
            method=str(data.get("method", "GET")),
            allowed=bool(data.get("allowed", False)),
            secret_injected=bool(data.get("secret_injected", False)),
            header_name=data.get("header_name"),
            status_code=data.get("status_code"),
            response_bytes=int(data.get("response_bytes", 0)),
            reason=data.get("reason"),
        )


@dataclass
class AuditRecord:
    timestamp_unix_ms: int
    capsule_blake3: str
    passport_root_hash: str
    passport_verified: bool
    passport_signer_pubkey: Optional[str]
    z3_obligations_proved: int
    fuel_budget: int
    fuel_consumed: int
    memory_limit_bytes: int
    peak_memory_bytes: int
    duration_us: int
    status: str
    error: Optional[str] = None
    egress_events: List[EgressAuditEvent] = field(default_factory=list)

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "AuditRecord":
        return cls(
            timestamp_unix_ms=int(data.get("timestamp_unix_ms", 0)),
            capsule_blake3=str(data.get("capsule_blake3", "")),
            passport_root_hash=str(data.get("passport_root_hash", "")),
            passport_verified=bool(data.get("passport_verified", False)),
            passport_signer_pubkey=data.get("passport_signer_pubkey"),
            z3_obligations_proved=int(data.get("z3_obligations_proved", 0)),
            fuel_budget=int(data.get("fuel_budget", 0)),
            fuel_consumed=int(data.get("fuel_consumed", 0)),
            memory_limit_bytes=int(data.get("memory_limit_bytes", 0)),
            peak_memory_bytes=int(data.get("peak_memory_bytes", 0)),
            duration_us=int(data.get("duration_us", 0)),
            status=str(data.get("status", "unknown")),
            error=data.get("error"),
            egress_events=[
                EgressAuditEvent.from_dict(ev) for ev in data.get("egress_events", [])
            ],
        )


@dataclass
class ExecuteResponse:
    ok: bool
    output_json: str
    fuel_consumed: int
    elapsed_us: int
    http_requests_made: int
    passport_root_hash: str
    error_code: Optional[int] = None
    audit: Optional[AuditRecord] = None

    def output(self) -> Any:
        """Parse `output_json` as JSON if non-empty."""
        if not self.output_json:
            return None
        return json.loads(self.output_json)

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "ExecuteResponse":
        audit_raw = data.get("audit")
        return cls(
            ok=bool(data.get("ok", False)),
            output_json=str(data.get("output_json", "")),
            fuel_consumed=int(data.get("fuel_consumed", 0)),
            elapsed_us=int(data.get("elapsed_us", 0)),
            http_requests_made=int(data.get("http_requests_made", 0)),
            passport_root_hash=str(data.get("passport_root_hash", "")),
            error_code=data.get("error_code"),
            audit=AuditRecord.from_dict(audit_raw) if isinstance(audit_raw, dict) else None,
        )


class SidecarClient:
    """Zero-dependency HTTP client for `infimum-rt-serve`."""

    def __init__(self, base_url: str = "http://127.0.0.1:8080", timeout: float = 10.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout

    def health(self) -> Dict[str, Any]:
        return self._request_json("GET", "/healthz")

    def list_capsules(self) -> Dict[str, Any]:
        return self._request_json("GET", "/v1/capsules")

    def execute(self, capsule_name: str, payload: Union[Dict[str, Any], str]) -> ExecuteResponse:
        body = payload.encode("utf-8") if isinstance(payload, str) else json.dumps(payload).encode("utf-8")
        encoded_name = urllib.parse.quote(capsule_name, safe="")
        data = self._request_json("POST", f"/v1/execute/{encoded_name}", body=body)
        if not isinstance(data, dict) or ("error" in data and "ok" not in data):
            raise InfimumRtError(str(data))
        return ExecuteResponse.from_dict(data)

    def _request_json(self, method: str, path: str, body: Optional[bytes] = None) -> Dict[str, Any]:
        req = urllib.request.Request(
            f"{self.base_url}{path}",
            data=body,
            method=method,
            headers={"Content-Type": "application/json", "Accept": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                raw = resp.read().decode("utf-8")
                return json.loads(raw)
        except urllib.error.HTTPError as exc:
            err_body = exc.read().decode("utf-8", errors="replace")
            raise InfimumRtError(f"HTTP {exc.code}: {err_body}") from exc
        except urllib.error.URLError as exc:
            raise InfimumRtError(f"Connection failed: {exc}") from exc


def _default_lib_names() -> List[str]:
    sys_name = platform.system().lower()
    if sys_name == "darwin":
        return ["libinfimum_rt.dylib"]
    if sys_name == "windows":
        return ["infimum_rt.dll", "libinfimum_rt.dll"]
    return ["libinfimum_rt.so"]


class NativeRuntime:
    """In-process C-ABI wrapper around `libinfimum_rt` (`ctypes`, zero external deps)."""

    def __init__(self, lib_path: Optional[Union[str, Path]] = None) -> None:
        resolved = self._resolve_library(lib_path)
        self._lib = ctypes.CDLL(str(resolved))
        self._lib.infimum_rt_execute_json.argtypes = [
            ctypes.POINTER(ctypes.c_uint8),
            ctypes.c_size_t,
            ctypes.c_char_p,
            ctypes.c_char_p,
            ctypes.c_char_p,
        ]
        self._lib.infimum_rt_execute_json.restype = ctypes.c_void_p
        self._lib.infimum_rt_free_string.argtypes = [ctypes.c_void_p]
        self._lib.infimum_rt_free_string.restype = None

    @staticmethod
    def _resolve_library(lib_path: Optional[Union[str, Path]]) -> Path:
        if lib_path is not None:
            p = Path(lib_path)
            if not p.exists():
                raise InfimumRtError(f"Shared library not found: {p}")
            return p
        env_path = os.environ.get("INFIMUM_RT_LIB")
        if env_path and Path(env_path).exists():
            return Path(env_path)
        names = _default_lib_names()
        repo_root = Path(__file__).resolve().parents[3]
        candidates = [
            repo_root / "target" / "release" / n for n in names
        ] + [
            repo_root / "target" / "debug" / n for n in names
        ]
        for c in candidates:
            if c.exists():
                return c
        raise InfimumRtError(
            "Could not locate libinfimum_rt shared library. Build with `cargo build --release -p infimum-rt` "
            "or pass `lib_path=...` / set `INFIMUM_RT_LIB`."
        )

    def execute_ifw(
        self,
        ifw_bytes: bytes,
        payload: Union[Dict[str, Any], str],
        secrets: Optional[Dict[str, Any]] = None,
        policy: Optional[Dict[str, Any]] = None,
    ) -> ExecuteResponse:
        if not ifw_bytes:
            raise InfimumRtError("ifw_bytes must not be empty")
        input_str = payload if isinstance(payload, str) else json.dumps(payload)
        secrets_str = json.dumps(secrets).encode("utf-8") if secrets is not None else None
        policy_str = json.dumps(policy).encode("utf-8") if policy is not None else None
        buf = (ctypes.c_uint8 * len(ifw_bytes)).from_buffer_copy(ifw_bytes)

        ptr = self._lib.infimum_rt_execute_json(
            buf,
            len(ifw_bytes),
            input_str.encode("utf-8"),
            secrets_str,
            policy_str,
        )
        if not ptr:
            raise InfimumRtError("infimum_rt_execute_json returned NULL")
        try:
            raw_json = ctypes.cast(ptr, ctypes.c_char_p).value.decode("utf-8")
        finally:
            self._lib.infimum_rt_free_string(ptr)

        data = json.loads(raw_json)
        if "error" in data and "ok" not in data:
            raise InfimumRtError(str(data["error"]))
        if not data.get("ok") and "error" in data and "audit" not in data:
            raise InfimumRtError(str(data["error"]))
        return ExecuteResponse.from_dict(data)
