# Infimum B2B Security & Performance Benchmark Results

All numbers below are reproducible from this repository using:

```bash
cargo build --release -p infimum-lang -p infimum-rt
python3 benchmarks/llm_b2b_bench/run_bench.py --dry-run
python3 benchmarks/llm_b2b_bench/rt_perf_bench.py
```

Raw timestamped logs are preserved under `benchmarks/llm_b2b_bench/logs/`.

---

## 1. Reference B2B Capsule Suite (Z3 Verification + Direct Wasm Compilation)

| Capsule | Domain | Binary Size (`.ifw`) | Compile + Z3 Time | Sandbox Exec (`infimum-rt`) |
| :--- | :--- | :---: | :---: | :---: |
| `fintech_pricing.ifm` | Exact `dec64` pricing, discount & tax invariants (`261` Z3 obligations) | **8,002 B (7.81 KB)** | 45.2 ms | **274.7 µs** |
| `policy_validator.ifm` | RBAC, daily quota & bounded loop validation | **6,981 B (6.82 KB)** | 47.7 ms | **230.7 µs** |
| `secret_api_rule.ifm` | Domain-pinned `Secret<str>` Stripe charge guard | **7,486 B (7.31 KB)** | 48.6 ms | **186.5 µs** |

*Reference benchmark (`run_bench.py --dry-run`): 3/3 Pass@1 (100%), avg execute 230.6 µs across 25 validated B2B tasks.*

---

## 2. Pre-Execution Security Defect Rejection (Compile-Time Gate)

What slips through standard Python / JavaScript / untyped Wasm sandboxes until runtime (or into production), vs. what Infimum mathematically rejects **before a single instruction executes**:

| Defect Class | Standard Python / JS | Infimum (`infimum verify`) | Verify Latency | Exact Compiler Diagnostic |
| :--- | :---: | :---: | :---: | :--- |
| **Broken FinTech `dec64` Postcondition** (`discount_pct <= 1.5d` causes negative total) | Ships to prod / fails only if unit-tested | **BLOCKED (Z3 Counterexample)** | 263.4 ms | `E050_CONTRACT_VIOLATION: Postcondition #1 failed for function 'calc_total_with_tax': ens (result >= dec64_raw(0))` |
| **`Secret<T>` Credential Leak** (returning secret into public JSON/value) | Ships to prod / leaks into logs & responses | **BLOCKED (Taint Type System)** | 6.4 ms | `E060_TYPE_MISMATCH: Function 'leak_key' declares return type 'i64', but body evaluates to 'Secret<i64>'` |
| **Unbounded Loop DoS** (`while` without `max N`) | Hangs worker until timeout | **BLOCKED (Halting Guard)** | 2.8 ms | `E010_UNEXPECTED_TOKEN: Expected Max, found LBrace` |
| **Shadow Network Egress** (calling `Net.call` inside `-[Mem]->`) | Executes unless blocked by external firewall | **BLOCKED (Flux Effect System)** | 7.0 ms | `E021_UNDECLARED_EFFECT: Function 'shadow_egress' performs effect 'Net' without declaring it in '-[...]->'` |

---

## 3. Runtime Performance (`infimum-rt` v0.3.0, Release Build, x86_64 Linux)

Measured on `fintech_pricing.ifw` (`261` Z3 proof obligations, `512 KiB` peak Wasm RAM, `27,720` Wasm fuel consumed per call) with **structured JSONL audit logging enabled**:

| Execution Mode | Workload | p50 Latency | p95 Latency | p99 Latency | Throughput (1 client) | Peak Wasm RAM |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| **`infimum-rt-serve` (Warm Sandbox Exec)** | 1,000 calls (cached `CompiledCapsule`) | **293 µs** | 599 µs | 838 µs | — | **512 KiB** |
| **`infimum-rt-serve` (Full HTTP + JSONL Audit)** | 1,000 sequential HTTP calls | **1.26 ms** | 1.60 ms | 1.95 ms | **773.5 RPS** | **512 KiB** |
| **`libinfimum_rt.so` (Python C-ABI Cold Start)** | 200 full cold starts (`load_ifw` + passport + `wasmi` + exec) | **959 µs** | 1.48 ms | 1.85 ms | **886.3 RPS** | **512 KiB** |

> **Comparison:** Cold-starting an isolated Docker container or Firecracker microVM typically costs **50–300 ms** and **16–128 MiB RAM** per tenant. Infimum RT executes a formally Z3-verified `.ifw` capsule in **< 1 ms cold (< 0.3 ms warm)** inside **512 KiB linear RAM**, with zero GPU dependencies and zero `curl`/subprocess calls.
