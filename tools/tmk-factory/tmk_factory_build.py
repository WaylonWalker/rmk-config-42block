#!/usr/bin/env python3
"""Explicit local compile plan for a verified factory-source directory.

Never installs dependencies, flashes, mounts, enrolls, or trusts prebuilt files.
The cache key partitions Cargo target directories; Cargo remains responsible
for validating its own incremental artifacts. It is not a binary signature.
"""
import argparse
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time
import stat
import struct
import tempfile
import tomllib
from contextlib import contextmanager
import tmk_factory as factory

TARGET="thumbv7em-none-eabihf"

def need(ok,msg):
    if not ok: raise ValueError(msg)

def hash_bytes(raw):
    return hashlib.sha256(raw).hexdigest()

def read_pinned_stage(root):
    root=pathlib.Path(root).resolve(strict=True)
    p=root/"project.json"; r=root/"source-receipt.json"
    need(not p.is_symlink() and not r.is_symlink(),"symlinked source metadata")
    body=factory.open_project(factory.read(p))
    rendered=factory.render(body)
    receipt=factory.read(r)
    need(receipt["schema"]=="tmk.factory-source-receipt.v1" and receipt["project_sha256"]==factory.digest(body)
         and receipt["source_commit"]==factory.SOURCE and receipt["rmk_commit"]==factory.RMK
         and receipt["build_status"]=="not-built" and receipt["device_identity"]=="unverified"
         and receipt["flash_authority"] is False,"source receipt mismatch")
    expected={}
    for path,git_blob in factory.INPUTS.items():
        f=root/path
        need(not f.is_symlink() and f.is_file() and f.resolve()==f,"unsafe source input")
        raw=f.read_bytes()
        need(factory.blob(raw)==git_blob,f"source input changed: {path}")
        expected[path]=hash_bytes(raw)
    f=root/"keyboard.toml"
    need(not f.is_symlink() and f.is_file() and f.read_bytes()==rendered,"generated TOML mismatch")
    expected["keyboard.toml"]=hash_bytes(rendered)
    need(receipt["files"]==expected,"source file receipt mismatch")
    if "dependency_lock" in receipt:
        need(receipt["dependency_lock"]==factory.dependency_lock_receipt((root/"Cargo.lock").read_bytes()),"dependency receipt mismatch")
    if "layer_allocation" in receipt:need(receipt["layer_allocation"]==factory.layer_allocation(body),"layer allocation receipt mismatch")
    direct=factory.wiring_summary(body)
    if direct is not None:need(receipt.get("wiring_summary")==direct,"direct-pin source receipt mismatch")
    else:need("wiring_summary" not in receipt,"unexpected direct-pin metadata on diode matrix")
    return root,receipt

def toolchain(version,host,flip_link):
    need(re.fullmatch(r"\d+\.\d+\.\d+",version) is not None,"exact Rust version required")
    need(re.fullmatch(r"[a-zA-Z0-9_-]{4,80}",host) is not None,"invalid compiler host")
    need(re.fullmatch(r"\d+\.\d+\.\d+",flip_link) is not None,"exact flip-link version required")
    return {"rust":version,"host":host,"flip_link":flip_link,"target":TARGET}

def plan(root, version, host, flip_link):
    root,receipt=read_pinned_stage(root)
    dep_lock=factory.dependency_lock_receipt((root/"Cargo.lock").read_bytes())
    allocation=factory.layer_allocation(factory.open_project(factory.read(root/"project.json")))
    tc=toolchain(version,host,flip_link)
    identity={"schema":"tmk.factory-build-cache.v1","source_commit":factory.SOURCE,"rmk_commit":factory.RMK,
              "project_sha256":receipt["project_sha256"],"files":receipt["files"],"toolchain":tc,
              "profile":"release","cargo_locked":True}
    key=factory.digest(identity)
    result={"cache_key":key,"inputs":identity,"dependency_lock":dep_lock,"layer_allocation":allocation,"argv":["cargo","+"+version,"build","--locked","--release","--target",TARGET],
        "cache_authority":"explicit private Cargo home and compatible target; verified root rebuilt on recipe change","prebuilt_reuse":False,"flash_authority":False,
        "prerequisites":["installed exact Rust and target","llvm-tools","installed exact flip-link",
            "Nordic GCC ARM cross compiler and newlib","libclang","network or populated locked dependency cache"]}
    if "wiring_summary" in receipt:result["wiring_summary"]=receipt["wiring_summary"]
    return result

