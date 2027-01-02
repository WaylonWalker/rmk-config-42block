#!/usr/bin/env python3
"""Actual native device rail: select exact newly detected USB, not an owner-service action."""
import csv, io, json, os, pathlib, re, shutil, subprocess, sys, tempfile, time
from collections import defaultdict
BIN=pathlib.Path(sys.argv[1]).resolve(); OUT=pathlib.Path(sys.argv[2]).resolve(); HERE=pathlib.Path(__file__).resolve().parent
OUT.mkdir(parents=True,exist_ok=True)
def cmd(*a,**kw):return subprocess.check_output(a,**kw)
def wait_for(fn,limit=20):
    end=time.monotonic()+limit
    while time.monotonic()<end:
        value=fn()
        if value:return value
        time.sleep(.2)
    raise AssertionError("Timed out awaiting actual native switch evidence")
def calls(root):
    try:return [json.loads(w) for w in (root/"calls.jsonl").read_text().splitlines() if w]
    except (OSError,ValueError):return []
def alive(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False
def screen(win,p):subprocess.run(["import","-window",win,str(p)],check=True)
def visible(win,p,phrase,rail=False):
    screen(win,p); norm=lambda v:re.sub(r"[^a-z0-9]","",v.lower())
    crop=["-crop","204x850+0+45","+repage"] if rail else []
    seen=[]
    for scale,mode,invert in [(3,11,False),(3,11,True),(2,6,False)]:
        px=cmd("convert",str(p),*crop,"-resize",f"{scale*100}%","-colorspace","Gray",*(["-negate"] if invert else []),"png:-")
        text=cmd("tesseract","stdin","stdout","--psm",str(mode),input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
        seen.append(text)
        if norm(phrase) in norm(text):
            p.with_suffix(".ocr.txt").write_text("\n---\n".join(seen));return True
    p.with_suffix(".ocr.txt").write_text("\n---\n".join(seen));return False
def recovery_button(win,p,activate=False):
    # Exact newly rendered action must be unique. Derive the click target
    # from its OCR bounding box; nav can change header/body positions.
    screen(win,p)
    if cmd("identify","-format","%wx%h",str(p)).decode()!="1120x900":return False
    for crop,ox,oy,mode in [("850x660+220+210",220,210,11),("850x420+220+450",220,450,11),("450x400+230+320",230,320,11)]:
        for threshold in ("55%","45%","65%"):
            px=cmd("convert",str(p),"-crop",crop,"+repage","-resize","300%","-colorspace","Gray","-threshold",threshold,"png:-")
            tsv=cmd("tesseract","stdin","stdout","--psm",str(mode),"tsv",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
            lines=defaultdict(list)
            for row in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
                if row["text"].strip():lines[tuple(row[k] for k in ("block_num","par_num","line_num"))].append(row)
            matches=[]
            for line in lines.values():
                for i in range(len(line)-2):
                    group=line[i:i+3]
                    if [r["text"].strip().lower() for r in group]!=["recover","&","open"]:continue
                    x0=min(int(r["left"]) for r in group);x1=max(int(r["left"])+int(r["width"]) for r in group)
                    y0=min(int(r["top"]) for r in group);y1=max(int(r["top"])+int(r["height"]) for r in group)
                    matches.append((ox+round((x0+x1)/6),oy+round((y0+y1)/6)))
            if len(matches)==1:
                if activate:
                    x,y=matches[0];subprocess.run(["xdotool","mousemove","--window",win,str(x),str(y),"click","1"],check=True)
                return True
    return False
def click(win,p,phrase):
    subprocess.run([sys.executable,str(HERE/"click_fixture_text.py"),win,str(p),phrase],check=True,timeout=30)
def run(mode):
    with tempfile.TemporaryDirectory(prefix="tmk-beta-switch-fixture-") as t:
        root=pathlib.Path(t);(root/"runtime/tmk-rmk").mkdir(parents=True);(root/"runtime").chmod(0o700);(root/"home").mkdir()
        (root/"state.json").write_text(json.dumps({"present":False}))
        for name in ("rmk-status","tmk-rmk-owner"):
            shutil.copyfile(HERE/"beta_usb_switch_backend.py",root/name);(root/name).chmod(0o755)
        (root/"config/ticklemykeys").mkdir(parents=True,exist_ok=True)
        (root/"config/ticklemykeys/workbench-theme").write_text("graphite\n")
        env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"TMK_BETA_USB_SWITCH":str(root),"TMK_BETA_USB_MODE":mode,"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
        with (OUT/(mode+".log")).open("wb") as log:
            proc=subprocess.Popen([str(BIN),"--backend",str(root/"rmk-status")],env=env,stdout=log,stderr=log)
            image=OUT/(mode+"-current.png")
            try:
                def locate():
                    lines=[x for x in cmd("xwininfo","-root","-tree").decode().splitlines() if "TMK · Device Workbench" in x]
                    if not lines:return None
                    win=lines[0].split()[0]
                    try:subprocess.run(["xdotool","windowfocus","--sync",win],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
                    except subprocess.CalledProcessError:return None
                    return win
                win=wait_for(locate)
                wait_for(lambda:(root/"old-viewer.pid").exists())
                oldpid=int((root/"old-viewer.pid").read_text())
                wait_for(lambda:visible(win,image,"Shortblock"))
                # Wide main layout always has rail, no Devices toggle.
                wait_for(lambda:visible(win,image,"Shortblock managed",True))
                assert not visible(win,image,"Just now")
                assert not visible(win,image,"Battery")
                if mode=="switch":
                    # Resize below the explicit breakpoint; the active board
                    # strip persists. Only the user's button expands it.
                    subprocess.run(["xdotool","windowsize",win,"780","780"],check=True)
                    wait_for(lambda:visible(win,image,"Active board") and visible(win,image,"Show boards"))
                    assert not visible(win,image,"shortblock_9",True)
                    click(win,image,"Show boards")
                    wait_for(lambda:visible(win,image,"shortblock_9",True) and visible(win,image,"Collapse boards"))
                    screen(win,OUT/"narrow-expanded.png")
                    click(win,image,"Collapse boards")
                    wait_for(lambda:visible(win,image,"Show boards") and not visible(win,image,"shortblock_9",True))
                    screen(win,OUT/"narrow-compact.png")
                    subprocess.run(["xdotool","windowsize",win,"1120","900"],check=True)
                    wait_for(lambda:visible(win,image,"Shortblock managed",True) and visible(win,image,"shortblock_9",True))
                    assert alive(oldpid) and sum(x["args"][-1:]==["--watch"] for x in calls(root))==1
                    screen(win,OUT/"wide-persistent.png")
                    # Wide rail can only collapse after explicit control use.
                    # Hover proves the actual rendered icon's accessible copy
                    # before activating; moving away cannot re-open/collapse.
                    subprocess.run(["xdotool","mousemove","--window",win,"31","24"],check=True)
                    wait_for(lambda:visible(win,image,"Collapse boards"))
                    screen(win,OUT/"wide-collapse-icon.png")
                    subprocess.run(["xdotool","click","1","mousemove","--window",win,"600","550"],check=True)
                    wait_for(lambda:not visible(win,image,"Shortblock managed",True) and not visible(win,image,"shortblock_9",True))
                    assert visible(win,image,"Shortblock")
                    screen(win,OUT/"wide-explicit-collapsed.png")
                    # A pointer click does not guarantee keyboard focus.
                    # Navigate with actual Tab events, and verify the icon's
                    # rendered focus accent before Enter. Exact audited
                    # Graphite icon x21..40 y14..33: collapsed screenshot
                    # had 0 accent pixels, expanded active icon had 58.
                    def focused_icon_pixels():
                        p=OUT/"wide-keyboard-focus.png";screen(win,p)
                        assert cmd("identify","-format","%wx%h",str(p)).decode()=="1120x900"
                        return float(cmd("convert",str(p),"-crop","20x20+21+14","+repage","-fill","black","+opaque","#d5f25a","-fill","white","-opaque","#d5f25a","-colorspace","Gray","-format","%[fx:mean*w*h]","info:").decode())
                    for _ in range(40):
                        if focused_icon_pixels()>20:break
                        subprocess.run(["xdotool","key","--clearmodifiers","Tab"],check=True)
                        time.sleep(.12)
                    assert focused_icon_pixels()>20, "Sidebar icon was not keyboard focusable"
                    subprocess.run(["xdotool","key","--clearmodifiers","Return"],check=True)
                    wait_for(lambda:visible(win,image,"Shortblock managed",True) and visible(win,image,"shortblock_9",True))
                    screen(win,OUT/"wide-keyboard-expanded.png")
                    assert alive(oldpid)

                wait_for(lambda:visible(win,image,"shortblock_9",True))
                # Exact enrolled BLE alias omitted; unproven alternate peer remains.
                assert visible(win,image,"Bluetooth paired",True)
                assert not visible(win,image,"shortblock_2",True)
                assert not visible(win,image,"Bluetooth read-only",True)
                screen(win,OUT/(mode+"-managed.png"))
                # Hotplug from an active managed viewer, no manual refresh.
                tmp=root/"state.tmp";tmp.write_text(json.dumps({"present":True}));tmp.replace(root/"state.json")
                wait_for(lambda:any(x["args"]==["--list","--transport","usb"] and x["present"] for x in calls(root)),12)
                wait_for(lambda:visible(win,image,"tmk-sam",True) and visible(win,image,"open read only",True),20)
                assert alive(oldpid)
                screen(win,OUT/(mode+"-plugged.png"))
                click(win,image,"tmk-sam")
                exact=["--transport","usb","--device","tmk-sam","--exact-device","--selected-usb-serial","rynk:sam-fixture"]
                wait_for(lambda:any(x["args"]==exact+["--layout"] for x in calls(root)))
                wait_for(lambda:not alive(oldpid))
                if mode in ("stale","live"):
                    wait_for(lambda:any(x["args"]==["inspect-serial-lease","--device","tmk-sam","--serial","rynk:sam-fixture"] for x in calls(root)))
                    assert not (root/"archive-receipt").exists()
                    assert not (root/"new-viewer.pid").exists()
                    if mode=="stale":
                        wait_for(lambda:recovery_button(win,image),25)
                        screen(win,OUT/(mode+"-recovery.png"))
                        assert recovery_button(win,image,True)
                        wait_for(lambda:(root/"archive-receipt").exists())
                        wait_for(lambda:(root/"new-viewer.pid").exists())
                        wait_for(lambda:visible(win,image,"tmk-sam") and visible(win,image,"USB read-only",True),18)
                        archives=[x for x in calls(root) if x["args"][0]=="archive-serial-lease"]
                        assert len(archives)==1 and archives[0]["args"]==["archive-serial-lease","--device","tmk-sam","--serial","rynk:sam-fixture","--expected-inode","1:2:3"]
                    else:
                        wait_for(lambda:visible(win,image,"Connection in use") and visible(win,image,"Another connection"),25)
                        assert not visible(win,image,"Recover & open")
                        assert not any(x["args"][0]=="archive-serial-lease" or x["args"]==exact+["--watch"] for x in calls(root))
                elif mode=="mismatch":
                    time.sleep(1)
                    assert not any(x["args"]==exact+["--watch"] for x in calls(root))
                    assert not (root/"new-viewer.pid").exists()
                else:
                    wait_for(lambda:(root/"new-viewer.pid").exists())
                    wait_for(lambda:visible(win,image,"tmk-sam") and visible(win,image,"USB read-only",True),18)
                    assert any(x["args"]==exact+["--watch"] for x in calls(root))
                screen(win,OUT/(mode+"-result.png"))
                for row in calls(root):
                    assert not any(s in row["args"] for s in ("--serve","--stop","--allow-key-edits","enroll","start","restart","stop","pin")),row
                assert proc.poll() is None
            finally:
                if (root/"calls.jsonl").exists():shutil.copyfile(root/"calls.jsonl",OUT/(mode+"-calls.jsonl"))
                if image.with_suffix(".ocr.txt").exists():print("Last OCR",mode,image.with_suffix(".ocr.txt").read_text())
                proc.terminate()
                try:proc.wait(7)
                except subprocess.TimeoutExpired:proc.kill();proc.wait()
for mode in sys.argv[3:] or ["switch","mismatch","stale","live"]:run(mode)
print("Actual native exact USB switch and wrong-serial refusal, prior viewer reaped, known BLE alias collapsed, distinct peer visible, no owner-service or write action.")
