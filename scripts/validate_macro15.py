#!/usr/bin/env python3
"""Check every active binding and physical position against the pinned public ZMK source."""
import hashlib
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
S = ROOT / "source"
config_path = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "variants/wyatt-macro15.toml"
cfg = tomllib.loads(config_path.read_text())
source_hashes = {
    "wyatt-macro15.overlay": "bf51de7369083a536da85207d486e31dbc85c84e",
    "wyatt-macro15.keymap": "9f78d869cde93ad1ff57df1faf8d1165d6f5dcb9",
    "wyatt-macro15.conf": "09b7f3cbcabe110b79b9ae5703dd4b3080abeaa1",
}
for filename, expected in source_hashes.items():
    raw = (S / filename).read_bytes()
    blob = b"blob " + str(len(raw)).encode() + b"\0" + raw
    assert hashlib.sha1(blob).hexdigest() == expected, filename
overlay = (S / "wyatt-macro15.overlay").read_text()
source = (S / "wyatt-macro15.keymap").read_text()
source_config = (S / "wyatt-macro15.conf").read_text()
matrix, layout, keymap = (cfg[k] for k in ("matrix", "layout", "keymap"))

def pins(which):
    body = re.search(rf"{which}-gpios\s*=(.*?);", overlay, re.S)[1]
    return [f"P{bank}_{int(pin):02}" for bank, pin in re.findall(r"&gpio(\d)\s+(\d+)", body)]

assert 'diode-direction = "col2row"' in overlay and matrix["row2col"] is False
assert matrix["row_pins"] == pins("row") and matrix["col_pins"] == pins("col")
assert len(set(matrix["row_pins"] + matrix["col_pins"])) == 8
assert layout["rows"] == len(matrix["row_pins"]) == 3
assert layout["cols"] == len(matrix["col_pins"]) == 5
positions = [tuple(map(int, x)) for x in re.findall(r"RC\((\d+),(\d+)\)", overlay)]
rendered = [tuple(map(int, x)) for x in re.findall(r"\((\d+),(\d+)\)", layout["map"])]
assert rendered == positions == [(r, c) for r in range(3) for c in range(5)]
assert len(set(rendered)) == 15
aliases = {
    "ESC": "Escape", "BACKSPACE": "Backspace", "LSHFT": "LShift",
    "LCTRL": "LCtrl", "SPACE": "Space", "ENTER": "Enter",
    "UP_ARROW": "Up", "DOWN_ARROW": "Down", "LEFT_ARROW": "Left",
    "RIGHT": "Right", "GRAVE": "Grave", "LEFT_SHIFT": "LShift",
    "TAB": "Tab", "N5": "Kc5",
}
mouse = {"MOVE_UP": "MouseUp", "MOVE_DOWN": "MouseDown",
         "MOVE_LEFT": "MouseLeft", "MOVE_RIGHT": "MouseRight",
         "LCLK": "MouseBtn1", "RCLK": "MouseBtn2"}

def mapped(binding):
    op, *args = binding.split()
    if op == "trans":
        assert not args
        return "_"
    assert len(args) == 1
    item = args[0]
    if op == "kp":
        if re.fullmatch(r"[A-Z]", item):
            return item
        return aliases[item]
    if op == "tog":
        assert 1 <= int(item) <= 4
        return f"TG({item})"
    if op in ("mmv", "mkp"):
        return mouse[item]
    raise ValueError(binding)

layers = re.findall(r'(\w+)\s*\{\s*(?:label\s*=\s*"[^"]+";\s*)?bindings\s*=\s*<([^>]+)>;\s*\}',
                    source.split("    keymap {", 1)[1], re.S)
assert keymap["layers"] == len(keymap["layer"]) == len(layers) == 5
converted = []
for (name, body), actual in zip(layers, keymap["layer"]):
    expected = [mapped(binding.strip()) for binding in re.findall(r"&([^&]+)", body)]
    assert actual["name"] == name and len(expected) == 15
    assert actual["keys"].split() == expected, name
    converted.append(expected)
assert "CONFIG_BT_MAX_CONN=10" in source_config and "CONFIG_BT_MAX_PAIRED=10" in source_config
assert cfg["rmk"]["num_ble_profiles"] == cfg["ble"]["max_connections"] == 10
assert cfg["host"]["unlock_keys"] == [[0, 0], [1, 4]]
assert converted[0][0] == "Escape" and converted[0][9] == "F"
assert cfg["host"]["rynk_enabled"] and cfg["host"]["write_requires_unlock"]
assert not cfg["host"]["vial_enabled"] and not cfg["host"].get("insecure", False)
assert cfg["storage"]["enabled"] and cfg["storage"]["start_addr"] == 0xA0000
assert not cfg["storage"]["clear_storage"]
assert cfg["keyboard"]["name"] == cfg["keyboard"]["product_name"] == "wyatt-macro15"
assert re.search(r"key-positions\s*=\s*<0 10 4 14>", source)
assert re.search(r"key-positions\s*=\s*<10 11>", source)
combos = cfg["behavior"]["combo"]["combos"]
elements = [(0, (0, 10, 4, 14), "Bootloader"),
            (0, (10, 11), "LT(1,A,TapPreferred)"),
            (1, (10, 11), "LT(1,A,TapPreferred)"),
            (3, (10, 11), "LT(1,A,TapPreferred)")]
assert len(combos) == len(elements)
for combo, (li, indices, output) in zip(combos, elements):
    effective = [v if v != "_" else converted[0][i] for i, v in enumerate(converted[li])]
    actions = [converted[li][i] for i in indices]
    assert "_" not in actions and len(set(actions)) == len(actions)
    assert all(effective.count(a) == 1 for a in actions)
    assert combo == {"actions": actions, "output": output, "layer": li}
# Layer 2's second combo trigger is transparent and depends on the active layer stack.
# Layer 4 has a second Space through transparent base position 14, so omit.
assert converted[2][11] == "_" and converted[4][11] == "Space" and converted[4][14] == "_"
assert converted[0][14] == "Space"
assert "prior_idle_time" not in cfg["behavior"]["combo"]
print("PASS: exact 15 positions, five layers x 15 bindings, 4 limited action combos, 10 BLE slots, secured Rynk")
