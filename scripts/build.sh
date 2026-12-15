#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
if [ "$#" -ne 0 ]; then
  echo "usage: scripts/build.sh" >&2
  exit 2
fi
# Rust embeds dependency source paths in panic locations even in stripped Wasm.
# Encode flags separately so Cargo home paths containing spaces stay intact.
separator=$(printf '\037')
flags=${CARGO_ENCODED_RUSTFLAGS-$(printf '%s' "${RUSTFLAGS-}" | tr -s ' ' '\037')}
remap="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$separator}$remap" \
  cargo build --locked --release --target wasm32-wasip2
# The packer reads notices from the package root, not the repository root.
test -s plugin/NOTICE
cp LICENSE plugin/LICENSE
mkdir -p plugin/dist
cp target/wasm32-wasip2/release/openidea_codeup.wasm plugin/dist/plugin.wasm
if command -v openidea-plugin >/dev/null; then openidea-plugin check plugin; fi
