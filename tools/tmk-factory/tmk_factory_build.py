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
        "cache_authority":"local cargo incremental only","prebuilt_reuse":False,"flash_authority":False,
        "prerequisites":["installed exact Rust and target","llvm-tools","installed exact flip-link",
            "Nordic GCC ARM cross compiler and newlib","libclang","network or populated locked dependency cache"]}

def actual_tools(version, host, flip_link):
    # rustup can install missing toolchains in some configurations; first require
    # the exact requested host toolchain to be in the existing installed list.
    for exe in ("rustup","rustc","cargo","flip-link","arm-none-eabi-gcc"):
        need(shutil.which(exe) is not None,f"Missing prerequisite: {exe}")
    installed=subprocess.check_output(["rustup","toolchain","list"],text=True)
    need(any(line.split()[0] in (version,version+"-"+host) for line in installed.splitlines() if line.strip()),"exact Rust version is not installed")
    info=subprocess.check_output(["rustc","+"+version,"-Vv"],text=True)
    need("release: "+version in info.splitlines() and "host: "+host in info.splitlines(),"installed compiler identity mismatch")
    targets=subprocess.check_output(["rustup","target","list","--installed","--toolchain",version],text=True)
    need(TARGET in targets.splitlines(),"missing exact ARM target")
    # flip-link is a linker wrapper; --version is forwarded to the native
    # linker, not its package version. Verify the installed Cargo record and
    # hash the actual executable selected on PATH instead.
    listing=subprocess.check_output(["cargo","+"+version,"install","--list"],text=True)
    need("flip-link v"+flip_link+":" in listing.splitlines(),"flip-link installed package version mismatch")
    cargo_home=pathlib.Path(os.environ.get("CARGO_HOME",str(pathlib.Path.home()/".cargo"))).resolve()
    flip_path=pathlib.Path(shutil.which("flip-link")).resolve(strict=True)
    need(flip_path==(cargo_home/"bin"/"flip-link").resolve(strict=True),"flip-link PATH does not match Cargo installation")
    rust_path=pathlib.Path(subprocess.check_output(["rustup","which","--toolchain",version,"rustc"],text=True).strip()).resolve(strict=True)
    gcc_info=subprocess.check_output(["arm-none-eabi-gcc","--version"],text=True)
    return {"rustc_verbose":info,"rustc_sha256":hash_bytes(rust_path.read_bytes()),"flip_link":flip_link,
            "flip_link_sha256":hash_bytes(flip_path.read_bytes()),"gcc_version":gcc_info.splitlines()[0]}

def compile_source(root,cache,version,host,flip_link):
    root,receipt=read_pinned_stage(root)
    p=plan(root,version,host,flip_link)
    actual=actual_tools(version,host,flip_link)
    cache=pathlib.Path(cache).absolute()
    need(not cache.is_symlink(),"cache root must not be a symlink")
    cache.mkdir(mode=0o700,parents=True,exist_ok=True)
    # Partition actual Cargo outputs by verified local tool executable identity
    # as well as the declared recipe/toolchain plan.
    actual_cache_key=factory.digest({"plan":p["cache_key"],"actual_tools":actual})
    target=cache/actual_cache_key
    need(not target.is_symlink(),"cache target must not be a symlink")
    # The caller explicitly selected local source and cache. No global
    # toolchain install, no UF2 generation, no physical target selection.
    env=os.environ.copy()
    for k in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER","RUSTC","RUSTDOC"):
        env.pop(k,None)
    env["KEYBOARD_TOML_PATH"]=str(root/"keyboard.toml")
    start=time.monotonic_ns()
    subprocess.run(p["argv"]+["--target-dir",str(target)],cwd=root,env=env,check=True)
    elapsed=time.monotonic_ns()-start
    path=target/TARGET/"release"/"rmk-config-42block"
    need(path.is_file() and not path.is_symlink(),"expected ELF absent")
    raw=path.read_bytes()
    need(raw.startswith(b"\x7fELF\x01\x01"),"expected 32-bit little-endian ELF")
    # Recheck exact source after the compiler finished. Output remains a local
    # build receipt, not authority to flash or publish.
    need(plan(root,version,host,flip_link)==p,"source changed during build")
    need(actual_tools(version,host,flip_link)==actual,"toolchain changed during build")
    return {**p,"actual_cache_key":actual_cache_key,"build_status":"compiled-local-unqualified","elapsed_ms":elapsed//1_000_000,
            "elf_sha256":hash_bytes(raw),"elf_bytes":len(raw),"actual_tools":actual}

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
