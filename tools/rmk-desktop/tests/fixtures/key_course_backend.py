#!/usr/bin/env python3
"""CI-only SAM source layout and deliberately synthetic logical bindings."""
import json
from pathlib import Path
import sys
import time
if len(sys.argv)!=4 or sys.argv[1]!="--socket" or sys.argv[2]!="/tmp/tmk-key-course-ci-fixture.sock":
    sys.exit("fixture refuses every other command/device")
name="SAM CI fixture (synthetic)"
status={"connected":True,"device":name,"transport":"usb","layer":0,"layer_name":"Test base","wpm":0,"profile":0}
if sys.argv[3]=="--watch":
    print(json.dumps(status),flush=True)
    while True:time.sleep(30)
elif sys.argv[3]=="--layout":
    layout=json.loads(Path(__file__).with_name("sam-linked-layout.json").read_text())
    keys=layout["variants"][0]["keys"]
    rows=max(k["row"] for k in keys)+1
    cols=max(k["col"] for k in keys)+1
    actions=["No"]*(rows*cols);labels=["No"]*len(actions)
    # Test-only map, not a claim about physical switch count or user firmware.
    hids=["W","A","S","D","Space","Kc1","Kc2","LeftControl","LeftShift","E","R","F","Q","Z","X","C","Tab","Escape","A","Enter"]
    for n,k in enumerate(keys):
        i=k["row"]*cols+k["col"]
        if n<len(hids):
            hid=hids[n];actions[i]={"Single":{"Key":{"Hid":hid}}};labels[i]=hid
        else:actions[i]={"Single":{"LayerOn":1}};labels[i]="MO1"
    print(json.dumps(dict(status,layout=layout,keymap=dict(rows=rows,cols=cols,layers=1,labels=labels,actions=actions,layer_names=["Test base"]))))
else:sys.exit("unsupported fixture command")
