#!/usr/bin/env bash
# Atomic artifact synchronization script for Infimum monorepo + optional sibling infimum-site.
# Run after editing std/*.ifm, apps/infimum-code/capsule/src/*.ifm, or host ABI definitions:
#   ./scripts/sync_all_artifacts.sh
#   ./scripts/sync_all_artifacts.sh --skip-wasm   # fast local rebuild without wasm32 compiler bundle
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SITE_DIR="$(cd "$ROOT/.." && pwd)/infimum-site"
SKIP_WASM=0
for arg in "$@"; do
  case "$arg" in
    --skip-wasm) SKIP_WASM=1 ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

echo "=== [1/5] Building release infimum CLI ==="
cargo build --manifest-path "$ROOT/Cargo.toml" --release -p infimum-lang --bin infimum
INFIMUM_BIN="$ROOT/target/release/infimum"

echo "=== [2/5] Regenerating Rust ABI bindings (browser_abi.rs & studio_abi.rs) ==="
"$INFIMUM_BIN" export-abi "$ROOT/crates/infimum-lang/std/host_abi.ifm" --rust -o "$ROOT/crates/infimum-web/src/browser_abi.rs"
"$INFIMUM_BIN" export-abi "$ROOT/apps/infimum-code/capsule/src/abi.ifm" --rust -o "$ROOT/apps/infimum-code/daemon/src/studio_abi.rs"

echo "=== [3/5] Verifying, compiling, and testing infimum_code.ifw ==="
"$INFIMUM_BIN" verify "$ROOT/apps/infimum-code/capsule/src/infimum_code.ifm"
"$INFIMUM_BIN" compile-wasm "$ROOT/apps/infimum-code/capsule/src/infimum_code.ifm" -o "$ROOT/apps/infimum-code/capsule/infimum_code.ifw"
"$INFIMUM_BIN" test "$ROOT/apps/infimum-code/capsule/src/infimum_code.ifm"

if [[ "$SKIP_WASM" -eq 0 && -d "$SITE_DIR/public/code" ]]; then
  echo "=== [4/5] Building compact wasm32 compiler (infimum_lang_bg.wasm) ==="
  cargo build --manifest-path "$ROOT/Cargo.toml" -p infimum-lang --lib \
    --target wasm32-unknown-unknown --release \
    --config 'profile.release.opt-level="z"' \
    --config 'profile.release.lto=true' \
    --config 'profile.release.codegen-units=1'
  wasm-bindgen --target web --no-typescript \
    --out-dir "$SITE_DIR/public/code" \
    "$ROOT/target/wasm32-unknown-unknown/release/infimum_lang.wasm"
else
  echo "=== [4/5] Skipping wasm32 compiler bundle ==="
fi

if [[ -x "$SITE_DIR/scripts/verify_and_deploy.sh" ]]; then
  echo "=== [5/5] Syncing & verifying infimum-site artifacts ==="
  (cd "$SITE_DIR" && ./scripts/verify_and_deploy.sh --sync --check-only)
else
  echo "=== [5/5] Sibling infimum-site not found; skipping site sync ==="
fi

echo "=== ALL ARTIFACTS SYNCHRONIZED ==="
