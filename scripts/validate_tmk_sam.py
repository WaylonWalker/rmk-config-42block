#!/usr/bin/env python3
"""Validate source-derived SAM scan, keymap, timing tradeoffs and editor layout."""
import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
S = ROOT / "source"
cfg = tomllib.loads((Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "variants/tmk-sam.toml").read_text())
audit = json.loads((S / "tmk-sam-port-audit.json").read_text())
assert audit["source_commit"] == "dafed3618a57a3a5abe473dc8ebbf50fe4eab2c6"
hashes = {
    "tmk-sam.overlay": "b726c643f8d80f5674d26ce7d715315097af0d5a",
    "tmk-sam.keymap": "f438a101fc6f42598378cc640ce8e569443459c7",
    "tmk-sam.conf": "c78d2f3c3893db1cd796d107bccb6038b045bbc8",
    "tmk-sam.json": "893d1ab4cc57ee9134d7c0552182ce943e406593",
}
assert audit["source_blobs"] == hashes
for name, sha in hashes.items():
    raw = (S / name).read_bytes()
    assert hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest() == sha, name
overlay = (S / "tmk-sam.overlay").read_text()
source = (S / "tmk-sam.keymap").read_text()
source_conf = (S / "tmk-sam.conf").read_text()
info = json.loads((S / "tmk-sam.json").read_text())["layouts"]["LAYOUT"]["layout"]

def gpio(which):
    body = re.search(rf"{which}-gpios\s*=(.*?);", overlay, re.S)[1]
    return [f"P{bank}_{int(pin):02}" for bank, pin in re.findall(r"&gpio(\d)\s+(\d+)", body)], body

matrix = cfg["matrix"]
rows, row_src = gpio("row")
cols, col_src = gpio("col")
# Source row output active-low; col input pulled high. Pinned RMK
# rmk/src/matrix.rs outputs high/reads high; GPIO macro inputs Pull::Down.
# Therefore use column outputs and row inputs to preserve diode conduction
# from column to row, without swapping logical coordinate names.
assert 'diode-direction = "row2col"' in overlay
assert row_src.count("GPIO_ACTIVE_LOW") == 4 and "GPIO_PULL_UP" not in row_src
assert col_src.count("GPIO_ACTIVE_LOW") == col_src.count("GPIO_PULL_UP") == 6
assert matrix["row2col"] is False
assert rows == matrix["row_pins"] and cols == matrix["col_pins"]
assert len(set(rows + cols)) == 10
layout = cfg["layout"]
assert layout["rows"] == len(rows) == 4 and layout["cols"] == len(cols) == 6
expected = [tuple(map(int, p)) for p in re.findall(r"RC\((\d+),(\d+)\)", overlay)]
assert expected == [(r,c) for r in range(3) for c in range(6)] + [(3,c) for c in range(3,6)]
assert [(k["row"], k["col"]) for k in info] == expected
assert len(expected) == 21 and info[-1]["w"] == 1.5
geom = audit["geometry"]["positions"]
assert [(k["row"], k["col"]) for k in geom] == expected
assert audit["geometry"]["pitch_mm"] == 19
assert len(layout["map"].strip().splitlines()) == 4
cells = []
for r, line in enumerate(layout["map"].strip().splitlines()):
    if r < 3:
        for c, cell in enumerate(line.split()):
            assert cell == f"({r},{c},L)"
            k = geom[6*r+c]
            assert k["x_mm"] == -95+19*c and k["y_mm"] == 19-19*r
            assert (k["cx"], k["cy"], k["rotation_deg"]) == (c+.5, r+.5, 0)
            cells.append((r,c))
    else:
        matches = re.findall(r"\[r=11@\(([\d.]+),([\d.]+)\)\]\s+\(3,([345]),L,@(sam_t[123])\)", line)
        assert len(matches) == 3
        for i, (x,y,c,name) in enumerate(matches):
            k = geom[18+i]
            assert int(c) == k["col"] == i+3 and name == f"sam_t{i+1}"
            assert k["rotation_deg"] == 11
            cx = (k["x_mm"]+95)/19+.5
            cy = (19-k["y_mm"])/19+.5
            assert abs(float(x)-cx)<1e-6 and abs(float(y)-cy)<1e-6
            shape = layout["shapes"][name]
            assert abs(shape["x"]+i+.5-cx)<1e-6
            assert abs(shape["y"]+3+.5-cy)<1e-6
            cells.append((3,int(c)))
