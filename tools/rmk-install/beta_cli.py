#!/usr/bin/env python3
"""Beta-local TMK CLI: exact per-tag read-only owner and optional source-only factory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
import types

HERE=Path(__file__).absolute().parent
PROFILE=re.compile(r"(?:default|board-[0-9a-f]{12})")
SEMVER=re.compile(r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)")
MAX=1024*1024
LIMITS={
    "tmk":MAX,"tmk-beta-owner-read":MAX,"tmk-agent-source":MAX,
    "owner-inspect-source":MAX,"rmk-status":32*MAX,
    "SOURCE-COMMIT":128,"VERSION":128,
    "tmk-rmk-owner.service":65536,"tmk-rmk-owner@.service":65536,
    "keymap_inventory.py":65536,"KEYMAP-INVENTORY.md":65536,
}
EXECUTABLES={"tmk","tmk-beta-owner-read","rmk-status","owner-inspect-source"}
OPERATIONS={"version","schema","skill.reference","skill.show","devices","status","inspect",
            "layout.get","find","events","tui","behaviors.inspect","behaviors.inspect-usb",
            "behaviors.usb-devices","inventory","macro.references","config.inspect-binding",
            "config.inspect-layer"}
PATHS={("devices",),("status",),("inspect",),("layout",),("layout","get"),("find",),
       ("events",),("tui",),("inventory",),("macro",),("macro","references"),
       ("behaviors",),("behaviors","inspect"),("behaviors","usb-devices"),
       ("config",),("config","inspect-binding"),("config","inspect-layer")}
# Optional source-build component; ordinary archives never stage these paths.
FACTORY_PINS={
    "SKILL.md": "26ab4e03ef68930fe39d0d87185275100b05a3da61a6faeae2061bc4f94eb685",
    "template/.cargo/config.toml": "4553cf91867e69a4d3ce880acbb5557b9b3bf4ac1cf21db41fea4e14e1e8d559",
    "template/Cargo.lock": "27eeb948e43e7f0330d4dbcec6b0fe306193e6743a30d6243f1fede928e827a3",
    "template/Cargo.toml": "b6e8603960cac0267c17fffd7a204c9d2223e38663ad7144b84cbf1d772109eb",
    "template/build.rs": "167ceafc7b658f393e95de39c27ba683b5a3a51cfbc3c0c9037e9c26a8019206",
    "template/memory.x": "18df1e72208e15f63ca635ef09073ff7df6494308a4dff6be06873d48790f09e",
    "template/rust-toolchain.toml": "94a58e751bb8eb5d3b848bc81caedcdc780a00fd920d2d5dda1f5a33735a2d73",
    "template/src/main.rs": "c0a93352b44e08f05984f1078b75027515847f9a4a177b2a614ec322ac3e35c0",
    "tmk_factory.py": "576487fee09507cf05e37ee016827c96297ae7655c02f20b879cac30b8a0dd66",
    "tmk_factory_build.py": "163dadb9985f66c109e0c5947f95e5a2ad21ad80627f8be29e6d8f5745cb7a15",
    "tmk_factory_cli.py": "8a0a3281f162c96c0a1f273e194f964c080fd156e7a7c4370d22735f140a54ec"
}
FACTORY_OPERATIONS={"factory.template","factory.new","factory.seal","factory.validate","factory.inspect","factory.doctor","factory.stage","factory.plan","factory.prepare","factory.build"}
FACTORY_PATHS={("factory",)}|{("factory",name.split(".",1)[1]) for name in FACTORY_OPERATIONS}
FACTORY_NOTICE="\nOptional source-only factory component is verified. Use tmk factory doctor, template, new, seal, validate, inspect, stage, plan, prepare or build. Local private recipes/ELFs only; explicit dependency download on first build if needed. No owner access, flashing or package installation.\n"
SKILL="""TMK beta-local read-only agent contract

