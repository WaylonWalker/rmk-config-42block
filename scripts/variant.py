#!/usr/bin/env python3
"""Generate a named unibody build without duplicating any keymap or wiring."""
import argparse, json, re, tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("variant", choices=("shortblock", "portajohn"))
parser.add_argument("output", type=Path)
args = parser.parse_args()
source = (ROOT / "keyboard.toml").read_text()
original = tomllib.loads(source)
# Only the two identity strings change. Every matrix, layout, action, storage,
# transport, and host-lock value is inherited from the shared keyboard.toml.
head, rest = source.split("\n[matrix]", 1)
for key in ("name", "product_name"):
    head, n = re.subn(rf'(?m)^{key} = "[^"]*"$', f"{key} = {json.dumps(args.variant)}", head)
    assert n == 1, key
output = head + "\n[matrix]" + rest
parsed = tomllib.loads(output)
for key in ("name", "product_name"):
    assert parsed["keyboard"][key] == args.variant
    original["keyboard"][key] = args.variant
assert parsed == original, "Named build modified non-identity settings"
args.output.parent.mkdir(parents=True, exist_ok=True)
args.output.write_text(output)
print(f"PASS: {args.variant} identity, shared source matrix/behavior exact")
