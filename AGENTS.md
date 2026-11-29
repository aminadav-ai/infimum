# Infimum Monorepo Agent Rules (`AGENTS.md`)

## 1. Mandatory Post-Push GitHub Actions Check
- After every `git push`, always check GitHub Actions (`gh run list -L 3`, `gh run watch <id>`, `gh run view <id> --log-failed`) and confirm all jobs (`workspace-verify-and-test`, `cross-platform-rt`, `security-audit`, `publish-repo-snapshot`) finish green.
- If a runner fails on transient Ubuntu `apt-get` mirror errors (e.g. 503), ensure workflows use `ubuntu-24.04` with apt retries and re-verify until green.

## 2. Local Verification Before Push
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- Zero-GPU invariant: `cargo tree -p infimum-rt` must never contain `wgpu`, `winit`, `fontdue`, or `arboard`.
- Pure-Rust TLS invariant: `crates/infimum-rt/src/net.rs` must never shell out to `curl`.
- SDK tests:
  - `python3 -m unittest discover -s sdk/python/tests -v`
  - `node --test sdk/node/test/sdk.test.mjs`

## 3. Code Hygiene
- Remove obsolete APIs/CLI flags instead of keeping legacy shims; update all call sites, tests, and benchmarks together.
- Preserve timestamped benchmark logs under `benchmarks/**/logs/`.
