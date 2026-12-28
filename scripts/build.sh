#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/validate.py
cargo build --locked --release --target thumbv7em-none-eabihf
host=$(rustc -vV | sed -n 's/^host: //p')
objcopy="$(rustc --print sysroot)/lib/rustlib/${host}/bin/llvm-objcopy"
mkdir -p dist
"$objcopy" -O binary target/thumbv7em-none-eabihf/release/rmk-config-42block dist/42block-rmk.bin
python3 scripts/uf2.py dist/42block-rmk.bin dist/42block-rmk.uf2
sha256sum dist/42block-rmk.uf2 > dist/SHA256SUMS