def actual_tools(version, host, flip_link):
    # rustup can install missing toolchains in some configurations; first require
    # the exact requested host toolchain to be in the existing installed list.
    for exe in ("rustup","rustc","cargo","flip-link","arm-none-eabi-gcc"):
        need(shutil.which(exe) is not None,f"Missing prerequisite: {exe}")
    exact_env={**os.environ,"RUSTUP_TOOLCHAIN":version,"RUSTUP_AUTO_INSTALL":"0"}
    installed=subprocess.check_output(["rustup","toolchain","list"],text=True,env=exact_env)
    need(any(line.split()[0] in (version,version+"-"+host) for line in installed.splitlines() if line.strip()),"exact Rust version is not installed")
    info=subprocess.check_output(["rustc","+"+version,"-Vv"],text=True,env=exact_env)
    need("release: "+version in info.splitlines() and "host: "+host in info.splitlines(),"installed compiler identity mismatch")
    targets=subprocess.check_output(["rustup","target","list","--installed","--toolchain",version],text=True,env=exact_env)
    need(TARGET in targets.splitlines(),"missing exact ARM target")
    # Read only Cargo's package installation receipt, never user's global
    # config/credentials. flip-link --version is forwarded to the linker.
    cargo_home=pathlib.Path(os.environ.get("CARGO_HOME",str(pathlib.Path.home()/".cargo"))).resolve()
    installed_receipt=cargo_home/".crates.toml"
    need(installed_receipt.is_file() and not installed_receipt.is_symlink() and installed_receipt.stat().st_size<=1024*1024,
         "missing bounded Cargo installed package receipt")
    packages=tomllib.loads(installed_receipt.read_text(encoding="utf-8")).get("v1",{})
    pattern=r"flip-link "+re.escape(flip_link)+r" \([^)]+\)"
    need(sum(1 for name,bins in packages.items() if re.fullmatch(pattern,name) and bins==["flip-link"])==1,
         "flip-link installed package version mismatch")
    flip_path=pathlib.Path(shutil.which("flip-link")).resolve(strict=True)
    need(flip_path==(cargo_home/"bin"/"flip-link").resolve(strict=True),"flip-link PATH does not match Cargo installation")
    rust_path=pathlib.Path(subprocess.check_output(["rustup","which","--toolchain",version,"rustc"],text=True,env=exact_env).strip()).resolve(strict=True)
    gcc_info=subprocess.check_output(["arm-none-eabi-gcc","--version"],text=True)
    return {"rustc_verbose":info,"rustc_sha256":hash_bytes(rust_path.read_bytes()),"flip_link":flip_link,
            "flip_link_sha256":hash_bytes(flip_path.read_bytes()),"gcc_version":gcc_info.splitlines()[0]}

def private_dir(path):
    path=pathlib.Path(path)
    need(not path.is_symlink(),"cache directories must not be symlinks")
    path.mkdir(mode=0o700,parents=True,exist_ok=True)
    st=path.lstat()
    need(stat.S_ISDIR(st.st_mode),"cache path must be a directory")
    if hasattr(os,"getuid"):
        need(st.st_uid==os.getuid() and not (st.st_mode&0o022),"cache directory must be private and owner controlled")
    return path

@contextmanager
def cache_lock(path):
    # mkdir is an exclusive cross-process acquisition on local filesystems.
    # Never auto-break a stale lock or kill its holder.
    try:
        path.mkdir(mode=0o700)
    except FileExistsError:
        raise ValueError("compatible build cache busy or previous build interrupted; close other builds and inspect lock") from None
    st=path.lstat()
    try:
        yield
    finally:
        current=path.lstat()
        need((st.st_dev,st.st_ino)==(current.st_dev,current.st_ino),"cache lock changed")
        path.rmdir()

