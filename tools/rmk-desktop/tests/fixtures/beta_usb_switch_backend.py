#!/usr/bin/env python3
"""Synthetic exact Rynk 0.4 managed BLE viewer + independent USB switch."""
import json, os, pathlib, sys, time
root=pathlib.Path(os.environ["TMK_BETA_USB_SWITCH"])
mode=os.environ["TMK_BETA_USB_MODE"]
program=pathlib.Path(sys.argv[0]).name; args=sys.argv[1:]
state=json.loads((root/"state.json").read_text())
product="tmk-sam";serial="rynk:sam-fixture"
old={"configured":True,"profile_id":"default","alias":"Shortblock managed","device":"shortblock","owner_identity":"rynk:old","enrolled_ble_id":json.dumps("managed-peer"),"service_available":True,"active":True,"enabled":True,"socket":str(pathlib.Path(os.environ["XDG_RUNTIME_DIR"])/"tmk-rmk/status.sock"),"error":None}
def emit(d):print(json.dumps(d),flush=True)
def note():
    with (root/"calls.jsonl").open("a") as f:f.write(json.dumps({"program":program,"args":args,"pid":os.getpid(),"present":state["present"],"time_ns":time.monotonic_ns()})+"\n")
def alive(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False
note()
if program=="tmk-rmk-owner":
    if args==["list"]:emit({"profiles":[old],"service_available":True,"default_profile":"default","pinned_profile":None,"error":None})
    elif args==["status","--profile","default"]:emit({k:v for k,v in old.items() if k!="enrolled_ble_id"})
    elif args==["inspect-serial-lease","--device",product,"--serial",serial] and mode in ("stale","live"):
        resolved=(root/"archive-receipt").exists()
        emit({"product":product,"serial":serial,"state":"absent" if resolved else mode,"reason":"Exact synthetic receipt",
              "token":"1:2:3" if mode=="stale" and not resolved else None,"archive":None})
    elif args==["archive-serial-lease","--device",product,"--serial",serial,"--expected-inode","1:2:3"] and mode=="stale":
        assert not (root/"archive-receipt").exists(),"Unexpected repeated archive"
        (root/"archive-receipt").write_text("archived")
        emit({"product":product,"serial":serial,"state":"archived","reason":"Exact synthetic archive","token":None,"archive":str(root/"archived.sock")})
    else:sys.exit("Unexpected owner operation (no control allowed)")
    sys.exit(0)
assert program=="rmk-status"
if args==["--list"] or (len(args)==3 and args[:2]==["--list","--transport"] and args[2] in ("usb","ble")):
    rows=[{"name":"shortblock_2","transport":"ble","ble_id":json.dumps("managed-peer"),"paired":True},
          {"name":"shortblock_9","transport":"ble","ble_id":json.dumps("different-peer"),"paired":True}]
    if state["present"]:rows.append({"name":product,"transport":"usb","usb_serial":serial})
    if len(args)==3:rows=[r for r in rows if r["transport"]==args[2]]
    emit({"devices":rows,"errors":[]});sys.exit(0)
if args[:2]==["--socket",old["socket"]] and len(args)==3 and args[-1] in ("--layout","--watch"):
    status={"connected":True,"device":"shortblock","transport":"ble","owner_identity":"rynk:old","session_generation":1,"guarded_single_hid_enabled":False,"edit_session":None,"layer":0,"layer_name":"Base","wpm":11}
elif args==["--transport","usb","--device",product,"--exact-device","--selected-usb-serial",serial,"--layout"] or args==["--transport","usb","--device",product,"--exact-device","--selected-usb-serial",serial,"--watch"]:
    assert (root/"old-viewer.pid").is_file() and not alive(int((root/"old-viewer.pid").read_text())), "Previous viewer not reaped before new exact USB"
    if mode in ("stale","live") and not (root/"archive-receipt").exists():
        assert args[-1]=="--layout"
        emit({"connected":False,"error":"This keyboard is already in use or its owner lease needs attention. Disconnect its owner or refresh boards."});sys.exit(0)
    if mode=="mismatch":
        assert args[-1]=="--layout";emit({"connected":True,"device":product,"transport":"usb","direct_serial":"rynk:wrong","layer":0});sys.exit(0)
    status={"connected":True,"device":product,"transport":"usb","direct_serial":serial,"layer":0,"layer_name":"Base","wpm":22}
else:sys.exit("Unexpected backend operation (no write/claim)")
if args[-1]=="--watch":
    emit(status)
    if args[0]=="--socket":
        (root/"old-viewer.pid").write_text(str(os.getpid()))
        while True:time.sleep(5)
    else:
        (root/"new-viewer.pid").write_text(str(os.getpid()));sys.stdin.buffer.read()
elif args[-1]=="--layout":
    emit(dict(status,layout={"default_variant":0,"variants":[{"name":"Fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},keymap={"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"KeyCode":"A"}}],"layer_names":["Base"]}))
else:sys.exit("Unexpected backend action")
