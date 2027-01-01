#!/usr/bin/env python3
"""Actual foreground-only board preview: inspect rendered keycap pixels."""
import csv,io,json,os,pathlib,re,shutil,subprocess,sys,tempfile,time
from collections import defaultdict
BIN=pathlib.Path(sys.argv[1]).resolve();OUT=pathlib.Path(sys.argv[2]).resolve();HERE=pathlib.Path(__file__).resolve().parent
OUT.mkdir(parents=True,exist_ok=True)
def cmd(*a,**kw):return subprocess.check_output(a,**kw)
def wait(fn,seconds=20):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        v=fn()
        if v:return v
        time.sleep(.15)
    raise AssertionError("Timed out awaiting actual foreground preview")
def screenshot(win,name):
    p=OUT/(name+".png");subprocess.run(["import","-window",win,str(p)],check=True);return p
def lime(win,name):
    p=screenshot(win,name)
    # Exact active cap fill color from the audited bench style; text/badge
    # pixels are baseline. No screenshots are edited for visual evidence.
    return float(cmd("convert",str(p),"-fill","black","+opaque","#d5f25a","-fill","white","-opaque","#d5f25a","-colorspace","Gray","-format","%[fx:mean*w*h]","info:").decode())
def preview_button(win,name,activate=False):
    p=screenshot(win,name)
    if cmd("identify","-format","%wx%h",str(p)).decode()!="1120x900":return False
    # The persistent rail may shift the main content. Derive actual rendered
    # text bounding box from the upper work area, never guess identity.
    px=cmd("convert",str(p),"-crop","700x300+0+90","+repage","-resize","300%","-colorspace","Gray","-threshold","45%","png:-")
    tsv=cmd("tesseract","stdin","stdout","--psm","11","tsv",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
    lines=defaultdict(list)
    for row in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
        if row["text"].strip():lines[tuple(row[k] for k in ("block_num","par_num","line_num"))].append(row)
    wanted=["start","live","key","preview"];matches=[]
    for line in lines.values():
        for i in range(len(line)-len(wanted)+1):
            group=line[i:i+len(wanted)]
            if [r["text"].strip().lower() for r in group]!=wanted:continue
            x0=min(int(r["left"]) for r in group);x1=max(int(r["left"])+int(r["width"]) for r in group)
            y0=min(int(r["top"]) for r in group);y1=max(int(r["top"])+int(r["height"]) for r in group)
            matches.append((round((x0+x1)/6),90+round((y0+y1)/6)))
    if len(matches)!=1:return False
    if activate:
        x,y=matches[0];subprocess.run(["xdotool","mousemove","--window",win,str(x),str(y),"click","1"],check=True)
    return True
def focus_ready(win,name):
    p=screenshot(win,name)
    px=cmd("convert",str(p),"-crop","700x300+0+90","+repage","-resize","400%","-colorspace","Gray","-threshold","45%","png:-")
    text=cmd("tesseract","stdin","stdout","--psm","6",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
    norm=re.sub(r"[^a-z0-9]","",text.lower())
    return "focusedpressakey" in norm
def press(action,k):subprocess.run(["xdotool",action,k],check=True)
with tempfile.TemporaryDirectory(prefix="tmk-live-preview-") as t:
    root=pathlib.Path(t);(root/"runtime").mkdir(mode=0o700);(root/"home").mkdir()
    # The prior proof measures exact audited Graphite accent pixels. Pin
    # the test palette in its isolated config, independent of host mode.
    theme=root/"config"/"ticklemykeys"/"workbench-theme";theme.parent.mkdir(parents=True);theme.write_text("graphite\n")
    backend=root/"rmk-status";shutil.copyfile(HERE/"live_preview_backend.py",backend);backend.chmod(0o755)
    env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"DIAG_OS_CALLS":str(OUT/"calls.jsonl"),"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
    with (OUT/"native.log").open("wb") as log:
        proc=subprocess.Popen([str(BIN),"--backend",str(backend),"--socket",str(root/"fixture.sock")],env=env,stdout=log,stderr=log)
        other=None
        try:
            def locate(title):
                lines=[x for x in cmd("xwininfo","-root","-tree").decode().splitlines() if title in x]
                if not lines:return None
                win=lines[0].split()[0]
                if not subprocess.run(["xdotool","windowfocus","--sync",win],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0:return None
                return win
            win=wait(lambda:locate("TMK · Device Workbench"))
            subprocess.run(["xdotool","windowfocus","--sync",win],check=True)
            wait(lambda:(OUT/"calls.jsonl").exists() and "--layout" in (OUT/"calls.jsonl").read_text())
            wait(lambda:preview_button(win,"ready"),35)
            off=lime(win,"off")
            press("keydown","w");time.sleep(.3);assert lime(win,"off-press")<off+900
            press("keyup","w")
            assert preview_button(win,"focus",True)
            wait(lambda:focus_ready(win,"focused-ready"),8);base=lime(win,"focused")
            press("keydown","w");wait(lambda:lime(win,"held")>base+1000,5)
            # The activation frame can still paint Start; a subsequent input
            # frame must expose Stop while preserving the focused area.
            p=screenshot(win,"stop-visible")
            px=cmd("convert",str(p),"-crop","700x300+0+90","+repage","-resize","400%","-colorspace","Gray","-threshold","45%","png:-")
            assert "stoplivepreview" in re.sub(r"[^a-z0-9]","",cmd("tesseract","stdin","stdout","--psm","6",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode().lower())
            press("keyup","w");wait(lambda:lime(win,"released")<base+900,5)
            press("keydown","q");time.sleep(.3);assert lime(win,"duplicate")<base+900
            press("keyup","q")
            press("keydown","d");wait(lambda:lime(win,"before-focus-loss")>base+1000,5)
            other=subprocess.Popen(["xmessage","-title","TMK preview focus fixture","Focus outside Workbench"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            ow=wait(lambda:locate("TMK preview focus fixture"))
            subprocess.run(["xdotool","windowfocus","--sync",ow],check=True)
            wait(lambda:lime(win,"focus-lost")<base+900,5)
            press("keyup","d")
            subprocess.run(["xdotool","windowfocus","--sync",win],check=True)
            press("keydown","a");time.sleep(.3);assert lime(win,"not-rearmed")<base+900
            press("keyup","a")
            assert preview_button(win,"resume",True);wait(lambda:focus_ready(win,"resume-ready"),8);base=lime(win,"resumed")
            press("keydown","a");wait(lambda:lime(win,"resumed-held")>base+1000,5)
            press("keyup","a");wait(lambda:lime(win,"resumed-release")<base+900,5)
            assert proc.poll() is None
            for line in (OUT/"calls.jsonl").read_text().splitlines():
                args=json.loads(line);assert args[0]=="--socket" and args[-1] in ("--layout","--watch")
        finally:
            for k in "waqd":press("keyup",k)
            if other is not None:other.terminate();other.wait()
            proc.terminate()
            try:proc.wait(5)
            except subprocess.TimeoutExpired:proc.kill();proc.wait()
print("Actual main canvas cap glow, release, opt-in, duplicate refusal, focus loss and explicit resume; no backend writes or key capture.")
