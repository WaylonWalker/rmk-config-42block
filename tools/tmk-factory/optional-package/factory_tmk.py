#!/usr/bin/env -S python3 -I -B
"""Isolated optional TMK local source builder. No device or installer capability."""
import argparse,hashlib,json,os,pathlib,sys
ROOT=pathlib.Path(__file__).resolve(strict=True).parent
EXPECTED_MANIFEST="__TMK_FACTORY_MANIFEST_SHA256__"
FACTORY_SOURCE="e154f33935f35d63500293ee8d9d25aa06f1c1d7"
MEMBERS={"tmk-factory-tool","README.md","factory/SKILL.md","factory/tmk_factory.py","factory/tmk_factory_build.py","factory/tmk_factory_cli.py",
         "factory/template/Cargo.toml","factory/template/Cargo.lock","factory/template/src/main.rs","factory/template/build.rs",
         "factory/template/rust-toolchain.toml","factory/template/.cargo/config.toml","factory/template/memory.x"}
def need(ok,msg):
    if not ok:raise ValueError(msg)
def sha(raw):return hashlib.sha256(raw).hexdigest()
def unique(pairs):
    out={}
    for k,v in pairs:
        need(k not in out,"Duplicate package manifest key");out[k]=v
    return out
def package():
    need(sys.version_info>=(3,11),"Python 3.11+ is required for the local source tools")
    p=ROOT/"manifest.json"
    need(p.is_file() and not p.is_symlink() and p.stat().st_size<=131072,"Missing safe package manifest")
    raw=p.read_bytes();need(sha(raw)==EXPECTED_MANIFEST,"Optional factory package manifest checksum mismatch")
    value=json.loads(raw,object_pairs_hook=unique)
    need(value["schema"]=="tmk.factory-source-preview-package.v1" and value["factory_source_commit"]==FACTORY_SOURCE and value["flash_authority"] is False and value["device_access"] is False,"Package scope mismatch")
    files=value["files"];need(isinstance(files,dict) and set(files)==MEMBERS,"Package member inventory differs")
    paths=list(ROOT.rglob("*"))
    need(not any(x.is_symlink() or not(x.is_dir() or x.is_file()) for x in paths),"Unexpected path type in optional factory package")
    expected_dirs={str(pathlib.Path(name).parent) for name in MEMBERS if "/" in name}
    expected_dirs|={str(pathlib.Path(p).parent) for p in list(expected_dirs) if "/" in p}
    need({str(x.relative_to(ROOT)) for x in paths if x.is_dir()}==expected_dirs,"Unexpected directory in optional factory package")
    actual={str(x.relative_to(ROOT)) for x in paths if x.is_file()}
    need(actual==MEMBERS|{"tmk","manifest.json","SHA256SUMS"},"Unexpected files in optional factory package; save projects outside tool folder")
    for name,item in files.items():
        path=ROOT/name
        need(path.is_file() and not path.is_symlink() and path.resolve(strict=True)==path and type(item["bytes"]) is int and 0<item["bytes"]<128*1024*1024 and path.stat().st_size==item["bytes"],"Invalid package member")
        need(sha(path.read_bytes())==item["sha256"],"Optional factory package member checksum mismatch")
    return value

def factory_spec():
    source=["--source PINNED_CHECKOUT"];progress=["--progress-file NEW_FILE (before subcommand)"]
    rows=[
        ("template",["template"],"read-public-template-receipt","verified-local-template",source),
        ("new",["new","NEW_FILE"],"write-local-draft","explicit-new-file",[]),
        ("seal",["seal","BODY_FILE","NEW_RECIPE"],"write-local-recipe","explicit-new-file",[]),
        ("validate",["validate","RECIPE","--complete"],"sensitive-read","explicit-local-file",[]),
        ("inspect",["inspect","RECIPE"],"sensitive-read","explicit-local-file",[]),
        ("doctor",["doctor"],"read-local-toolchain","local-toolchain",[]),
        ("stage",["stage","RECIPE","--output","NEW_DIR"],"write-local-source","explicit-local-directories",source),
        ("plan",["plan","STAGED_DIR"],"read-local-source","explicit-local-directory",[]),
        ("prepare",["prepare","RECIPE","--output","NEW_DIR","--cache","PRIVATE_CACHE"],"explicit-local-source-build","explicit-local-directories",source+["--offline"]),
        ("build",["build","STAGED_DIR","--cache","PRIVATE_CACHE"],"explicit-local-source-build","explicit-local-directories",["--offline"])]
    return [{"id":"factory."+key,"argv":["tmk","factory",*argv],"access":access,"scope":scope,"optional_flags":progress+opt} for key,argv,access,scope,opt in rows]

