# Infimum — Verified AI-Native Programming Stack, Sandbox Runtime & IDE

[![Infimum CI](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml/badge.svg)](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml)
[![License: AGPL-3.0 / Commercial](https://img.shields.io/badge/License-AGPL--3.0%20%7C%20Commercial-blue.svg)](LICENSE)
[![Compiler Output: Apache-2.0](https://img.shields.io/badge/Output%20License-Apache--2.0-green.svg)](LICENSE)
[![Platform: Linux | WebGL2](https://img.shields.io/badge/Platform-Linux%20%7C%20WebGL2%20(Wasm)-orange.svg)](https://infimum-lang.org)

**Official Portal & Interactive Sandbox:** [**https://infimum-lang.org**](https://infimum-lang.org)

---

**Infimum** is a vertically integrated, formally verified programming language and execution platform engineered specifically for the age of autonomous AI coders.

When Large Language Models generate code, traditional compilers only check syntactic and basic type correctness — runtime crashes, edge-case arithmetic bugs, security leaks, and memory overflows slip straight into production. **Infimum eliminates these risks mathematically at compile time with zero runtime overhead.**

```
   ┌─────────────────────────────────────────────────────────────┐
   │                    AI Agent / Developer                     │
   └──────────────────────────────┬──────────────────────────────┘
                                  │ .ifm source
                                  ▼
   ┌─────────────────────────────────────────────────────────────┐
   │                   Infimum Compiler (Rust)                   │
   │  ┌───────────────────────┐       ┌───────────────────────┐  │
   │  │   Infimum.Telos       │       │    Infimum.Flux       │  │
   │  │   Z3 Formal Verifier  │       │ Capability Passports  │  │
   │  │ (req/ens, div0, loops)│       │ (Secret<T> & Taint)   │  │
   │  └───────────────────────┘       └───────────────────────┘  │
   │  ┌───────────────────────┐       ┌───────────────────────┐  │
   │  │   Infimum.Forma       │       │    Infimum.Strata     │  │
   │  │ Z3-Proven Native UI   │       │ Direct Wasm/ELF (0-rs)│  │
   │  └───────────────────────┘       └───────────────────────┘  │
   └──────────────────────────────┬──────────────────────────────┘
                                  │ .ifw capsule (17–108 KB)
                                  ▼
   ┌─────────────────────────────────────────────────────────────┐
   │                   Execution Runtimes                        │
   │  ┌──────────────────────────┐  ┌─────────────────────────┐  │
   │  │  infimum-rt (Headless)   │  │ infimum-web (Native UI) │  │
   │  │  Zero-GPU B2B Sandbox    │  │ wgpu Vulkan/GL/WebGL2   │  │
   │  │  wasmi fuel + 2 MiB RAM  │  │ Forma 2D/3D GPU Apps    │  │
   │  │  Pure-Rust TLS + Vault   │  │ 19–55 KB Capsules       │  │
   │  │  HTTP Sidecar + C/Py/JS  │  │                         │  │
   │  └──────────────────────────┘  └─────────────────────────┘  │
   └─────────────────────────────────────────────────────────────┘
```

---

## Key Pillars

### 1. Mathematical Guarantee of Correctness (`Infimum.Telos`)
Every function, loop, and layout contract can be verified using the built-in **Z3 SMT solver**. Division by zero, array out-of-bounds, contract regressions, and integer overflows are proven impossible *before a single byte of Wasm is emitted*. If a contract fails, Infimum returns a human- and LLM-friendly counterexample showing the exact inputs that trigger the violation.

### 2. Unforgeable Capability Passports & Taint Tracking (`Infimum.Flux`)
Pure capability-based security. A function cannot access the network, filesystem, or audio device unless declared in its effect signature (`-[Net("api.mybank.com"), Audit]->`). Data wrapped in `Secret<T>` cannot be leaked or logged without explicit scoped `reveal(...)` permissions. Every compiled `.ifw` capsule carries a cryptographic capability passport verified before byte 0 executes.

### 3. Sub-Second Direct Compilation (`Infimum.Strata`)
No heavy LLVM or `rustc` toolchain required. The Infimum direct compiler produces tiny, deterministic WebAssembly (`.ifw`) capsules in **100–300 ms**. A complete graphical desktop app or game weighs **17 to 108 KB** (3 orders of magnitude smaller than Electron).

### 4. Zero-Chromium Native UI & Runtime (`infimum-web`)
Forget 150 MB Chromium runtimes. Infimum apps run on `infimum-web`, a lightweight native Rust engine powered by `wgpu` (Vulkan/Metal/OpenGL) and `wasmi` per-frame fuel metering. Interactive widgets, SDF 2D text, and 3D PBR meshes are rendered in single-digit milliseconds with native startup times under 10 ms.

### 5. Zero-GPU Headless B2B Sandbox (`infimum-rt`)
Designed for **AI Agent Platforms, FinTech Pricing/Billing, and Policy-as-Code** workloads. `infimum-rt` executes Ed25519-signed, Z3-verified `.ifw` capsules inside a `wasmi` sandbox with strict `fuel` and `2 MiB` linear memory limits:
- **Pure-Rust TLS Egress (`rustls` + `webpki-roots`):** zero `curl` subprocesses, TCP IP-pinning against DNS rebinding, SSRF blocking (RFC 1918 + `169.254.169.254` IMDS), zero redirects.
- **Multi-Secret Vault:** domain-scoped credentials with custom headers (`Authorization: Bearer`, `X-API-Key`, etc.) injected strictly on the host side — raw secrets never enter Wasm linear memory.
- **Structured JSON Audit Trail:** every invocation emits an `AuditRecord` (capsule BLAKE3 hash, Ed25519 signer pubkey, Z3 proof obligations, fuel consumed, peak Wasm RAM, allowed/blocked egress events) ready for SOC2 / ISO-27001 / FinTech compliance.
- **Multi-Stack Integration:** HTTP JSON sidecar (`infimum-rt-serve` + distroless `Dockerfile`), C ABI (`libinfimum_rt.so`/`.dylib`/`.dll` + `include/infimum_rt.h`), zero-dependency **Python SDK** (`sdk/python/`) and **Node.js/TypeScript SDK** (`sdk/node/`).

### 6. Built for AI Agents & MCP
Infimum provides a first-class Model Context Protocol server via `infimum mcp`, allowing Claude, Cursor, OpenAI, or local agents to verify, compile, and execute sandboxed code with deterministic feedback loops.

---

## Measured B2B Benchmarks (`benchmarks/llm_b2b_bench/RESULTS.md`)

Reproducible with `python3 benchmarks/llm_b2b_bench/rt_perf_bench.py`:

| Metric | Measured Result |
| :--- | :--- |
| **B2B Capsule Sizes** (`fintech_pricing`, `policy_validator`, `secret_api_rule`) | **6.82 – 7.81 KB** |
| **Pre-Execution Defect Rejection** (broken `dec64` contract, `Secret<T>` leak, unbounded loop, shadow `Net` egress) | **4 / 4 (100%) blocked at compile time** |
| **Warm Sandbox Latency (`infimum-rt-serve`)** | **293 µs p50** (512 KiB peak Wasm RAM, 261 Z3 obligations proved) |
| **Cold Start via Python C-ABI (`libinfimum_rt.so`)** | **959 µs p50** (`load_ifw` + passport verify + `wasmi` + execute) |
| **Sidecar Throughput (`infimum-rt-serve` + JSONL Audit Log)** | **773.5 RPS** single-client sequential (1.26 ms p50 E2E) |

---

## Code at a Glance

### Formally Verified Business Logic (`Telos` + `Flux`)

```infimum
// Leaf node with explicit scoped network capability and audit logging
fn send_bank_wire(token: Secret<str>, net_amount: i64) -[Net("api.mybank.com"), Audit]-> bool
  req net_amount > 0
  ens result == true
{
  do Audit.record(net_amount);
  do Net.post(reveal("api.mybank.com", token), net_amount);
  true
}

// Fee calculation with contract bounds
fn calc_fee(amount: i64, rate_bps: i64) -> i64
  req amount >= 0 && rate_bps >= 0 && rate_bps <= 5000
  ens result >= 0 && result <= amount / 2
{
  (amount * rate_bps) / 10000
}

// Z3 modularly proves that `net > 0` holds before `send_bank_wire` is called!
fn checkout(auth_token: Secret<str>, total: i64) -[Net("api.mybank.com"), Audit]-> bool
  req total > 100
  ens result == true
{
  let fee = calc_fee(total, 250);
  let net = total - fee;
  send_bank_wire(auth_token, net)
}
```

### Declarative Native UI with Zero CSS (`Forma`)

```infimum
use forma::prelude::*;

forma CounterApp {
  state count: i32 = 0;

  layout {
    Column(gap: 16, align: Center, padding: 24) {
      Text(format("Clicks: {}", self.count), size: 24, color: #ffffff);
      Row(gap: 8) {
        Button("-1", on_click: || self.count -= 1);
        Button("+1", on_click: || self.count += 1);
      }
    }
  }
}
```

---

## Comparison: Infimum vs. Traditional AI Stacks

| Feature | Infimum Stack | Python / Node Sandbox | Electron + JS |
| :--- | :--- | :--- | :--- |
| **Logic Verification** | **Z3 SMT Formal Proofs** | None (Runtime exceptions) | None (Runtime crashes) |
| **Executable Bundle Size** | **17 KB – 108 KB** | 50 MB – 500 MB (Virtualenv) | 150 MB – 300 MB |
| **Cold Start Latency** | **< 10 ms** | 300 ms – 1500 ms | 2000 ms – 4000 ms |
| **Capability Sandboxing** | **Hardware/Passport Level** | OS Process (Docker / gVisor) | Insecure (Node integration) |
| **Secret Leak Protection** | **`Secret<T>` Taint Tracker** | None | None |
| **Compilation Speed** | **100–300 ms** (Direct) | Interpreted / JIT | Transpiler + Bundler (slow) |
| **Renderer Overhead** | **Zero Chromium** (wgpu SDF) | Headless OS only | Full Blink / Chromium DOM |

---

## Monorepo Architecture

```
ProjectInfimum/infimum/
├── crates/
│   ├── infimum-lang/     # Compiler, Z3 verifier, Forma UI engine, MCP server, stdlib
│   └── infimum-web/      # Native wgpu / WebGL2 sandbox runtime (wasmi fuel metering)
└── apps/
    └── infimum-code/     # 108 KB Native AI Studio (.ifw) & agent daemon (infimum-agentd)
```

| Component | Path | Description |
| :--- | :--- | :--- |
| **Compiler & Verifier** | [`crates/infimum-lang`](crates/infimum-lang) | `infimum` CLI, AST, Z3 Telos engine, Wasm/ELF emitters, MCP server, and `std/`. |
| **Runtime Engine** | [`crates/infimum-web`](crates/infimum-web) | Pure-Rust lightweight runtime with Vulkan/GL/WebGL2 SDF rendering and capability sandbox. |
| **Infimum Code IDE** | [`apps/infimum-code`](apps/infimum-code) | Native GPU IDE built entirely in Infimum, backed by bubblewrap-sandboxed agentd. |

---

## Getting Started

### Prerequisites

- **Rust:** `stable` toolchain (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- **Z3 SMT Solver:** `libz3-dev` or `z3` binary on `PATH` (`sudo apt install z3 libz3-dev` on Debian/Ubuntu)

### 1. Build the Entire Workspace

```bash
cargo build --release --workspace
```

This builds the core binaries & shared library:
- `target/release/infimum` (CLI, compiler, Z3 verifier, MCP server)
- `target/release/infimum-rt-exec` (Headless B2B capsule CLI runner)
- `target/release/infimum-rt-serve` (Multi-threaded HTTP JSON Sidecar server for Python/Node/Go/Java backends)
- `target/release/libinfimum_rt.so` (C ABI shared library + `crates/infimum-rt/include/infimum_rt.h`)
- `target/release/infimum-web` (Native GPU sandbox capsule runtime)
- `target/release/infimum-agentd` (Sandboxed agent execution daemon)

### 2. Verify, Compile & Serve a B2B Capsule (`infimum-rt`)

```bash
# Verify & compile B2B FinTech pricing capsule (261 Z3 obligations, 7.8 KB .ifw)
./target/release/infimum compile-wasm crates/infimum-lang/examples/b2b/fintech_pricing.ifm -o /tmp/capsules/fintech_pricing.ifw

# Start the zero-GPU HTTP Sidecar with structured JSONL audit logging
./target/release/infimum-rt-serve --capsules-dir /tmp/capsules --bind 127.0.0.1:8080 --audit-log /tmp/audit.jsonl

# Call from Python, Node.js, or curl
curl -s http://127.0.0.1:8080/v1/execute/fintech_pricing \
  -H 'Content-Type: application/json' \
  -d '{"amount": 100.00, "discount_pct": 0.10, "tax_rate": 0.20, "currency": "EUR"}'
```

Or build the zero-`curl` container image: `docker build -f crates/infimum-rt/Dockerfile -t infimum-rt:local .`
SDKs: [`sdk/python/`](sdk/python/) (`SidecarClient` + `NativeRuntime` ctypes FFI) and [`sdk/node/`](sdk/node/) (`@infimum/rt`).

### 3. Verify and Compile a General Infimum File

```bash
# Verify mathematical contracts via Z3 SMT solver
./target/release/infimum verify crates/infimum-lang/examples/payment_demo.ifm

# Compile to a compact WebAssembly capsule (.ifw)
./target/release/infimum compile-wasm crates/infimum-lang/examples/payment_demo.ifm -o payment.ifw
```

### 4. Run a Native GPU Capsule

```bash
# Run interactive showcase capsule in high-performance wgpu window
./target/release/infimum-web crates/infimum-lang/examples/showcase/color-lines/color_lines.ifw
```

### 5. Connect to AI Agents via MCP

Add `infimum` to your Claude Desktop or Cursor configuration:

```json
{
  "mcpServers": {
    "infimum": {
      "command": "/absolute/path/to/target/release/infimum",
      "args": ["mcp"]
    }
  }
}
```

---

## Live Demonstrations

Explore real interactive `.ifw` capsules compiled directly from Infimum Lang running inside the WebGL2 browser runtime:

- 🎮 **Color Lines Showcase:** [infimum-lang.org/player/?app=color-lines](https://infimum-lang.org/player/?app=color-lines)
- 🌌 **Ceres Drift Procedural Demo:** [infimum-lang.org/player/?app=ceres-drift](https://infimum-lang.org/player/?app=ceres-drift)
- 🌀 **Slipgate Retro FPS Showcase:** [infimum-lang.org/player/?app=slipgate](https://infimum-lang.org/player/?app=slipgate)
- 🦁 **Lion Herd Ecosystem Simulation:** [infimum-lang.org/player/?app=lion-herd](https://infimum-lang.org/player/?app=lion-herd)
- ⚫ **Gomoku Five-in-a-Row:** [infimum-lang.org/player/?app=gomoku](https://infimum-lang.org/player/?app=gomoku)

Or try the full in-browser IDE: **[infimum-lang.org/code/](https://infimum-lang.org/code/)**

---

## Licensing

- **Core Platform & Runtime (Open Source):** Licensed under the **GNU AGPL-3.0** (see [`LICENSE`](LICENSE)).
- **Compiler Output & Stdlib Exception:** Your code and compiled `.ifw` / `.wasm` capsules are **100% yours**. The standard library (`std/`), runtime UI widgets, and compiler-generated glue code are licensed under **Apache-2.0** with explicit license exceptions guaranteeing that your proprietary applications are never tainted by AGPL copyleft.
- **Commercial Licensing:** Closed-source enterprise distributions, private SaaS embedding, and OEM agreements are available via **Infimum Commercial License**. Inquiries: **`licensing@infimum-lang.org`**.
