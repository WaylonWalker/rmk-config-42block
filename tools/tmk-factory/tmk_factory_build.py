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
import tempfile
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
    return root,receipt

def toolchain(version,host,flip_link):
    need(re.fullmatch(r"\d+\.\d+\.\d+",version) is not None,"exact Rust version required")
    need(re.fullmatch(r"[a-zA-Z0-9_-]{4,80}",host) is not None,"invalid compiler host")
    need(re.fullmatch(r"\d+\.\d+\.\d+",flip_link) is not None,"exact flip-link version required")
    return {"rust":version,"host":host,"flip_link":flip_link,"target":TARGET}

def plan(root, version, host, flip_link):
    _,receipt=read_pinned_stage(root)
    tc=toolchain(version,host,flip_link)
    identity={"schema":"tmk.factory-build-cache.v1","source_commit":factory.SOURCE,"rmk_commit":factory.RMK,
              "project_sha256":receipt["project_sha256"],"files":receipt["files"],"toolchain":tc,
              "profile":"release","cargo_locked":True}
    key=factory.digest(identity)
    return {"cache_key":key,"inputs":identity,"argv":["cargo","+"+version,"build","--locked","--release","--target",TARGET],
        "cache_authority":"compatible local cargo dependencies; verified root rebuilt on recipe change","prebuilt_reuse":False,"flash_authority":False,
        "prerequisites":["installed exact Rust and target","llvm-tools","installed exact flip-link",
            "Nordic GCC ARM cross compiler and newlib","libclang","network or populated locked dependency cache"]}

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
    # flip-link is a linker wrapper; --version is forwarded to the native
    # linker, not its package version. Verify the installed Cargo record and
    # hash the actual executable selected on PATH instead.
    listing=subprocess.check_output(["cargo","+"+version,"install","--list"],text=True,env=exact_env)
    need("flip-link v"+flip_link+":" in listing.splitlines(),"flip-link installed package version mismatch")
    cargo_home=pathlib.Path(os.environ.get("CARGO_HOME",str(pathlib.Path.home()/".cargo"))).resolve()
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

def compile_source(root,cache,version,host,flip_link,progress=None):
    emit=progress or (lambda stage,**fields: None)
    emit("validating_source")
    root,receipt=read_pinned_stage(root)
    emit("source_validated",recipe_sha256=receipt["project_sha256"])
    p=plan(root,version,host,flip_link)
    emit("checking_toolchain")
    actual=actual_tools(version,host,flip_link)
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
        env=os.environ.copy()
        for k in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER","RUSTC","RUSTDOC"):
            env.pop(k,None)
        env["KEYBOARD_TOML_PATH"]=str(root/"keyboard.toml")
        env["RUSTUP_TOOLCHAIN"]=version
        env["RUSTUP_AUTO_INSTALL"]="0"
        start=time.monotonic_ns()
        # A newly-created empty target has no CACHEDIR.TAG yet; Cargo
        # correctly refuses to clean it. It cannot contain stale outputs.
        if not reusable and target.exists() and any(target.iterdir()):
            emit("invalidating_root")
            subprocess.run(["cargo","+"+version,"clean","-p","rmk-config-42block","--release",
                            "--target",TARGET,"--target-dir",str(target)],cwd=root,env=env,check=True)
        emit("compiling",indeterminate=True)
        subprocess.run(p["argv"]+["--target-dir",str(target)],cwd=root,env=env,check=True)
        elapsed=time.monotonic_ns()-start
        emit("verifying_output")
        need(path.is_file() and not path.is_symlink(),"expected ELF absent")
        raw=path.read_bytes()
        need(raw.startswith(b"\x7fELF\x01\x01"),"expected 32-bit little-endian ELF")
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
                "elf_path":str(artifact),"actual_tools":actual}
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
    a=p.parse_args()
    try:
        if a.command=="plan": r=plan(a.source,a.rust_version,a.host,a.flip_link_version)
        else:
            need(a.cache is not None,"explicit local cache directory required")
            r=compile_source(a.source,a.cache,a.rust_version,a.host,a.flip_link_version)
        print(factory.canonical(r).decode())
    except (ValueError,OSError,KeyError,TypeError,subprocess.CalledProcessError) as e:
        print(f"HOLD: {e}",file=sys.stderr)
        return 2
    return 0

if __name__=="__main__":
    raise SystemExit(main())
