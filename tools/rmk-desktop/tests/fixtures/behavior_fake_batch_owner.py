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
batch_mode=os.environ.get("TMK_BATCH_FIXTURE","")
names=["W","A","S","D","Q","Escape"] if batch_mode else ["A","B","C","D","E"]
def hid(n):return {"Single":{"Key":{"Hid":n}}}
def name(a):return a.get("Single",{}).get("Key",{}).get("Hid","Unsupported") if isinstance(a,dict) else a
def empty():return dict(actions=[],output="No",layer=None)
slots=[empty(),empty()]
if os.environ.get('TMK_PAIRED_FIXTURE')=='1':slots[0]=dict(actions=[hid('A'),hid('B')],output=hid('Enter'),layer=0)
if batch_mode:
    names[-1]="Escape"
    slots=[dict(actions=[hid("W"),hid("A")],output=hid("Enter"),layer=0),dict(actions=[hid("W"),hid("S")],output=hid("Escape"),layer=0)]
    if batch_mode=="new_reachable":slots=[dict(actions=[hid("Up"),hid("Q")],output={"Single":{"User":2}},layer=0),empty()]
sticky_value=dict(release_on=dict(key="AfterRelease",layer_change=False),ignore=dict(builtin={n:False for n in ("alpha","number","symbol","navigation","modifier","media","mouse","left_hand","right_hand")},keys=[]),wait_timeout_ms=200,hold_timeout_ms=0)
extended_mode=os.environ.get("TMK_EXTENDED_FIXTURE","")
if extended_mode=="1":extended_mode="sticky"
morse_value=dict(profile=dict(unilateral_tap=None,enable_flow_tap=False,mode="Normal",hold_timeout_ms=200,gap_timeout_ms=180,quick_tap_timeout_ms=0),actions=[[2,hid("A")["Single"]]])
morses=lambda:dict(state="available",slots=1,rows=[dict(slot=0,configured=True,patterns=[dict(gesture="Tap",action="A")],profile={("flow_tap" if k=="enable_flow_tap" else k):v for k,v in morse_value["profile"].items()})],reason=None)
mods=("left_ctrl","left_shift","left_alt","left_gui","right_ctrl","right_shift","right_alt","right_gui")
leds=("num_lock","caps_lock","scroll_lock","compose","kana")
mouse=tuple("button"+str(n) for n in range(1,9))
def bits(names,enabled=()):return {n:n in enabled for n in names}
def state(enabled=()):return dict(modifiers=bits(mods,enabled),leds=bits(leds),mouse=bits(mouse))
fork_value=dict(trigger=hid("A"),positive_output=hid("C"),negative_output="Transparent",match_any=state(("left_shift",)),match_none=state(),kept_modifiers=bits(mods),bindable=False,layers=4294967295)
forks=lambda:dict(state="available",slots=1,rows=[dict(slot=0,configured=True,trigger="A",positive=name(fork_value["positive_output"]),negative="Transparent",match_any=fork_value["match_any"],match_none=fork_value["match_none"],kept_modifiers=fork_value["kept_modifiers"],bindable=False,layers=4294967295)],reason=None)
def ext_value(kind):return {"sticky":sticky_value,"morse":morse_value,"fork":fork_value}[kind]
def ext_index(kind):return 255 if kind=="sticky" else 0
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
                macros=section("No slots"),morse=(morses() if extended_mode=="morse" else section("No slots")),sticky=(dict(state="available",slots=1,rows=[dict(slot=255,release_key=sticky_value["release_on"]["key"],release_on_layer_change=sticky_value["release_on"]["layer_change"],wait_timeout_ms=sticky_value["wait_timeout_ms"],hold_timeout_ms=sticky_value["hold_timeout_ms"],ignore=sticky_value["ignore"])],reason=None) if extended_mode=="sticky" else section("No slots")),forks=(forks() if extended_mode=="fork" else section("No slots")),timings=None,macro_space_bytes=0,macro_writable=False)
