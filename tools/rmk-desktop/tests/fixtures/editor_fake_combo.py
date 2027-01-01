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
        if command == "layout":
            with lock:
                capture+=1;pending=None
                actions=[hid(old),hid("W"),hid("P"),hid("D")]
                keys=[dict(row=0,col=i,rect=dict(x=i,y=0,w=1,h=1)) for i in range(4)]
                value=dict(status,capture_id=capture,lock=dict(locked=True,unlocking=False),
                   layout=dict(default_variant=0,variants=[dict(name="Default",keys=keys)]),
                   keymap=dict(rows=1,cols=4,layers=1,actions=actions,labels=[old,"W","P","D"],layer_names=["Base"]))
                note("layout:"+old)
            send(f,value);return
        try: wire=json.loads(command);req=wire["request"]["data"];op=wire["request"]["op"]
        except Exception:
            send(f,reject("fixture invalid command"));return
        with lock:
            if wire.get("version")!=1 or req.get("session")!=session or req.get("capture_id")!=capture or req.get("position")!=pos or req.get("expected_old")!=hid(old):
                send(f,reject("fixture mismatch"));return
            if op=="preview":
                if req.get("candidate_name")!="ComboPreserve:F12" or old!="A" or pending is not None:
                    send(f,reject("fixture candidate mismatch"));return
                pending=(req["request_id"],capture)
                note("preview:ComboPreserve:F12")
                send(f,envelope(req,dict(ok=True,stage="preview",position=pos,old_action=hid("A"),new_action=hid("F12"),
                      token="abc-1",expires_in_seconds=60,challenge=[[0,1],[0,2]],write_attempted=False,\
                      instruction="Review affected live combos. Their definitions will remain unchanged. Synthetic slot 0: D + F12. unreachable to reachable.")))
            elif op=="apply":
                if pending!=(req.get("preview_request_id"),capture) or req.get("token")!="abc-1" or req.get("expected_new")!=hid("F12") or req["request_id"]<=pending[0]:
                    send(f,reject("fixture apply mismatch"));return
                pending=None;old="F12";note("apply")
                send(f,envelope(req,dict(ok=True,stage="apply",position=pos,old_action=hid("A"),new_action=hid("F12"),
                      write_attempted=True,readback_action=hid("F12"),persistence="acknowledged_and_read_back",lock_verified=True,error=None)))
            else:
                send(f,reject("fixture unknown operation"))
with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as listener:
    listener.bind(str(path));os.chmod(path,0o600);listener.listen(12)
    while True:
        c,_=listener.accept()
        threading.Thread(target=handle,args=(c,),daemon=True).start()
