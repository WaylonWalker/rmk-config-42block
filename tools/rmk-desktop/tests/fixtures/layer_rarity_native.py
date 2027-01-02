#!/usr/bin/env python3
"""Actual sampled layer panel shows zero-sample configured layers honestly."""
import json,os,pathlib,re,shutil,subprocess,sys,tempfile,time
BIN=pathlib.Path(sys.argv[1]).resolve();OUT=pathlib.Path(sys.argv[2]).resolve();HERE=pathlib.Path(__file__).resolve().parent
OUT.mkdir(parents=True,exist_ok=True)
def cmd(*a,**kw):return subprocess.check_output(a,**kw)
def wait(fn,seconds=20):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        v=fn()
        if v:return v
        time.sleep(.2)
    raise AssertionError("Timed out awaiting actual sampled layer panel")
def ocr(win,name):
    p=OUT/(name+".png");subprocess.run(["import","-window",win,str(p)],check=True)
    all=[]
    for crop in [[],["-crop","1100x760+0+120","+repage"]]:
        px=cmd("convert",str(p),*crop,"-resize","200%","-colorspace","Gray","png:-")
        text=cmd("tesseract","stdin","stdout","--psm","11",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode();all.append(text)
    # Palette-aware exact label read from the same rendered image; capture the
    # left label column separately so timing-bar numbers do not interpose.
    if cmd("identify","-format","%wx%h",str(p)).decode()=="1120x900":
        px=cmd("convert",str(p),"-crop","270x900+180+0","+repage","-resize","300%","-colorspace","Gray","-negate","png:-")
        text=cmd("tesseract","stdin","stdout","--psm","6",input=px,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode();all.append(text)
    p.with_suffix(".txt").write_text("\n---\n".join(all))
    return re.sub(r"[^a-z0-9]","","".join(all).lower())
with tempfile.TemporaryDirectory(prefix="tmk-layer-rarity-") as t:
    root=pathlib.Path(t);(root/"runtime").mkdir(mode=0o700);(root/"home").mkdir()
    backend=root/"rmk-status";shutil.copyfile(HERE/"layer_rarity_backend.py",backend);backend.chmod(0o755)
    (root/"config/ticklemykeys").mkdir(parents=True,exist_ok=True)
    (root/"config/ticklemykeys/workbench-theme").write_text("graphite\n")
    env={**os.environ,"HOME":str(root/"home"),"XDG_RUNTIME_DIR":str(root/"runtime"),"XDG_CONFIG_HOME":str(root/"config"),"XDG_DATA_HOME":str(root/"data"),"DIAG_OS_CALLS":str(OUT/"calls.jsonl"),"TMK_REDUCE_MOTION":"1","TMK_NO_UPDATE_CHECK":"1"}
    with (OUT/"native.log").open("wb") as log:
        proc=subprocess.Popen([str(BIN),"--backend",str(backend),"--socket",str(root/"fixture.sock")],env=env,stdout=log,stderr=log)
        try:
            def locate():
                lines=[x for x in cmd("xwininfo","-root","-tree").decode().splitlines() if "TMK · Device Workbench" in x]
                if not lines:return None
                win=lines[0].split()[0]
                if subprocess.run(["xdotool","windowfocus","--sync",win],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode:return None
                return win
            win=wait(locate)
            wait(lambda:any(x in ocr(win,"initial") for x in ("noverifieddiagnosticfixturecaseoutline","caseoutlineunavailable")),35)
            subprocess.run(["python3",str(HERE/"click_legacy_fixture_text.py"),win,str(OUT/"history-click.png"),"WPM history"],check=True)
            time.sleep(.8)
            subprocess.run(["xdotool","mousemove","--window",win,"900","770"],check=True)
            def panel():
                seen=ocr(win,"layer-panel")
                if all(s in seen for s in ["layertime","neversampled","auxiliary","notobservedinthissampledwindow"]):return True
                subprocess.run(["xdotool","click","--repeat","2","5"],check=True);return False
            wait(panel,35)
            assert proc.poll() is None
            for line in (OUT/"calls.jsonl").read_text().splitlines():
                a=json.loads(line);assert a[0]=="--socket" and a[-1] in ("--layout","--watch")
        finally:
            proc.terminate()
            try:proc.wait(5)
            except subprocess.TimeoutExpired:proc.kill();proc.wait()
print("Actual layer panel includes all configured layers and sampled-window absence; no key event/matrix scan.")