def atomic_write(path,data):
    need(not path.is_symlink(),"cache output must not be a symlink")
    with tempfile.NamedTemporaryFile(dir=path.parent,prefix=".tmk-",delete=False) as f:
        temp=pathlib.Path(f.name)
        try:
            f.write(data);f.flush();os.fsync(f.fileno())
        except BaseException:
            temp.unlink(missing_ok=True);raise
    try:
        os.replace(temp,path)
    finally:
        temp.unlink(missing_ok=True)

def compatible_key(p,actual):
    # Generated TOML and portable metadata are root application inputs. Every
    # other pinned build blob and actual tool identity must agree before any
    # dependency artifact can be reused.
    return factory.digest({"schema":"tmk.factory-compatible-cache.v1",
       "source":p["inputs"]["source_commit"],"rmk":p["inputs"]["rmk_commit"],
       "files":{k:v for k,v in p["inputs"]["files"].items() if k!="keyboard.toml"},
       "profile":p["inputs"]["profile"],"toolchain":p["inputs"]["toolchain"],"actual_tools":actual})

def can_reuse_root(state,path,recipe_key,source):
    # Missing/corrupt/interrupted state is not evidence of a valid no-op build.
    try:
        need(not state.is_symlink() and not path.is_symlink(),"unsafe cached artifact")
        value=factory.read(state)
        return (value["status"]=="complete" and value["recipe_key"]==recipe_key and
                value["source_path"]==str(source) and value["elf_sha256"]==hash_bytes(path.read_bytes()))
    except (OSError,ValueError,KeyError,TypeError):
        return False

def private_environment(cache,version,source):
    # Explicit isolated dependency home; do not copy credentials or configs.
    cargo_home=private_dir(cache/"cargo-home")
    home=private_dir(cache/"build-home")
    xdg_config=private_dir(home/"config")
    for name in ("config","config.toml","credentials","credentials.toml"):
        p=cargo_home/name
        need(not p.exists() and not p.is_symlink(),"private Cargo home must not contain config or credentials")
    rustup_home=pathlib.Path(os.environ.get("RUSTUP_HOME",str(pathlib.Path.home()/".rustup"))).resolve()
    need(rustup_home.is_dir(),"existing rustup home required")
    # Whitelist environment; no inherited tokens, git/ssh credentials, proxy
    # secrets, wrapper variables or global config overrides. Public dependency
    # network failure is a visible HOLD, not a global-cache fallback.
    paths=[p for p in os.environ.get("PATH","").split(os.pathsep) if pathlib.Path(p).is_absolute()]
    env={"PATH":os.pathsep.join(paths),"HOME":str(home),"XDG_CONFIG_HOME":str(xdg_config),
         "CARGO_HOME":str(cargo_home),"RUSTUP_HOME":str(rustup_home),"RUSTUP_TOOLCHAIN":version,
         "RUSTUP_AUTO_INSTALL":"0","KEYBOARD_TOML_PATH":str(source/"keyboard.toml"),
         "GIT_CONFIG_GLOBAL":os.devnull,"GIT_CONFIG_SYSTEM":os.devnull,"GIT_CONFIG_NOSYSTEM":"1",
         "GIT_TERMINAL_PROMPT":"0","LANG":"C.UTF-8"}
    return env

def neutral_cargo_args(cwd,source):
    # Cargo otherwise reads .cargo/config in ancestors of cwd, including
    # ~/.cargo/config when a recipe is nested under a user's HOME. Use a fresh
    # neutral temp directory and explicitly pass only our pinned source config.
    for p in (cwd,*cwd.parents):
        for name in ("config","config.toml"):
            candidate=p/".cargo"/name
            need(not candidate.exists() and not candidate.is_symlink(),"neutral build directory has ancestor Cargo config; refuse")
    return ["--manifest-path",str(source/"Cargo.toml"),"--config",str(source/".cargo/config.toml")]

