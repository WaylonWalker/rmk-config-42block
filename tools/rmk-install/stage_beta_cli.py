#!/usr/bin/env python3
"""Stage read-only beta-local CLI into an explicit new per-tag archive root.

This is an authoring/build step only. It never reads an installed stable
current link, starts services, accesses hardware, installs files elsewhere,
or publishes archives. Run after copying native files but before SHA256SUMS.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import stat

HERE=Path(__file__).absolute().parent
POLICY=runpy.run_path(str(HERE/"beta_cli.py"))
LIMITS=POLICY["LIMITS"]
EXECUTABLES=POLICY["EXECUTABLES"]
def need(ok,message):
    if not ok:raise ValueError(message)
def raw(path,limit):
    info=path.lstat()
    need(stat.S_ISREG(info.st_mode) and info.st_uid==os.getuid() and info.st_nlink==1 and not info.st_mode&0o7022 and info.st_size<=limit,"Unsafe staging file")
    with path.open("rb") as f:data=f.read(limit+1)
    need(len(data)<=limit,"Oversized staging file");return data
def write_new(path,data,mode):
    fd=os.open(path,os.O_CREAT|os.O_EXCL|os.O_WRONLY|os.O_NOFOLLOW|os.O_CLOEXEC,mode)
    with os.fdopen(fd,"wb") as f:
        os.fchmod(f.fileno(),mode);f.write(data)
def stage(root,theme_desktop_sha256=None,theme_catalog_sha256=None):
    root=Path(root).absolute()
    info=root.lstat()
    need(stat.S_ISDIR(info.st_mode) and info.st_uid==os.getuid() and not info.st_mode&0o022,"Unsafe staging directory")
    source=raw(root/"SOURCE-COMMIT",128).decode("ascii").strip()
    version=raw(root/"VERSION",128).decode("ascii").strip()
    need(re.fullmatch(r"[0-9a-f]{40}",source) and POLICY["SEMVER"].fullmatch(version),"Invalid staging source/version")
    tag="tmk-workbench-beta-"+source[:12]
    need(root.name==tag,"Use exact per-tag staging directory")
    need(raw(root/"owner-inspect-source",1024*1024)==raw(HERE/"tmk-rmk-owner",1024*1024),"Beta owner source differs from reviewed CLI source")
    extras={"tmk":"beta_cli.py","tmk-beta-owner-read":"beta_cli.py","tmk-agent-source":"tmk",
            "keymap_inventory.py":"keymap_inventory.py","KEYMAP-INVENTORY.md":"KEYMAP-INVENTORY.md"}
    for name in (*extras,"BETA-CLI-MANIFEST.json","SHA256SUMS",POLICY["THEME_MARKER"]):
        need(not os.path.lexists(root/name),"Refusing to overwrite staged files")
    # Validate every existing base member before any copy.
    for path in root.iterdir():
        need(re.fullmatch(r"[A-Za-z0-9._@-]+",path.name),"Unexpected staging member name")
        raw(path,64*1024*1024)
    for name,limit in LIMITS.items():
        if name not in extras:
            raw(root/name,limit)
            need(bool((root/name).lstat().st_mode&0o111)==(name in EXECUTABLES),"Existing executable mode mismatch")
    theme_flags=(theme_desktop_sha256,theme_catalog_sha256)
    if any(flag is not None for flag in theme_flags):
        need(all(flag is not None for flag in theme_flags),"Theme staging requires exact desktop and catalog digests")
        need(POLICY["valid_sha"](theme_desktop_sha256) and theme_catalog_sha256==POLICY["THEME_CATALOG_SHA"],
             "Exact reviewed local theme catalog required")
        expected=POLICY["THEME_BASE_FILES"]-set(extras)-{"BETA-CLI-MANIFEST.json","SHA256SUMS"}
        need({p.name for p in root.iterdir()}==expected,"Theme-only staging requires exact ordinary flat base inventory")
        desktop=raw(root/"rmk-desktop",64*1024*1024)
        need(hashlib.sha256(desktop).hexdigest()==theme_desktop_sha256 and
             bool((root/"rmk-desktop").lstat().st_mode&0o111) and POLICY["theme_binary_valid"](desktop),
             "Theme feature desktop digest or catalog mismatch")
    for name,source_name in extras.items():
        write_new(root/name,raw(HERE/source_name,LIMITS[name]),0o755 if name in EXECUTABLES else 0o644)
    hashes={name:hashlib.sha256(raw(root/name,limit)).hexdigest() for name,limit in LIMITS.items()}
    manifest={"schema":"tmk.beta-cli.package.v1","source_commit":source,"tag":tag,
              "version":version,"wire_protocol":"0.4","files":hashes}
    write_new(root/"BETA-CLI-MANIFEST.json",(json.dumps(manifest,sort_keys=True,separators=(",",":"))+"\n").encode(),0o644)
    if theme_desktop_sha256 is not None:
        receipt={"schema":"tmk.theme.component.v1","component":POLICY["THEME_COMPONENT"],
                 "source_commit":source,"tag":tag,"desktop_sha256":theme_desktop_sha256,
                 "catalog_sha256":theme_catalog_sha256,"capability_marker":POLICY["THEME_FEATURE_MARKER"]}
        write_new(root/POLICY["THEME_MARKER"],(json.dumps(receipt,sort_keys=True,separators=(",",":"))+"\n").encode(),0o644)
    sums="".join(hashlib.sha256(raw(path,64*1024*1024)).hexdigest()+"  "+path.name+"\n" for path in sorted(root.iterdir()))
    write_new(root/"SHA256SUMS",sums.encode("ascii"),0o644)
    return {"tag":tag,"source_commit":source,"manifest_sha256":hashlib.sha256(raw(root/"BETA-CLI-MANIFEST.json",16384)).hexdigest(),"stage_only":True,"theme_preference_component":theme_desktop_sha256 is not None}
def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument("--directory",required=True,type=Path)
    parser.add_argument("--theme-desktop-sha256",help="Explicit exact theme-cli-lab desktop digest")
    parser.add_argument("--theme-catalog-sha256",help="Exact embedded shared theme catalog digest")
    args=parser.parse_args()
    try:print(json.dumps(stage(args.directory,args.theme_desktop_sha256,args.theme_catalog_sha256),sort_keys=True));return 0
    except (OSError,ValueError,TypeError) as err:print("Beta CLI staging refused: "+str(err));return 1
if __name__=="__main__":raise SystemExit(main())
