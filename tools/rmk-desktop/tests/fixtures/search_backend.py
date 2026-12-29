#!/usr/bin/env python3
"""Explicit test-only backend: source layout geometry, synthetic bindings."""
import json
import os
from pathlib import Path
import sys
import time

if len(sys.argv) != 4 or sys.argv[1] != "--socket" or sys.argv[2] != "/tmp/tmk-search-ci-fixture.sock":
    sys.exit("CI fixture does not open devices or owners")
reference_model = os.environ.get("TMK_CASE_OUTLINE_FIXTURE")
reference_fixture = reference_model in ("portajohn", "sam")
name = {"portajohn": "portajohn", "sam": "tmk-sam"}.get(reference_model, "CI FIXTURE — NOT HARDWARE")
status = {"connected": True, "device": name, "transport": "usb", "layer": 0,
          "layer_name": "CI FIXTURE · NOT HARDWARE" if reference_fixture else "Base", "wpm": 0, "profile": 0}
if sys.argv[3] == "--watch":
    print(json.dumps(status), flush=True)
    while True:
        time.sleep(30)
elif sys.argv[3] == "--layout":
    layout = json.loads(Path(__file__).with_name("sam-linked-layout.json" if reference_model == "sam" else "42-source-layout.json").read_text())
    keys = layout["variants"][0]["keys"]
    rows = max(k["row"] for k in keys) + 1
    cols = max(k["col"] for k in keys) + 1
    names = ["Base", "Symbols", "Numpad", "Gaming", "Vim", "Switch", "Join",
             "Send", "FKeys", "Media", "Gaming2", "FKeys2"]
    if reference_fixture:
        names[0] = "CI FIXTURE · NOT HARDWARE"
    actions = ["No"] * (rows * cols * len(names))
    labels = ["No"] * len(actions)
    alphabet = "QWERTYUIOPASDFGHJKLZXCVBNM"
    for layer in range(len(names)):
        for n, key in enumerate(keys):
            if n == 40 and layer in (0, 2, 8):
                hid = "Enter"
            elif n == 41:
                hid = "Space"
            elif layer == 8:
                hid = f"F{(n % 12) + 1}"
            elif layer == 2:
                hid = f"Kc{n % 10}"
            else:
                hid = alphabet[(n + layer) % len(alphabet)]
            i = (layer * rows + key["row"]) * cols + key["col"]
            actions[i] = {"Single": {"Key": {"Hid": hid}}}
            labels[i] = f"Single(Key(Hid({hid})))"
    print(json.dumps(dict(status, layout=layout,
          keymap=dict(rows=rows, cols=cols, layers=len(names), actions=actions,
                      labels=labels, layer_names=names))), flush=True)
    if reference_fixture and os.environ.get("TMK_PROOF_READY_FILE"):
        Path(os.environ["TMK_PROOF_READY_FILE"]).write_text("synthetic source layout, no hardware\n")
else:
    sys.exit("unsupported fixture command")