def elf_memory_receipt(raw):
    # Independent little-endian ELF32 PT_LOAD bounds check against the exact
    # pinned memory.x. Linker success alone does not prove physical behavior.
    need(len(raw)>=52 and raw.startswith(b"\x7fELF\x01\x01") and struct.unpack_from("<H",raw,18)[0]==40,"expected ARM ELF32")
    off=struct.unpack_from("<I",raw,28)[0]; entsize,count=struct.unpack_from("<HH",raw,42)
    need(entsize==32 and 0<count<=128 and off+entsize*count<=len(raw),"invalid ELF program headers")
    flash0,flash1=0x00001000,0x000A0000
    ram0,ram1=0x20000008,0x20000008+255*1024
    flash_high,ram_high=flash0,ram0;loads=0
    for i in range(count):
        typ,offset,vaddr,paddr,filesz,memsz,flags,alignment=struct.unpack_from("<8I",raw,off+i*entsize)
        if typ!=1:continue
        need(filesz<=memsz and offset+filesz<=len(raw),"invalid ELF load size")
        if not memsz:continue
        loads+=1
        if flash0<=vaddr and vaddr+memsz<=flash1:flash_high=max(flash_high,vaddr+memsz)
        elif ram0<=vaddr and vaddr+memsz<=ram1:ram_high=max(ram_high,vaddr+memsz)
        else:raise ValueError("ELF load memory outside pinned app/RAM bounds")
        if filesz:
            need(flash0<=paddr and paddr+filesz<=flash1,"ELF physical load outside pinned app flash")
            flash_high=max(flash_high,paddr+filesz)
    need(loads>0 and flash_high>flash0,"ELF contains no app flash loads")
    return {"schema":"tmk.factory-memory-map.v1","flash_start":flash0,"flash_end_exclusive":flash1,
            "flash_high_water":flash_high,"flash_margin_after_high_water":flash1-flash_high,
            "ram_start":ram0,"ram_end_exclusive":ram1,"ram_high_water":ram_high,
            "ram_margin_after_high_water":ram1-ram_high,"pt_load_count":loads,
            "scope":"ELF load segment bounds only; not runtime stack/heap or physical device qualification"}

def actual_payload_tool(version,host):
    # Caller first checks the exact installed compiler; no rustup auto-install.
    env={**os.environ,"RUSTUP_TOOLCHAIN":version,"RUSTUP_AUTO_INSTALL":"0"}
    sysroot=pathlib.Path(subprocess.check_output(["rustc","+"+version,"--print","sysroot"],
                              text=True,env=env).strip()).resolve(strict=True)
    candidate=sysroot/"lib"/"rustlib"/host/"bin"/"llvm-objcopy"
    need(candidate.is_file(),"Missing prerequisite: installed llvm-tools component")
    tool=candidate.resolve(strict=True)
    need(tool.is_relative_to(sysroot) and tool.is_file(),"Unexpected llvm-objcopy location")
    info=subprocess.check_output([str(tool),"--version"],text=True,env=env)
    need(0<len(info)<=8192,"Unrecognized LLVM payload verifier")
    return tool,{"tool":"llvm-objcopy","tool_sha256":hash_bytes(tool.read_bytes()),
                 "tool_version":info.strip(),"rust_toolchain":version}

def elf_flash_payload(raw):
    """Reconstruct all file-backed ARM PT_LOAD bytes at physical flash addresses.

    Zero-fill gaps, refuse overlap or unrecognized layouts, and verify entry /
    vector bounds. This is an independent parser; llvm-objcopy must separately
    agree byte-for-byte before any payload receipt is issued.
    """
    flash0,flash1=0x1000,0xA0000
    need(len(raw)>=52 and raw[:7]==b"\x7fELF\x01\x01\x01","expected ARM ELF32 little-endian")
    typ,machine,version,entry,off,_,_,eh,entsize,count,_,_,_=struct.unpack_from("<HHIIIIIHHHHHH",raw,16)
    need(typ==2 and machine==40 and version==1 and eh==52
         and entsize==32 and 0<count<=128 and off+entsize*count<=len(raw),"invalid ARM program headers")
    segments=[]
    for i in range(count):
        kind,offset,va,pa,fs,ms,flags,align=struct.unpack_from("<8I",raw,off+i*entsize)
        if kind!=1:continue
        need(fs<=ms and offset+fs<=len(raw),"invalid ELF load size")
        if ms:
            need((flash0<=va and va+ms<=flash1)
                 or (0x20000008<=va and va+ms<=0x20000008+255*1024),"ELF load memory outside pinned range")
        if fs:
            need(flash0<=pa and pa+fs<=flash1,"ELF physical load outside pinned app flash")
            segments.append((pa,pa+fs,raw[offset:offset+fs]))
    segments.sort(key=lambda x:x[0])
    need(segments and segments[0][0]==flash0,"ELF application does not start at pinned vector address")
    high=max(b for a,b,data in segments)
    payload=bytearray(high-flash0);last=flash0;spans=[]
    for a,b,data in segments:
        need(a>=last,"Overlapping ELF physical flash segments; payload unqualified")
        payload[a-flash0:b-flash0]=data
        spans.append({"start":a,"end_exclusive":b,"sha256":hash_bytes(data)})
        last=b
    need(len(payload)>=8,"Missing ARM application vectors")
    sp,reset=struct.unpack_from("<II",payload)
    need(0x20000008<=sp<=0x20000008+255*1024 and sp%8==0
         and reset&1 and flash0<=(reset&~1)<high and (entry&~1)==(reset&~1),
         "ELF entry or application vector mismatch")
    return bytes(payload),spans

