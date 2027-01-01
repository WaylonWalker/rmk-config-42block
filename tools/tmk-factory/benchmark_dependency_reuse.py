"""Hosted synthetic dependency reuse experiment; never an automatic device update."""
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import time
from test_factory import example,ROOT
import tmk_factory as factory
import tmk_factory_build as build

VERSION="1.101.0"
HOST="x86_64-unknown-linux-gnu"
FLIP="0.1.12"
PACKAGE="rmk-config-42block"

def sha(raw):
    return hashlib.sha256(raw).hexdigest()

def compile_app(source,target,app,tool,clean=False):
    plan=build.plan(source,VERSION,HOST,FLIP)
    env=os.environ.copy()
    for k in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER","RUSTC","RUSTDOC"):
        env.pop(k,None)
    env["KEYBOARD_TOML_PATH"]=str(source/"keyboard.toml")
    if clean:
        # Force only the root application to recompile while retaining ordinary
        # dependency artifacts. A generated config is never edited in place.
        subprocess.run(["cargo","+"+VERSION,"clean","-p",PACKAGE,"--release","--target",build.TARGET,
                        "--target-dir",str(target)],cwd=source,env=env,check=True)
    start=time.monotonic_ns()
    result=subprocess.run(plan["argv"]+["--target-dir",str(target),"--color","never"],
                          cwd=source,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,check=True)
    elapsed=(time.monotonic_ns()-start)//1_000_000
    print(result.stdout)
    # Explicit proof the app crate compiled, not just that Cargo returned 0.
    assert re.search(r"Compiling rmk-config-42block v",result.stdout), "application was not compiled"
    elf=target/build.TARGET/"release"/PACKAGE
    subprocess.run([str(tool),"-O","binary",str(elf),str(app)],check=True)
    data=app.read_bytes()
    assert 0<len(data)<=636*1024 and b"factory-test" in data and b"42block-RMK" not in data
    assert build.plan(source,VERSION,HOST,FLIP)==plan
    crates=re.findall(r"Compiling ([^\s]+) v",result.stdout)
    return {"recipe_sha256":plan["inputs"]["project_sha256"],"cache_key":plan["cache_key"],
            "app_sha256":sha(data),"app_bytes":len(data),"elapsed_ms":elapsed,
            "compiled_dependencies":sum(k!=PACKAGE for k in crates),"compiled_root":crates.count(PACKAGE)}

def main(root):
    root=pathlib.Path(root)
    assert root.is_absolute() and not root.exists()
    root.mkdir()
    actual=build.actual_tools(VERSION,HOST,FLIP)
    sysroot=pathlib.Path(subprocess.check_output(["rustc","+"+VERSION,"--print","sysroot"],text=True).strip())
    tool=sysroot/"lib"/"rustlib"/HOST/"bin"/"llvm-objcopy"
    assert tool.is_file()
    base=example()
    key=example();key["keymap"][0][0]="D"
    pin=example();pin["matrix"]["col_pins"][2]="P0_02"
    recipes={"base":base,"changed_key":key,"changed_pin":pin}
    for name,body in recipes.items():
        factory.stage(body,ROOT,root/name)
    shared=root/"shared-target"
    results={"base":compile_app(root/"base",shared,root/"base.bin",tool)}
    for name in ("changed_key","changed_pin"):
        reused=compile_app(root/name,shared,root/(name+"-reuse.bin"),tool,clean=True)
        cold=compile_app(root/name,root/(name+"-cold-target"),root/(name+"-cold.bin"),tool)
        assert reused["app_sha256"]==cold["app_sha256"],"shared dependency result differs from isolated independent build"
        assert reused["recipe_sha256"]!=results["base"]["recipe_sha256"]
        assert reused["app_sha256"]!=results["base"]["app_sha256"],"recipe change did not affect application"
        results[name]={"reused":reused,"independent_cold":cold}
    assert results["changed_key"]["reused"]["app_sha256"]!=results["changed_pin"]["reused"]["app_sha256"]
    assert build.actual_tools(VERSION,HOST,FLIP)==actual
    print(json.dumps({"schema":"tmk.factory-dependency-reuse-experiment.v1","actual_tools":actual,
                      "results":results,"prebuilt_reuse":False,"flash_authority":False},sort_keys=True))
    # Raw app data are local CI scratch only, never published.
    for app in root.glob("*.bin"):
        app.unlink()

if __name__=="__main__":
    main(sys.argv[1])
