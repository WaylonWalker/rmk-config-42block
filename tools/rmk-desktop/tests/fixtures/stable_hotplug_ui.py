#!/usr/bin/env python3
"""Actual Xvfb frames and test-only drawn widget rects; no internal action invocation."""
import json,os,pathlib,re,shutil,subprocess,sys,tempfile,time
BIN=pathlib.Path(sys.argv[1]).resolve();OUT=pathlib.Path(sys.argv[2]).resolve()
HERE=pathlib.Path(__file__).resolve().parent
OUT.mkdir(parents=True,exist_ok=True)
def cmd(*a,**kw):return subprocess.check_output(a,**kw)
def wait_for(fn,limit=12):
    end=time.monotonic()+limit
    while time.monotonic()<end:
        value=fn()
        if value:return value
        time.sleep(.2)
    raise AssertionError("Timed out awaiting actual GUI/backend evidence")
def calls(root):
    try:return [json.loads(w) for w in (root/"calls.jsonl").read_text().splitlines() if w]
    except (OSError,ValueError):return []
def screen(win,p):subprocess.run(["import","-window",win,str(p)],check=True)
def widgets(root):
    try:return json.loads((root/"ui-proof.json").read_text())
    except (OSError,ValueError):return {"widgets":[],"pixels_per_point":1}
def find(root,kind,label,enabled=None):
    matches=[r for r in widgets(root)["widgets"] if r["kind"]==kind and r["label"]==label and (enabled is None or r["enabled"]==enabled)]
    return matches[0] if len(matches)==1 else None
