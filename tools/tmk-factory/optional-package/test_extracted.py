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
import shutil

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
                    if [r["text"].strip("‘’'\"—–_|").casefold() for r in selected]==[w.casefold() for w in wanted]:
                        matches.append(selected)
            if len(matches)==1:
                selected=matches[0]
                a=min(int(r["left"]) for r in selected);b=max(int(r["left"])+int(r["width"]) for r in selected)
                y=min(int(r["top"]) for r in selected);z=max(int(r["top"])+int(r["height"]) for r in selected)
                subprocess.run(["xdotool","mousemove",str((a+b)//2),str((y+z)//2),"click","1"],check=True)
                return
        subprocess.run(["xdotool","mousemove","--window",win,str(12+int(time.monotonic()*10)%4),"12"],check=True)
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
        subprocess.run(["xdotool","mousemove","--window",win,str(12+int(time.monotonic()*10)%4),"12"],check=True)
        time.sleep(.4)
    raise RuntimeError("Visible state not found: "+phrase)

def main(pkg,repo,root,out):
    root.mkdir(mode=0o700);out.mkdir()
    log=out/"native.log";scratch=root/"job-tmp";scratch.mkdir(mode=0o700)
    home=root/"home";home.mkdir(mode=0o700);data=home/".local/share";cache_base=home/".cache"
    factory=data/"ticklemykeys-factory";cache=cache_base/"ticklemykeys-factory";config=home/".config"
    original_home=pathlib.Path.home()
    env={**os.environ,"TMPDIR":str(scratch),"HOME":str(home),"XDG_DATA_HOME":str(data),"XDG_CACHE_HOME":str(cache_base),"XDG_CONFIG_HOME":str(config),
        "RUSTUP_HOME":os.environ.get("RUSTUP_HOME",str(original_home/".rustup")),"CARGO_HOME":os.environ.get("CARGO_HOME",str(original_home/".cargo"))}
    tmk=pkg/"tmk"
    def command(*args,code=0,tool=tmk):
        r=subprocess.run([str(tool),*map(str,args)],env=env,cwd=root,capture_output=True,text=True)
        assert r.returncode==code,(args,r.returncode,r.stderr[-5000:])
        return r.stdout
    schema=json.loads(command("schema","--json"))
    assert schema["package_scope"]=="optional-local-source-only" and schema["factory_source_template"]["packaged_verified"]
    source=json.loads(subprocess.check_output([sys.executable,"-B",str(repo/"tools/rmk-install/tmk"),"schema","--json"],text=True))
    a={x["id"]:x["argv"] for x in schema["operations"] if x["id"].startswith("factory.")}
    b={x["id"]:x["argv"] for x in source["operations"] if x["id"].startswith("factory.")}
    assert a==b and len(a)==10,"optional package factory routes differ from qualified source"
    receipt=json.loads(command("factory","template"));assert receipt["dependency_lock"]["package_count"]==275 and not receipt["flash_authority"]
    assert json.loads(command("factory","doctor"))["status"]=="toolchain-present"
    for args in (("devices",),("status",),("flash",),("uninstall",),("upgrade",),("owner",),("factory","flash"),("gui","--fixture")):
        command(*args,code=2)
    assert "Source-only" in command("skill","show")
    # Untampered source package is isolated; additional module names or
    # changed exact helper cannot run even a harmless operation.
    tampered=root/"tampered";shutil.copytree(pkg,tampered)
    (tampered/"factory"/"unexpected_module.py").write_text("raise SystemExit(9)\n")
    command("schema","--json",code=2,tool=tampered/"tmk")
    (tampered/"factory"/"unexpected_module.py").unlink()
    (tampered/"factory"/"tmk_factory.py").write_text("# changed\n")
    command("factory","new",root/"should-not-exist.json",code=2,tool=tampered/"tmk")
    assert not (root/"should-not-exist.json").exists()
    empty=root/"empty.json";command("factory","new",empty);assert stat.S_IMODE(empty.stat().st_mode)==0o600
    body={"schema":"tmk.factory-project.v1","base_source":"b7bfc341536534b39cb3c6bdeaca7bc186243cdc","rmk_commit":"c803cdf737f6f0b3395a7a0021434176a7009082",
        "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC-PACKAGE","name":"Synthetic package fixture"},
        "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
        "identity":{"product_name":"factory-test"},"matrix":{"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},
        "layout":{"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},"features":{"ble_profiles":3,"layer_capacity":2},
        "keymap":[["A","B","C"]],"hardware_geometry":None}
    src_body=root/"body.json";src_body.write_text(json.dumps(body));recipe=root/"recovery.json"
    command("factory","seal",src_body,recipe);assert json.loads(command("factory","inspect",recipe))["body"]==body
    assert not factory.exists() and not cache.exists()
    with log.open("wb") as sink:
        proc=subprocess.Popen([str(tmk),"gui","--recipe",str(recipe)],stdout=sink,stderr=sink,env=env,cwd=root)
        try:
            deadline=time.monotonic()+25
            while time.monotonic()<deadline:
                q=subprocess.run(["xdotool","search","--onlyvisible","--name","TMK Factory"],capture_output=True,text=True)
                ids=q.stdout.split()
                if len(ids)==1 and "IsViewable" in run("xwininfo","-id",ids[0]):
                    win=ids[0];break
                assert proc.poll() is None
                time.sleep(.4)
            else:raise RuntimeError("Packaged source-only GUI did not map")
            subprocess.run(["xdotool","windowfocus",win],check=True)
            wait_text(win,out/"package-initial.png","Create a DIY project",30)
            assert not factory.exists() and not cache.exists(),"GUI startup performed a factory action"
            click_label(win,out/"open-before.png","Open recovery recipe")
            wait_text(win,out/"package-recovered.png","Recovery recipe opened",30)
            assert not factory.exists() and not cache.exists()
            click_label(win,out/"wiring-before.png","checked the actual wiring and diode direction")
            click_label(win,out/"validate-before.png","Validate project")
            wait_text(win,out/"package-validated.png","Project validated",30)
            click_label(win,out/"prepare-before.png","Prepare & build")
            wait_text(win,out/"package-compiling.png","Compiling firmware source",120)
            wait_text(win,out/"package-complete.png","Local source compiled",280)
            receipts=list((cache/"recipes").glob("*/*.receipt.json"));assert len(receipts)==1
            actual=json.loads(receipts[0].read_text());assert actual["build_status"]=="compiled-local-unqualified" and not actual["flash_authority"]
            assert actual["layer_allocation"]["allocated_layers"]==2 and actual["layer_allocation"]["reserved_transparent_layers"]==1
            assert actual["dependency_lock"]["package_count"]==275 and actual["offline_requested"] is False
            sources=list((factory/"sources").iterdir());assert len(sources)==1
            assert not list(scratch.glob("tmk-factory-*")),"verified worker scratch retained"
            assert not list(home.rglob("*.uf2"))
            assert not (data/"ticklemykeys/rmk").exists() and not (config/"ticklemykeys/rmk").exists()
            (out/"native-receipt.json").write_text(json.dumps(actual,sort_keys=True)+"\n")
            warm=json.loads(command("factory","build",sources[0],"--cache",cache,"--offline"))
            assert warm["elf_sha256"]==actual["elf_sha256"] and warm["actual_cache_key"]==actual["actual_cache_key"]
            assert warm["offline_requested"] and not warm["root_rebuild_forced"] and not warm["flash_authority"]
            (out/"cli-warm-receipt.json").write_text(json.dumps(warm,sort_keys=True)+"\n")
            print(json.dumps({"schema":"tmk.optional-factory-package-fixture.v1","actual_extracted_gui":True,
                "startup_idle":True,"recipe_explicitly_opened":True,"actual_build":True,"gui_managed_source":True,
                "canonical_cli_warm_exact":True,"warm_elapsed_ms":warm["elapsed_ms"],"elf_sha256":warm["elf_sha256"],"flash_authority":False,
                "device_access":False,"stable_install_changes":False},sort_keys=True))
        except Exception:
            print("Native package trace:",log.read_text(errors="replace")[-7000:],file=sys.stderr)
            for job in sorted(scratch.glob("tmk-factory-*")):
                for p in job.iterdir():
                    if p.suffix in (".err",".ndjson",".out") and p.is_file():print(p.name,p.read_text(errors="replace")[-3000:],file=sys.stderr)
            raise
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:proc.wait(timeout=6)
                except subprocess.TimeoutExpired:proc.kill();proc.wait()

if __name__=="__main__":main(*map(pathlib.Path,sys.argv[1:]))
