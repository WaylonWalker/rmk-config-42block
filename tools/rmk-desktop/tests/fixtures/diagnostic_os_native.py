#!/usr/bin/env python3
"""Actual native focused OS-key diagnostics: unique WASD, duplicate Q, lost focus."""
import csv,io,json,os,pathlib,re,shutil,subprocess,sys,tempfile,time
from collections import defaultdict
BIN=pathlib.Path(sys.argv[1]).resolve();OUT=pathlib.Path(sys.argv[2]).resolve();HERE=pathlib.Path(__file__).resolve().parent
OUT.mkdir(parents=True,exist_ok=True)
def cmd(*a,**kw):return subprocess.check_output(a,**kw)
def wait(fn,seconds=20):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        val=fn()
        if val:return val
        time.sleep(.2)
    raise AssertionError("Timed out awaiting focused key test")
def screenshot(win,name):
    p=OUT/(name+".png");subprocess.run(["import","-window",win,str(p)],check=True);return p
def seen(win,phrase,name="current"):
    p=screenshot(win,name);norm=lambda x:re.sub(r"[^a-z0-9]","",x.lower())
    guesses=[]
    for scale,mode,invert in [(2,11,False),(2,11,True),(2.5,6,False)]:
        png=cmd("convert",str(p),"-resize",f"{scale*100:g}%","-colorspace","Gray",*(["-negate"] if invert else []),"png:-")
        text=cmd("tesseract","stdin","stdout","--psm",str(mode),input=png,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
        guesses.append(text)
        if norm(phrase) in norm(text):p.with_suffix(".txt").write_text("\n--\n".join(guesses));return True
    # Painted focus surface can be omitted by whole-page OCR. Search the
    # centered test area; preserve original screenshot evidence.
    if cmd("identify","-format","%wx%h",str(p)).decode()=="1120x900":
        px=cmd("convert",str(p),"-crop","940x480+90+260","+repage","-resize","300%","-colorspace","Gray","-threshold","55%","png:-")
        text=cmd("tesseract","stdin","stdout","--psm","6",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
        guesses.append(text)
        if norm(phrase) in norm(text):p.with_suffix(".txt").write_text("\n--\n".join(guesses));return True
    p.with_suffix(".txt").write_text("\n--\n".join(guesses));return False
def click(win,phrase,name="click"):
    if phrase=="Click to resume focused test":
        # Focus-loss state at Step 1. Derive the exact rendered text rectangle
        # from the local panel crop; case-provenance label adds a row.
        p=screenshot(win,name)
        assert cmd("identify","-format","%wx%h",str(p)).decode()=="1120x900"
        wanted=phrase.lower().split()
        # Exact actual button lies in the local diagnostic panel. Try measured
        # button crop plus original broad panel, several contrasts. Never click
        # without an unambiguous rendered exact token sequence.
        for crop,ox,oy,mode in [("940x480+90+260",90,260,11),("560x440+90+280",90,280,6),("430x300+0+350",0,350,6)]:
            for threshold in ("45%","60%","55%","35%","65%"):
                px=cmd("convert",str(p),"-crop",crop,"+repage","-resize","300%","-colorspace","Gray","-threshold",threshold,"png:-")
                tsv=cmd("tesseract","stdin","stdout","--psm",str(mode),"tsv",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
                lines=defaultdict(list)
                for row in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
                    if row["text"].strip():lines[tuple(row[k] for k in ("block_num","par_num","line_num"))].append(row)
                matches=[]
                for line in lines.values():
                    for i in range(len(line)-len(wanted)+1):
                        group=line[i:i+len(wanted)]
                        if [r["text"].strip().lower() for r in group]!=wanted:continue
                        x0=min(int(r["left"]) for r in group);x1=max(int(r["left"])+int(r["width"]) for r in group)
                        y0=min(int(r["top"]) for r in group);y1=max(int(r["top"])+int(r["height"]) for r in group)
                        matches.append((ox+round((x0+x1)/6),oy+round((y0+y1)/6)))
                if len(matches)==1:
                    x,y=matches[0]
                    subprocess.run(["xdotool","mousemove","--window",win,str(x),str(y),"click","1"],check=True)
                    return
        raise AssertionError("Could not locate the exact rendered focus resume control")
    subprocess.run([sys.executable,str(HERE/"click_fixture_text.py"),win,str(OUT/(name+".png")),phrase],check=True)
def key(name):subprocess.run(["xdotool","key",name],check=True)
with tempfile.TemporaryDirectory(prefix="tmk-diag-os-") as temp:
    root=pathlib.Path(temp);(root/"runtime").mkdir(mode=0o700);(root/"home").mkdir()
    backend=root/"rmk-status";shutil.copyfile(HERE/"diagnostic_os_backend.py",backend);backend.chmod(0o755)
    (root/"config/ticklemykeys").mkdir(parents=True,exist_ok=True)
    (root/"config/ticklemykeys/workbench-theme").write_text("graphite\n")
    env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"DIAG_OS_CALLS":str(OUT/"calls.jsonl"),"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
    with (OUT/"native.log").open("wb") as log:
        app=subprocess.Popen([str(BIN),"--backend",str(backend),"--socket",str(root/"fixture.sock")],env=env,stdout=log,stderr=log)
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
            wait(lambda:seen(win,"Diagnostics"))
            click(win,"Diagnostics","open-diagnostics")
            wait(lambda:seen(win,"Listening · focused","autofocus"))
            assert seen(win,"Step 1 / 6","step1")
            # A held expected key must not advance on focus loss or release
            # delivered elsewhere, nor should coming back silently rearm.
            subprocess.run(["xdotool","keydown","w"],check=True)
            wait(lambda:seen(win,"release it","held"))
            other=subprocess.Popen(["xmessage","-title","TMK focus loss fixture","Focus outside Workbench"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            ow=wait(lambda:locate("TMK focus loss fixture"))
            subprocess.run(["xdotool","windowfocus","--sync",ow],check=True)
            time.sleep(.5);subprocess.run(["xdotool","keyup","w"],check=True)
            subprocess.run(["xdotool","windowfocus","--sync",win],check=True)
            wait(lambda:seen(win,"Click to resume focused test","focus-loss"))
            key("w");time.sleep(.3);assert seen(win,"Step 1 / 6","still-step1")
            click(win,"Click to resume focused test","resume")
            wait(lambda:seen(win,"Listening · focused"))
            for index,ch in enumerate("wasd",start=2):
                key(ch);wait(lambda:seen(win,f"Step {index} / 6",f"advance-{index}"))
            # Q appears twice. Both physical positions remain untested; OS Q
            # cannot cause either one to pass. Manual skip still advances.
            wait(lambda:seen(win,"Manual check required","duplicate"))
            key("q");time.sleep(.4);assert seen(win,"Step 5 / 6","duplicate-held")
            click(win,"Skip / unsure","skip");wait(lambda:seen(win,"Step 6 / 6","duplicate-next"))
            key("q");time.sleep(.4);assert seen(win,"Step 6 / 6","duplicate-last")
            click(win,"Review results","results-button");wait(lambda:seen(win,"Observed results","result"))
            assert seen(win,"4 observed","coverage")
            click(win,"Reset test","free-reset");wait(lambda:seen(win,"Step 1 / 6","free-start"))
            click(win,"Free typing","free-switch")
            wait(lambda:seen(win,"Listening · type a unique ordinary key","free-focus"))
            key("d");wait(lambda:seen(win,"1 observed","free-one"))
            key("q");time.sleep(.4);assert seen(win,"1 observed","free-duplicate")
            # Manual evidence is explicit, not automatic or hardware-confirmed.
            click(win,"Reset test","manual-reset");wait(lambda:seen(win,"Step 1 / 6","manual-start"))
            click(win,"Record no response","manual-no-response");wait(lambda:seen(win,"Step 2 / 6","manual-advance"))
            assert seen(win,"1 no response observed","manual-count")
            wait(lambda:seen(win,"Click to resume focused test","manual-resume-needed"))
            click(win,"Click to resume focused test","manual-resume")
            wait(lambda:seen(win,"Listening · focused","manual-listening"))
            # Advance via real keyboard to the duplicate. Its value still
            # cannot automatically identify one physical position; manual Works is explicit.
            for index,ch in enumerate("asd",start=3):
                key(ch);wait(lambda:seen(win,f"Step {index} / 6",f"manual-auto-{index}"))
            wait(lambda:seen(win,"Manual check required","manual-duplicate"))
            click(win,"Works","manual-works");wait(lambda:seen(win,"Step 6 / 6","manual-works-next"))
            assert seen(win,"4 observed","manual-works-count")
            # Narrow actual route retains explicit manual observation; duplicate
            # Q must still not auto-advance after resizing.
            subprocess.run(["xdotool","windowsize","--sync",win,"700","640"],check=True)
            wait(lambda:seen(win,"Step 6 / 6","narrow-manual"))
            assert seen(win,"1 no response observed","narrow-count")
            key("q");time.sleep(.4);assert seen(win,"Step 6 / 6","narrow-duplicate")
            subprocess.run(["xdotool","windowsize","--sync",win,"1120","900"],check=True)
            assert app.poll() is None
            # New ordinary route-level close icon: require exact tooltip
            # before clicking known top-right position; return to keyboard.
            subprocess.run(["xdotool","mousemove","--window",win,"1085","28"],check=True)
            wait(lambda:seen(win,"Close diagnostics","close-icon"))
            subprocess.run(["xdotool","click","1"],check=True)
            wait(lambda:seen(win,"Diagnostics","returned-to-keyboard") and seen(win,"Keyboard"))

            for line in (OUT/"calls.jsonl").read_text().splitlines():
                args=json.loads(line);assert args[0]=="--socket" and args[-1] in ("--layout","--watch")
        finally:
            if other is not None:other.terminate();other.wait()
            app.terminate()
            try:app.wait(5)
            except subprocess.TimeoutExpired:app.kill();app.wait()
print("Actual native focused OS matching WASD, duplicate Q held manual, focus loss and release elsewhere not recorded; no device scan or writes.")
