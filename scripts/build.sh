#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/validate.py

variant=${1:-experimental}
# Rynk 0.4 migration beta: only SAM is admitted until other configs and physical storage reset are reviewed.
if [[ "$variant" != tmk-sam ]]; then echo "Rynk 0.4 beta build HOLD: only tmk-sam admitted" >&2; exit 2; fi
case "$variant" in
  experimental)
    firmware=42block-rmk
    target_dir=target
    config="$PWD/keyboard.toml"
    ;;
  shortblock|portajohn|ironhorse)
    firmware="$variant-rmk"
    # Separate build outputs prevent a previous device identity from being
    # reused through Cargo's proc-macro/dependency cache.
    target_dir="target/$variant"
    config="$PWD/target/variants/$variant/keyboard.toml"
    python3 scripts/variant.py "$variant" "$config"
    ;;
  wyatt-macro15)
    firmware="$variant-rmk"
    target_dir="target/$variant"
    config="$PWD/variants/$variant.toml"
    python3 scripts/validate_macro15.py "$config"
    ;;
  tmk-sam)
    firmware="$variant-rmk"
    target_dir="target/$variant"
    config="$PWD/variants/$variant.toml"
    python3 scripts/validate_tmk_sam.py "$config"
    ;;
  *) echo "Unknown firmware variant: $variant" >&2; exit 2 ;;
esac

KEYBOARD_TOML_PATH="$config" cargo build --locked --release --target thumbv7em-none-eabihf --target-dir "$target_dir"
host=$(rustc -vV | sed -n 's/^host: //p')
objcopy="$(rustc --print sysroot)/lib/rustlib/${host}/bin/llvm-objcopy"
mkdir -p dist
"$objcopy" -O binary "$target_dir/thumbv7em-none-eabihf/release/rmk-config-42block" "dist/$firmware.bin"
if [[ "$variant" != experimental ]]; then
  # Check the compiled application actually contains the selected USB/BLE
  # identity instead of silently returning the default from a stale build.
  python3 - "$variant" "dist/$firmware.bin" <<'PY'
import sys
from pathlib import Path
name, filename = sys.argv[1:]
data = Path(filename).read_bytes()
assert name.encode() in data, f"Missing {name!r} in compiled binary"
assert b"42block-RMK" not in data, "Experimental identity leaked into named build"
PY
fi
if [[ "$variant" == tmk-sam ]]; then
  python3 scripts/verify_tmk_sam_compiled_layout.py "dist/$firmware.bin"
fi
python3 scripts/uf2.py "dist/$firmware.bin" "dist/$firmware.uf2"
sha256sum "dist/$firmware.uf2" > dist/SHA256SUMS
