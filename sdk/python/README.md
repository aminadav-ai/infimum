# Infimum RT Python SDK (`infimum-rt`)

Zero-dependency Python client for executing Z3-verified, Ed25519-signed `.ifw` business-logic capsules via:

1. **HTTP Sidecar (`SidecarClient`)** — connects to `infimum-rt-serve` (ideal for microservices & Kubernetes sidecars).
2. **Native C ABI (`NativeRuntime`)** — in-process execution via `ctypes` + `libinfimum_rt.so` / `.dylib` / `.dll`.

## Sidecar Quickstart

```bash
docker run -p 8080:8080 -v $(pwd)/capsules:/capsules ghcr.io/aminadav-ai/infimum-rt:latest
```

```python
from infimum_rt import SidecarClient

client = SidecarClient("http://127.0.0.1:8080")
res = client.execute("fintech_pricing", {
    "amount": 100.00,
    "discount_pct": 0.10,
    "tax_rate": 0.20,
    "currency": "EUR",
})
print(res.output())       # {'status': 'ok', 'currency': 'EUR', 'total_cents': 10800, ...}
print(res.audit.fuel_consumed, res.audit.capsule_blake3)
```

## Native In-Process Quickstart

```python
from pathlib import Path
from infimum_rt import NativeRuntime

rt = NativeRuntime()  # auto-discovers target/release/libinfimum_rt.so or INFIMUM_RT_LIB
ifw = Path("fintech_pricing.ifw").read_bytes()
res = rt.execute_ifw(ifw, {"amount": 100.00, "discount_pct": 0.10, "tax_rate": 0.20, "currency": "EUR"})
assert res.ok
print(res.output())
```