def objcopy_payload(raw,tool):
    # Never keep or export a separate raw firmware file. Input is the exact
    # verified ELF bytes, not an untrusted mutable path. Private scratch is
    # discarded even on verifier failure; the full ELF remains independently
    # content-addressed in the user's local artifact cache.
    with tempfile.TemporaryDirectory(prefix="tmk-factory-payload-") as temp:
        directory=pathlib.Path(temp)
        source=directory/"input.elf";output=directory/"temporary.bin"
        atomic_write(source,raw)
        subprocess.run([str(tool),"-O","binary",str(source),str(output)],check=True,
                       stdin=subprocess.DEVNULL)
        need(output.is_file() and not output.is_symlink() and 8<=output.stat().st_size<=0xA0000-0x1000,
             "unexpected objcopy application output")
        return output.read_bytes()

def loadable_payload_receipt(raw,tool,tool_receipt):
    payload,segments=elf_flash_payload(raw)
    actual=objcopy_payload(raw,tool)
    need(actual==payload,"Independent ELF and llvm-objcopy application bytes differ; HOLD")
    need(hash_bytes(tool.read_bytes())==tool_receipt["tool_sha256"],"Payload verifier changed during inspection")
    return {"schema":"tmk.factory-loadable-payload.v1",
            "sha256":hash_bytes(payload),"bytes":len(payload),
            "flash_start":0x1000,"flash_end_exclusive":0x1000+len(payload),
            "allowed_flash_end_exclusive":0xA0000,
            "zero_gap_fill":True,"file_backed_segments":segments,
            "independent_objcopy_equal":True,"verifier":tool_receipt,
            "scope":"Exact reconstructed application bytes only; not physical or transfer qualification",
            "flash_authority":False}