def schema():
    return {"schema":"tmk.agent.command-registry.v1","platform":"linux","package_scope":"optional-local-source-only","device_access":False,
        "flash_authority":False,"factory_source_template":{"packaged_verified":True,"flash_authority":False},
        "operations":[{"id":"gui","argv":["tmk","gui"],"access":"explicit-local-ui","scope":"source-only","optional_flags":["--recipe ABSOLUTE_LOCAL_FILE"]},
          {"id":"skill.show","argv":["tmk","skill","show"],"access":"read","scope":"package","optional_flags":[]},*factory_spec()],
        "unimplemented":["devices","status","events","owner","enroll","config.write","flash","uf2","install","update","upgrade","uninstall","rollback","raw_key_events","service"],
        "note":"Exact local source recipe build only. No hardware claims, transfer, stable install changes, auto tool installation or background compilation."}

def parser():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version",action="store_true");p.add_argument("--version-json",action="store_true");p.add_argument("--skill",action="store_true")
    sub=p.add_subparsers(dest="command")
    s=sub.add_parser("schema",help="Read exact optional source command registry");s.add_argument("--json",action="store_true")
    g=sub.add_parser("gui",help="Open local factory GUI, never a hardware configurator");g.add_argument("--recipe",type=pathlib.Path)
    k=sub.add_parser("skill");k.add_argument("action",choices=["show"])
    f=sub.add_parser("factory",help="Compile reviewed local source only");f.add_argument("--progress-file",type=pathlib.Path)
    cmds=f.add_subparsers(dest="factory_command",required=True)
    for name,desc in (("template","Verify built-in public source template"),("new","Create private draft"),("seal","Seal reviewed recipe body"),
        ("validate","Validate sealed recipe"),("inspect","Read private recovery recipe"),("doctor","Check installed pinned tools, no install"),("stage","Stage source"),("plan","Review exact local build plan"),
        ("prepare","Stage and compile source"),("build","Compile staged source")):
        a=cmds.add_parser(name,help=desc)
        if name=="new":a.add_argument("output",type=pathlib.Path)
        if name=="seal":a.add_argument("input",type=pathlib.Path);a.add_argument("output",type=pathlib.Path)
        if name in ("validate","inspect","stage","prepare"):a.add_argument("project",type=pathlib.Path)
        if name=="validate":a.add_argument("--complete",action="store_true")
        if name in ("template","stage","prepare"):a.add_argument("--source",type=pathlib.Path)
        if name in ("stage","prepare"):a.add_argument("--output",required=True,type=pathlib.Path)
        if name in ("plan","build"):a.add_argument("source",type=pathlib.Path)
        if name in ("prepare","build"):a.add_argument("--cache",required=True,type=pathlib.Path);a.add_argument("--offline",action="store_true")
    return p

def dispatch_factory(a):
    args=[]
    if a.progress_file:args.extend(["--progress-file",str(a.progress_file)])
    args.append(a.factory_command)
    if a.factory_command=="new":args.append(str(a.output))
    elif a.factory_command=="seal":args.extend([str(a.input),str(a.output)])
    elif a.factory_command in ("inspect","validate","prepare","stage"):args.append(str(a.project))
    elif a.factory_command in ("plan","build"):args.append(str(a.source))
    if a.factory_command=="validate" and a.complete:args.append("--complete")
    if a.factory_command in ("template","prepare","stage") and a.source is not None:args.extend(["--source",str(a.source)])
    if a.factory_command in ("prepare","stage"):args.extend(["--output",str(a.output)])
    if a.factory_command in ("prepare","build"):
        args.extend(["--cache",str(a.cache)])
        if a.offline:args.append("--offline")
    os.execv(sys.executable,[sys.executable,"-B","-E","-s","-S",str(ROOT/"factory/tmk_factory_cli.py"),*args])

def main():
    p=parser();a=p.parse_args()
    try:
        value=package()
        if a.version or a.version_json:
            need(a.command is None and not a.skill and not(a.version and a.version_json),"Choose one action")
            if a.version:print("TMK Factory source preview "+FACTORY_SOURCE[:12])
            else:print(json.dumps({k:value[k] for k in ("schema","factory_source_commit","package_source_commit","platform","flash_authority","device_access")},sort_keys=True))
        elif a.skill or a.command=="skill":
            need(a.command in (None,"skill"),"Choose one action")
            print("Optional isolated factory package. Run ./tmk factory … from this folder; never the global stable tmk.\n")
            print((ROOT/"factory/SKILL.md").read_text(),end="")
        elif a.command=="schema":print(json.dumps(schema(),sort_keys=True))
        elif a.command=="factory":dispatch_factory(a)
        elif a.command=="gui":
            args=[str(ROOT/"tmk-factory-tool")]
            if a.recipe is not None:
                need(a.recipe.is_absolute() and ".." not in a.recipe.parts,"Choose an absolute local recipe path")
                args.extend(["--recipe",str(a.recipe)])
            os.execv(args[0],args)
        else:p.print_help()
        return 0
    except (OSError,ValueError,KeyError,TypeError) as e:
        print("Factory package HOLD: "+str(e),file=sys.stderr);return 2
if __name__=="__main__":raise SystemExit(main())
