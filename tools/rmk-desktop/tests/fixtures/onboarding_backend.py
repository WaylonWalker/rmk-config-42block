#!/usr/bin/env python3
"""CI-only first-run fixture. No physical devices, service or enrollment writes."""
import json,sys,os,time
from pathlib import Path
root=Path(sys.argv[0]).parent
args=sys.argv[1:]
log=root/"onboarding-events.txt"
def emit(x): print(json.dumps(x),flush=True)
def event(x):
    with log.open("a") as out: out.write(x+"\n")
if Path(sys.argv[0]).name=="tmk-rmk-owner":
    if args==["list"]: emit(dict(profiles=[],service_available=True))
    elif args==["status"]: emit(dict(configured=False,service_available=True,active=False,enabled=False))
    else: event("unexpected-helper:"+repr(args));sys.exit(9)
elif args==["--list"]:
    devices=[dict(name="shortblock_2",transport="ble",paired=True,ble_id="ci-os-id")]
    if (root/"usb-now").exists(): devices.append(dict(name="shortblock",transport="usb",usb_serial="rynk:fixture"))
    event("scan:"+str(len(devices)));emit(dict(devices=devices,errors=[]))
elif args==["--transport","ble","--device","shortblock_2","--exact-device","--paired-ble-id","ci-os-id","--layout"]:
    event("ble-layout")
    emit(dict(connected=True,device="shortblock",transport="ble",direct_serial="rynk:fixture"))
elif args==["--transport","ble","--device","shortblock_2","--exact-device","--paired-ble-id","ci-os-id","--expected-serial","rynk:fixture","--expected-product","shortblock","--watch"]:
    event("ble-watch")
    emit(dict(connected=True,device="shortblock",transport="ble",direct_serial="rynk:fixture"))
    sys.stdin.read()
else:
    event("unexpected-backend:"+repr(args));sys.exit(9)
