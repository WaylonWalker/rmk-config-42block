#!/usr/bin/env python3
"""Disposable real X11 test of actual remembered-board lock failure.

Run under Xvfb with the exact 0877 native binary. No real device, owner service,
user profile, or production filesystem is used. The actual worker (unmodified)
must time out on our private registry flock, then permit one visible Retry or
Cancel. All clicks come from exact rendered text in fresh screenshots.
"""
import csv, fcntl, hashlib, io, json, os, subprocess, sys, tempfile, time
from collections import defaultdict
from pathlib import Path
from PIL import Image, ImageOps

BIN=Path(sys.argv[1]).resolve(strict=True)
OUT=Path(sys.argv[2]).resolve();OUT.mkdir(parents=True,exist_ok=True)
IDENTITY={"product":"offline-fixture","link":{"transport":"usb","serial":"rynk:rename-test"}}
SOURCE="0877c7170c443bbb3f24c0831f2610ab58ffb20d"

def run(*args,**kw):return subprocess.check_output(args,**kw)
def private(path,data):
    with os.fdopen(os.open(path,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600),"wb") as f:f.write(data)
def memory_hash(path,label):
    data=path.read_bytes()
    assert json.loads(data)=={"schema_version":1,"boards":[{"identity":IDENTITY,"label":label}]}
    return hashlib.sha256(data).hexdigest()

