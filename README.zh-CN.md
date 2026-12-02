# Infimum

**[English](README.md) | 简体中文**

**面向 AI 智能体安全、金融科技与零信任业务规则的形式化验证 WebAssembly 胶囊平台**

[![Infimum CI](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml/badge.svg)](https://github.com/aminadav-ai/infimum/actions/workflows/ci.yml)
[![License: AGPL-3.0 / Commercial](https://img.shields.io/badge/License-AGPL--3.0%20%7C%20Commercial-blue.svg)](LICENSE)
[![Compiler Output: Apache-2.0](https://img.shields.io/badge/Output%20License-Apache--2.0-green.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows%20%7C%20WebGL2%20(Wasm)-brightgreen.svg)](https://infimum-lang.org)
[![Website](https://img.shields.io/badge/live%20demos-infimum--lang.org-indigo.svg)](https://infimum-lang.org)
[![Z3](https://img.shields.io/badge/verification-Z3%20SMT%20Solver-purple.svg)](#核心架构)

**Infimum** 是一个基于 Rust 构建的开源编程语言、内置 Z3 形式化验证的编译器、零信任 WebAssembly 运行时，以及原生/浏览器双端 AI IDE（**Infimum Code**）。

当大语言模型（LLM）生成核心业务逻辑或 AI 智能体规则时，单纯靠「再用 LLM 审一次代码」仍然是概率性的，而直接用 `eval()` 或宿主机权限运行 AI 生成的代码存在极高安全风险。Infimum 将每个模块编译为 **6.8–168 KB 的加密签名 WebAssembly 胶囊（`.ifw`）**：在运行任何一行指令之前，**Z3 SMT 求解器**会在编译期数学证明算术溢出、数组越界、除零、资金守恒、密钥不泄漏（`Secret<T>`）及权限策略。

---

## 核心特性

- **编译期 Z3 自动形式化验证**：自动检查除零、越界、溢出与显式业务契约（`req` / `ens`）。若存在可破坏规则的边界情况，Z3 会直接给出具体反例输入。
- **428 行精简 AI 语言规范**：完整的 [`INFIMUM_LANG_GUIDE.md`](crates/infimum-lang/docs/INFIMUM_LANG_GUIDE.md) 可直接放进单次 LLM 上下文，模型无需对抗庞大生态即可稳定生成通过验证的代码。
- **超轻量签名 Wasm 胶囊（`.ifw`）**：零 GC、确定性 Fuel 计费，内嵌加密 `SecurityPassport` 权限护照（默认禁止文件与网络访问，除非显式声明）。
- **Infimum Code AI IDE（支持中文界面，桌面端 + 浏览器零安装）**：原生内置 **DeepSeek、智谱 (Z.ai)、Gemini、OpenAI、OpenRouter、Groq、Mistral** 7 大模型提供方，支持实时 Z3 验证、`.ifw` 即时预览与护照检查。
- **服务端无头运行时 + Python / Node.js SDK**：`infimum-rt` 无 GPU/GUI 依赖，支持进程内 C-FFI 调用与 HTTP Sidecar 部署。

---

## 核心架构

| 层级 | 目录 / Crate | 功能说明 |
| :--- | :--- | :--- |
| **语言与 Z3 编译器** | `crates/infimum-lang/` (`infimum`) | Z3 SMT 形式化验证（`req`/`ens`、`dec64` 定点精确小数、`Secret<T>` 污点隔离、`Forma` 声明式 UI 布局证明）、直接 Wasm 代码生成与 Ed25519 护照签名。 |
| **企业级无头运行时** | `crates/infimum-rt/` (`infimum-rt-exec`, `infimum-rt-serve`) | 零 GPU `wasmi` 沙箱，支持 Fuel 步数限制、纯 Rust TLS 与 DNS/TCP IP-Pinning SSRF 防护、JSONL 审计日志、HTTP Sidecar 与 C-FFI。 |
| **官方 SDK** | `sdk/python/`, `sdk/node/` | 零依赖 Python 与 Node.js 客户端，支持进程内 `NativeRuntime` 与 `SidecarClient`。 |
| **原生与浏览器 GPU 播放器** | `crates/infimum-web/` (`infimum-web`) | 桌面端基于 Wasmtime Cranelift JIT + `wgpu`，浏览器端基于 WebGL2/Wasm，支持动态 Unicode、中文与彩色 Emoji 渲染。 |
| **Infimum Code AI IDE** | `apps/infimum-code/` | 自身编译为约 **168 KB `.ifw`** 胶囊的 AI 编程工作台，支持中/英界面，在线版位于 [`infimum-lang.org/code/`](https://infimum-lang.org/code/)。 |

---

## 在线体验（零安装，浏览器直接运行）

以下所有示例均使用 Infimum Lang (`.ifm`) 编写、通过 Z3 验证并编译为 `.ifw` 胶囊，可在 **[infimum-lang.org](https://infimum-lang.org)** 直接运行：

| 应用 | 胶囊体积 | 亮点说明 | 在线运行 |
| :--- | :---: | :--- | :---: |
| **Z3 Playground** | 浏览器 Z3.wasm | 在线编写 `.ifm` 代码、运行 Z3 数学证明，支持一键破坏规则查看反例 | [打开](https://infimum-lang.org/playground/) |
| **Infimum Code Online IDE** | ~168 KB | 完整浏览器端 AI IDE，支持 DeepSeek / 智谱 / Gemini / OpenAI 等 7 家模型 | [打开](https://infimum-lang.org/code/) |
| **Escrow 分账守恒验证器** | ~23 KB | 多方分账计算，Z3 数学证明「零分钱误差」守恒定律 | [运行](https://infimum-lang.org/player/?app=escrow-split) |
| **AI Agent 安全防火墙** | ~24 KB | `Flux` 权限 + `Secret<T>` + 预算上限与 SSRF 防护模拟器 | [运行](https://infimum-lang.org/player/?app=agent-firewall) |
| **FinTech 发票与税务引擎** | ~24 KB | `dec64` 精确货币运算与银行家舍入，对比 IEEE-754 浮点误差 | [运行](https://infimum-lang.org/player/?app=fintech-invoice) |
| **3D / 2D GPU 示例集** | 19–55 KB | `SlipGate` (3D FPS)、`Ceres Drift` (3D 太空)、`Lion Herd`、`Gomoku`、`Color Lines` | [体验](https://infimum-lang.org/#showcase) |

---

## 快速开始

### 预编译二进制与桌面端 IDE

```bash
# Linux (静态 musl) & macOS (arm64)
curl -fsSL https://infimum-lang.org/install.sh | sh

# Windows (PowerShell)
irm https://infimum-lang.org/install.ps1 | iex

# Docker 无头 B2B Sidecar 镜像
docker pull ghcr.io/aminadav-ai/infimum-rt:latest
```

桌面版 **Infimum Code IDE**（`.deb` / `.tar.gz` / `.zip`）可在 **[infimum-lang.org/download](https://infimum-lang.org/download/)** 或 [GitHub Releases](https://github.com/aminadav-ai/infimum/releases) 下载。

### 从源码构建

需要 **Rust 1.80+** 和 **Z3**（`sudo apt install z3` / `brew install z3` / `winget install Microsoft.Z3`）：

```bash
git clone https://github.com/aminadav-ai/infimum.git
cd infimum

# 构建编译器与无头运行时
cargo build --release -p infimum-lang -p infimum-rt

# 使用 Z3 验证并编译为签名 Wasm 胶囊 (.ifw)
./target/release/infimum verify crates/infimum-lang/examples/b2b/fintech_pricing.ifm
./target/release/infimum compile-wasm crates/infimum-lang/examples/b2b/fintech_pricing.ifm -o fintech_pricing.ifw

# 在沙箱中执行
./target/release/infimum-rt-exec fintech_pricing.ifw --fn compute_total --args "1999,3,10,17"
```

---

## 开源协议

- **核心平台与运行时**：采用 **GNU AGPL-3.0**（见 [`LICENSE`](LICENSE)）。
- **编译器输出与标准库例外**：你使用 Infimum 编写的业务代码以及编译产出的 `.ifw` / `.wasm` 胶囊 **100% 归你所有**；标准库 (`std/`) 与编译器胶水代码采用 **Apache-2.0** 协议，不受 AGPL 传染。
- **商业授权**：如需闭源企业分发或私有化嵌入，详见 [**infimum-lang.org/licensing/**](https://infimum-lang.org/licensing/) 或联系 `licensing@infimum-lang.org`。

Copyright © 2026 **Yehuda Aminadav** (`aminadav@infimum-lang.org`).
