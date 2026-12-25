#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=plugin
case "${1-}" in
  "") set -- ;;
  --local)
    out=target/local/plugin
    mkdir -p "$out"
    cp -R plugin/locales plugin/web plugin/mcp plugin/settings.schema.json "$out/"
    # The Local API 1.26 host predates marketplace screenshot metadata.
    awk '/^\[/{skip=($0=="[[screenshots]]")} !skip' plugin/plugin.toml |
      sed -e 's/^name = "oauth_/name = "local_oauth_/' \
        -e 's/^label = "Yunxiao browser sign-in"/label = "Yunxiao browser sign-in (Local)"/' \
        -e 's/^label = "Yunxiao automatic renewal"/label = "Yunxiao automatic renewal (Local)"/' \
        > "$out/plugin.toml"
    set -- --features local ;;
  --preview)
    out=target/preview/plugin
    mkdir -p "$out"
    cp -R plugin/locales plugin/web "$out/"
    # Keep only the offline commands and views in the preview.
    awk '/^\[capabilities\]/{print; print "required = [\"storage\"]"; skip=1}
         /^id = "open"$/{skip=0; print "[[contributes.commands]]"} !skip' plugin/plugin.toml |
      sed 's/wjqburning.codeup"/wjqburning.codeup-preview"/; s/name = "Codeup"/name = "Codeup Preview"/' > "$out/plugin.toml"
    set -- --features preview ;;
  *) echo "usage: scripts/build.sh [--preview|--local]" >&2; exit 2;;
esac
mkdir -p "$out/screenshots"
sed -n 's|^path = "\(screenshots/[a-z0-9-]*\.png\)"$|\1|p' "$out/plugin.toml" |
  while IFS= read -r image; do
    cp "docs/$image" "$out/$image"
  done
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