def compile_source(root,cache,version,host,flip_link,progress=None,offline=False):
    emit=progress or (lambda stage,**fields: None)
    emit("validating_source")
    root,receipt=read_pinned_stage(root)
    emit("source_validated",recipe_sha256=receipt["project_sha256"])
    p=plan(root,version,host,flip_link)
    emit("checking_toolchain")
    actual=actual_tools(version,host,flip_link)
    payload_tool,payload_tool_info=actual_payload_tool(version,host)
    emit("toolchain_verified")
    cache=private_dir(pathlib.Path(cache).absolute())
    actual_recipe_key=factory.digest({"plan":p["cache_key"],"actual_tools":actual})
    compatibility_key=compatible_key(p,actual)
    pool=private_dir(private_dir(cache/"compatible")/compatibility_key)
    target=pool/"target"
    state=pool/"state.json"
    path=target/TARGET/"release"/"rmk-config-42block"
    emit("checking_cache")
    with cache_lock(pool/"build.lock"):
        # Let Cargo create its target directory and CACHEDIR.TAG. Never add a
        # tag ourselves to make a pre-existing unrelated directory cleanable.
        need(not target.is_symlink(),"cache target cannot be a symlink")
        if target.exists(): private_dir(target)
        # All reads and writes of shared target/state are serialized.
        reusable=can_reuse_root(state,path,actual_recipe_key,root)
        emit("cache_locked",root_rebuild_forced=not reusable)
        atomic_write(state,factory.canonical({"status":"building","recipe_key":actual_recipe_key})+b"\n")
        env=private_environment(cache,version,root)
        start=time.monotonic_ns()
        # The private Cargo home contains only public pinned dependency cache.
        # Cargo itself controls its download lock. No toolchain installation.
        with tempfile.TemporaryDirectory(prefix="tmk-factory-build-") as temp:
            cwd=pathlib.Path(temp).resolve()
            common=neutral_cargo_args(cwd,root)+["--target-dir",str(target)]
            if offline:common.append("--offline")
            if not reusable and target.exists() and any(target.iterdir()):
                emit("invalidating_root")
                subprocess.run(["cargo","+"+version,"clean","-p","rmk-config-42block","--release",
                                "--target",TARGET]+common,cwd=cwd,env=env,check=True)
            emit("compiling",indeterminate=True,network_may_be_required=not offline)
            subprocess.run(p["argv"]+common,cwd=cwd,env=env,check=True)
        elapsed=time.monotonic_ns()-start
        emit("verifying_output")
        need(path.is_file() and not path.is_symlink(),"expected ELF absent")
        raw=path.read_bytes()
        need(raw.startswith(b"\x7fELF\x01\x01"),"expected 32-bit little-endian ELF")
        memory=elf_memory_receipt(raw)
        need(actual_payload_tool(version,host)==(payload_tool,payload_tool_info),"Payload verifier changed during build")
        payload_started=time.monotonic_ns()
        loadable=loadable_payload_receipt(raw,payload_tool,payload_tool_info)
        payload_verification_ms=(time.monotonic_ns()-payload_started)//1_000_000
        need(loadable["flash_end_exclusive"]==memory["flash_high_water"],"Application payload extent disagrees with ELF memory receipt")
        need(plan(root,version,host,flip_link)==p,"source changed during build")
        need(actual_tools(version,host,flip_link)==actual,"toolchain changed during build")
        digest=hash_bytes(raw)
        # Preserve each local result independently of future shared-target
        # compiles. No cross-machine prebuilt trust, no flash admission.
        artifacts=private_dir(private_dir(cache/"recipes")/actual_recipe_key)
        artifact=artifacts/(digest+".elf")
        if artifact.exists():
            need(not artifact.is_symlink() and artifact.is_file() and hash_bytes(artifact.read_bytes())==digest,"existing cached artifact failed integrity check")
        else:
            atomic_write(artifact,raw)
        result={**p,"actual_cache_key":actual_recipe_key,"compatible_dependency_key":compatibility_key,
                "root_rebuild_forced":not reusable,"build_status":"compiled-local-unqualified",
                "elapsed_ms":elapsed//1_000_000,"elf_sha256":digest,"elf_bytes":len(raw),
                "elf_path":str(artifact),"actual_tools":actual,"offline_requested":offline,"memory_map":memory,
                "loadable_payload":loadable,"payload_verification_ms":payload_verification_ms,
                "dependency_cache_scope":"private local cargo home; locked compile succeeded, not proof of portable offline cache completeness"}
        atomic_write(artifacts/(digest+".receipt.json"),factory.canonical(result)+b"\n")
        atomic_write(state,factory.canonical({"status":"complete","recipe_key":actual_recipe_key,
                     "source_path":str(root),"elf_sha256":digest})+b"\n")
    emit("ready_source_only",elapsed_ms=result["elapsed_ms"])
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("command",choices=["plan","build"])
    p.add_argument("source")
    p.add_argument("--rust-version",required=True)
    p.add_argument("--host",required=True)
    p.add_argument("--flip-link-version",required=True)
    p.add_argument("--cache")
    p.add_argument("--offline",action="store_true",help="never fetch network dependencies")
    a=p.parse_args()
    try:
        if a.command=="plan": r=plan(a.source,a.rust_version,a.host,a.flip_link_version)
        else:
            need(a.cache is not None,"explicit local cache directory required")
            r=compile_source(a.source,a.cache,a.rust_version,a.host,a.flip_link_version,offline=a.offline)
        print(factory.canonical(r).decode())
    except (ValueError,OSError,KeyError,TypeError,subprocess.CalledProcessError) as e:
        print(f"HOLD: {e}",file=sys.stderr)
        return 2
    return 0

if __name__=="__main__":
    raise SystemExit(main())
