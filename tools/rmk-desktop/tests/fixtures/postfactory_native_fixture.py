#!/usr/bin/env python3
"""Actual synthetic X11 native factory UI fixture. No real board or UF2."""
import csv
import hashlib
import stat
import json
import pathlib
import subprocess
import sys
import time
import os

def run(*args):
    return subprocess.check_output(args,text=True).strip()

def capture(win,path):
    subprocess.run(["import","-window","root",str(path)],check=True)
    assert path.is_file() and path.stat().st_size>1000

def ocr(path,psm="11"):
    tsv=run("tesseract",str(path),"stdout","--psm",psm,"tsv")
    rows=list(csv.DictReader(tsv.splitlines(),delimiter="\t"))
    lines={}
    for r in rows:
        if r.get("text","").strip():
            key=(r["block_num"],r["par_num"],r["line_num"])
            lines.setdefault(key,[]).append(r)
    return list(lines.values())

def click_label(win,path,label,timeout=20):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        capture(win,path)
        wanted=label.split()
        # Use exact text under two OCR layout modes. PSM6 independently read
        # the lime Validate button as a decorative dash/underscore + label.
        for mode in ("11","6"):
            matches=[]
            for line in ocr(path,mode):
                for i in range(len(line)-len(wanted)+1):
                    selected=line[i:i+len(wanted)]
                    if [r["text"].strip("‘’'\"—–_|") for r in selected]==wanted:
                        matches.append(selected)
            if len(matches)==1:
                selected=matches[0]
                a=min(int(r["left"]) for r in selected);b=max(int(r["left"])+int(r["width"]) for r in selected)
                y=min(int(r["top"]) for r in selected);z=max(int(r["top"])+int(r["height"]) for r in selected)
                subprocess.run(["xdotool","mousemove",str((a+b)//2),str((y+z)//2),"click","1"],check=True)
                return
        time.sleep(.4)
    raise RuntimeError("Could not locate exact button: "+label)

def header_words(path,win):
    # Diagnose/capture the actual composited root. OCR-only crop expands
    # the status header; raw PNG is always retained untouched.
    geom=run("xdotool","getwindowgeometry","--shell",win)
    g={k:int(v) for line in geom.splitlines() if "=" in line for k,v in [line.split("=",1)] if k in ("X","Y","WIDTH","HEIGHT")}
    width,height=g["WIDTH"],min(180,g["HEIGHT"])
    region=f"{width}x{height}+{g['X']}+{g['Y']}"
    for mode in ("6","11"):
        data=subprocess.check_output(["convert",str(path),"-crop",region,"+repage","-resize","300%","-colorspace","Gray","-negate","-contrast-stretch","2%x2%","png:-"])
        out=subprocess.check_output(["tesseract","stdin","stdout","--psm",mode],input=data,stderr=subprocess.DEVNULL).decode()
        yield " ".join(out.split())

def wait_text(win,path,phrase,seconds):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        capture(win,path)
        for mode in ("11","6"):
            words=" ".join(r["text"] for line in ocr(path,mode) for r in line)
            if phrase.lower() in words.lower():return
        for words in header_words(path,win):
            if phrase.lower() in words.lower():return
        time.sleep(.4)
    raise RuntimeError("Visible state not found: "+phrase)

def wait_rendered(win,path,phrase,seconds,log,require_visual=True,soft=False):
    """Require render-frame trace AND actual visible pixels. Keep cold proof
    running if only the intermediate compile screenshot is missing, then
    report a failing visual gate at the end (never claim it was visible)."""
    end=time.monotonic()+seconds
    seen_at=None;attempt=0;last=""
    window_path=path.with_name(path.stem+"-window.png")
    while time.monotonic()<end:
        if any(phrase in line for line in log.read_text(errors="replace").splitlines()
               if line.startswith("FACTORY RENDERED: ")):
            if seen_at is None:
                seen_at=time.monotonic()
                print("Actual render-frame label:",phrase,flush=True)
        if seen_at is None:
            time.sleep(.15)
            continue
        # Vary pointer coordinates, without clicking, only to synchronize
        # stale Xvfb/GL captures. Keep original full root capture and a second
        # actual window drawable capture; accept text from either.
        subprocess.run(["xdotool","mousemove","--window",win,str(12+attempt%17),str(12+attempt%17)],check=True)
        attempt+=1
        time.sleep(.2)
        capture(win,path)
        subprocess.run(["import","-window",win,str(window_path)],check=True)
        for capture_path in (window_path,path):
            for mode in ("11","6"):
                words=" ".join(r["text"] for line in ocr(capture_path,mode) for r in line)
                last=words
                if seen_at is not None and phrase.lower() in words.lower():
                    print("Actual visible native status:",phrase,flush=True)
                    return True
        if seen_at is not None:
            for words in header_words(path,win):
                last=words
                if phrase.lower() in words.lower():
                    print("Actual visible native status:",phrase,flush=True)
                    return True
            if soft and time.monotonic()-seen_at>15:
                print("Visual intermediate status HOLD:",phrase,"trace observed but pixels not verified",flush=True)
                return False
        time.sleep(.4)
    capture(win,path)
    if soft:
        print("Visual intermediate status HOLD:",phrase,"render trace seen:",seen_at is not None,flush=True)
        return False
    raise RuntimeError("Render/visible status not proven: "+phrase+"; trace "+str(seen_at is not None)+"; OCR: "+last)

def main(binary,repo,root,out):
    root.mkdir();out.mkdir()
    log=out/"native.log"
    scratch=root/"job-tmp";scratch.mkdir(mode=0o700)
    home=root/"home";home.mkdir(mode=0o700)
    data=home/".local/share";cache_base=home/".cache"
    factory=data/"ticklemykeys-factory";cache=cache_base/"ticklemykeys-factory"
    original_home=pathlib.Path.home()
    env={**os.environ,"TMPDIR":str(scratch),"TMK_FACTORY_SYNTHETIC_TRACE":"1","HOME":str(home),"XDG_DATA_HOME":str(data),"XDG_CACHE_HOME":str(cache_base),"RUSTUP_HOME":os.environ.get("RUSTUP_HOME",str(original_home/".rustup")),"CARGO_HOME":os.environ.get("CARGO_HOME",str(original_home/".cargo"))}
    with log.open("wb") as sink:
        proc=subprocess.Popen([str(binary),"--fixture",str(repo),str(root)],stdout=sink,stderr=sink,env=env)
        try:
            deadline=time.monotonic()+25
            while time.monotonic()<deadline:
                q=subprocess.run(["xdotool","search","--onlyvisible","--name","TMK Factory Source Preview"],capture_output=True,text=True)
                ids=q.stdout.split()
                if len(ids)==1 and "IsViewable" in run("xwininfo","-id",ids[0]):
                    win=ids[0];break
                assert proc.poll() is None
                time.sleep(.4)
            else:raise RuntimeError("Native preview window not mapped")
            subprocess.run(["xdotool","windowfocus",win],check=True)
            assert not factory.exists() and not cache.exists(), "construction wrote a managed factory path"
            click_label(win,out/"positions-before.png","Fill from wiring")
            click_label(win,out/"confirm-before.png","checked the actual")
            click_label(win,out/"draft-before.png","Save new draft")
            until=time.monotonic()+5
            while not list((factory/"drafts").glob("*.json")) and time.monotonic()<until:time.sleep(.1)
            drafts=list((factory/"drafts").glob("*.json"));assert len(drafts)==1
            first=drafts[0];first_raw=first.read_bytes();d=json.loads(first_raw)
            assert stat.S_IMODE(first.stat().st_mode)==0o600
            assert d["schema"]=="tmk.factory-ui-draft.v1" and d["draft"]["product"]=="factory-test"
            assert d["draft"]["direct_mode"] is True and d["draft"]["direct_low_active"] is True and d["draft"]["wiring_confirmed"] is True
            assert d["draft"]["positions"]=="0,0 0,2 1,0 1,1 2,1 2,2"
            click_label(win,out/"validate-before.png","Validate project")
            wait_rendered(win,out/"validated.png","Project validated",30,log,True)
            click_label(win,out/"recovery-before.png","Save recovery recipe")
            until=time.monotonic()+5
            while not list((factory/"recipes").glob("*.json")) and time.monotonic()<until:time.sleep(.1)
            recipes=list((factory/"recipes").glob("*.json"));assert len(recipes)==1
            first_recipe=recipes[0];first_recipe_raw=first_recipe.read_bytes();raw=json.loads(first_recipe_raw); body=raw["body"]
            assert raw["sha256"]==hashlib.sha256(json.dumps(body,ensure_ascii=True,sort_keys=True,separators=(",",":")).encode("ascii")).hexdigest()
            assert body["hardware_geometry"] is None and body["matrix"]=={"matrix_type":"direct_pin","direct_pin_low_active":True,"direct_pins":[["P1_06",None,"P1_11"],["P1_13","P1_15",None],[None,"P0_02","P0_29"]]}
            assert body["layout"]["positions"]==[[0,0],[0,2],[1,0],[1,1],[2,1],[2,2]] and body["keymap"]==[list("ABCDEF")]
            assert stat.S_IMODE(first_recipe.stat().st_mode)==0o600
            assert not any(x in body for x in ["serial","device_id","ble_bonds","flash_authority"])
            # egui OCR may render the ampersand as a separate glyph; exact label
            # is intentionally tested rather than clicking hard-coded positions.
            click_label(win,out/"prepare-before.png","Prepare & build")
            compile_visible=wait_rendered(win,out/"compiling.png","Compiling firmware source",90,log,True,soft=True)
            wait_rendered(win,out/"complete.png","Local source compiled",250,log,True)
            receipts=list((cache/"recipes").glob("*/*.receipt.json"))
            assert len(receipts)==1
            receipt=json.loads(receipts[0].read_text())
            assert receipt["build_status"]=="compiled-local-unqualified" and receipt["flash_authority"] is False
            assert receipt["dependency_lock"]["package_count"]==275 and receipt["offline_requested"] is False
            assert receipt["wiring_summary"]=={"mode":"direct_pin","rows":3,"cols":3,"populated_switches":6,"holes":3,"polarity":"active_low","physical_wiring_verified":False,"flash_authority":False}
            assert not list(root.rglob("*.uf2"))
            assert (cache/"cargo-home"/"registry").is_dir()
            sources=list((factory/"sources").iterdir());assert len(sources)==1 and (sources[0]/"source-receipt.json").is_file()
            assert stat.S_IMODE(factory.stat().st_mode)==0o700 and stat.S_IMODE(cache.stat().st_mode)==0o700
            assert not list(scratch.glob("tmk-factory-*")), "verified worker scratch must be deleted"
            assert not (data/"ticklemykeys/rmk").exists() and not (cache_base/"ticklemykeys/rmk").exists()
            click_label(win,out/"open-before.png","Open recovery recipe")
            wait_rendered(win,out/"recovered.png","Recovery recipe opened",30,log,True)
            print(json.dumps({"schema":"tmk.factory-native-ui-fixture.v1","actual_gui":True,"saved_draft":True,"recovery_saved_opened":True,"managed_paths_created_on_action":True,"explicit_direct_gpio_ui_verified":True,"compile_visual_verified":compile_visible,"validated":True,"compiled":True,"flash_authority":False,"elf_sha256":receipt["elf_sha256"]},sort_keys=True))
            (out/"visual-result.json").write_text(json.dumps({"compile_visual_verified":compile_visible,"completion_visual_verified":True,"recovery_visual_verified":True,"flash_authority":False},sort_keys=True)+"\n")
            assert compile_visible, "Intermediate compile progress was not visually verified; local build and recovery were proven separately"
        except Exception:
            print("Synthetic native trace:",log.read_text(errors="replace")[-12000:],file=sys.stderr)
            for job in sorted(scratch.glob("tmk-factory-*")):
                print("Synthetic job files:",[p.name for p in job.iterdir()],file=sys.stderr)
                for p in job.iterdir():
                    if p.suffix in (".err",".ndjson",".out") and p.is_file():
                        print(p.name,p.read_text(errors="replace")[-4000:],file=sys.stderr)
            raise
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:proc.wait(timeout=5)
                except subprocess.TimeoutExpired:proc.kill();proc.wait()
            print("Synthetic native trace (terminal):",log.read_text(errors="replace")[-12000:],file=sys.stderr)

if __name__=="__main__":
    main(*map(pathlib.Path,sys.argv[1:]))
