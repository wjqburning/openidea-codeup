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
    # Isolated sample package, with no network, project or secret capabilities.
    awk '/^\[capabilities\]/{print; print "required = [\"storage\"]"; skip=1}
         /^\[\[contributes.commands\]\]/{skip=0} !skip' plugin/plugin.toml |
      sed 's/wjqburning.codeup"/wjqburning.codeup-preview"/; s/name = "Codeup"/name = "Codeup Preview"/' > "$out/plugin.toml"
    set -- --features preview ;;
  *) echo "usage: scripts/build.sh [--preview]" >&2; exit 2;;
esac
cargo build --locked --release --target wasm32-wasip2 "$@"
mkdir -p "$out/dist"
cp LICENSE "$out/LICENSE"
if [ "$out" != plugin ]; then cp plugin/NOTICE "$out/NOTICE"; fi
cp target/wasm32-wasip2/release/openidea_codeup.wasm "$out/dist/plugin.wasm"
if command -v openidea-plugin >/dev/null; then openidea-plugin check "$out"; fi
