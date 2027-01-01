#!/usr/bin/env python3
"""Actual native Xvfb rendering, OCR locators only; no physical device/service operations."""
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
def visible(win,p,phrase):
    screen(win,p)
    norm=lambda value:re.sub(r"[^a-z0-9]","",value.lower())
    want=norm(phrase);seen=[]
    # Match actual rendered text using original and inverted enlarged pixels.
    # For fixed 204-point rail or 2-column setup card, narrow OCR to actual
    # screenshot-derived region. Never click guessed coordinates.
    w,h=map(int,cmd("identify","-format","%w %h",str(p)).split())
    crop=[]
    if "open hotplugpad" in phrase:crops=[[],["-crop",f"{min(260,w)}x{h}+0+0","+repage"]]
    elif "hotplugpad" in phrase:crops=[[],["-crop",f"{max(1,(w-204)//2+36)}x{h}+204+0","+repage"]]
    else:crops=[[]]
    passes=[(1,11,False,[]),(2,11,True,[]),(2,6,False,[])]
    if len(crops)>1:passes.insert(1,(3,11,True,crops[1]))
    for scale,mode,invert,crop in passes:
        pixels=cmd("convert",str(p),*crop,"-resize",f"{scale*100}%","-colorspace","Gray",*(["-negate"] if invert else []),"png:-")
        out=cmd("tesseract","stdin","stdout","--psm",str(mode),input=pixels,stderr=subprocess.DEVNULL).decode().lower()
        seen.append(out)
        if want in norm(out):
            p.with_suffix(".ocr.txt").write_text("\n--- OCR pass ---\n".join(seen));return True
    p.with_suffix(".ocr.txt").write_text("\n--- OCR pass ---\n".join(seen));return False
def click(win,p,label):subprocess.run([sys.executable,str(HERE/"click_fixture_text.py"),win,str(p),label],check=True,timeout=30)
def alive(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False
def run(mode,disconnect=False):
    with tempfile.TemporaryDirectory(prefix="tmk-stable-fixture-") as t:
        root=pathlib.Path(t);(root/"runtime/tmk-rmk").mkdir(parents=True);(root/"runtime").chmod(0o700);(root/"home").mkdir()
        (root/"state.json").write_text(json.dumps({"present":mode!="setup"}))
        for name in ("rmk-status","tmk-rmk-owner"):
            shutil.copyfile(HERE/"stable_hotplug_backend.py",root/name);(root/name).chmod(0o755)
        env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"TMK_STABLE_HOTPLUG_FIXTURE":str(root),"TMK_STABLE_HOTPLUG_MODE":mode,"TMK_STABLE_LAYOUT_FIXTURE":str(HERE/"42-source-layout.json"),"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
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
            if mode=="setup":
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and not x["present"] for x in calls(root)))
                wait_for(lambda:visible(win,image,"Open a detected keyboard read only"),15)
                screen(win,OUT/"setup-empty.png")
                def set_state(present):
                    p=root/"state.tmp";p.write_text(json.dumps({"present":present}));p.replace(root/"state.json")
                    return time.monotonic()
                # No simulated udev events: this measures real fallback polling and rendered rows.
                begin=set_state(True)
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and x["present"] and x["time_ns"]/1e9>=begin for x in calls(root)),5)
                wait_for(lambda:visible(win,image,"hotplugpad"),7);latency=time.monotonic()-begin
                assert latency<7,latency
                screen(win,OUT/"setup-plugged.png")
                begin=set_state(False)
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and not x["present"] and x["time_ns"]/1e9>=begin for x in calls(root)),7)
                wait_for(lambda:not visible(win,image,"hotplugpad"),7);removed=time.monotonic()-begin
                assert removed<7,removed
                screen(win,OUT/"setup-unplugged.png")
                print(json.dumps({"plug_visible_s":round(latency,3),"unplug_removed_s":round(removed,3),"method":"actual rendered OCR plus fallback discovery, no physical event asserted"}))
            else:
                wait_for(lambda:(root/"old-viewer.pid").exists())
                oldpid=int((root/"old-viewer.pid").read_text())
                wait_for(lambda:visible(win,image,"shortblockfixture"),12)
                click(win,image,"Devices")
                wait_for(lambda:visible(win,image,"open hotplugpad"),12)
                if disconnect:
                    click(win,image,"Disconnect viewer");wait_for(lambda:not alive(oldpid))
                click(win,image,"Open HotplugPad")
                exact=["--transport","usb","--device","HotplugPad","--exact-device","--selected-usb-serial","rynk:hotplug"]
                wait_for(lambda:any(x["args"]==exact+["--layout"] for x in calls(root)))
                wait_for(lambda:not alive(oldpid))
                if mode=="mismatch":
                    wait_for(lambda:visible(win,image,"this board uses rynk"),15)
                    assert not (root/"new-viewer.pid").exists()
                else:
                    wait_for(lambda:(root/"new-viewer.pid").exists())
                    assert any(x["args"]==exact+["--watch"] for x in calls(root))
                    wait_for(lambda:visible(win,image,"hotplugpad") and visible(win,image,"usb live"),15)
                screen(win,OUT/(mode+"-result.png"))
                if mode=="switch":
                    newpid=int((root/"new-viewer.pid").read_text());tmp=root/"state.tmp";tmp.write_text(json.dumps({"present":False}));tmp.replace(root/"state.json")
                    begin=time.monotonic();wait_for(lambda:not alive(newpid),7);wait_for(lambda:visible(win,image,"no board selected") and not visible(win,image,"usb live"),7)
                    assert time.monotonic()-begin<7,"Unplugged direct viewer remained live"
                    screen(win,OUT/"switch-unplugged.png")
            for row in calls(root):
                a=row["args"]
                assert not any(s in a for s in ("--serve","--stop","--allow-key-edits","enroll","start","restart","stop","pin")),row
            shutil.copyfile(root/"calls.jsonl",OUT/(mode+"-calls.jsonl"))
            assert proc.poll() is None
        finally:
            if (root/"calls.jsonl").exists():shutil.copyfile(root/"calls.jsonl",OUT/(mode+"-calls.jsonl"))
            if image.with_suffix(".ocr.txt").exists():print("Last native OCR",mode,image.with_suffix(".ocr.txt").read_text())
            proc.terminate()
            try:proc.wait(5)
            except subprocess.TimeoutExpired:proc.kill();proc.wait()
            log.close()
run("setup")
run("switch")
run("mismatch",True)
print("Actual stable native plug/unplug rows and switching with old viewer reaped; mismatch read-only refusal; no owner service/write action.")
