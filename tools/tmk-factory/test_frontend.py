import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
import tmk_factory as f
import tmk_factory_build as compiler
import time
from benchmark_compatible_cli import application
from test_factory import example,ROOT

CLI=ROOT/"tools/tmk-factory/tmk_factory_cli.py"

def run(*args):
    return subprocess.run([sys.executable,"-B",str(CLI),*map(str,args)],capture_output=True,text=True)

def events(path):
    rows=[json.loads(line) for line in path.read_text().splitlines()]
    assert [x["sequence"] for x in rows]==list(range(1,len(rows)+1))
    assert all(x["schema"]=="tmk.factory-progress.v1" and x["source_sha"]==f.SOURCE and x["flash_authority"] is False for x in rows)
    assert rows[-1]["stage"] in ("ready_source_only","ready_project_only","held","cancelled")
    assert all(x["stage"] not in ("ready_source_only","ready_project_only","held","cancelled") for x in rows[:-1])
    return rows

class FrontendTests(unittest.TestCase):
    def test_help_and_draft(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=pathlib.Path(tmp)
            self.assertEqual(run("--help").returncode,0)
            r=run("--progress-file",p/"new.ndjson","new",p/"draft.json")
            self.assertEqual(r.returncode,0,r.stderr)
            self.assertEqual(events(p/"new.ndjson")[-1]["stage"],"ready_project_only")
            self.assertEqual(run("--progress-file",p/"new.ndjson","new",p/"other.json").returncode,2)
            self.assertFalse((p/"other.json").exists())
            r=run("--progress-file",p/"hold.ndjson","prepare",p/"draft.json","--output",p/"source","--cache",p/"cache")
            self.assertEqual(r.returncode,2)
            self.assertEqual(events(p/"hold.ndjson")[-1]["stage"],"held")
            self.assertFalse((p/"source").exists())
    def test_staging_and_plan(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=pathlib.Path(tmp)
            f.write_new(p/"project.json",f.seal(example()))
            r=run("--progress-file",p/"stage.ndjson","stage",p/"project.json","--output",p/"source")
            self.assertEqual(r.returncode,0,r.stderr)
            stages=events(p/"stage.ndjson")
            self.assertEqual([x["stage"] for x in stages],["validating_project","preparing_source","source_prepared","ready_source_only"])
            self.assertEqual(stages[-1]["recipe_sha256"],f.digest(example()))
            self.assertNotIn(str(p), (p/"stage.ndjson").read_text())
            r=run("plan",p/"source");self.assertEqual(r.returncode,0,r.stderr)
            self.assertFalse(json.loads(r.stdout)["flash_authority"])

def smoke(root):
    root.mkdir()
    f.write_new(root/"project.json",f.seal(example()))
    doc=run("doctor")
    assert doc.returncode==0,doc.stderr
    first=run("--progress-file",root/"prepare.ndjson","prepare",root/"project.json","--output",root/"source","--cache",root/"cache")
    assert first.returncode==0,first.stderr
    r1=json.loads(first.stdout);ev1=events(root/"prepare.ndjson")
    assert [e["stage"] for e in ev1]==["validating_project","preparing_source","source_prepared","validating_source","source_validated","checking_toolchain","toolchain_verified","checking_cache","cache_locked","compiling","verifying_output","ready_source_only"]
    assert all(e.get("indeterminate") is True for e in ev1 if e["stage"]=="compiling")
    assert all(e["recipe_sha256"]==f.digest(example()) for e in ev1[1:])
    second=run("--progress-file",root/"warm.ndjson","build",root/"source","--cache",root/"cache","--offline")
    assert second.returncode==0,second.stderr
    r2=json.loads(second.stdout);ev2=events(root/"warm.ndjson")
    assert r1["elf_sha256"]==r2["elf_sha256"] and r1["root_rebuild_forced"] and not r2["root_rebuild_forced"]
    assert ev2[-1]["stage"]=="ready_source_only" and str(root) not in (root/"warm.ndjson").read_text()
    assert next(e for e in ev1 if e["stage"]=="compiling")["network_may_be_required"] is True
    assert next(e for e in ev2 if e["stage"]=="compiling")["network_may_be_required"] is False
    # These independent raw app hashes came from prior fresh-target verified
    # comparison in run53180003004 and actual CLI run53181283783.
    expected={"changed_key":"d95f426467538b0bcbc9c55afb41c4eff5344de7c7b6a7fc168cd08e5535b675",
              "changed_pin":"a6b0f0dc7bd874a721e4d4446d2e7b5ce37f677a7cf4c69b6eb45ae5cf418394"}
    changed={}
    base_raw=application(r1,root,"base")
    for name in expected:
        body=example()
        if name=="changed_key":body["keymap"][0][0]="D"
        else:body["matrix"]["col_pins"][2]="P0_02"
        f.write_new(root/(name+".json"),f.seal(body))
        res=run("--progress-file",root/(name+".ndjson"),"prepare",root/(name+".json"),
                "--output",root/name,"--cache",root/"cache","--offline")
        assert res.returncode==0,res.stderr
        receipt=json.loads(res.stdout)
        assert receipt["root_rebuild_forced"] and receipt["compatible_dependency_key"]==r1["compatible_dependency_key"]
        assert receipt["actual_cache_key"]!=r1["actual_cache_key"]
        raw=application(receipt,root,name)
        # Compare to an independent target built from the same exact staged
        # source and private dependency environment. A different Cargo home
        # from the prior global-home experiment is not assumed bit-reproducible.
        target=root/(name+"-independent-target")
        assert not target.exists()
        source=root/name
        env=compiler.private_environment(root/"cache","1.101.0",source)
        p=compiler.plan(source,"1.101.0","x86_64-unknown-linux-gnu","0.1.12")
        start=time.monotonic_ns()
        with tempfile.TemporaryDirectory(prefix="tmk-private-reference-") as tmp:
            cwd=pathlib.Path(tmp).resolve()
            subprocess.run(p["argv"]+compiler.neutral_cargo_args(cwd,source)+["--target-dir",str(target),"--offline"],
                           cwd=cwd,env=env,check=True)
        reference_ms=(time.monotonic_ns()-start)//1_000_000
        reference=application({"elf_path":str(target/compiler.TARGET/"release"/"rmk-config-42block")},root,name+"-reference")
        assert raw==reference and raw!=base_raw,"private reused app differs from independent private cold or unchanged base"
        changed[name]={"elapsed_ms":receipt["elapsed_ms"],"independent_ms":reference_ms,"raw_app_sha256":raw,
                       "previous_global_home_sha_match":raw==expected[name]}
    assert changed["changed_key"]["raw_app_sha256"]!=changed["changed_pin"]["raw_app_sha256"]
    assert (root/"cache"/"cargo-home"/"registry").is_dir() and (root/"cache"/"cargo-home"/"git").is_dir()
    print(json.dumps({"prepare_elapsed_ms":r1["elapsed_ms"],"warm_elapsed_ms":r2["elapsed_ms"],"changed_offline":changed,
                      "private_dependency_home":True,"source_only":True,"progress_stages":[e["stage"] for e in ev1]},sort_keys=True))

if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--smoke":smoke(pathlib.Path(sys.argv[2]))
    else:unittest.main()
