#!/usr/bin/env python3
"""Beta-local TMK CLI: exact per-tag owner and optional local theme preference."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import stat
import subprocess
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

# This narrow variant is exactly the ordinary flat32 package plus one marker.
# The broad source/build and firmware-review optional components are not included.
THEME_BASE_FILES=frozenset("""README.md SOURCE-COMMIT VERSION rmk-desktop rmk-status
start-workbench.sh tmk-rmk-owner owner-inspect-source tmk-rmk-owner.service
tmk-rmk-owner@.service KEY-COURSE.md MATRIX-CHECK-SAM.md
SAM-GUARDED-USB-EDIT-BETA.md SAM-GUARDED-EXISTING-LAYERS.md
GUARDED-COMBO-REFERENCE-DETAILS.md SELECTED-USB-STALE-LEASE-RECOVERY.md
WAYLAND-RESPONSIVENESS.md ASSEMBLY-GUIDE.md SAM-ADVANCED-PRESERVE-COMBO.md
SAM-MOMENTARY-UNDO.md TAKE-CONTROL.md DIRECT-EDIT-TEARDOWN.md AUTO-DISCOVERY.md SHA256SUMS
BETA-CLI.md BEHAVIOR-CLI.md tmk tmk-beta-owner-read tmk-agent-source keymap_inventory.py
KEYMAP-INVENTORY.md BETA-CLI-MANIFEST.json""".split())
THEME_PACKAGE_FILES=THEME_BASE_FILES|{THEME_MARKER}
THEME_PACKAGE_EXECUTABLES={"rmk-desktop","rmk-status","start-workbench.sh","tmk-rmk-owner",
                           "owner-inspect-source","tmk","tmk-beta-owner-read"}

def theme_flat_inventory(root,sums):
    need(len(THEME_BASE_FILES)==32 and {p.name for p in root.iterdir()}==THEME_PACKAGE_FILES,
         "Unexpected theme-only package inventory")
    need(set(sums)==THEME_PACKAGE_FILES-{"SHA256SUMS"},"Theme-only root checksum inventory mismatch")
    for name in THEME_PACKAGE_FILES:
        st=(root/name).lstat()
        need(stat.S_ISREG(st.st_mode) and st.st_uid==os.getuid() and st.st_nlink==1
             and stat.S_IMODE(st.st_mode)==(0o755 if name in THEME_PACKAGE_EXECUTABLES else 0o644),
             "Unsafe theme-only package member")

def theme_binary_valid(data):
    return (data.startswith(b"\x7fELF") and THEME_FEATURE_MARKER.encode() in data
            and THEME_SCHEMA.encode() in data and THEME_CATALOG_SHA.encode() in data)

def theme_admission(manifest,sums):
    try:
        raw=owned(HERE/THEME_MARKER,16384)
        theme_flat_inventory(HERE,sums)
        need(sums.get(THEME_MARKER)==digest(raw),"Theme component marker checksum mismatch")
        meta=component_json(raw)
        need(type(meta) is dict and set(meta)=={"schema","component","source_commit","tag","desktop_sha256","catalog_sha256","capability_marker"}
             and meta["schema"]=="tmk.theme.component.v1" and meta["component"]==THEME_COMPONENT
             and meta["source_commit"]==manifest["source_commit"] and meta["tag"]==manifest["tag"]
             and meta["catalog_sha256"]==THEME_CATALOG_SHA and meta["capability_marker"]==THEME_FEATURE_MARKER
             and valid_sha(meta["desktop_sha256"]),
             "Theme component identity mismatch")
        desktop=owned(HERE/"rmk-desktop",64*MAX)
        need(digest(desktop)==meta["desktop_sha256"]==sums.get("rmk-desktop")
             and bool((HERE/"rmk-desktop").lstat().st_mode&0o111) and theme_binary_valid(desktop),
             "Theme feature executable mismatch")
        return meta
    except (OSError,ValueError,TypeError,KeyError):
        return None

def theme_args(argv):
    args=list(argv)
    machine=bool(args and args[-1]=="--json")
    if machine:args.pop()
    need(args and ((len(args)==1 and args[0] in ("list","get"))
         or (len(args)==2 and args[0]=="set" and THEME_KEY.fullmatch(args[1]))),
         "Use theme list/get/set KEY [--json]; choose a key from theme list")
    return args,machine

def theme_common():
    return {"schema":THEME_SCHEMA,"scope":"workbench-local","device_changes":False,
            "owner_changes":False,"catalog_sha256":THEME_CATALOG_SHA}

def theme_preference(p):
    need(type(p) is dict and set(p)=={"key","label","state"} and
         isinstance(p["key"],str) and THEME_KEY.fullmatch(p["key"]) and
         isinstance(p["label"],str) and 0<len(p["label"])<=128 and p["label"].isprintable() and
         p["state"] in ("default","saved","invalid","unavailable"),"Malformed theme preference")
    return p

def theme_response(raw,operation,returncode):
    need(len(raw)<=128*1024,"Oversized local theme response")
    d=component_json(raw);common=theme_common()
    need(type(d) is dict and all(k in d for k in common) and
         d["schema"]==common["schema"] and d["scope"]==common["scope"]
         and d["catalog_sha256"]==common["catalog_sha256"]
         and d["device_changes"] is False and d["owner_changes"] is False,
         "Unverified local theme response")
    keys=set(common)
    if returncode!=0:
        need(d.get("status") in ("refused","unverified") and type(d.get("reason")) is str
             and 0<len(d["reason"])<=200 and d["reason"].isprintable(),"Malformed local theme refusal")
        expected=keys|{"status","reason"}|({"changed"} if d["status"]=="unverified" else set())
        need(set(d)==expected and (d["status"]!="unverified" or d["changed"] is None),"Malformed local theme failure")
        return d
    if operation=="schema":
        need(set(d)==keys|{"operations","aliases","capability_marker"} and d["operations"]==["list","get","set"]
             and d["capability_marker"]==THEME_FEATURE_MARKER
             and d["aliases"]=={"markata-dark":"default-dark","markata-light":"default-light"},
             "Malformed local theme schema")
    elif operation=="list":
        need(set(d)==keys|{"themes","preference"} and type(d["themes"]) is list and 1<=len(d["themes"])<=256,
             "Malformed local theme list")
        pref=theme_preference(d["preference"]);seen={}
        for row in d["themes"]:
            need(type(row) is dict and set(row)=={"key","label"} and isinstance(row["key"],str) and
                 THEME_KEY.fullmatch(row["key"]) and row["key"] not in seen and isinstance(row["label"],str)
                 and 0<len(row["label"])<=128 and row["label"].isprintable(),"Malformed theme catalog row")
            seen[row["key"]]=row["label"]
        need(seen.get(pref["key"])==pref["label"],"Current preference not in verified theme list")
    elif operation=="get":
        need(set(d)==keys|{"preference"},"Malformed local theme read");theme_preference(d["preference"])
    elif operation=="set":
        need(set(d)==keys|{"status","preference"} and d["status"]=="saved" and
             theme_preference(d["preference"])["state"]=="saved","Unverified local theme save")
    else:raise ValueError("Unsupported local theme operation")
    return d

def theme_exec(meta,args):
    # Descriptor launch has exact verified bytes, never a second pathname,
    # shell, PATH helper, library injection, or desktop/owner fallback.
    path=HERE/"rmk-desktop";fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_CLOEXEC|os.O_NONBLOCK)
    try:
        before=os.fstat(fd)
        need(stat.S_ISREG(before.st_mode) and before.st_uid==os.getuid() and before.st_nlink==1
             and not before.st_mode&0o7022 and bool(before.st_mode&0o111) and before.st_size<=64*MAX,
             "Unsafe local theme executable")
        with os.fdopen(os.dup(fd),"rb") as f:data=f.read(64*MAX+1)
        after=os.fstat(fd)
        need((before.st_dev,before.st_ino,before.st_size,before.st_mtime_ns,before.st_ctime_ns)==
             (after.st_dev,after.st_ino,after.st_size,after.st_mtime_ns,after.st_ctime_ns) and
             len(data)==before.st_size and digest(data)==meta["desktop_sha256"] and theme_binary_valid(data),
             "Local theme executable changed")
        env={"HOME":os.environ["HOME"],"PATH":"/usr/bin:/bin","LC_ALL":"C"}
        if os.environ.get("XDG_CONFIG_HOME"):env["XDG_CONFIG_HOME"]=os.environ["XDG_CONFIG_HOME"]
        # Native early headless route validates its own private local config
        # path and atomic write. No system or terminal theme is changed.
        result=subprocess.run([f"/proc/self/fd/{fd}","--theme-pref",*args],pass_fds=(fd,),
                              cwd=HERE,env=env,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL,timeout=10,check=False)
        return result.returncode,theme_response(result.stdout,args[0],result.returncode)
    finally:os.close(fd)

def run_theme(meta,argv):
    args,machine=theme_args(argv)
    operation=args[0];started=False
    try:
        canonical=None
        if operation=="set":
            code,schema=theme_exec(meta,["schema"])
            need(code==0,"Local theme schema unavailable")
            canonical=schema["aliases"].get(args[1],args[1])
            started=True
        code,result=theme_exec(meta,args)
        if operation=="set" and code==0:
            need(result["preference"]["key"]==canonical,"Local theme selection was not verified")
    except (OSError,ValueError,KeyError,TypeError,subprocess.SubprocessError):
        code=1;result={**theme_common(),"status":"unverified" if started else "refused",
                      "reason":"Could not confirm the local theme save; inspect theme get before another explicit set." if started else
                               "Local theme component or preference unavailable."}
        if started:result["changed"]=None
    if machine:
        print(json.dumps(result,separators=(",",":"),allow_nan=False))
    elif code!=0:
        print(result["reason"],file=sys.stderr)
    elif operation=="list":
        p=result["preference"]
        print("Workbench theme · "+p["label"]+" ("+p["state"]+")")
        for row in result["themes"]:print(("* " if p["key"]==row["key"] else "  ")+row["key"]+" · "+row["label"])
        print("Terminal palette unchanged.")
    elif operation=="get":
        p=result["preference"];print(p["key"]+" · "+p["label"]+" ("+p["state"]+")")
    else:
        p=result["preference"];print("Workbench theme saved: "+p["label"]+" ("+p["key"]+"). Terminal palette unchanged.")
    return 0 if code==0 else 1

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
    theme=theme_admission(manifest,sums)
    parser,_=cli.parse([])
    children=parser._tmk_command_parsers
    def help_text():
        print("TMK Workbench beta · optional Linux read-only agent CLI")
        print("Use the explicit per-tag tmk path. Stable tmk and services are unchanged.")
        print("Commands: version, schema, skill show, completions, devices, status, inspect, layout get, find, events, tui, inventory, macro references, config inspect-binding, config inspect-layer, behaviors inspect, behaviors usb-devices")
        if theme:print("Local appearance: theme list, theme get, theme set KEY (Workbench only).")
        print("Run tmk help <command> for the selected command.")
    if not argv or argv==["--help"] or argv==["-h"] or argv==["help"]:
        help_text();return 0
    if argv in (["--version"],["-V"],["version"]):
        print(manifest["version"]);return 0
    if argv in (["--version-json"],["version","--json"]):
        print(json.dumps({k:v for k,v in manifest.items() if k!="files"},separators=(",",":")));return 0
    def schema_for():
        schema=cli.native_schema()
        all_ids={x["id"] for x in schema["operations"]}
        admitted=[]
        for row in schema["operations"]:
            if row["id"] in OPERATIONS:
                admitted.append({**row,"argv":[str(HERE/"tmk"),*row["argv"][1:]]})
        unavailable=set(schema["unavailable"])|(all_ids-OPERATIONS)|THEME_OPERATIONS
        if theme:
            for name,args,access in (
                ("theme.list",["theme","list","--json"],"read-local-theme-preference"),
                ("theme.get",["theme","get","--json"],"read-local-theme-preference"),
                ("theme.set",["theme","set","KEY","--json"],"explicit-local-preference-write"),
            ):
                admitted.append({"id":name,"argv":[str(HERE/"tmk"),*args],"access":access,
                                 "scope":"workbench-local","optional_flags":[]})
            unavailable-=THEME_OPERATIONS
            for row in admitted:
                if row["id"]=="skill.show":row["optional_flags"]=list(row["optional_flags"])+["--json"]
        schema["operations"]=admitted
        schema["unavailable"]=sorted(unavailable)
        schema["theme_component"]={"admitted":bool(theme),"scope":"workbench-local","device_changes":False,
                                  "owner_changes":False,"terminal_palette_changes":False}
        schema["note"]="Beta-local package; exactly listed read-only owner operations and, when admitted, explicit local theme preference. Stable package/service management and firmware writes are unavailable."
        return schema
    if argv in (["--skill"],["skill","show"]):
        print(SKILL,end="")
        if theme:
            print("\nVerified optional local Workbench theme preference. Use the absolute package-local path:")
            for row in schema_for()["operations"]:
                if row["id"] in THEME_OPERATIONS:print("  "+shlex.join(row["argv"]))
            print("Choose an exact key from list; get current preference; ask before an explicit local set. Do not retry uncertain saves. No keyboard, owner, OS or terminal configuration changes.")
        return 0
    if theme and argv==["skill","show","--json"]:
        schema=schema_for();print(json.dumps({"schema":"tmk.agent.skill.v1","source_commit":manifest["source_commit"],
            "tag":manifest["tag"],"entrypoint":str(HERE/"tmk"),"registry_argv":[str(HERE/"tmk"),"schema","--json"],
            "operations":schema["operations"],"unavailable":schema["unavailable"],"unimplemented":schema["unimplemented"],
            "component_status":{"theme":schema["theme_component"]},
            "optional_guides":{"theme":{"operations":["theme.list","theme.get","theme.set"],"output_schema":THEME_SCHEMA,
                                        "scope":"workbench-local","device_changes":False,"owner_changes":False,
                                        "terminal_palette_changes":False,
                                        "steps":["List exact keys; get current preference; ask before explicit local set.",
                                                 "An uncertain save requires get before another explicit set. No device/owner/system/terminal write."]}}},
            separators=(",",":"),allow_nan=False));return 0
    if argv==["schema"] or argv==["schema","--json"]:
        print(json.dumps(schema_for(),separators=(",",":")));return 0
    if len(argv)==2 and argv[0]=="completions" and argv[1] in ("bash","fish","zsh"):
        original=cli.completion_tree
        allowed={" ".join(x) for x in PATHS|(THEME_PATHS if theme else set())}
        parents={k for k in allowed if any(v.startswith(k+" ") for v in allowed)}|{""}
        tree={k:[t for t in values if k not in parents or t.startswith("-") or (" ".join(filter(None,(k,t))) in allowed)]
              for k,values in original(parser).items() if k in allowed or k==""}
        tree[""]=sorted(set(tree[""]+["version","schema","skill","help","completions"]))
        tree["version"]=["--json"];tree["schema"]=["--json"];tree["skill"]=["show"];tree["completions"]=["bash","fish","zsh"]
        # Preserve actual choices (e.g. tap/hold); only strip disallowed config operations.
        tree["config"]=["--help","-h","inspect-binding","inspect-layer"]
        if theme:
            tree[""]=sorted(set(tree[""]+["theme"]));tree["theme"]=["list","get","set"];tree["theme list"]=["--json"];tree["theme get"]=["--json"];tree["theme set"]=["--json"];tree["skill show"]=["--json"]
        cli.completion_tree=lambda *_args,**_kwargs:tree
        print(cli.shell_completions(parser,argv[1]),end="");return 0
    if argv[0]=="help":
        path=tuple(argv[1:])
        if theme and path in THEME_HELP:print(THEME_HELP[path]);return 0
        need(path in PATHS,"Unsupported beta help topic")
        if path in (("config",),):print("config inspect-binding or config inspect-layer");return 0
        children[path].print_help();return 0
    if theme and argv[0]=="theme":
        tail=argv[1:]
        if not tail or tail in (["--help"],["-h"]):print(THEME_HELP[("theme",)]);return 0
        if len(tail)==2 and tail[1] in ("--help","-h") and ("theme",tail[0]) in THEME_HELP:
            print(THEME_HELP[("theme",tail[0])]);return 0
        return run_theme(theme,tail)
    # Validate top-level and nested route BEFORE using the original parser;
    # its help includes operations not admitted by this optional package.
    top=argv[0];prefix=(top,)
    if top in ("layout","macro","config","behaviors"):
        if len(argv)<2 or argv[1] in ("--help","-h"):
            need(prefix in PATHS,"Unsupported beta command")
            if top=="config":print("config inspect-binding or config inspect-layer");return 0
            children[prefix].print_help();return 0
        prefix=(top,argv[1])
    need(prefix in PATHS,"Unsupported beta command; no stable package or device writes")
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