def ocr_lines(image,origin,scale,invert,psm):
    g=ImageOps.autocontrast(image.convert("L"))
    if invert:g=ImageOps.invert(g)
    g=g.resize((g.width*scale,g.height*scale),getattr(Image,"Resampling",Image).LANCZOS)
    png=io.BytesIO();g.save(png,format="PNG")
    tsv=run("tesseract","stdin","stdout","--psm",str(psm),"tsv",input=png.getvalue(),
            stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
    lines=defaultdict(list)
    for r in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
        if r.get("level")=="5" and r.get("text","").strip():lines[tuple(r[k] for k in ("block_num","par_num","line_num"))].append(r)
    return lines.values()

def hits(lines,phrase,y,scale):
    words=phrase.casefold().split();found=[]
    for line in lines:
        for i in range(len(line)-len(words)+1):
            group=line[i:i+len(words)]
            if [r["text"].strip().casefold() for r in group]!=words:continue
            x1=min(int(r["left"]) for r in group);x2=max(int(r["left"])+int(r["width"]) for r in group)
            y1=min(int(r["top"]) for r in group);y2=max(int(r["top"])+int(r["height"]) for r in group)
            found.append((round((x1+x2)/(2*scale)),y+round((y1+y2)/(2*scale))))
    return found

class UI:
    def __init__(self,process):
        self.process=process
        end=time.monotonic()+15
        while time.monotonic()<end:
            assert process.poll() is None
            try:
                windows=run("xdotool","search","--onlyvisible","--name","TMK.*Device Workbench").split()
                if len(windows)==1:self.window=windows[0].decode();break
            except subprocess.CalledProcessError:pass
            time.sleep(.2)
        else:raise AssertionError("No unique Workbench window")
        run("xdotool","windowfocus","--sync",self.window)
    def screenshot(self,name):
        assert self.process.poll() is None
        path=OUT/(name+".png")
        run("import","-window",self.window,str(path))
        with Image.open(path) as im:return im.convert("RGB")
    def find(self,name,phrases,pair=False,field=None):
        end=time.monotonic()+55
        while time.monotonic()<end:
            im=self.screenshot(name);w=min(204,im.width);h=im.height
            for y,bottom in [(0,min(h,380)),(0,h)]+[(i,min(h,i+240)) for i in range(45,h-80,100)]:
                crop=im.crop((0,y,w,bottom))
                for scale in (3,5):
                    for invert in (True,False):
                        for psm in (6,11):
                            lines=list(ocr_lines(crop,(0,y),scale,invert,psm))
                            observed=[hits(lines,p,y,scale) for p in phrases]
                            if not all(observed):continue
                            if pair:
                                # The inline warning also contains Try again
                                # and Cancel; only a side-by-side button row qualifies.
                                rows=[(a,b) for a in observed[0] for b in observed[1] if abs(a[1]-b[1])<=7 and 30<=b[0]-a[0]<=125]
                                if len(rows)!=1:continue
                                a,b=rows[0]
                                if field:self.check_field(name+"-field",field)
                                return a,b
                            if all(len(x)==1 for x in observed):return tuple(x[0] for x in observed)
            time.sleep(.2)
        raise AssertionError(f"Exact visible control missing: {phrases}; field={field}")
    def move(self,p):run("xdotool","mousemove","--window",self.window,str(p[0]),str(p[1]))
    def click(self,p):
        self.move(p);run("xdotool","mousedown","1");time.sleep(.12);run("xdotool","mouseup","1")
    def verify_hover_label(self,image,pos,phrase):
        # A tooltip can break full-rail OCR after hover. Use only the
        # actual previously located center and bounded control label crop;
        # exact text must still reappear in the fresh screenshot.
        width={"Rename":62,"Save":54,"Cancel":60,"Try again":78}[phrase]
        x,y=pos
        half=width//2-4
        crop=image.crop((max(0,x-half),max(0,y-10),min(image.width,x+half+1),min(image.height,y+11)))
        for invert in (True,False):
            g=ImageOps.autocontrast(crop.convert("L"))
            if invert:g=ImageOps.invert(g)
            g=g.resize((g.width*6,g.height*6),getattr(Image,"Resampling",Image).LANCZOS)
            png=io.BytesIO();g.save(png,format="PNG")
            raw=run("tesseract","stdin","stdout","--psm","7",input=png.getvalue(),stderr=subprocess.DEVNULL,
                    env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
            if " ".join(raw.split()).casefold()==phrase.casefold():return True
        return False
    def verified_click(self,name,phrases,which=0,pair=False,field=None):
        first=self.find(name,phrases,pair,field);self.move(first[which]);time.sleep(.15)
        hovered=self.screenshot(name+"-hover")
        # Verify each visible action at the same observed position; never
        # retry an actual click, use a guessed coordinate or click a tooltip.
        assert all(self.verify_hover_label(hovered,first[i],phrase) for i,phrase in enumerate(phrases)),f"Exact hovered label changed: {phrases}"
        self.click(first[which])
    def locate_field(self,name,action_y):
        # Find an actual long field border immediately above the observed
        # Save/Cancel row; never type at a guessed or title OCR coordinate.
        im=self.screenshot(name);edges=[]
        for y in range(max(0,action_y-75),action_y-10):
            start=None
            for x in range(7,195):
                p=im.getpixel((x,y));bright=min(p)>=70 and max(p)>=110
                if bright and start is None:start=x
                if (not bright or x==194) and start is not None:
                    end=x if bright else x-1
                    if end-start+1>=110:edges.append((y,start,end))
                    start=None
        pairs=[(a,b) for a in edges for b in edges if 15<=b[0]-a[0]<=30 and abs(a[1]-b[1])<=4 and abs(a[2]-b[2])<=4]
        assert pairs and max(a[0] for a,b in pairs)-min(a[0] for a,b in pairs)<=3,"Unique editor border not found"
        a,b=max(pairs,key=lambda q:min(q[0][2]-q[0][1],q[1][2]-q[1][1]))
        self.draft_rect=(max(a[1],b[1])+2,a[0]+2,min(a[2],b[2])-1,b[0]-1)
        assert self.draft_rect[2]-self.draft_rect[0]>=110
    def check_field(self,name,expected):
        # The same exact rendered editor stays above the worker progress/
        # recovery controls. Match its text independently of button OCR;
        # the blinking caret must never cause an approximate text match.
        for i,delay in enumerate((0,.17,.43,.29,.67,.11)):
            time.sleep(delay);im=self.screenshot(name+f"-{i}");crop=im.crop(self.draft_rect)
            for invert in (True,False):
                g=ImageOps.autocontrast(crop.convert("L"))
                if invert:g=ImageOps.invert(g)
                g=g.resize((g.width*6,g.height*6),getattr(Image,"Resampling",Image).LANCZOS)
                png=io.BytesIO();g.save(png,format="PNG")
                raw=run("tesseract","stdin","stdout","--psm","7",input=png.getvalue(),stderr=subprocess.DEVNULL,
                        env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
                if " ".join(raw.split())==expected:
                    crop.save(OUT/(name+"-exact-crop.png"))
                    return
        raise AssertionError(f"Exact visible draft field did not match {expected}")
    def draft(self,name,old,new):
        self.verified_click(name+"-rename",["Rename"])
        a,b=self.find(name+"-editor",["Save","Cancel"],True)
        self.locate_field(name+"-editor-border",a[1])
        self.check_field(name+"-before",old)
        x1,y1,x2,y2=self.draft_rect
        self.click(((x1+x2)//2,(y1+y2)//2));run("xdotool","key","--clearmodifiers","ctrl+a")
        run("xdotool","type","--clearmodifiers","--delay","20",new)
        self.check_field(name+"-typed",new)
        self.find(name+"-editor-ready",["Save","Cancel"],True)

def main():
    with tempfile.TemporaryDirectory(prefix="tmk-nickname-lock-") as tmp:
        root=Path(tmp);config=root/"config";runtime=root/"runtime";home=root/"home";data=root/"data";cache=root/"cache"
        for p in (config,runtime,home,data,cache):p.mkdir(mode=0o700)
        store=config/"ticklemykeys/rmk/remembered";store.mkdir(mode=0o700,parents=True)
        (config/"ticklemykeys/workbench-theme").write_text("graphite\n")
        memory=store/"boards-v1.json";lock=store/"boards-v1.lock"
        private(memory,(json.dumps({"schema_version":1,"boards":[{"identity":IDENTITY,"label":"Original Sam"}]})+"\n").encode())
        private(lock,b"");original=memory_hash(memory,"Original Sam")
        status=root/"rmk-status";owner=root/"tmk-rmk-owner"
        status.write_text("""#!/bin/sh
printf 'status %s\\n' "$*" >> "$AUTOSCAN_FIXTURE/argv.log"
case "$*" in
 '--list'|'--list --transport usb'|'--list --transport ble') printf '%s\\n' '{"devices":[],"errors":[]}' ;;
 *) exit 12 ;;
esac
""")
        owner.write_text("""#!/bin/sh
printf 'owner %s\\n' "$*" >> "$AUTOSCAN_FIXTURE/argv.log"
case "$*" in
 list) printf '%s\\n' '{"profiles":[],"service_available":true}' ;;
 status) printf '%s\\n' '{"configured":false,"profile_id":"default","active":false,"enabled":false,"service_available":true}' ;;
 *) exit 12 ;;
esac
""")
        for p in (status,owner):p.chmod(0o700)
        env={**os.environ,"HOME":str(home),"XDG_CONFIG_HOME":str(config),"XDG_RUNTIME_DIR":str(runtime),
             "XDG_DATA_HOME":str(data),"XDG_CACHE_HOME":str(cache),"TMK_NO_UPDATE_CHECK":"1","AUTOSCAN_FIXTURE":str(root)}
        with (OUT/"native.log").open("wb") as log:
            process=subprocess.Popen([str(BIN),"--backend",str(status)],env=env,stdout=log,stderr=subprocess.STDOUT)
            try:
                ui=UI(process);ui.find("original",["Original Sam","Rename","Forget"])
                ui.draft("retry","Original Sam","Retry Sam")
                with lock.open("r+b") as held:
                    fcntl.flock(held,fcntl.LOCK_EX|fcntl.LOCK_NB)
                    ui.verified_click("retry-save",["Save","Cancel"],0,True,"Retry Sam")
                    ui.find("retry-failed",["Try again","Cancel"],True,"Retry Sam")
                    assert memory_hash(memory,"Original Sam")==original
                    fcntl.flock(held,fcntl.LOCK_UN)
                time.sleep(1.2);assert memory_hash(memory,"Original Sam")==original
                ui.verified_click("retry-explicit",["Try again","Cancel"],0,True,"Retry Sam")
                deadline=time.monotonic()+8
                while time.monotonic()<deadline:
                    try:saved=memory_hash(memory,"Retry Sam");break
                    except AssertionError:time.sleep(.15)
                else:raise AssertionError("Explicit retry did not persist exact record")
                ui.find("retry-persisted",["Retry Sam","Rename","Forget"])
                ui.draft("cancel","Retry Sam","Discard Draft")
                with lock.open("r+b") as held:
                    fcntl.flock(held,fcntl.LOCK_EX|fcntl.LOCK_NB)
                    ui.verified_click("cancel-save",["Save","Cancel"],0,True,"Discard Draft")
                    ui.find("cancel-failed",["Try again","Cancel"],True,"Discard Draft")
                    assert memory_hash(memory,"Retry Sam")==saved
                    fcntl.flock(held,fcntl.LOCK_UN)
                time.sleep(1.2);assert memory_hash(memory,"Retry Sam")==saved
                ui.verified_click("cancel-explicit",["Try again","Cancel"],1,True,"Discard Draft")
                ui.find("cancelled-persisted",["Retry Sam","Rename","Forget"])
                assert memory_hash(memory,"Retry Sam")==saved
                calls=(root/"argv.log").read_text().splitlines()
                assert calls and all(c in {"owner list","owner status","status --list","status --list --transport usb","status --list --transport ble"} for c in calls),calls
                (OUT/"receipt.json").write_text(json.dumps({"schema":"tmk.nickname-recovery.actual-fixture.v1","source":SOURCE,
                    "actual_worker_lock_failure":True,"record_identity":IDENTITY,"original_file_sha256":original,"saved_file_sha256":saved,
                    "explicit_retry_saved":True,"explicit_cancel_preserved":True,"no_automatic_retry":True,
                    "only_synthetic_read_calls":True,"device_writes":False,"owner_mutation":False},indent=2)+"\n")
            finally:
                process.terminate()
                try:process.wait(timeout=8)
                except subprocess.TimeoutExpired:process.kill();process.wait()
                if (root/"argv.log").exists():(OUT/"synthetic-argv.log").write_bytes((root/"argv.log").read_bytes())

if __name__=="__main__":main()
