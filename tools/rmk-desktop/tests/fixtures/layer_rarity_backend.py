#!/usr/bin/env python3
"""Synthetic shared viewer only. No real device or owner actions."""
import json, os, sys
args=sys.argv[1:]
with open(os.environ["DIAG_OS_CALLS"],"a") as f:f.write(json.dumps(args)+"\n")
assert len(args)==3 and args[0]=="--socket" and args[2] in ("--watch","--layout")
status=dict(connected=True,device="diagnostic-fixture",transport="usb",owner_identity="rynk:diag",session_generation=1,layer=0,layer_name="Base",guarded_single_hid_enabled=False,wpm=12)
if args[-1]=="--layout":
    labels=["W","A","S","D","Q","Q"]
    keys=[dict(row=i//3,col=i%3,rect=dict(x=i%3,y=i//3,w=1,h=1)) for i in range(6)]
    status.update(layout=dict(default_variant=0,variants=[dict(name="Fixture",keys=keys)]),keymap=dict(rows=2,cols=3,layers=3,labels=labels*3,actions=[{"Single":{"Key":{"Hid":x}}} for x in labels*3],layer_names=["Base","NeverSampled","Auxiliary"]))
print(json.dumps(status),flush=True)
if args[-1]=="--watch":
    import time
    while True:time.sleep(2)
