#!/usr/bin/env python3
"""Fake private Unix owner for desktop CI. No hardware, device files or Rynk calls."""
import json
import os
from pathlib import Path
import socket
import sys
import threading

if len(sys.argv) != 3:
    raise SystemExit("fixture socket path and log path required")
path, log_path = Path(sys.argv[1]), Path(sys.argv[2])
if path.parent.name != "tmk-rmk" or not path.is_absolute():
    raise SystemExit("fixture must use private runtime")
path.parent.mkdir(mode=0o700, exist_ok=True)
os.chmod(path.parent, 0o700)
session = dict(socket=str(path), product="CI-BOUND-FIXTURE", serial="rynk:ci-fixture",
               vendor_id=0x4c4b, product_id=0x4643, instance="12"*16,generation=1)
status = dict(connected=True, device=session["product"], transport="usb",
              owner_identity=session["serial"], session_generation=1,
              edit_session=session, guarded_single_hid_enabled=True, layer=0, layer_name="Base",wpm=0)
pos = dict(layer=0,row=0,col=0)
def hid(name):
    return {"Single":{"Key":{"Hid":name}}}
lock = threading.Lock()
capture = 0
pending = None
old = "A"
def note(event):
    with log_path.open("a") as f:
        f.write(event+"\n")
def envelope(req, result):
    return dict(session=session,capture_id=req["capture_id"],request_id=req["request_id"],result=result)
def send(f, value):
    f.write(json.dumps(value).encode()+b"\n");f.flush()
def reject(message):
    return dict(ok=False,error=message,write_attempted=False)
def handle(conn):
    global capture,pending,old
    with conn, conn.makefile("rwb") as f:
        line = f.readline(4097)
        if not line.endswith(b"\n") or len(line)>4096:
            return
        command = line.decode().strip()
        if command == "watch":
            send(f,status)
            f.read(1)
            return
        if command == "status":
            send(f,status);return
        if command == "behaviors":
            note("behaviors")
            def available(rows):
                return dict(state="available", slots=len(rows), rows=rows)
            profile = dict(mode="Normal",hold_timeout_ms=180,gap_timeout_ms=160,quick_tap_timeout_ms=None,flow_tap=False,unilateral_tap=None)
            send(f,dict(schema="tmk.behaviors.v1",connected=True,
                identity=dict(product=session["product"],serial=session["serial"],transport="usb",generation=1,instance=session["instance"]),
                combos=available([dict(slot=0,configured=True,triggers=["A","B"],output="C",layer=None)]),
                macros=available([dict(slot=0,configured=True,encoded_bytes=10,operations=4,text_steps=2)]),
                morse=available([dict(slot=0,configured=True,patterns=[dict(gesture="Tap · Hold",action="D")],profile=profile)]),
                sticky=available([dict(slot=255,release_key="AfterRelease",release_on_layer_change=False,wait_timeout_ms=1000,hold_timeout_ms=500,ignore=[])]),
                forks=available([dict(slot=0,configured=True,trigger="A",positive="Z",negative="A",match_any=dict(modifiers=1,leds=0,mouse=0),match_none=dict(modifiers=0,leds=0,mouse=0),kept_modifiers=0,bindable=False,layers=4294967295)]),
                timings=dict(combo_timeout_ms=50,tap_interval_ms=200,tap_capslock_interval_ms=20,morse_prior_idle_time_ms=130,morse_default=profile),
                macro_space_bytes=256,macro_writable=True))
            return
        if command == "layout":
            with lock:
                capture+=1;pending=None
                actions=[hid(old),hid("W"),hid("P")]
                keys=[dict(row=0,col=i,rect=dict(x=i,y=0,w=1,h=1)) for i in range(3)]
                value=dict(status,capture_id=capture,lock=dict(locked=True,unlocking=False),
                   layout=dict(default_variant=0,variants=[dict(name="Default",keys=keys)]),
                   keymap=dict(rows=1,cols=3,layers=1,actions=actions,labels=[old,"W","P"],layer_names=["Base"]))
                note("layout:"+old)
            send(f,value);return
        try: wire=json.loads(command);req=wire["request"]["data"];op=wire["request"]["op"]
        except Exception:
            send(f,reject("fixture invalid command"));return
        with lock:
            if wire.get("version")!=1 or req.get("session")!=session or req.get("capture_id")!=capture or req.get("position")!=pos or req.get("expected_old")!=hid(old):
                send(f,reject("fixture mismatch"));return
            if op=="preview":
                if req.get("candidate_name") not in ("B","AutoComboReview:B") or old!="A" or pending is not None:
                    send(f,reject("fixture candidate mismatch"));return
                pending=(req["request_id"],capture)
                note("preview")
                send(f,envelope(req,dict(ok=True,stage="preview",position=pos,old_action=hid("A"),new_action=hid("B"),
                      token="abc-1",expires_in_seconds=60,challenge=[[0,1],[0,2]],write_attempted=False,
                      instruction=("Review affected live combos. Their definitions will remain unchanged. This changes one key only. Synthetic combo A + W → C. reachable → unreachable."
                                   if os.environ.get("TMK_FIXTURE_COMBO_REVIEW")=="1" and req.get("candidate_name")=="AutoComboReview:B"
                                   else "Confirm this token, then hold all reported physical challenge coordinates simultaneously. No change has been made."))))
            elif op=="apply":
                if pending!=(req.get("preview_request_id"),capture) or req.get("token")!="abc-1" or req.get("expected_new")!=hid("B") or req["request_id"]<=pending[0]:
                    send(f,reject("fixture apply mismatch"));return
                pending=None;old="B";note("apply")
                send(f,envelope(req,dict(ok=True,stage="apply",position=pos,old_action=hid("A"),new_action=hid("B"),
                      write_attempted=True,readback_action=hid("B"),persistence="acknowledged_and_read_back",lock_verified=True,error=None)))
            else:
                send(f,reject("fixture unknown operation"))
with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as listener:
    listener.bind(str(path));os.chmod(path,0o600);listener.listen(12)
    while True:
        c,_=listener.accept()
        threading.Thread(target=handle,args=(c,),daemon=True).start()
