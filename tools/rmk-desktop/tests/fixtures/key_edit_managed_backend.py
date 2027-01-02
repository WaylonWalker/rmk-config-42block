#!/usr/bin/env python3
"""Synthetic exact managed owner navigation; no hardware or system services."""
import json,os,pathlib,sys,time,socket
root=pathlib.Path(os.environ["TMK_MANAGED_KEY_FIXTURE"]);mode=os.environ.get("TMK_MANAGED_KEY_MODE","exact")
runtime=pathlib.Path(os.environ["XDG_RUNTIME_DIR"])/"tmk-rmk"; runtime.mkdir(mode=0o700,parents=True,exist_ok=True)
old_socket=str(runtime/"status.sock"); product="tmk-sam";serial="rynk:managed-fixture";profile="default"
old=dict(configured=True,profile_id=profile,alias="Workshop managed",device=product,owner_identity=serial,enrolled_ble_id=json.dumps("fixture-peer"),service_available=True,active=True,enabled=True,socket=old_socket,error=None)
args=sys.argv[1:];program=pathlib.Path(sys.argv[0]).name
def note(s):
    with (root/"events.txt").open("a") as f:f.write(s+"\n")
def emit(v):print(json.dumps(v),flush=True)
with (root/"calls.jsonl").open("a") as f:f.write(json.dumps(dict(program=program,args=args))+"\n")
def alive(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False
def session(path):
    return dict(socket=path,product=product,serial=serial,vendor_id=0x4c4b,product_id=0x4643,instance="34"*16,generation=1)
def status(path):
    guarded=path!=old_socket
    return dict(connected=True,device=product,transport="usb",owner_identity=serial,session_generation=1 if guarded else 4,
        guarded_single_hid_enabled=guarded,edit_session=session(path) if guarded else None,layer=0,layer_name="Base",wpm=0)
def layout(path):
    d=dict(status(path),lock=dict(locked=True,unlocking=False),layout=dict(default_variant=0,variants=[dict(name="Default",keys=[dict(row=0,col=0,rect=dict(x=0,y=0,w=1,h=1))])]),
        keymap=dict(rows=1,cols=1,layers=1,labels=["A"],actions=[{"Single":{"Key":{"Hid":"A"}}}],layer_names=["Base"]))
    if path!=old_socket:d["capture_id"]=2
    return d
def reject(s):
    note("unexpected "+s);sys.exit(9)
choice=["--profile",profile,"--expected-device",product,"--expected-serial",serial,"--expected-socket",old_socket,"--expected-generation","4"]
if program=="tmk-rmk-owner":
    if args==["list"]:emit(dict(profiles=[old],service_available=True,default_profile=profile,pinned_profile=None,error=None))
    elif args==["status","--profile",profile]:emit(old)
    elif args==["inspect-take-control"]+choice:
        note("readiness-inspected")
        emit(dict(schema=1,state="ready",profile_id=profile,product=product,serial="rynk:other" if mode=="mismatch" else serial,socket=old_socket,generation=4,reason="synthetic exact readiness",owner_token="1:2:3:4:5"))
    elif args[:len(choice)+1]==["take-control"]+choice and len(args)==len(choice)+5 and args[-4:-1]==["--expected-owner-token","1:2:3:4:5","--edit-socket"]:
        if mode!="exact":reject("handoff after mismatched readiness")
        path=args[-1]
        if pathlib.Path(path).parent!=runtime or pathlib.Path(path).exists() or not (root/"old-viewer.pid").exists() or alive(int((root/"old-viewer.pid").read_text())):reject("prior viewer not reaped or bad edit path")
        owner=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM);owner.bind(path);os.chmod(path,0o600);note("managed-handoff-open")
        emit(dict(schema=1,state="acquired",profile_id=profile,product=product,serial=serial,edit_socket=path,child_pid=os.getpid(),session=session(path)))
        sys.stdin.read();owner.close();pathlib.Path(path).unlink();note("managed-handoff-closed")
    else:reject("owner operation "+repr(args))
    sys.exit(0)
if program!="rmk-status":reject("backend name")
if args in (["--list"],["--list","--transport","usb"]):emit(dict(devices=[dict(name=product,transport="usb",usb_serial=serial)],errors=[]));sys.exit(0)
if args==["--list","--transport","ble"]:emit(dict(devices=[],errors=[]));sys.exit(0)
if len(args) in (2,3) and args[0]=="--socket":
    path=args[1]
    if path!=old_socket and not pathlib.Path(path).is_socket():reject("unknown exact socket")
    if len(args)==2:emit(status(path))
    elif args[2]=="--layout":
        note("managed-read-layout" if path==old_socket else "guarded-layout");emit(layout(path))
    elif args[2]=="--watch":
        if path==old_socket:
            note("managed-read-open");(root/"old-viewer.pid").write_text(str(os.getpid()))
            emit(status(path))
            while True:time.sleep(.1)
        else:
            note("guarded-view-open");emit(status(path))
            while pathlib.Path(path).exists():time.sleep(.05)
    else:reject("socket command "+repr(args))
else:reject("backend command "+repr(args))
