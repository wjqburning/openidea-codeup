#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=plugin
case "${1-}" in
  "") set -- ;;
  --preview)
    out=target/preview/plugin
    mkdir -p "$out"
    cp -R plugin/locales plugin/web "$out/"
    # Drop connected-only settings and the Git branch menu along with their permissions.
    awk '/^\[capabilities\]/{print; print "required = [\"storage\"]"; skip=1}
         /^\[\[contributes.commands\]\]/{skip=0} !skip' plugin/plugin.toml |
      sed 's/wjqburning.codeup"/wjqburning.codeup-preview"/; s/name = "Codeup"/name = "Codeup Preview"/' > "$out/plugin.toml"
    set -- --features preview ;;
  *) echo "usage: scripts/build.sh [--preview]" >&2; exit 2;;
esac
# Rust embeds dependency source paths in panic locations even in stripped Wasm.
# Encode flags separately so Cargo home paths containing spaces stay intact.
separator=$(printf '\037')
flags=${CARGO_ENCODED_RUSTFLAGS-$(printf '%s' "${RUSTFLAGS-}" | tr -s ' ' '\037')}
remap="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$separator}$remap" \
  cargo build --locked --release --target wasm32-wasip2 "$@"
mkdir -p "$out/dist"
test -s plugin/NOTICE
cp LICENSE "$out/LICENSE"
if [ "$out" != plugin ]; then cp plugin/NOTICE "$out/NOTICE"; fi
cp target/wasm32-wasip2/release/openidea_codeup.wasm "$out/dist/plugin.wasm"
if command -v openidea-plugin >/dev/null; then openidea-plugin check "$out"; fi
