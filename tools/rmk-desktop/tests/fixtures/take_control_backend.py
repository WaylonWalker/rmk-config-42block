#!/usr/bin/env python3
"""Only a synthetic owner/helper protocol fixture. Never opens hardware."""
import json,os,sys,time
from pathlib import Path
root=Path(sys.argv[0]).parent; args=sys.argv[1:]; log=root/"events"
runtime=Path(os.environ["XDG_RUNTIME_DIR"])/"tmk-rmk"
runtime.mkdir(mode=0o700,exist_ok=True)
profile="board-aaaaaaaaaaaa"; product="tmk-sam"; serial="rynk:sam-fixture"
managed=str(runtime/(profile+".sock"))
token="1:2:3:4:5"
def event(x):
    with log.open("a") as f:f.write(x+"\n")
def emit(x):print(json.dumps(x),flush=True)
def owner():
    return dict(configured=True,profile_id=profile,device=product,owner_identity=serial,service_available=True,active=True,enabled=True,socket=managed)
def session(p):
    return dict(socket=p,product=product,serial=serial,vendor_id=0x4c4b,product_id=0x4643,instance="12"*16,generation=1)
def status(p):
    base=dict(connected=True,device=product,transport="usb",owner_identity=serial,session_generation=4,wpm=0,layer=0)
    if p!=managed:base.update(session_generation=1,guarded_single_hid_enabled=True,edit_session=session(p))
    return base
def layout(p):
    out=status(p)
    out.update(layout=dict(default_variant=0,variants=[dict(name="Default",keys=[dict(row=0,col=i,rect=dict(x=i,y=0,w=1,h=1)) for i in range(3)])]),keymap=dict(rows=1,cols=3,layers=1,actions=[{"Single":{"Key":{"Hid":k}}} for k in ["A","W","P"]],labels=["A","W","P"],layer_names=["Base"]),lock=dict(locked=True,unlocking=False))
    if p!=managed:out["capture_id"]=1
    return out
base=["--profile",profile,"--expected-device",product,"--expected-serial",serial,"--expected-socket",managed,"--expected-generation","4"]
if Path(sys.argv[0]).name=="tmk-rmk-owner":
    if args==["list"]:emit(dict(profiles=[owner()],service_available=True,pinned_profile=profile))
    elif args==["status","--profile",profile]:event("status:managed");emit(owner())
    elif args==["inspect-take-control",*base]:
        event("inspect:exact");emit(dict(schema=1,state="ready",profile_id=profile,product=product,serial=serial,socket=managed,generation=4,reason="fixture",owner_token=token))
    elif args[:13]==["take-control",*base,"--expected-owner-token",token] and len(args)==15 and args[13]=="--edit-socket":
        p=args[14];assert Path(p).parent==runtime and Path(p).name.startswith("gui-edit-") and not Path(p).exists()
        event("take:exact");Path(p).touch()
        emit(dict(schema=1,state="acquired",profile_id=profile,product=product,serial=serial,edit_socket=p,child_pid=os.getpid(),session=session(p)))
        sys.stdin.read();Path(p).unlink(missing_ok=True);event("closed:exact")
    else:event("unexpected-helper:"+repr(args));sys.exit(9)
elif args==["--list"]:emit(dict(devices=[dict(name=product,transport="usb",usb_serial=serial)],errors=[]))
elif len(args) in (2,3) and args[0]=="--socket":
    p=args[1];assert p==managed or Path(p).exists()
    side="managed" if p==managed else "edit"
    op=args[2] if len(args)==3 else "--status";event(side+":"+op)
    if op=="--layout":emit(layout(p))
    elif op=="--watch":emit(status(p));time.sleep(60)
    elif op=="--status":emit(status(p))
    else:raise SystemExit(9)
else:event("unexpected-backend:"+repr(args));sys.exit(9)