assert cells == expected
assert len(layout["shapes"]) == 3

aliases = {"ESC":"Escape","LSHFT":"LShift","LCTRL":"LCtrl","N1":"Kc1","N2":"Kc2","SPACE":"Space"}
src_keys = re.findall(r"&kp\s+(\w+)", source.split("    keymap {", 1)[1])
actions = [aliases.get(k,k) for k in src_keys]
assert len(actions) == len(set(actions)) == len(src_keys) == 21
assert cfg["keymap"]["layers"] == 4 and len(cfg["keymap"]["layer"]) == 1
assert cfg["keymap"]["layer"][0]["keys"].split() == actions
assert "CONFIG_BT_MAX_CONN=5" in source_conf and "CONFIG_BT_MAX_PAIRED=5" in source_conf
assert cfg["rmk"]["num_ble_profiles"] == cfg["ble"]["max_connections"] == 5
assert cfg["host"]["unlock_keys"] == [[0,0],[1,4]]
assert actions[0] == "Escape" and actions[10] == "F"
assert cfg["host"]["rynk_enabled"] and cfg["host"]["write_requires_unlock"]
assert not cfg["host"]["vial_enabled"] and not cfg["host"].get("insecure",False)
assert cfg["storage"]["enabled"] and not cfg["storage"]["clear_storage"]
# Preserve existing SAM app/storage boundary, not a proposed second partition.
assert cfg["storage"]["start_addr"] == 0xA0000
assert cfg["storage"]["num_sectors"] == 32
assert cfg["storage"]["start_addr"] + 32 * 4096 == 0xC0000
assert 0xA0000 <= 0xAD000 < 0xF4000
# Firmware may automatically reset storage on upstream schema change.
assert cfg["keyboard"]["name"] == cfg["keyboard"]["product_name"] == "tmk-sam"
assert cfg["keyboard"]["chip"] == "nrf52840" and cfg["keyboard"]["usb_enable"]

output_by_source = {"bootloader":"Bootloader", "bt BT_SEL 1":"User1", "bt BT_SEL 2":"User2", "bt BT_SEL 3":"User3", "bt BT_SEL 4":"User4", "out OUT_BLE":None, "out OUT_USB":"User8", "kp N3":"Kc3"}
source_combos = re.findall(r"(combo_\w+)\s*\{(.*?)\};", source,re.S)
assert len(source_combos) == len(audit["combos"]) == 8
target = []
def optional_ms(body, key):
    field = re.search(rf"{key}\s*=\s*<(\d+)>",body)
    return int(field[1]) if field else None
for (name,body), record in zip(source_combos,audit["combos"]):
    positions = list(map(int,re.search(r"key-positions\s*=\s*<([^>]+)>",body)[1].split()))
    action = re.search(r"bindings\s*=\s*<&([^>]+)>",body)[1]
    output = output_by_source[action]
    assert record == dict(name=name,positions=positions,source_action=action,output=output,source_timeout_ms=optional_ms(body,"timeout-ms"),source_prior_idle_ms=optional_ms(body,"require-prior-idle-ms"))
    if output is not None:
        target.append(dict(actions=[actions[i] for i in positions],output=output,layer=0))
assert len(target) == 7
assert cfg["behavior"]["combo"]["combos"] == target
assert cfg["behavior"]["combo"]["timeout"] == "50ms"
assert cfg["behavior"]["combo"]["prior_idle_time"] == "500ms"
assert cfg["rmk"]["max_combo_keys"] >= max(len(c["actions"]) for c in target)
assert not any("Escape" in c["actions"] and "F" in c["actions"] and len(c["actions"]) == 2 for c in target)
print("PASS: source-pinned SAM 21 positions and bindings, active-low to active-high diode conversion, corrected 19mm/11deg geometry, 7 explicit combo decisions, 5 BLE profiles, secured Rynk")
