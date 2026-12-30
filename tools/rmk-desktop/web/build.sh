#!/usr/bin/env bash
set -euo pipefail

desktop_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
output="$desktop_dir/web-dist"
target_dir="${CARGO_TARGET_DIR:-$desktop_dir/target}"

if [[ $(wasm-bindgen --version) != 'wasm-bindgen 0.2.131' ]]; then
  printf '%s\n' 'Install the pinned CLI with cargo install wasm-bindgen-cli --version 0.2.131 --locked.' >&2
  exit 1
fi

cargo --config 'profile.release.strip=false' build --locked --release \
  --manifest-path "$desktop_dir/Cargo.toml" --target-dir "$target_dir" \
  --target wasm32-unknown-unknown --features web --bin tmk-workbench-web
wasm-bindgen --target web --no-typescript --out-dir "$output" \
  --out-name tmk_workbench_web \
  "$target_dir/wasm32-unknown-unknown/release/tmk-workbench-web.wasm"
cp -- "$desktop_dir/web/index.html" "$output/index.html"
cp -- "$desktop_dir/assets/fonts/LICENSE.md" "$output/TMK-FONT-LICENSE.md"
