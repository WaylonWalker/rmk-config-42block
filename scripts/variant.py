#!/usr/bin/env python3
"""Generate a named unibody build without duplicating any keymap or wiring."""
import argparse, json, re, tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("variant", choices=("shortblock", "portajohn", "ironhorse"))
parser.add_argument("output", type=Path)
args = parser.parse_args()
source = (ROOT / "keyboard.toml").read_text()
original = tomllib.loads(source)
# Named unibody targets inherit the entire base configuration. Ironhorse's
# separately verified transform and physical unlock are applied below.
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
if args.variant == "ironhorse":
    # The real ZMK Ironhorse central uses the same electrical GPIO wiring but
    # reverses each logical row's columns. Its View peripheral is intentionally
    # not part of this standalone build.
    source_dir = ROOT / "source"
    overlay = (source_dir / "ironhorse.overlay").read_text()
    assert '#include "../42block/42block.overlay"' in overlay
    assert "map = <IRONHORSE_VIEW_TRANSFORM_MAP>" in overlay
    config = (source_dir / "ironhorse.conf").read_text()
    assert all(setting in config for setting in ("CONFIG_BT_MAX_CONN=11","CONFIG_BT_MAX_PAIRED=11","CONFIG_ZMK_SPLIT_BLE_CENTRAL_PERIPHERALS=1"))
    # Original 11 includes one split peer; standalone uses the original 10 hosts.
    transform = (source_dir / "ironhorse_view_transform.dtsi").read_text()
    full = [tuple(map(int, p)) for p in re.findall(r"RC\((\d+),(\d+)\)", transform)]
    base_overlay = (source_dir / "42block.overlay").read_text()
    logical = [tuple(map(int, p)) for p in re.findall(r"RC\((\d+),(\d+)\)", base_overlay)]
    assert len(full) == 51 and len(logical) == 42
    raw = full[:42]
    assert raw == [(r, 11-c) for r,c in logical]
    assert full[42:] == [(0,c) for c in range(12,21)]
    assert len(set(raw)) == 42 and all(0<=r<4 and 0<=c<12 for r,c in raw)

    # The 51-key ZMK overrides intentionally preserve their first 42 bindings.
    # Verify that against every actual source layer, not just a comment.
    base_s = (source_dir / "42block.keymap").read_text().split("    keymap {",1)[1]
    iron_s = (source_dir / "ironhorse.keymap").read_text()
    def bindings(s):
        return [x.strip() for x in re.findall(r"&([^&]+)",s)]
    base_layers = [(n,bindings(b)) for n,b in re.findall(
        r'(\w+)\s*\{\s*(?:label\s*=\s*"[^"]+";\s*)?bindings\s*=\s*<([^>]+)>;\s*\}',base_s,re.S)]
    iron_layers = [(n,bindings(b)) for n,b in re.findall(
        r'&\{/keymap/(\w+)\}\s*\{\s*bindings\s*=\s*<([^>]+)>;',iron_s,re.S)]
    assert len(base_layers)==len(iron_layers)==12
    for (bn,b),(inn,ib) in zip(base_layers,iron_layers):
        assert bn==inn and len(b)==42 and len(ib)==51 and ib[:42]==b

    # No dimensioned Ironhorse layout exists in the baseline. A schematic
    # preview only: flat split groups and three thumb keys each; do not claim
    # that the PortaJohn CAD coordinates describe this different product.
    rows=[]
    for row in range(4):
        tokens=["[3]"] if row==3 else []
        for (lr,lc),(rr,rc) in zip(logical,raw):
            if lr!=row: continue
            if lc==6: tokens.append("[6]")
            tokens.append(f"({rr},{rc},{'L' if lc<6 else 'R'})")
        rows.append("  ".join(tokens))
    layout='[layout]\nrows = 4\ncols = 12\nmap = """\n' + "\n".join(rows) + '\n"""\n\n'
    output=output.split("[layout]",1)[0]+layout+"[host]"+output.split("[host]",1)[1]
    # Translate the physical W/P challenge from logical source positions.
    unlock = [raw[logical.index((0,c))] for c in (2,10)]
    assert unlock==[(0,9),(0,1)]
    output,n=re.subn(r'(?m)^unlock_keys = .*$', 'unlock_keys = '+json.dumps(unlock),output)
    assert n==1
    actual=tomllib.loads(output)
    assert actual["host"]["unlock_keys"]==[[0,9],[0,1]]
    assert actual["host"]["write_requires_unlock"] and not actual["host"].get("insecure",False)
    assert actual["rmk"]["num_ble_profiles"]==actual["ble"]["max_connections"]==10
    assert "split" not in actual
    positions=[tuple(map(int, m)) for m in re.findall(r'\((\d+),(\d+),[LR]\)',actual["layout"]["map"])]
    assert positions==raw
    for layer in actual["keymap"]["layer"]:
        assert len(layer["keys"].split())==42
    # Only identity, visual/physical matrix map, and lock coordinates differ.
    parsed["layout"]=actual["layout"]
    parsed["host"]["unlock_keys"]=actual["host"]["unlock_keys"]
    assert parsed==actual
    print("PASS: Ironhorse 42 central keys only; exact reverse transform, 10 host links, W/P secure challenge, schematic view")
args.output.parent.mkdir(parents=True, exist_ok=True)
args.output.write_text(output)
print(f"PASS: {args.variant} identity, shared source keymap and behavior exact")
