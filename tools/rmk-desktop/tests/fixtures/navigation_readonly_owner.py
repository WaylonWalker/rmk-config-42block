#!/usr/bin/env python3
"""Read-only synthetic Workbench owner for navigation qualification. No hardware writes."""
import json, os, socket, sys, threading
from pathlib import Path
path,log=map(Path,sys.argv[1:])
assert path.is_absolute() and path.parent.name=="tmk-rmk"
path.parent.mkdir(mode=0o700,parents=True,exist_ok=True);os.chmod(path.parent,0o700)
status=dict(connected=True,device="CI-NAV-FIXTURE",transport="usb",owner_identity="rynk:nav-fixture",session_generation=1,
            edit_session=None,guarded_single_hid_enabled=False,layer=0,layer_name="Base",wpm=0)
keys=["W","A","S","D","Q","Escape"]
upper=["F1","F2","F3","F4","F5","F6"]
def hid(n):return {"Single":{"Key":{"Hid":n}}}
lock=threading.Lock();capture=0
def note(s):
    with lock,log.open("a") as f:f.write(s+"\n")
def send(f,v):f.write(json.dumps(v).encode()+b"\n");f.flush()
def handle(conn):
    global capture
    with conn,conn.makefile("rwb") as f:
        line=f.readline(4097)
        if not line.endswith(b"\n") or len(line)>4096:return
        cmd=line.decode().strip()
        if cmd=="watch":
            send(f,status);f.read(1);return
        if cmd=="status":send(f,status);return
        if cmd=="layout":
            with lock:
                capture+=1
                cap=capture
            note("layout:"+str(cap))
            send(f,dict(status,capture_id=cap,lock=dict(locked=True,unlocking=False),
                layout=dict(default_variant=0,variants=[dict(name="Default",keys=[dict(row=0,col=i,rect=dict(x=i,y=0,w=1,h=1)) for i in range(len(keys))]),dict(name="Offset",keys=[dict(row=0,col=i,rect=dict(x=i,y=0.35*(i%2),w=1,h=1)) for i in range(len(keys))])]),
                keymap=dict(rows=1,cols=len(keys),layers=2,actions=[hid(n) for n in keys+upper],labels=keys,layer_names=["Base","Function"])))
            return
        # Any unexpected command is an explicit test failure, and never executed.
        note("unexpected-request");send(f,dict(ok=False,error="Read-only fixture"))
with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as server:
    server.bind(str(path));os.chmod(path,0o600);server.listen()
    while True:
        conn,_=server.accept();threading.Thread(target=handle,args=(conn,),daemon=True).start()