def effect(d,key_names=None):
    key_names=names if key_names is None else key_names
    tr=[dict(action=a,coordinates=[[0,key_names.index(name(a))]] if name(a) in key_names else []) for a in d["actions"]]
    return dict(triggers=tr,reachable=bool(tr) and all(t["coordinates"] for t in tr),empty=not tr,layer=d["layer"],output=d["output"])
def handle(conn):
    global capture,pending,slots,sticky_value,morse_value,fork_value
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
                kind=req.get("kind")
                if kind not in ("sticky","morse","fork") or kind!=extended_mode or req.get("index")!=ext_index(kind):send(f,envelope(i,reject("fixture wrong slot")));return
                note("inspect:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_inspect",kind=kind,index=ext_index(kind),value=dict(kind=kind,value=ext_value(kind)),
                    num_layers=1,max_morses=int(kind=="morse"),max_sticky_profiles=0,max_forks=int(kind=="fork"),max_patterns_per_key=4,max_key_group_items=4,pool_used=0,pool_size=4,write_attempted=False)));return
            if op=="preview_extended":
                d=req.get("draft",{});kind=d.get("kind")
                if kind not in ("sticky","morse","fork") or kind!=extended_mode or pending is not None or d.get("index")!=ext_index(kind) or d.get("expected")!=ext_value(kind):send(f,envelope(i,reject("fixture wrong typed draft")));return
                old=ext_value(kind)
                if kind=="sticky":
                    draft=d["draft"]
                    new=dict(release_on=draft["release_on"],ignore=dict(builtin=draft["builtin"],keys=draft["custom"]),wait_timeout_ms=draft["wait_timeout_ms"],hold_timeout_ms=draft["hold_timeout_ms"])
                    expected=dict(old,release_on=dict(key="AfterPress",layer_change=False))
                elif kind=="morse":
                    draft=d["draft"]
                    if len(draft["patterns"])!=1 or draft["patterns"][0]["steps"]!=["hold"]:send(f,envelope(i,reject("fixture expected one selected hold")));return
                    new=dict(profile=draft["timing"],actions=[[3,draft["patterns"][0]["action"]]])
                    expected=dict(old,actions=[[3,hid("A")["Single"]]])
                else:
                    new=d["next"];expected=dict(old,positive_output=hid("F"))
                if new!=expected:send(f,envelope(i,reject("fixture only permits exact selected change")));return
                token="abc-"+str(capture);pending=(i["request_id"],capture,token,new)
                binding=dict(session,capture_id=capture,transport="usb")
                slot={kind.capitalize():ext_index(kind)}
                note("preview:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_preview",kind=kind,index=ext_index(kind),receipt=dict(token=token,request_id=str(i["request_id"]),expires_in_seconds=60,challenge=[[0,4]],
                    review=dict(binding=binding,slot=slot,before=dict(kind=kind,value=old),after=dict(kind=kind,value=new),references=[],warnings=[],holds=[],request_payload_bytes=8,pool_before=0,pool_after=0,write_attempted=False,write_authorized=False)))));return
            if op=="apply_extended":
                kind=req.get("kind")
                if kind not in ("sticky","morse","fork") or kind!=extended_mode or pending is None:send(f,envelope(i,reject("fixture no extended preview")));return
                reqid,cap,token,new=pending
                if cap!=capture or req.get("preview_request_id")!=reqid or i["request_id"]<=reqid or req.get("token")!=token or req.get("index")!=ext_index(kind) or req.get("expected_old")!=dict(kind=kind,value=ext_value(kind)) or req.get("expected_new")!=dict(kind=kind,value=new):
                    send(f,envelope(i,reject("fixture mismatched extended confirmation")));return
                pending=None
                if kind=="sticky":sticky_value=new
                elif kind=="morse":morse_value=new
                else:fork_value=new
                note("apply:extended")
                send(f,envelope(i,dict(ok=True,stage="extended_apply",kind=kind,index=ext_index(kind),receipt=dict(ok=True,request_id=str(i["request_id"]),stage="apply",write_attempted=True,write_acknowledged=True,full_readback_verified=True,lock_verified=True,reconnect_required=False,error=None))));return
            if op=="preview_batch" and batch_mode=="collision":
                keys=[dict(row=0,col=0,old=hid("W"),new=hid("A"))]
                if pending is not None or req.get("keys")!=keys:send(f,envelope(i,reject("fixture invalid collision")));return
                note("preview:batch")
                send(f,envelope(i,dict(ok=False,stage="batch_blocked",receipt=dict(request_id=i["request_id"],keys=keys,physical_hold="A shortcut trigger would match multiple physical keys",values_hold="A shortcut trigger would become ambiguous",collisions=[dict(action=hid("A"),before=[[0,1]],after=[[0,0],[0,1]],draft_positions=[[0,0]])],write_attempted=False))));return
            if op=="apply_batch" and batch_mode=="collision":
                note("unexpected:apply");send(f,envelope(i,reject("blocked fixture never authorizes writes")));return
            if op=="preview_batch":
                keys=[dict(row=0,col=col,old=hid(old),new=hid(new)) for col,(old,new) in enumerate(zip(["W","A","S","D"],["Up","Left","Down","Right"]))]
                if batch_mode.startswith("single_"):keys=keys[:1]
                if not batch_mode or pending is not None or req.get("keys")!=keys:send(f,envelope(i,reject("fixture invalid batch")));return
                future=["Up","A","S","D","Q","Escape"] if batch_mode.startswith("single_") else ["Up","Left","Down","Right","Q","Escape"]
                if batch_mode=="new_reachable":
                    next_slots=slots[:]
                else:
                    next_slots=[dict(actions=[hid("Up"),hid(future[1])],output=hid("Enter"),layer=0),dict(actions=[hid("Up"),hid(future[2])],output=hid("Escape"),layer=0)]
                def review(choice,after):
                    rewritten=[j for j,(a,b) in enumerate(zip(slots,after)) if a!=b]
                    selected=[dict(slot=j,before=effect(a),after=effect(b,future),before_definition=a,after_definition=b,matching_original_values_after=effect(a,future)) for j,(a,b) in enumerate(zip(slots,after)) if effect(a)!=effect(b,future)]
                    return dict(choice=choice,keys=keys,selected=selected,rewritten_slots=rewritten,step_count=len(keys)+len(rewritten))
                token="abc-"+str(capture);pending=(i["request_id"],capture,token,keys,next_slots)
                note("preview:batch")
                send(f,envelope(i,dict(ok=True,stage="batch_preview",receipt=dict(token=token,request_id=i["request_id"],expires_in_seconds=60,keys=keys,
                    preserve_physical=None if batch_mode=="new_reachable" else review("preserve_physical",next_slots),preserve_values=review("preserve_values",slots),
                    physical_hold="Shortcut had no physical mapping before this draft" if batch_mode=="new_reachable" else None,values_hold=None,challenge=[[0,5]],write_attempted=False))));return
            if op=="apply_batch":
                if pending is None or not batch_mode:send(f,envelope(i,reject("fixture no batch review")));return
                reqid,cap,token,keys,next_slots=pending
                choice="preserve_values" if batch_mode in ("new_reachable","single_values") else "preserve_physical"
                rewrites=[] if choice=="preserve_values" else [0,1]
                if cap!=capture or req.get("preview_request_id")!=reqid or i["request_id"]<=reqid or req.get("token")!=token or req.get("keys")!=keys or req.get("choice")!=choice or req.get("rewritten_slots")!=rewrites:send(f,envelope(i,reject("fixture stale batch")));return
                pending=None;names[:]=["Up","A","S","D","Q","Escape"] if batch_mode.startswith("single_") else ["Up","Left","Down","Right","Q","Escape"]
                if rewrites:slots[:]=next_slots
                steps=len(keys)+len(rewrites);note("apply:batch:"+choice)
                send(f,envelope(i,dict(ok=True,stage="batch_apply",keys=keys,choice=choice,receipt=dict(status="verified",write_attempted=True,lock_verified=True,reconnect=False,reason=None,
                    attempted_steps=steps,acknowledged_steps=steps,verified_prefix_steps=steps,observed_exact_prefix=steps,planned_steps=steps))));return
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
