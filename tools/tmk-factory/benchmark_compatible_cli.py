"""Measure the actual compatible-cache CLI; synthetic source, no flash."""
import json
import pathlib
import subprocess
import sys
import hashlib
import tmk_factory as factory
import tmk_factory_build as build
from test_factory import example,ROOT

VERSION="1.101.0";HOST="x86_64-unknown-linux-gnu";FLIP="0.1.12"
def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()

def invoke(source,cache):
    script=pathlib.Path(build.__file__)
    result=subprocess.check_output([sys.executable,"-B",str(script),"build",str(source),
        "--rust-version",VERSION,"--host",HOST,"--flip-link-version",FLIP,"--cache",str(cache)],text=True)
    r=json.loads(result)
    artifact=pathlib.Path(r["elf_path"])
    assert artifact.is_file() and digest(artifact)==r["elf_sha256"] and not r["flash_authority"]
    assert json.loads(artifact.with_suffix(".receipt.json").read_text())==r
    return r

def application(r,root,label):
    sysroot=pathlib.Path(subprocess.check_output(["rustc","+"+VERSION,"--print","sysroot"],text=True).strip())
    objcopy=sysroot/"lib"/"rustlib"/HOST/"bin"/"llvm-objcopy"
    raw=root/(label+".bin")
    subprocess.run([str(objcopy),"-O","binary",r["elf_path"],str(raw)],check=True)
    d=raw.read_bytes();raw.unlink()
    assert 0<len(d)<=636*1024 and b"factory-test" in d and b"42block-RMK" not in d
    return hashlib.sha256(d).hexdigest()

def main(root):
    root=pathlib.Path(root);assert not root.exists();root.mkdir()
    base=example()
    key=example();key["keymap"][0][0]="D"
    pin=example();pin["matrix"]["col_pins"][2]="P0_02"
    for name,body in {"base":base,"changed_key":key,"changed_pin":pin}.items():
        factory.stage(body,ROOT,root/name)
    cache=root/"shared"
    first=invoke(root/"base",cache);warm=invoke(root/"base",cache)
    assert first["root_rebuild_forced"] and not warm["root_rebuild_forced"]
    assert first["actual_cache_key"]==warm["actual_cache_key"] and first["elf_sha256"]==warm["elf_sha256"]
    basebin=application(first,root,"base")
    results={"base":first,"warm":warm}
    for label in ("changed_key","changed_pin"):
        reused=invoke(root/label,cache)
        isolated=invoke(root/label,root/("isolated-"+label))
        assert reused["root_rebuild_forced"] and isolated["root_rebuild_forced"]
        assert first["compatible_dependency_key"]==reused["compatible_dependency_key"]==isolated["compatible_dependency_key"]
        assert first["actual_cache_key"]!=reused["actual_cache_key"]
        assert reused["actual_cache_key"]==isolated["actual_cache_key"]
        raw=application(reused,root,label+"-shared")
        assert raw==application(isolated,root,label+"-isolated") and raw!=basebin
        results[label]={"shared":reused,"isolated":isolated,"raw_app_sha256":raw}
    assert results["changed_key"]["raw_app_sha256"]!=results["changed_pin"]["raw_app_sha256"]
    assert digest(pathlib.Path(first["elf_path"]))==first["elf_sha256"]
    compact={k:(v["elapsed_ms"] if k in ("base","warm") else {"shared_ms":v["shared"]["elapsed_ms"],"isolated_ms":v["isolated"]["elapsed_ms"],"raw_app_sha256":v["raw_app_sha256"]}) for k,v in results.items()}
    print(json.dumps({"schema":"tmk.factory-compatible-cache-cli-test.v1","same_compatible_key":True,
                      "base_elf_sha256":first["elf_sha256"],"results":compact,"flash_authority":False},sort_keys=True))

if __name__=="__main__": main(sys.argv[1])
