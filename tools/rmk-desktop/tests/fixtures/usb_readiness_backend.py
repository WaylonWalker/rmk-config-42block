#!/usr/bin/env python3
"""Synthetic exact-identity local readiness fixture; no hardware/services."""
import json,sys,os
from pathlib import Path
root=Path(sys.argv[0]).parent
args=sys.argv[1:]
log=root/"events"
def emit(x): print(json.dumps(x),flush=True)
def event(x):
    with log.open("a") as f:f.write(x+"\n")
boards={"tmk-sam":("rynk:sam-fixture","absent"),"shortblock":("rynk:short-fixture","live"),"ironhorse":("rynk:iron-fixture","blocked")}
if Path(sys.argv[0]).name=="tmk-rmk-owner":
    if args==["list"]:emit(dict(profiles=[],service_available=True))
    elif args==["status"]:emit(dict(configured=False,service_available=True,active=False,enabled=False))
    elif len(args)==5 and args[0]=="inspect-serial-lease" and args[1]=="--device" and args[3]=="--serial":
        p=args[2];serial,state=boards[p];assert serial==args[4]
        event("inspect:"+p+":"+state)
        emit(dict(product=p,serial=serial,state=state,reason="synthetic fixture"))
    else: event("unexpected-helper:"+repr(args));sys.exit(9)
elif args==["--list"]:
    emit(dict(devices=[dict(name=p,transport="usb",usb_serial=s) for p,(s,_) in boards.items()],errors=[]))
elif args[:7]==["--transport","usb","--device","tmk-sam","--exact-device","--selected-usb-serial","rynk:sam-fixture"] and args[7:]==["--layout"]:
    event("read:layout:tmk-sam")
    emit(dict(connected=True,device="tmk-sam",transport="usb",direct_serial="rynk:sam-fixture",layout=dict(default_variant=0,variants=[dict(name="Default",keys=[dict(row=0,col=0,rect=dict(x=0,y=0,w=1,h=1))])]),keymap=dict(rows=1,cols=1,layers=1,actions=[{"Single":{"Key":{"Hid":"A"}}}],labels=["A"],layer_names=["Base"])))
elif args[:7]==["--transport","usb","--device","tmk-sam","--exact-device","--selected-usb-serial","rynk:sam-fixture"] and args[7:]==["--watch"]:
    event("read:watch:tmk-sam");emit(dict(connected=True,device="tmk-sam",transport="usb",direct_serial="rynk:sam-fixture"));sys.stdin.read()
else:event("unexpected-backend:"+repr(args));sys.exit(9)
