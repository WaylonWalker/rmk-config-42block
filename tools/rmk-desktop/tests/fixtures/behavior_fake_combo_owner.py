#!/usr/bin/env python3
"""Synthetic exact private owner for combo UI qualification. No hardware or real keys."""
import json, os, socket, sys, threading
from pathlib import Path
if len(sys.argv)!=3: raise SystemExit("socket and log paths required")
path,log=map(Path,sys.argv[1:])
if not path.is_absolute() or path.parent.name!="tmk-rmk": raise SystemExit("private owner path required")
path.parent.mkdir(mode=0o700,exist_ok=True);os.chmod(path.parent,0o700)
session=dict(socket=str(path),product="CI-COMBO-FIXTURE",serial="rynk:combo-fixture",vendor_id=0x4c4b,product_id=0x4643,instance="12"*16,generation=1)
status=dict(connected=True,device=session["product"],transport="usb",owner_identity=session["serial"],session_generation=1,
            edit_session=session,guarded_single_hid_enabled=True,layer=0,layer_name="Base",wpm=0)
names=["A","B","C","D","E"]
def hid(n):return {"Single":{"Key":{"Hid":n}}}
def name(a):return a.get("Single",{}).get("Key",{}).get("Hid","Unsupported") if isinstance(a,dict) else a
def empty():return dict(actions=[],output="No",layer=None)
slots=[empty(),empty()]
if os.environ.get('TMK_PAIRED_FIXTURE')=='1':slots[0]=dict(actions=[hid('A'),hid('B')],output=hid('Enter'),layer=0)
sticky_value=dict(release_on=dict(key="AfterRelease",layer_change=False),ignore=dict(builtin={n:False for n in ("alpha","number","symbol","navigation","modifier","media","mouse","left_hand","right_hand")},keys=[]),wait_timeout_ms=200,hold_timeout_ms=0)
extended_mode=os.environ.get("TMK_EXTENDED_FIXTURE")=="1"
capture=0;pending=None
lock=threading.Lock()
def note(s):
    with log.open("a") as f:f.write(s+"\n")
def send(f,v):f.write(json.dumps(v).encode()+b"\n");f.flush()
def reject(msg):return dict(ok=False,error=msg,write_attempted=False)
def envelope(i,result):return dict(session=session,capture_id=i["capture_id"],request_id=i["request_id"],result=result)
def section(reason):return dict(state="unsupported",slots=0,rows=[],reason=reason)
def behavior_summary():
    return dict(schema="tmk.behaviors.v1",connected=True,identity=dict(product=session["product"],serial=session["serial"],transport="usb",generation=1,instance=session["instance"]),
                combos=dict(state="available",slots=len(slots),rows=[dict(slot=i,configured=bool(c["actions"]),triggers=[name(a) for a in c["actions"]],output=name(c["output"]),layer=c["layer"]) for i,c in enumerate(slots)],reason=None),
                macros=section("No slots"),morse=section("No slots"),sticky=(dict(state="available",slots=1,rows=[dict(slot=255,release_key=sticky_value["release_on"]["key"],release_on_layer_change=sticky_value["release_on"]["layer_change"],wait_timeout_ms=sticky_value["wait_timeout_ms"],hold_timeout_ms=sticky_value["hold_timeout_ms"],ignore=sticky_value["ignore"])],reason=None) if extended_mode else section("No slots")),forks=section("No slots"),timings=None,macro_space_bytes=0,macro_writable=False)
def effect(d,key_names=None):
    key_names=names if key_names is None else key_names
    tr=[dict(action=a,coordinates=[[0,key_names.index(name(a))]] if name(a) in key_names else []) for a in d["actions"]]
    return dict(triggers=tr,reachable=bool(tr) and all(t["coordinates"] for t in tr),empty=not tr,layer=d["layer"],output=d["output"])
