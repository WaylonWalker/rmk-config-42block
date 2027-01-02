#!/usr/bin/env python3
"""Sealed native Behavior browser display fixture. No hardware or writes."""
import json, os, pathlib, socket, sys, threading
sock=pathlib.Path(sys.argv[1]); log=pathlib.Path(sys.argv[2]); here=pathlib.Path(__file__).resolve().parent
mode=os.environ.get("TMK_BROWSER_MODE","guarded")
sock.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
if sock.parent.name!="tmk-rmk" or not sock.is_absolute():raise SystemExit("private fixture socket required")
session=dict(socket=str(sock),product="tmk-sam",serial="rynk:visual-fixture",vendor_id=0x4c4b,product_id=0x4643,instance="45"*16,generation=1)
guarded=mode in ("guarded","empty","unknown")
status=dict(connected=True,device=session["product"],transport="usb",owner_identity=session["serial"],session_generation=1,edit_session=session if guarded else None,guarded_single_hid_enabled=guarded,layer=0,layer_name="Base",wpm=0)
layout=json.loads((here/"sam-linked-layout.json").read_text())
def hid(v):return {"Single":{"Key":{"Hid":v}}}
actions=["No"]*24
for col,name in [(0,"Escape"),(1,"A"),(2,"A"),(3,"B"),(4,"F"),(5,"C")]: actions[col]=hid(name)
actions[6]=hid("LShift");actions[7]=hid("LCtrl")
labels=[a.get("Single",{}).get("Key",{}).get("Hid","—") if isinstance(a,dict) else "—" for a in actions]
capture=0; reads=0; lock=threading.Lock()
def note(m):
    with log.open("a") as f:f.write(m+"\n")
def send(f,v):f.write(json.dumps(v).encode()+b"\n");f.flush()
def sec(rows):return dict(state="available",slots=len(rows),rows=rows,reason=None)
def flags(fields,*enabled):return {f:f in enabled for f in fields}
mods=["left_ctrl","left_shift","left_alt","left_gui","right_ctrl","right_shift","right_alt","right_gui"]
leds=["num_lock","caps_lock","scroll_lock","compose","kana"]
mouse=[f"button{i}" for i in range(1,9)]
groups=["alpha","number","symbol","navigation","modifier","media","mouse","left_hand","right_hand"]
def bits(*active):return dict(modifiers=flags(mods,*active),leds=flags(leds),mouse=flags(mouse))
def raw(v):return f"Single(Key(Hid({v})))"
def summary():
    profile=dict(mode="Normal",hold_timeout_ms=180,gap_timeout_ms=160,quick_tap_timeout_ms=None,flow_tap=False,unilateral_tap=None)
    empty_fork=dict(configured=False,trigger="No",positive="No",negative="No",match_any=bits(),match_none=bits(),kept_modifiers=flags(mods),bindable=False,layers=4294967295)
    forks=[dict(slot=0,**empty_fork),dict(slot=1,**empty_fork)]
    if mode!="empty":
        forks[0].update(configured=True,trigger=raw("A"),positive=raw("Z"),negative="Transparent",match_any=bits("left_shift"))
    return dict(schema="tmk.behaviors.v1",connected=True,identity=dict(product=session["product"],serial=session["serial"],transport="usb",generation=1,instance=session["instance"] if guarded else None),
      combos=sec([dict(slot=0,configured=True,triggers=[raw("Escape"),raw("F")],output="Single(KeyboardControl(Bootloader))",layer=0),dict(slot=1,configured=True,triggers=[raw("A"),"Single(User(3))"],output=raw("B"),layer=None),dict(slot=2,configured=True,triggers=[raw("Escape"),raw("LShift"),raw("LCtrl")],output="Single(User(1))",layer=0),dict(slot=3,configured=False,triggers=[],output="No",layer=None)]),
      macros=sec([dict(slot=0,configured=True,encoded_bytes=12,operations=3,text_steps=1),dict(slot=1,configured=False,encoded_bytes=0,operations=0,text_steps=0)]),
      morse=sec([dict(slot=0,configured=True,patterns=[dict(gesture="Tap · Hold",action="Key(Hid(D))"),dict(gesture="Tap",action="KeyboardControl(CapsWordToggle)")],profile=profile),dict(slot=1,configured=False,patterns=[],profile=profile)]),
      sticky=sec([dict(slot=255,release_key="AfterRelease",release_on_layer_change=False,wait_timeout_ms=1000,hold_timeout_ms=0,ignore=dict(builtin=flags(groups,"modifier"),keys=[]))]),
      forks=sec(forks),timings=dict(combo_timeout_ms=50,tap_interval_ms=200,tap_capslock_interval_ms=20,morse_prior_idle_time_ms=130,morse_default=profile),
      macro_space_bytes=256,macro_writable=True,user_action_context=None if mode=="unknown" else dict(mapping="tmk-rmk-0.9.0-user-actions-v1",ble_profiles=5,usb_confirmed=True,split=False,dongle=False))
def handle(conn):
    global capture,reads
    with conn,conn.makefile("rwb") as f:
        line=f.readline(4097)
        if not line.endswith(b"\n") or len(line)>4096:return
        c=line.decode().strip()
        if c=="watch":send(f,status);f.read(1);return
        if c=="status":send(f,status);return
        if c=="layout":
            with lock:capture+=1
            note("layout")
            send(f,dict(status,capture_id=capture,lock=dict(locked=True,unlocking=False),layout=layout,keymap=dict(rows=4,cols=6,layers=1,actions=actions,labels=labels,layer_names=["Base"])))
            return
        if c=="behaviors":
            with lock:reads+=1; n=reads
            note("behaviors")
            if mode=="unavailable" and n==1:send(f,{"error":"Synthetic read unavailable"});return
            if mode=="unsupported" and n==1:send(f,{"schema":"tmk.behaviors.v0"});return
            send(f,summary());return
        note("refused-write-or-unknown")
        send(f,dict(ok=False,error="read-only fixture refuses all mutations",write_attempted=False))
with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as listener:
    listener.bind(str(sock));os.chmod(sock,0o600);listener.listen(12)
    while True:
        c,_=listener.accept()
        threading.Thread(target=handle,args=(c,),daemon=True).start()
