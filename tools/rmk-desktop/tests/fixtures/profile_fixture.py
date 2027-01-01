#!/usr/bin/env python3
"""Explicit CI-only owner/backend fixture. No hardware/socket/service claims."""
import json
import os
from pathlib import Path
import sys
import time

mode = os.environ.get("TMK_PROFILE_FIXTURE_MODE")
if mode not in ("registry", "onboarding", "training"):
    sys.exit("This fixture is only for labeled native CI screenshots")
root = Path(os.environ["XDG_RUNTIME_DIR"]) / "tmk-rmk"
log = Path(os.environ["TMK_PROFILE_FIXTURE_LOG"])
ready = Path(os.environ["TMK_PROOF_READY_FILE"])
program = Path(sys.argv[0]).name
args = sys.argv[1:]
with log.open("a") as f:
    f.write(json.dumps({"program": program, "args": args}) + "\n")
product = "CI FIXTURE — NOT HARDWARE"

def board(pid, alias, serial, active=True):
    sock = "status.sock" if pid == "default" else pid + ".sock"
    return {"configured": True, "profile_id": pid, "alias": alias, "device": product,
            "owner_identity": serial, "service_available": True, "active": active,
            "enabled": active, "socket": str(root / sock), "error": None}

profiles = [
    board("default", "Desk fixture", "rynk:fixture-one"),
    board("board-0123456789ab", "Travel fixture", "rynk:fixture-two"),
    board("board-abcdef012345", "Gaming fixture", "rynk:fixture-three", False),
]
pinned = profiles[1]

def emit(data):
    print(json.dumps(data), flush=True)

if program == "tmk-rmk-owner":
    if args == ["list"]:
        ready = mode in ("registry", "training")
        emit({"profiles": profiles if ready else [], "service_available": True,
              "default_profile": "default" if ready else None,
              "pinned_profile": pinned["profile_id"] if ready else None, "error": None})
    elif mode in ("registry", "training") and args == ["status", "--profile", pinned["profile_id"]]:
        emit(pinned)
    elif mode == "onboarding" and args == ["status"]:
        emit({"configured": False, "profile_id": "default", "alias": None, "device": None,
              "owner_identity": None, "service_available": True, "active": False,
              "enabled": False, "socket": str(root / "status.sock"), "error": None})
    else:
        sys.exit("Unexpected fixture owner action; no enrollment or system service invoked")
elif program == "rmk-status":
    if args == ["--list"] or (len(args)==3 and args[:2]==["--list","--transport"] and args[2] in ("usb","ble")):
        devices = [{"name": product, "transport": "usb", "usb_serial": "rynk:fixture-one"},
                   {"name": product + "_2", "transport": "ble", "ble_id": '"fixture-paired"', "paired": True},
                   {"name": "Unpaired fixture", "transport": "ble", "ble_id": '"fixture-unpaired"', "paired": False}] if mode=="onboarding" else []
        if len(args)==3: devices=[d for d in devices if d["transport"]==args[2]]
        emit({"devices":devices,"errors":[]})
        if mode=="onboarding":ready.touch()
    elif mode in ("registry", "training") and args[:2] == ["--socket", pinned["socket"]] and len(args) == 3:
        status = {"connected": True, "device": product, "transport": "ble",
                  "owner_identity": pinned["owner_identity"], "session_generation": 2,
                  "layer": 1, "layer_name": "Symbols", "wpm": 27, "profile": 2}
        if args[2] == "--watch":
            emit(status)
            while True:
                time.sleep(30)
        elif args[2] == "--layout":
            layout = json.loads(Path(__file__).with_name("42-source-layout.json").read_text())
            keys = layout["variants"][0]["keys"]
            rows = max(k["row"] for k in keys) + 1
            cols = max(k["col"] for k in keys) + 1
            names = ["Base", "Symbols", "Numpad"]
            actions = ["No"] * (rows * cols * len(names))
            labels = ["No"] * len(actions)
            letters = "QWERTYUIOPASDFGHJKLZXCVBNM"
            for layer in range(len(names)):
                for n, key in enumerate(keys):
                    hid = "Enter" if n == 40 and (layer in (0, 2) or mode == "training") else "Space" if n == 41 else letters[(n + layer) % len(letters)]
                    i = (layer * rows + key["row"]) * cols + key["col"]
                    actions[i] = {"Single": {"Key": {"Hid": hid}}}
                    labels[i] = f"Single(Key(Hid({hid})))"
            if mode == "training":
                for layer in range(len(names)):
                    for n in (0, 1):
                        key = keys[n]
                        i = (layer * rows + key["row"]) * cols + key["col"]
                        if layer == 0:
                            actions[i] = {"Single": {"LayerOn": 1}}
                            labels[i] = "Single(LayerOn(1))"
                        else:
                            actions[i] = "Transparent"
                            labels[i] = "Transparent"
            emit(dict(status, layout=layout, keymap=dict(rows=rows, cols=cols, layers=len(names),
                 actions=actions, labels=labels, layer_names=names)))
            ready.touch()
        else:
            sys.exit("Unexpected fixture status action")
    else:
        sys.exit("Fixture refuses direct device claims")
else:
    sys.exit("Unexpected fixture executable name")