def click(root,win,p,label):
    r=wait_for(lambda:find(root,"button",label,True),8)
    proof=widgets(root);scale=proof["pixels_per_point"];a,b,c,d=[round(v*scale) for v in r["rect"]]
    time.sleep(.15);screen(win,p)
    w,h=map(int,cmd("identify","-format","%w %h",str(p)).split())
    assert 0<=a<c<=w and 0<=b<d<=h,(label,r,w,h)
    # Real rendered widget bounds captured from egui Response; assert actual
    # pixels are non-uniform, then issue ordinary X11 mouse input.
    colors=int(cmd("convert",str(p),"-crop",f"{c-a}x{d-b}+{a}+{b}","+repage","-format","%k","info:"))
    assert colors>2,(label,colors)
    subprocess.run(["xdotool","mousemove","--window",win,str((a+c)//2),str((b+d)//2),"click","1"],check=True)
    print("Clicked actual rendered native widget:",label,r["rect"])
def alive(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False
def run(mode,disconnect=False):
    with tempfile.TemporaryDirectory(prefix="tmk-stable-fixture-") as t:
        root=pathlib.Path(t);(root/"runtime/tmk-rmk").mkdir(parents=True);(root/"runtime").chmod(0o700);(root/"home").mkdir()
        (root/"state.json").write_text(json.dumps({"present":mode!="setup"}))
        for name in ("rmk-status","tmk-rmk-owner"):
            shutil.copyfile(HERE/"stable_hotplug_backend.py",root/name);(root/name).chmod(0o755)
        env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"TMK_STABLE_HOTPLUG_FIXTURE":str(root),"TMK_STABLE_HOTPLUG_MODE":mode,"TMK_STABLE_UI_PROOF":"1","TMK_STABLE_LAYOUT_FIXTURE":str(HERE/"42-source-layout.json"),"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
        log=(OUT/(mode+".log")).open("wb")
        proc=subprocess.Popen([str(BIN),"--backend",str(root/"rmk-status")],env=env,stdout=log,stderr=log)
        image=OUT/(mode+"-current.png")
        try:
            def locate():
                tree=cmd("xwininfo","-root","-tree").decode()
                lines=[x for x in tree.splitlines() if "TMK · Device Workbench" in x]
                return lines[0].split()[0] if lines else None
            def mapped_and_focused():
                win=locate()
                if not win:return None
                state=subprocess.run(["xwininfo","-id",win],capture_output=True,text=True)
                if state.returncode!=0 or "Map State: IsViewable" not in state.stdout:return None
                focused=subprocess.run(["xdotool","windowfocus","--sync",win],capture_output=True)
                return win if focused.returncode==0 else None
            win=wait_for(mapped_and_focused)
            # Focus is asynchronous across X11/egui. Verify the app's actual
            # input focus before measuring the focused 2-second scan fallback.
            wait_for(lambda:widgets(root).get("focused") is True,5)
            if mode=="setup":
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and not x["present"] for x in calls(root)))
                wait_for(lambda:find(root,"heading","Connect your keyboard"),15)
                screen(win,OUT/"setup-empty.png")
                def set_state(present):
                    p=root/"state.tmp";p.write_text(json.dumps({"present":present}));p.replace(root/"state.json")
                    return time.monotonic()
                # No simulated udev events: this measures real fallback polling and rendered rows.
                begin=set_state(True)
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and x["present"] and x["time_ns"]/1e9>=begin for x in calls(root)),5)
                wait_for(lambda:find(root,"board","HotplugPad"),7);time.sleep(.15);screen(win,OUT/"setup-plugged.png");latency=time.monotonic()-begin
                assert latency<7,latency
                begin=set_state(False)
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and not x["present"] and x["time_ns"]/1e9>=begin for x in calls(root)),7)
                wait_for(lambda:not find(root,"board","HotplugPad"),7);time.sleep(.15);screen(win,OUT/"setup-unplugged.png");removed=time.monotonic()-begin
                assert removed<7,removed
                print(json.dumps({"plug_visible_s":round(latency,3),"unplug_removed_s":round(removed,3),"method":"actual rendered widget response plus screenshot, fallback discovery, no physical event asserted"}))
            else:
                wait_for(lambda:(root/"old-viewer.pid").exists())
                oldpid=int((root/"old-viewer.pid").read_text())
                wait_for(lambda:find(root,"header","ShortblockFixture") and find(root,"badge","BLE live"),12)
                click(root,win,image,"Devices")
                wait_for(lambda:find(root,"button","Open HotplugPad",True),12)
                if disconnect:
                    click(root,win,image,"Disconnect viewer");wait_for(lambda:not alive(oldpid))
                click(root,win,image,"Open HotplugPad")
                exact=["--transport","usb","--device","HotplugPad","--exact-device","--selected-usb-serial","rynk:hotplug"]
                wait_for(lambda:any(x["args"]==exact+["--layout"] for x in calls(root)))
                wait_for(lambda:not alive(oldpid))
                if mode=="mismatch":
                    wait_for(lambda:find(root,"warning","This board uses Rynk 0.4"),15)
                    assert not (root/"new-viewer.pid").exists()
                else:
                    wait_for(lambda:(root/"new-viewer.pid").exists())
                    assert any(x["args"]==exact+["--watch"] for x in calls(root))
                    wait_for(lambda:find(root,"header","HotplugPad") and find(root,"badge","USB live"),15)
                screen(win,OUT/(mode+"-result.png"))
                if mode=="switch":
                    newpid=int((root/"new-viewer.pid").read_text());tmp=root/"state.tmp";tmp.write_text(json.dumps({"present":False}));tmp.replace(root/"state.json")
                    begin=time.monotonic();wait_for(lambda:not alive(newpid),7);wait_for(lambda:find(root,"header","No board selected") and not find(root,"badge","USB live"),7)
                    assert time.monotonic()-begin<7,"Unplugged direct viewer remained live"
                    screen(win,OUT/"switch-unplugged.png")
            for row in calls(root):
                a=row["args"]
                assert not any(s in a for s in ("--serve","--stop","--allow-key-edits","enroll","start","restart","stop","pin")),row
            shutil.copyfile(root/"calls.jsonl",OUT/(mode+"-calls.jsonl"))
            assert proc.poll() is None
        finally:
            if (root/"calls.jsonl").exists():shutil.copyfile(root/"calls.jsonl",OUT/(mode+"-calls.jsonl"))
            if (root/"ui-proof.json").exists():shutil.copyfile(root/"ui-proof.json",OUT/(mode+"-last-widget-proof.json"))
            proc.terminate()
            try:proc.wait(5)
            except subprocess.TimeoutExpired:proc.kill();proc.wait()
            log.close()
run("setup")
run("switch")
run("mismatch",True)
print("Actual stable native plug/unplug rows and switching with old viewer reaped; mismatch read-only refusal; no owner service/write action.")
