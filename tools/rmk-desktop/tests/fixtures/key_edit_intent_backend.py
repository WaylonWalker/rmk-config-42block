#!/usr/bin/env python3
"""CI-only direct key navigation across a temporary guarded USB session. No hardware, service or write."""
import json
import os
from pathlib import Path
import socket
import sys
import time

root = Path(os.environ["XDG_RUNTIME_DIR"]) / "tmk-rmk"
root.mkdir(mode=0o700, parents=True, exist_ok=True)
log = Path(os.environ["TMK_READER_FIXTURE_LOG"])
product = "tmk-sam"
serial = "rynk:sam-fixture"
lease = root / ("enrolled-" + serial.encode().hex() + ".sock")
args = sys.argv[1:]
program = Path(sys.argv[0]).name
def event(s):
    with log.open("a") as f:
        f.write(s + "\n")
def emit(v):
    print(json.dumps(v), flush=True)
def bind(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.bind(str(path)); os.chmod(path, 0o600)
    return s
def status(shared=False, path=None):
    base = dict(connected=True, device=product, transport="usb", layer=0, layer_name="Base", wpm=0)
    if shared:
        session=dict(socket=str(path),product=product,serial=serial,vendor_id=0x4c4b,product_id=0x4643,instance="12"*16,generation=1)
        base.update(owner_identity=serial, session_generation=1, guarded_single_hid_enabled=True,edit_session=session)
    else: base["direct_serial"] = serial
    return base
def layout(shared=False,path=None):
    action="B" if shared and os.environ.get("TMK_EDIT_INTENT_MISMATCH")=="yes" else "A"
    data=dict(status(shared,path), lock=dict(locked=True, unlocking=False),
        layout=dict(default_variant=0, variants=[dict(name="Default", keys=[dict(row=0,col=0,rect=dict(x=0,y=0,w=1,h=1))])]),
        keymap=dict(rows=1, cols=1, layers=1, actions=[{"Single":{"Key":{"Hid":action}}}],labels=[action],layer_names=["Base"]))
    if shared:data["capture_id"]=2
    return data
def behaviors():
    return dict(schema="tmk.behaviors.v1", connected=True,
        identity=dict(product=product,serial=serial,transport="usb",generation=1,instance=None),
        combos=dict(state="available",slots=1,rows=[dict(slot=0,configured=True,triggers=["A","B"],output="C",layer=None)]),
        macros=dict(state="available",slots=1,rows=[dict(slot=0,configured=True,encoded_bytes=8,operations=3,text_steps=1)]),
        morse=dict(state="unsupported",slots=0,rows=[],reason="No allocated slots"),
        sticky=dict(state="unavailable",slots=1,rows=[],reason="Fixture unqualified"),
        forks=dict(state="unsupported",slots=0,rows=[],reason="No allocated slots"),
        timings=dict(combo_timeout_ms=50,tap_interval_ms=200,tap_capslock_interval_ms=20,morse_prior_idle_time_ms=130,
            morse_default=dict(mode=None,hold_timeout_ms=None,gap_timeout_ms=None,quick_tap_timeout_ms=None,flow_tap=None,unilateral_tap=None)),
        macro_space_bytes=128,macro_writable=True)
if program == "tmk-rmk-owner":
    if args == ["list"]: emit(dict(profiles=[], service_available=True, error=None))
    elif args == ["status"]: emit(dict(configured=False,service_available=True,active=False,enabled=False,error=None))
    elif args == ["inspect-serial-lease","--device",product,"--serial",serial]:
        emit(dict(product=product,serial=serial,state="live" if lease.exists() else "absent",reason="CI fixture, no hardware"))
    else: event("unexpected-helper "+repr(args));sys.exit(9)
elif args in (["--list"], ["--list","--transport","usb"]):
    emit(dict(devices=[dict(name=product,transport="usb",usb_serial=serial)],errors=[]))
elif args == ["--list","--transport","ble"]:
    emit(dict(devices=[],errors=[]))
elif args == ["--transport","usb","--device",product,"--exact-device","--selected-usb-serial",serial,"--layout"]:
    if lease.exists(): event("unexpected-double-claim");sys.exit(9)
    emit(layout())
elif args == ["--transport","usb","--device",product,"--exact-device","--selected-usb-serial",serial,"--watch"]:
    claim=bind(lease);event("direct-open");emit(status())
    sys.stdin.read();claim.close();lease.unlink()
    if os.environ.get("TMK_READER_FAIL")=="nonzero": event("direct-uncertain");sys.exit(7)
    event("direct-clean")
elif len(args)==12 and args[:2]==["--serve","--socket"] and args[3:]==["--allow-key-edits","--exact-device","--transport","usb","--device",product,"--bound-edit-serial",serial,"--temporary-bound-edit"]:
    path=Path(args[2])
    if path.parent!=root or lease.exists() or "direct-clean" not in log.read_text().splitlines():
        event("unexpected-double-claim");sys.exit(9)
    if os.environ.get("TMK_EDIT_INTENT_MISMATCH") in ("cancel","cancel-button"):event("edit-launching");time.sleep(16)
    owner=bind(path);claim=bind(lease);event("edit-open")
    sys.stdin.read();owner.close();claim.close();path.unlink();lease.unlink();event("edit-closed")
elif len(args) in (2,3) and args[0]=="--socket":
    path=Path(args[1])
    if path.parent!=root or not path.is_socket() or not lease.is_socket():sys.exit(8)
    if len(args)==2: emit(status(True,path))
    elif args[2]=="--layout": event("guarded-layout");emit(layout(True,path))
    elif args[2]=="--watch":
        emit(status(True,path))
        while path.exists():time.sleep(.05)
    else: event("unexpected-socket-command");sys.exit(9)
else:
    event("unexpected-backend "+repr(args));sys.exit(9)
