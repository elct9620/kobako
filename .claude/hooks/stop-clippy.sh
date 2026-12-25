#!/bin/bash
# Stop: clippy gate over every workspace — host ext, crates/ host
# crates, wasm sub-workspace, and the standalone kobako-baker — plus
# the wasm32-wasip2 cross check when the target toolchain and the
# mruby build's archive are both present. The wasm sub-workspace's host lane
# links the host archive `rake beni:build` stages, found through
# BENI_VENDOR_DIR.
set -euo pipefail

root="${CLAUDE_PROJECT_DIR:?}"

source "$root/.claude/hooks/stop-gate.sh"
gate_start clippy

clippy() {
  local label="$1"
  shift
  # Under Bundler, so rb-sys builds against the project's Ruby, as `rake` does.
  if ! bundle exec cargo clippy "$@" -q -- -D warnings >>"$GATE_LOG" 2>&1; then
    gate_fail "clippy:$label" <"$GATE_LOG"
  fi
}

clippy host --manifest-path "$root/Cargo.toml" --workspace --all-targets
clippy crates --manifest-path "$root/crates/Cargo.toml" --workspace --all-targets
BENI_VENDOR_DIR="$root/vendor" \
  clippy wasm --manifest-path "$root/wasm/Cargo.toml" --workspace --all-targets
clippy baker --manifest-path "$root/wasm/kobako-baker/Cargo.toml" --all-targets

if rustc --target wasm32-wasip2 --print sysroot >/dev/null 2>&1 \
  && [ -f "$root/vendor/mruby/build/wasip2/lib/libmruby.a" ]; then
  MRUBY_LIB_DIR="$root/vendor/mruby/build/wasip2/lib" \
    WASI_SDK_PATH="$root/vendor/wasi-sdk" \
    clippy wasm32 --target wasm32-wasip2 --manifest-path "$root/wasm/Cargo.toml" --workspace
fi
gate_pass