Use this exact per-tag executable, not a stable tmk on PATH. Start with schema --json.
Only listed operations are available. Ask the user to select a specific enrolled
profile or exact unowned USB product and serial. Keep serials/keymaps private.
Behavior inspection returns counts, not macro contents. Explicit USB inspection
may open a temporary read-only lease; success requires exact closure. Busy or
unknown connection: stop, do not take over or retry automatically.
No configuration writes, enrollment, service changes, stable upgrades, rollback,
uninstall, firmware flash, skill installation, or automatic fallback.
"""

def need(ok,message):
    if not ok: raise ValueError(message)

def owned(path,limit):
    with os.fdopen(os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_CLOEXEC|os.O_NONBLOCK),"rb") as f:
        s=os.fstat(f.fileno())
        need(stat.S_ISREG(s.st_mode) and s.st_uid==os.getuid() and s.st_nlink==1 and not s.st_mode&0o7022,"Unsafe beta file")
        need(s.st_size<=limit,"Oversized beta file")
        raw=f.read(limit+1)
        need(len(raw)<=limit,"Oversized beta file")
        return raw

def digest(raw):return hashlib.sha256(raw).hexdigest()

def check_dir(path):
    s=path.lstat()
    need(stat.S_ISDIR(s.st_mode) and s.st_uid==os.getuid() and not s.st_mode&0o022,"Unsafe beta directory")

def admission():
    home=Path(os.environ.get("HOME",""));data=Path(os.environ.get("XDG_DATA_HOME") or str(home/".local/share"))
    need(home.is_absolute() and data.is_absolute() and ".." not in data.parts,"Invalid beta data home")
    # Every existing ancestor must be a real directory; never follow symlinks.
    current=Path(data.anchor)
    for part in data.parts[1:]:
        current=current/part
        need(stat.S_ISDIR(current.lstat().st_mode),"Unsafe beta data path")
    check_dir(data)
    current=data
    for part in ("ticklemykeys","rmk","beta","releases"):
        current=current/part;check_dir(current)
    need(HERE.parent==current,"Run the explicit installed beta-local tmk path")
    check_dir(HERE)
    sums={}
    for line in owned(HERE/"SHA256SUMS",65536).decode("ascii").splitlines():
        m=re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9._@-]+)",line)
        need(m is not None and m[2] not in sums,"Malformed beta checksum manifest")
        sums[m[2]]=m[1]
    raw=owned(HERE/"BETA-CLI-MANIFEST.json",16384)
    need(sums.get("BETA-CLI-MANIFEST.json")==digest(raw),"Beta CLI manifest checksum mismatch")
    def unique(pairs):
        out={}
        for key,value in pairs:
            need(key not in out,"Duplicate beta manifest key");out[key]=value
        return out
    manifest=json.loads(raw,object_pairs_hook=unique)
    need(isinstance(manifest,dict) and set(manifest)=={"schema","source_commit","tag","version","wire_protocol","files"},"Malformed beta CLI manifest")
    source=manifest["source_commit"];version=manifest["version"]
    need(manifest["schema"]=="tmk.beta-cli.package.v1" and manifest["wire_protocol"]=="0.4" and isinstance(source,str) and re.fullmatch(r"[0-9a-f]{40}",source),"Unknown beta CLI package")
    need(isinstance(version,str) and SEMVER.fullmatch(version) and manifest["tag"]=="tmk-workbench-beta-"+source[:12] and HERE.name==manifest["tag"],"Beta source/tag/version mismatch")
    need(isinstance(manifest["files"],dict) and set(manifest["files"])==set(LIMITS),"Unexpected beta CLI manifest files")
    loaded={}
    for name,limit in LIMITS.items():
        member=owned(HERE/name,limit);h=digest(member)
        need(h==manifest["files"][name]==sums.get(name),"Beta CLI file checksum mismatch")
        need(bool((HERE/name).lstat().st_mode&0o111)==(name in EXECUTABLES),"Beta CLI executable mode mismatch")
        if name!="rmk-status":loaded[name]=member
    need(loaded["SOURCE-COMMIT"]==(source+"\n").encode() and loaded["VERSION"]==(version+"\n").encode(),"Beta source/version mismatch")
    return manifest,loaded,sums

def factory_admission(manifest,sums):
    """Return only an exact package-relative optional source component."""
    root=HERE/"factory"; marker=HERE/"FACTORY-COMPONENT.json"
    try:
        check_dir(root)
        raw=owned(marker,32768)
        need(sums.get(marker.name)==digest(raw),"Factory component manifest checksum mismatch")
        def unique(pairs):
            out={}
            for k,v in pairs:
                need(k not in out,"Duplicate factory component key");out[k]=v
            return out
        meta=json.loads(raw,object_pairs_hook=unique)
        need(set(meta)=={"schema","source_commit","tag","feature","desktop_sha256","files"}
             and meta["schema"]=="tmk.beta-factory-component.v1"
             and meta["source_commit"]==manifest["source_commit"] and meta["tag"]==manifest["tag"]
             and meta["feature"]=="factory-source-beta"
             and meta["files"]==FACTORY_PINS,"Factory component identity mismatch")
        # The explicit package stage records the actual feature-built binary,
        # and extraction gates qualify it separately. This is not physical authority.
        desktop=owned(HERE/"rmk-desktop",64*MAX)
        need(sums.get("rmk-desktop")==digest(desktop)==meta["desktop_sha256"]
             and bool((HERE/"rmk-desktop").lstat().st_mode&0o111),"Factory feature desktop mismatch")
        files=set();dirs=set()
        for base,subdirs,members in os.walk(root,followlinks=False):
            base=Path(base);check_dir(base)
            for sub in subdirs:
                child=base/sub;check_dir(child);dirs.add(child.relative_to(root).as_posix())
            for name in members:
                child=base/name;files.add(child.relative_to(root).as_posix())
        expected_dirs={p.as_posix() for member in FACTORY_PINS for p in Path(member).parents if p!=Path(".")}
        need(files==set(FACTORY_PINS) and dirs==expected_dirs,"Factory component inventory mismatch")
        for name,want in FACTORY_PINS.items():
            path=root/name
            need(digest(owned(path,131072))==want and not(path.lstat().st_mode&0o111),"Factory component file mismatch")
        return root
    except (OSError,ValueError,TypeError,KeyError):
        return None

def profile_args(args):
    return len(args)==2 and args[0]=="--profile" and PROFILE.fullmatch(args[1])

def bounded_number(value,ceiling):
    return re.fullmatch(r"[0-9]{1,3}",value) is not None and int(value)<=ceiling

def exact_owner_route(argv):
    if not argv:return False
    command,args=argv[0],argv[1:]
    if command in ("list","behavior-usb-devices"):return not args
    if command in ("status","layout","inventory"):return bool(profile_args(args))
    if command=="telemetry":return bool(profile_args(args) or len(args)==3 and args[-1]=="--watch" and profile_args(args[:2]))
    if command=="behaviors":
        if profile_args(args):return True
        return (len(args)==4 and args[0]=="--usb-device" and args[2]=="--serial" and
                0<len(args[1])<=128 and args[1].isprintable() and re.fullmatch(r"rynk:[!-~]{1,27}",args[3]) is not None)
    if command=="macro-references":
        return (len(args)==6 and profile_args(args[:2]) and args[2]=="--slot" and
                bounded_number(args[3],254) and args[4]=="--limit" and bounded_number(args[5],500) and int(args[5])>=1)
    if command=="binding-inspect":
        return len(args)==8 and profile_args(args[:2]) and args[2::2]==["--layer","--row","--col"] and all(bounded_number(v,255) for v in args[3::2])
    if command=="layer-inspect":return len(args)==4 and profile_args(args[:2]) and args[2]=="--layer" and bounded_number(args[3],255)
    return False

def read_owner(argv):
    need(exact_owner_route(argv),"Unsupported beta owner command; read-only exact selection required")
    os.execv(sys.executable,[sys.executable,"-I","-B",str(HERE/"owner-inspect-source"),*argv])

def read_cli(manifest,loaded,sums,argv):
    cli=types.ModuleType("tmk_beta_source");cli.__file__=str(HERE/"tmk-agent-source")
    sys.modules[cli.__name__]=cli
    exec(compile(loaded["tmk-agent-source"],cli.__file__,"exec"),cli.__dict__)
    cli.OWNER=HERE/"tmk-beta-owner-read"
    def owner_capabilities(files):
        aliases={"tmk":"tmk-agent-source","tmk-rmk-owner":"owner-inspect-source"}
        for name,limit in files.items():
            name=aliases.get(name,name)
            need(name in LIMITS and digest(owned(HERE/name,min(limit,LIMITS[name])))==manifest["files"][name],"Beta owner capability not admitted")
    cli.check_owner_capability_package=owner_capabilities
    def no_management(*_args,**_kwargs):raise ValueError("Stable management unavailable in the optional beta")
    cli.checked_local_release=no_management;cli.run_management=no_management
    cli.run_skill_install=no_management
    cli.skill_available=lambda:False
    cli.firmware_available=lambda _files:False
    factory=factory_admission(manifest,sums)
    # Never use the canonical source-checkout/adjacent fallback in an installed beta.
    cli.factory_bundle=lambda:factory
    operations=OPERATIONS|(FACTORY_OPERATIONS if factory else set())
    paths=PATHS|(FACTORY_PATHS if factory else set())
    parser,_=cli.parse([])
    children=parser._tmk_command_parsers
    def help_text():
        print("TMK Workbench beta · optional Linux read-only agent CLI")
        print("Use the explicit per-tag tmk path. Stable tmk and services are unchanged.")
        print("Commands: version, schema, skill show, completions, devices, status, inspect, layout get, find, events, tui, inventory, macro references, config inspect-binding, config inspect-layer, behaviors inspect, behaviors usb-devices")
        if factory:print("Optional: factory · local source build only")
        print("Run tmk help <command> for the selected command.")
    if not argv or argv==["--help"] or argv==["-h"] or argv==["help"]:
        help_text();return 0
    if argv in (["--version"],["-V"],["version"]):
        print(manifest["version"]);return 0
    if argv in (["--version-json"],["version","--json"]):
        print(json.dumps({k:v for k,v in manifest.items() if k!="files"},separators=(",",":")));return 0
    if argv in (["--skill"],["skill","show"]):
        print(SKILL+(FACTORY_NOTICE if factory else ""),end="");return 0
    if argv==["schema"] or argv==["schema","--json"]:
        schema=cli.native_schema()
        all_ids={x["id"] for x in schema["operations"]}
        admitted=[]
        for row in schema["operations"]:
            if row["id"] in operations:
                admitted.append({**row,"argv":[str(HERE/"tmk"),*row["argv"][1:]]})
        schema["operations"]=admitted
        schema["unavailable"]=sorted(set(schema["unavailable"])|(all_ids-operations))
        schema["factory_component"]={"admitted":bool(factory),"source_only":True,"flash_authority":False}
        schema["note"]="Optional beta-local package; exactly listed read-only owner and, when admitted, explicit local source-build operations. Stable package/service management and firmware writes are unavailable."
        print(json.dumps(schema,separators=(",",":")));return 0
    if len(argv)==2 and argv[0]=="completions" and argv[1] in ("bash","fish","zsh"):
        original=cli.completion_tree
        allowed={" ".join(x) for x in paths}
        parents={k for k in allowed if any(v.startswith(k+" ") for v in allowed)}|{""}
        tree={k:[t for t in values if k not in parents or t.startswith("-") or (" ".join(filter(None,(k,t))) in allowed)]
              for k,values in original(parser).items() if k in allowed or k==""}
        tree[""]=sorted(set(tree[""]+["version","schema","skill","help","completions"]))
        tree["version"]=["--json"];tree["schema"]=["--json"];tree["skill"]=["show"];tree["completions"]=["bash","fish","zsh"]
        # Preserve actual choices (e.g. tap/hold); only strip disallowed config operations.
        tree["config"]=["--help","-h","inspect-binding","inspect-layer"]
        cli.completion_tree=lambda *_args,**_kwargs:tree
        print(cli.shell_completions(parser,argv[1]),end="");return 0
    if argv[0]=="help":
        path=tuple(argv[1:])
        need(path in paths,"Unsupported beta help topic")
        if path in (("config",),):print("config inspect-binding or config inspect-layer");return 0
        children[path].print_help();return 0
    # Validate top-level and nested route BEFORE using the original parser;
    # its help includes operations not admitted by this optional package.
    top=argv[0];prefix=(top,)
    if top=="factory":
        need(factory is not None,"Exact source-only factory component is not admitted in this package")
        # Canonical parser only exposes the reviewed factory commands and bounds;
        # the top-level factory route cannot reach other CLI operations.
        cli.parse(argv)
        return cli.main(argv)
    if top in ("layout","macro","config","behaviors"):
        if len(argv)<2 or argv[1] in ("--help","-h"):
            need(prefix in paths,"Unsupported beta command")
            if top=="config":print("config inspect-binding or config inspect-layer");return 0
            children[prefix].print_help();return 0
        prefix=(top,argv[1])
    need(prefix in paths,"Unsupported beta command; no stable package or device writes")
    cli.parse(argv)
    return cli.main(argv)

def main():
    try:
        manifest,loaded,sums=admission()
        argv=sys.argv[1:]
        if Path(__file__).name=="tmk-beta-owner-read":return read_owner(argv)
        need(Path(__file__).name=="tmk","Unknown beta launcher")
        return read_cli(manifest,loaded,sums,argv)
    except (OSError,ValueError,TypeError,KeyError) as err:
        print("tmk beta: "+str(err),file=sys.stderr)
        return 1

if __name__=="__main__":sys.exit(main())
