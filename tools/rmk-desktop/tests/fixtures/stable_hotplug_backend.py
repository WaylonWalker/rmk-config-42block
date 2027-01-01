#!/usr/bin/env python3
"""CI-only synthetic discovery/owner and exact selected USB. Never opens devices."""
import json,os,pathlib,sys,time
root=pathlib.Path(os.environ["TMK_STABLE_HOTPLUG_FIXTURE"])
mode=os.environ["TMK_STABLE_HOTPLUG_MODE"]
program=pathlib.Path(sys.argv[0]).name
args=sys.argv[1:]
state=json.loads((root/"state.json").read_text())
product="HotplugPad"
serial="rynk:hotplug"
old={"configured":True,"profile_id":"default","alias":"Shortblock fixture","device":"ShortblockFixture","owner_identity":"rynk:old","service_available":True,"active":True,"enabled":True,"socket":str(pathlib.Path(os.environ["XDG_RUNTIME_DIR"])/"tmk-rmk/status.sock"),"error":None}
call={"program":program,"args":args,"pid":os.getpid(),"present":state["present"],"time_ns":time.monotonic_ns()}
with (root/"calls.jsonl").open("a") as f:f.write(json.dumps(call)+"\n")
def emit(d):print(json.dumps(d),flush=True)
if program=="tmk-rmk-owner":
    if args==["list"]:
        emit({"profiles":[] if mode=="setup" else [old],"service_available":True,"default_profile":None if mode=="setup" else "default","pinned_profile":None,"error":None})
    elif args==["status"] and mode=="setup":
        emit({"configured":False,"profile_id":"default","service_available":True,"active":False,"enabled":False,"error":None})
    elif args==["status","--profile","default"] and mode!="setup":emit(old)
    else:sys.exit("Fixture refused mutation/unknown owner call")
    sys.exit(0)
assert program=="rmk-status"
if args==["--list"] or (len(args)==3 and args[:2]==["--list","--transport"] and args[2] in ("usb","ble")):
    rows=[{"name":product,"transport":"usb","usb_serial":serial}] if state["present"] else []
    if len(args)==3:rows=[r for r in rows if r["transport"]==args[2]]
    emit({"devices":rows,"errors":[]});sys.exit(0)
if args[:2]==["--socket",old["socket"]] and len(args)==3:
    status={"connected":True,"device":"ShortblockFixture","transport":"ble","owner_identity":"rynk:old","session_generation":1,"layer":0,"layer_name":"Base","wpm":11}
elif args[:6]==["--transport","usb","--device",product,"--exact-device","--selected-usb-serial"] and len(args)==8 and args[6]==serial and args[7] in ("--layout","--watch"):
    if mode=="mismatch":
        assert args[7]=="--layout";emit({"connected":False,"device":product,"error":"HotplugPad: protocol version mismatch: firmware speaks v0.4, this tool speaks v0.3."});sys.exit(0)
    status={"connected":True,"device":product,"transport":"usb","direct_serial":serial,"layer":0,"layer_name":"Base","wpm":22}
else:sys.exit("Fixture refused unselected device or mutation")
if args[-1]=="--watch":
    emit(status)
    if args[0]=="--socket":
        (root/"old-viewer.pid").write_text(str(os.getpid()))
        while True:time.sleep(5)
    else:
        (root/"new-viewer.pid").write_text(str(os.getpid()));sys.stdin.buffer.read()
elif args[-1]=="--layout":
    layout=json.loads(pathlib.Path(os.environ["TMK_STABLE_LAYOUT_FIXTURE"]).read_text())
    keys=layout["variants"][0]["keys"];rows=max(k["row"] for k in keys)+1;cols=max(k["col"] for k in keys)+1
    actions=["No"]*(rows*cols);labels=["No"]*(rows*cols)
    for k in keys:
        i=k["row"]*cols+k["col"];actions[i]={"Single":{"Key":{"Hid":"A"}}};labels[i]="Single(Key(Hid(A)))"
    emit(dict(status,layout=layout,keymap={"rows":rows,"cols":cols,"layers":1,"actions":actions,"labels":labels,"layer_names":["Base"]}))
else:sys.exit("Fixture refused unexpected operation")
