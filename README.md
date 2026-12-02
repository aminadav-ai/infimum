# Infimum

**English | [简体中文](README.zh-CN.md)**

**Formally Verified WebAssembly Capsules for Safe AI Agents, FinTech & Zero-Trust Business Rules**

[![Infimum CI](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml/badge.svg)](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml)
[![License: AGPL-3.0 / Commercial](https://img.shields.io/badge/License-AGPL--3.0%20%7C%20Commercial-blue.svg)](LICENSE)
[![Compiler Output: Apache-2.0](https://img.shields.io/badge/Output%20License-Apache--2.0-green.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows%20%7C%20WebGL2%20(Wasm)-brightgreen.svg)](https://infimum-lang.org)
[![Website](https://img.shields.io/badge/live%20demos-infimum--lang.org-indigo.svg)](https://infimum-lang.org)
[![Z3](https://img.shields.io/badge/verification-Z3%20SMT%20Solver-purple.svg)](#core-architecture)
[![Wasm](https://img.shields.io/badge/artifact-.ifw%20Signed%20Wasm%20Capsules-orange.svg)](#core-architecture)

**Infimum** is an open-source programming language, Z3-backed compiler, and zero-trust execution runtime designed for **AI-generated code, FinTech business logic, and verifiable cloud/desktop applications**. Instead of trusting LLM output or running heavy containers per task, Infimum compiles every module into a **6.8–168 KB cryptographically signed WebAssembly capsule (`.ifw`)** whose arithmetic, memory bounds, secret non-interference, and effect permissions are mathematically proven by the Z3 SMT solver before execution.

---

## Core Architecture

```mermaid
flowchart TD
    SRC["Source Code (.ifm)<br/>Telos contracts · Flux effects · dec64 · Secret&lt;T&gt; · Forma UI"]
    COMP["infimum CLI Compiler<br/>AST → IR → Z3 SMT Proof → Direct Wasm Emitter + Ed25519 Passport"]
    IFW["Signed Capsule (.ifw)<br/>6.8–7.8 KB B2B · ~24 KB Interactive Apps · ~168 KB Full IDE"]
    RT["infimum-rt (Headless Enterprise Runtime)<br/>wasmi · Zero-GPU · Pure-Rust TLS/SSRF IP Pinning<br/>HTTP/JSON Sidecar · C-FFI · Python & Node.js SDKs"]
    WEB["infimum-web (Native & Browser GPU Player)<br/>Wasmtime Cranelift JIT (Desktop) · WebGL2/Wasm (Browser)<br/>Single Draw-Call Stream · Dynamic Unicode & Color Emoji Atlas"]
    IDE["Infimum Code IDE (.ifw)<br/>AI Coding Studio running inside infimum-web<br/>Sandboxed agent · Built-in Z3 & Wasm compiler"]

    SRC --> COMP --> IFW
    IFW --> RT
    IFW --> WEB
    WEB --> IDE
```

| Layer | Crate / Path | What It Does |
| :--- | :--- | :--- |
| **Language & Z3 Compiler** | `crates/infimum-lang/` (`infimum`) | Formal verification via Z3 SMT solver (`req`/`ens` contracts, loop bounds, `Secret<T>` taint analysis, `dec64` exact decimal arithmetic, `Forma` UI layout proofs), direct Wasm codegen (`zero rustc`), Ed25519 Passport signing, and `wasm32` browser compiler. |
| **Headless Enterprise Runtime** | `crates/infimum-rt/` (`infimum-rt-exec`, `infimum-rt-serve`) | Zero-GPU, zero-GUI `wasmi` sandbox with fuel metering, pure-Rust TLS + DNS/TCP IP-pinning SSRF protection, host-injected secret vault, JSONL audit logs, HTTP sidecar, and C-FFI (`libinfimum_rt`). |
| **Official B2B SDKs** | `sdk/python/`, `sdk/node/` | Zero-dependency Python and Node.js clients for `infimum-rt-serve` and `infimum-rt-exec` with passport enforcement and structured audit telemetry. |
| **GPU Player (Desktop & Web)** | `crates/infimum-web/` (`infimum-web`) | Cross-platform wgpu/WebGL2 renderer powered by **Wasmtime Cranelift JIT** on desktop and WebAssembly in browsers. Single draw-call command stream, event-driven UI loop (`0%` idle CPU), 2048-slot Unicode LRU atlas + full-color RGBA emoji atlas. |
| **AI Coding Studio** | `apps/infimum-code/` | Self-hosted AI IDE compiled to a single **~168 KB `.ifw`** capsule with desktop daemon (`infimum-agentd`) and zero-install browser edition at [`infimum-lang.org/code/`](https://infimum-lang.org/code/). |

---

## Verified Language Features (Real, Z3-Proved Examples)

### 1. FinTech Exact Money (`dec64`), `Secret<T>`, & `Flux` Effects
Every arithmetic overflow, negative price, invalid discount, or secret leak is caught by Z3 **at compile time** — before a single instruction runs:

```infimum
use "std/dec.ifm";

/// Exact decimal invoice total (10^-4 scale, zero IEEE-754 float drift).
/// Z3 proves the result is always non-negative and bounded for ALL valid inputs.
pub fn calc_invoice_total(
  unit_price: dec64,
  qty: i64,
  discount_pct: i64,
  tax_pct: i64
) -> dec64
  req unit_price >= 0.01d && unit_price <= 100000.00d
  req qty >= 1 && qty <= 100
  req discount_pct >= 0 && discount_pct <= 50
  req tax_pct >= 0 && tax_pct <= 30
  ens result >= 0.0d
{
  let subtotal = dec64_clamp(unit_price * dec64(qty), 0.0d, 10000000.0d);
  let discount = dec64_clamp(dec64_round_half_even_cents(subtotal * (dec64(discount_pct) / 100.0d)), 0.0d, subtotal);
  let net = dec64_clamp(subtotal - discount, 0.0d, subtotal);
  let tax = dec64_clamp(dec64_round_half_even_cents(net * (dec64(tax_pct) / 100.0d)), 0.0d, net);
  net + tax
}

/// Secret<T> enforces compile-time non-interference: tainted credentials
/// cannot leak into return values, logs, or unauthorized network calls.
pub fn verify_api_policy(api_key: Secret<i64>, amount_cents: i64) -> i64
  req amount_cents >= 0 && amount_cents <= 500000
  ens result == 0 || result == 1
{
  let _ = api_key; // Secret<T> stays sealed inside the verified gate
  if amount_cents <= 100000 { 1 } else { 0 }
}
```

### 2. `Forma` 2.1 — Z3-Verified Declarative Native UI
`Forma` compiles declarative UI trees (`Col`, `Row`, `Button`, `Slider`, `Toggle`, `TextInput`, `Slot`) into pure GPU command streams while Z3 mathematically proves **zero sibling overlaps, zero bounds overflows, and non-degenerate hitboxes** across every viewport size:

```infimum
use "std/prelude.ifm";

layout App { count: word inv 0..=1000, }

forma CounterScreen(vw: i64, vh: i64)
  req vw >= 640 && vw <= 4096 && vh >= 480 && vh <= 2160
  -[Mem]-> i64
{
  Col(x: 0, y: 0, w: vw, h: vh, pad: 24, gap: 16, bg: pack_rgba(14, 17, 25, 255)) {
    Text("Verified Forma UI", w: 320, h: 28, size: 22, style: 1, color: pack_rgba(248, 250, 255, 255))
    Row(h: 40, gap: 12) {
      Button(w: 140, h: 38, radius: 8, bg: pack_rgba(37, 99, 235, 255), hover_bg: pack_rgba(59, 130, 246, 255), align: center, on_click: 1) {
        Text("Increment", w: 110, h: 18, size: 13, style: 1, color: pack_rgba(255, 255, 255, 255), align: center)
      }
      Button(w: 110, h: 38, radius: 8, bg: pack_rgba(30, 41, 59, 255), hover_bg: pack_rgba(51, 65, 85, 255), align: center, on_click: 2) {
        Text("Reset", w: 80, h: 18, size: 13, style: 1, color: pack_rgba(255, 255, 255, 255), align: center)
      }
    }
  }
}
```

---

## Live Interactive Demonstrations

All demonstrations below are written in Infimum Lang (`.ifm`), formally verified with Z3, and compiled directly to signed `.ifw` WebAssembly capsules running live in your browser at **[infimum-lang.org](https://infimum-lang.org)**:

### Business & Security Interactive Capsules

| Application | Capsule Size | Verified Capabilities & Live Proof | Try Live |
| :--- | :---: | :--- | :---: |
| **FinTech Invoice & Tax Engine** | **~24 KB** | Exact `dec64` billing & VAT calculator, Banker's Rounding, IEEE-754 `f64` drift comparison, Z3 non-negativity & cap proofs | [Launch](https://infimum-lang.org/player/?app=fintech-invoice) |
| **AI Agent Security Firewall** | **~24 KB** | Interactive `Flux` + `Secret<T>` + Ed25519 policy simulator, IMDS/RFC1918 SSRF shield, budget cap & live JSONL Audit Trail | [Launch](https://infimum-lang.org/player/?app=agent-firewall) |
| **Escrow & Split-Payment Verifier** | **~23 KB** | Multi-party marketplace payout splitter with Z3-proven **zero-cent-loss conservation law** (`seller + platform + partner + tax == gross`) | [Launch](https://infimum-lang.org/player/?app=escrow-split) |
| **Infimum Code IDE** | **~168 KB** | Full AI coding studio with built-in Z3.wasm verifier, Wasm compiler, Unicode/RTL/Emoji renderer, and file diff viewer | [Launch](https://infimum-lang.org/code/) |

### Bonus: Native GPU Engine Showcase (2D & 3D)

| Application | Capsule Size | Highlights | Try Live |
| :--- | :---: | :--- | :---: |
| **Slipgate** | ~55 KB | 3D Arena FPS (PBR materials, procedural textures, dynamic lighting & synth SFX) | [Play](https://infimum-lang.org/player/?app=slipgate) |
| **Ceres Drift** | ~51 KB | 3D Procedural Space Flight (orbital physics, asteroid fields, HUD) | [Play](https://infimum-lang.org/player/?app=ceres-drift) |
| **Lion Herd** | ~44 KB | 3D Savanna Ecology Simulation (flocking AI, dynamic shadows) | [Play](https://infimum-lang.org/player/?app=lion-herd) |
| **Gomoku (Renju)** | ~32 KB | 2D Strategy Board Game (Alpha-Beta tactical AI, clean wooden UI) | [Play](https://infimum-lang.org/player/?app=gomoku) |
| **Color Lines** | ~19 KB | 2D Logic Puzzle (BFS pathfinding, combo animations, high scores) | [Play](https://infimum-lang.org/player/?app=color-lines) |

---

## Benchmarks & Production Metrics (`infimum-rt` B2B Capsules)

| Benchmark Capsule | `.ifw` Size | Cold Boot + Verify | Warm Execution | Peak Sandbox RAM | Proof Guarantee |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `fintech_pricing.ifw` | **7.81 KB** | **0.80 ms** | **0.07 ms** | **< 1 MB** | Z3 exact `dec64` pricing, discount ≤ 50% |
| `policy_validator.ifw` | **6.82 KB** | **0.54 ms** | **0.05 ms** | **< 1 MB** | Z3 RBAC & zero-privilege escalation |
| `secret_api_rule.ifw` | **7.02 KB** | **0.65 ms** | **0.05 ms** | **< 1 MB** | `Secret<T>` non-interference + Ed25519 Passport |

*(Measured on Linux x86_64 via `infimum-rt` `wasmi` headless runner with full Ed25519 passport verification and deterministic fuel metering.)*

---

## Quick Start

### Prebuilt Binaries & Desktop IDE

```bash
# Linux (static musl) & macOS (arm64) — installs infimum, infimum-rt-exec, infimum-rt-serve, and C ABI
curl -fsSL https://infimum-lang.org/install.sh | sh

# Windows (PowerShell)
irm https://infimum-lang.org/install.ps1 | iex

# Distroless B2B HTTP/JSONL sidecar container
docker pull ghcr.io/aminadav-ai/infimum-rt:latest
```

Download the native **Infimum Code Desktop IDE** (`.deb`, `.tar.gz`, `.zip`) and `SHA256SUMS.txt` from **[infimum-lang.org/download](https://infimum-lang.org/download/)** or [GitHub Releases](https://github.com/aminadav-ai/infimum/releases).

### Build from Source

### Prerequisites
- **Rust** (stable toolchain, 1.80+)
- **Z3 SMT Solver** (`sudo apt install z3` on Ubuntu/Debian, `brew install z3` on macOS, or `winget install Microsoft.Z3` on Windows)

### 1. Build the Compiler, Headless Runtime & GPU Player
```bash
git clone https://github.com/aminadav-ai/infimum.git
cd infimum

# Build the compiler CLI and headless B2B runtime
cargo build --release -p infimum-lang -p infimum-rt

# Optional: build the native desktop GPU player (Wasmtime Cranelift JIT) and IDE daemon
cargo build --release -p infimum-web -p infimum-agentd
```

### 2. Verify, Test, and Compile an Infimum Capsule
```bash
# Formally verify with Z3 and run built-in unit tests
./target/release/infimum verify crates/infimum-lang/examples/b2b/fintech_pricing.ifm
./target/release/infimum test   crates/infimum-lang/examples/b2b/fintech_pricing.ifm

# Compile directly to a signed WebAssembly capsule (.ifw)
./target/release/infimum compile-wasm crates/infimum-lang/examples/b2b/fintech_pricing.ifm -o fintech_pricing.ifw

# Run headlessly in infimum-rt (strictly sandboxed, fuel-metered)
./target/release/infimum-rt-exec fintech_pricing.ifw --fn compute_total --args "1999,3,10,17"

# Or launch an interactive GPU showcase capsule in native infimum-web
./target/release/infimum-web crates/infimum-lang/examples/showcase/fintech-invoice/fintech_invoice.ifw
```

### 3. Run the Full Verification Suite
```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 -m unittest discover -s sdk/python/tests -v
node --test sdk/node/test/sdk.test.mjs
```

---

## Monorepo Architecture

```text
infimum/
├── crates/
│   ├── infimum-lang/         # Compiler CLI, Z3 verifier, Forma UI, stdlib, B2B & GPU examples
│   │   ├── std/              # Standard library (dec64, utf8, slices, gfx, text, forma, input, mesh3d)
│   │   ├── examples/b2b/     # Headless FinTech, RBAC policy & Secret<T> capsules
│   │   ├── examples/showcase/# Interactive B2B capsules (Invoice, Firewall, Escrow) + 5 GPU games
│   │   └── docs/             # Canonical INFIMUM_LANG_GUIDE.md
│   ├── infimum-rt/           # Zero-GPU enterprise sandbox (infimum-rt-exec, infimum-rt-serve, C-FFI)
│   └── infimum-web/          # Native (Wasmtime JIT + wgpu) & Browser (WebGL2/Wasm) capsule player
├── sdk/
│   ├── python/               # Zero-dependency Python SDK + unit tests
│   └── node/                 # Zero-dependency Node.js ESM SDK + unit tests
├── apps/
│   └── infimum-code/         # Self-hosted AI IDE capsule (.ifw) + local agent daemon (infimum-agentd)
└── scripts/                  # Atomic artifact sync, verification & release helpers
```

---

## Documentation & Resources

- **[Canonical Language Guide](crates/infimum-lang/docs/INFIMUM_LANG_GUIDE.md)** — Complete syntax, `Telos` contracts, `dec64`, `Secret<T>`, `Flux`, `Forma` 2.1, and ABI reference.
- **[Interactive Playground](https://infimum-lang.org/playground/)** — Write, Z3-verify, and compile `.ifm` code directly in your browser.
- **[Online Infimum Code IDE](https://infimum-lang.org/code/)** — Build and run verified `.ifw` apps with an integrated AI agent.
- **[Enterprise Docs & Licensing](https://infimum-lang.org/docs/)** — Sidecar deployment, Python/Node.js SDKs, Docker, and commercial SLA options.

---

## Licensing

- **Core Platform & Runtime (Open Source):** Licensed under the **GNU AGPL-3.0** (see [`LICENSE`](LICENSE)).
- **Compiler Output & Stdlib Exception:** Your code and compiled `.ifw` / `.wasm` capsules are **100% yours**. The standard library (`std/`), runtime UI widgets, and compiler-generated glue code are licensed under **Apache-2.0** with explicit license exceptions guaranteeing that your proprietary applications are never tainted by AGPL copyleft.
- **Commercial Licensing:** Closed-source enterprise distributions, private SaaS embedding, and OEM agreements are available via **Infimum Commercial License**. Inquiries: [**infimum-lang.org/licensing/**](https://infimum-lang.org/licensing/) or **`licensing@infimum-lang.org`**.

Copyright © 2026 **Yehuda Aminadav** (`aminadav@infimum-lang.org`).
