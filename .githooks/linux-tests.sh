#!/bin/bash
# pre-push: run the tests that reach what only Linux compiles — a Bind's own
# walk, and a Mount reached through wasi:filesystem — in a Linux container,
# as CI runs on ubuntu, since a macOS gate never builds that walk.
# `rake hooks:install` registers it.
set -euo pipefail

root="$(git rev-parse --show-toplevel)"

# Nothing to run in where docker is absent or stopped.
docker info >/dev/null 2>&1 || {
  echo "[linux-tests] docker unavailable — skipping the Linux-only tests" >&2
  exit 0
}

log="${TMPDIR:-/tmp}"
log="${log%/}/kobako-linux-tests.log"

# Named volumes keep the target, the registry, and the toolchain between
# pushes, so a later run compiles only what changed and downloads none of
# the components and targets rust-toolchain.toml adds to the slim image.
# A push waits on this with its connection open, which the remote closes
# once it idles too long.
toolchain=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' "$root/rust-toolchain.toml")
echo "[linux-tests] running the Linux-only tests in rust:${toolchain}-slim" >&2
if ! docker run --rm -v "$root":/src:ro -v kobako-linux-target:/target \
  -v kobako-linux-cargo:/usr/local/cargo/registry \
  -v kobako-linux-rustup:/usr/local/rustup -e CARGO_TARGET_DIR=/target \
  -w /src/crates "rust:${toolchain}-slim" \
  cargo test -p kobako-runtime -p kobako-wasmtime --lib \
  -- filesystem::bind preview2::mount_view >"$log" 2>&1; then
  grep -E 'FAILED|panicked|left:|right:|error' "$log" | head -n 40 >&2
  echo "[linux-tests] failed; full output: $log" >&2
  exit 1
fi
