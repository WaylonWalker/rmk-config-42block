#!/usr/bin/env python3
"""Native onboarding fixture with synthetic helper; no real socket/service."""
import json
import sys
from pathlib import Path

root = Path(sys.argv[0]).parent
log = root / "recovery-events.txt"
def emit(event, value):
    with log.open("a") as f:
        f.write(event+"\n")
    print(json.dumps(value), flush=True)
args = sys.argv[1:]
state = dict(configured=False,profile_id="default",active=False,enabled=False,service_available=True,error=None)
if args == ["list"]:
    emit("list",dict(profiles=[],service_available=True,default_profile=None,pinned_profile=None,error=None))
elif args == ["status"]:
    emit("status",dict(state,error="Selected owner socket already exists; enrollment was not saved. Inspect it before starting the service."))
elif args == ["inspect-stale"]:
    emit("inspect",dict(state,socket_recovery=dict(state="stale",reason="Inactive stale socket verified. Move it aside to continue.",token="1:2:3")))
elif args == ["recover-stale","--expected-inode","1:2:3"]:
    emit("archive",dict(state,socket_recovery=dict(state="archived",reason="Moved the reviewed stale socket aside. Scan and enroll again.",archive="/fixture/status.sock.stale-123")))
elif args == ["--list"] or (len(args)==3 and args[:2]==["--list","--transport"] and args[2] in ("usb","ble")):
    emit("scan",dict(devices=[],errors=[]))
else:
    emit("unexpected:"+repr(args),{})
    sys.exit(1)