def handle(conn):
    global capture,pending,slots,sticky_value
    with conn,conn.makefile("rwb") as f:
        line=f.readline(4097)
        if not line.endswith(b"\n") or len(line)>4096:return
        command=line.decode().strip()
        if command=="watch":
            send(f,status);f.read(1);return
        if command=="status":send(f,status);return
        if command=="behaviors":
            with lock:send(f,behavior_summary())
            return
        if command=="layout":
            with lock:
                capture+=1;pending=None
                keys=[dict(row=0,col=i,rect=dict(x=i,y=0,w=1,h=1)) for i in range(len(names))]
                value=dict(status,capture_id=capture,lock=dict(locked=True,unlocking=False),
                           layout=dict(default_variant=0,variants=[dict(name="Default",keys=keys)]),
                           keymap=dict(rows=1,cols=len(names),layers=1,actions=[hid(n) for n in names],labels=names,layer_names=["Base"]))
                note("layout:"+str(capture))
            send(f,value);return
        try:
            wire=json.loads(command);op=wire["request"]["op"];req=wire["request"]["data"]
            i=req if op=="inspect_combos" else req["identity"]
        except Exception:send(f,reject("fixture invalid request"));return
        with lock:
            if wire.get("version")!=2 or i.get("session")!=session or i.get("capture_id")!=capture or i.get("request_id",0)<=0:
                send(f,reject("fixture binding mismatch"));return
            if op=="inspect_combos":
                note("inspect")
                send(f,envelope(i,dict(ok=True,stage="combo_inspect",slots=slots,max_combo_keys=2,editable=True,reason=None,write_attempted=False,ble_enabled=False,num_ble_profiles=0)));return
            if op=="inspect_extended":
                if not extended_mode or req.get("kind")!="sticky" or req.get("index")!=255:send(f,envelope(i,reject("fixture wrong slot")));return
                note("inspect:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_inspect",kind="sticky",index=255,value=dict(kind="sticky",value=sticky_value),
                    num_layers=1,max_morses=0,max_sticky_profiles=0,max_forks=0,max_patterns_per_key=4,max_key_group_items=4,pool_used=0,pool_size=4,write_attempted=False)));return
            if op=="preview_extended":
                d=req.get("draft",{})
                old=sticky_value
                if not extended_mode or pending is not None or d.get("kind")!="sticky" or d.get("index")!=255 or d.get("expected")!=old:send(f,envelope(i,reject("fixture wrong typed draft")));return
                draft=d["draft"]
                new=dict(release_on=draft["release_on"],ignore=dict(builtin=draft["builtin"],keys=draft["custom"]),wait_timeout_ms=draft["wait_timeout_ms"],hold_timeout_ms=draft["hold_timeout_ms"])
                expected=dict(old,release_on=dict(key="AfterPress",layer_change=False))
                if new!=expected:send(f,envelope(i,reject("fixture only permits selected release mode")));return
                token="abc-"+str(capture);pending=(i["request_id"],capture,token,new)
                binding=dict(session,capture_id=capture,transport="usb")
                note("preview:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_preview",kind="sticky",index=255,receipt=dict(token=token,request_id=str(i["request_id"]),expires_in_seconds=60,challenge=[[0,4]],
                    review=dict(binding=binding,slot=dict(Sticky=255),before=dict(kind="sticky",value=old),after=dict(kind="sticky",value=new),references=[],warnings=["Synthetic exact reviewed release mode."],holds=[],request_payload_bytes=8,pool_before=0,pool_after=0,write_attempted=False,write_authorized=False)))));return
            if op=="apply_extended":
                if not extended_mode or pending is None:send(f,envelope(i,reject("fixture no extended preview")));return
                reqid,cap,token,new=pending
                if cap!=capture or req.get("preview_request_id")!=reqid or i["request_id"]<=reqid or req.get("token")!=token or req.get("kind")!="sticky" or req.get("index")!=255 or req.get("expected_old")!=dict(kind="sticky",value=sticky_value) or req.get("expected_new")!=dict(kind="sticky",value=new):
                    send(f,envelope(i,reject("fixture mismatched extended confirmation")));return
                pending=None;sticky_value=new;note("apply:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_apply",kind="sticky",index=255,receipt=dict(ok=True,request_id=str(i["request_id"]),stage="apply",write_attempted=True,write_acknowledged=True,full_readback_verified=True,lock_verified=True,reconnect_required=False,error=None))));return
            if op=="preview_key_combo":
                if pending is not None or req.get("row")!=0 or req.get("col")!=0 or req.get("expected_old")!=hid("A") or req.get("candidate_name")!="F":
                    send(f,envelope(i,reject("fixture wrong paired key")));return
                old=slots[0];new=dict(actions=[hid("F"),hid("B")],output=hid("Enter"),layer=0)
                future=["F",*names[1:]]
                def review(choice,after,steps):
                    change=dict(slot=0,before=effect(old),after=effect(after,future),before_definition=old,after_definition=after,matching_original_values_after=effect(old,future))
                    return dict(choice=choice,row=0,col=0,old_key=hid("A"),new_key=hid("F"),selected=[change],key_value_alternative_changes=[0],step_count=steps,instruction="Synthetic paired review.")
                token="abc-"+str(capture);pending=(i["request_id"],capture,token,new)
                note("preview:paired")
                send(f,envelope(i,dict(ok=True,stage="key_combo_preview",receipt=dict(token=token,request_id=i["request_id"],expires_in_seconds=60,row=0,col=0,old_key=hid("A"),new_key=hid("F"),
                    recommended="preserve_physical",preserve_physical=review("preserve_physical",new,2),preserve_values=review("preserve_values",old,1),
                    physical_hold=None,values_hold=None,physical_rewrite_slots=[0],challenge=[[0,4]],write_attempted=False))));return
            if op=="apply_key_combo":
                if pending is None:send(f,envelope(i,reject("fixture no paired preview")));return
                reqid,cap,token,new=pending
                choice=req.get("choice")
                if cap!=capture or req.get("preview_request_id")!=reqid or i["request_id"]<=reqid or req.get("token")!=token or req.get("row")!=0 or req.get("col")!=0 or req.get("expected_old")!=hid("A") or req.get("expected_new")!=hid("F") or choice not in ("preserve_physical","preserve_values") or req.get("rewritten_slots")!=([0] if choice=="preserve_physical" else []):
                    send(f,envelope(i,reject("fixture wrong paired confirmation")));return
                pending=None;names[0]="F";steps=1
                if choice=="preserve_physical":slots[0]=new;steps=2
                note("apply:paired:"+choice)
                send(f,envelope(i,dict(ok=True,stage="key_combo_apply",row=0,col=0,choice=choice,receipt=dict(status="verified",write_attempted=True,lock_verified=True,reconnect=False,reason=None,
                    attempted_steps=steps,acknowledged_steps=steps,verified_prefix_steps=steps,observed_exact_prefix=steps,planned_steps=steps))));return
            if req.get("slot")!=0 or req.get("expected_old")!=slots[0]:
                send(f,envelope(i,reject("fixture slot mismatch")));return
            if op=="preview_combo":
                if pending is not None:send(f,envelope(i,reject("fixture pending")));return
                d=req["draft"]
                new=dict(actions=d["triggers"],output=d["output"],layer=d["layer"])
                old=slots[0]
                if new==old or (new!=empty() and (new["actions"]!=[hid("A"),hid("B")] or new["output"]!=hid("Enter") or new["layer"] not in (None,0))):
                    send(f,envelope(i,reject("fixture invalid candidate")));return
                mode="delete" if new==empty() else ("add" if old==empty() else "edit")
                token="abc-"+str(capture)
                pending=(i["request_id"],capture,old,new,token,mode)
                note("preview:"+mode)
                send(f,envelope(i,dict(ok=True,stage="combo_preview",receipt=dict(token=token,request_id=i["request_id"],expires_in_seconds=60,
                    review=dict(slot=0,before=effect(old),after=effect(new),preserves_other_slots=True,definitions_are_action_based=True,warning="Synthetic review only. Confirm the exact physical trigger keys."),
                    challenge=[[0,4]],write_attempted=False,old_definition=old,new_definition=new))))
            elif op=="apply_combo":
                if pending is None:send(f,envelope(i,reject("fixture no preview")));return
                reqid,cap,old,new,token,mode=pending
                if cap!=capture or req.get("preview_request_id")!=reqid or i["request_id"]<=reqid or req.get("token")!=token or req.get("expected_new")!=new:
                    send(f,envelope(i,reject("fixture mismatched confirmation")));return
                pending=None;slots[0]=new;note("apply:"+mode)
                send(f,envelope(i,dict(ok=True,stage="combo_apply",slot=0,old_definition=old,new_definition=new,
                            receipt=dict(status="verified",write_attempted=True,lock_verified=True,reconnect=False,reason=None))))
            else:send(f,envelope(i,reject("unsupported fixture operation")))
with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as listener:
    listener.bind(str(path));os.chmod(path,0o600);listener.listen(12)
    while True:
        c,_=listener.accept();threading.Thread(target=handle,args=(c,),daemon=True).start()
