#!/usr/bin/env python3
"""Optional beta package source-only factory boundary, no apparatus or compiler."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

SOURCE=Path(__file__).resolve().parent
FACTORY=SOURCE.parent/"tmk-factory"
OPS={"factory.template","factory.new","factory.seal","factory.validate","factory.inspect",
     "factory.doctor","factory.stage","factory.plan","factory.prepare","factory.build"}

class OptionalFactory(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmk-optional-source-")
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.home=self.root/"home";self.home.mkdir(mode=0o700)
        self.config=self.root/"config";self.config.mkdir(mode=0o700)
        self.runtime=self.root/"runtime";self.runtime.mkdir(mode=0o700)
        self.data=self.root/"data";self.data.mkdir(mode=0o700)
        base=self.data/"ticklemykeys/rmk"
        self.stable=base/"releases/v0.3.2";self.stable.mkdir(parents=True)
        self.current=base/"current";self.current.symlink_to("releases/v0.3.2")
        self.sentinel=self.stable/"unchanged";self.sentinel.write_text("never modify")
        self.source="b"*40
        self.install=base/"beta/releases"/("tmk-workbench-beta-"+self.source[:12]);self.install.mkdir(parents=True)
        shutil.copy2(SOURCE/"tmk-rmk-owner",self.install/"owner-inspect-source")
        (self.install/"owner-inspect-source").chmod(0o755)
        for name in ("tmk-rmk-owner.service","tmk-rmk-owner@.service"):
            shutil.copy2(SOURCE/name,self.install/name)
        for name in ("rmk-status","rmk-desktop"):
            # Test stage admission only; not a qualified feature executable.
            p=self.install/name;p.write_text("#!/bin/sh\nexit 87\n");p.chmod(0o755)
        (self.install/"VERSION").write_text("0.3.2\n")
        (self.install/"SOURCE-COMMIT").write_text(self.source+"\n")
        self.desktop_sha=hashlib.sha256((self.install/"rmk-desktop").read_bytes()).hexdigest()
        self.env=dict(os.environ,HOME=str(self.home),XDG_RUNTIME_DIR=str(self.runtime),
            XDG_CONFIG_HOME=str(self.config),XDG_DATA_HOME=str(self.data))

    def tearDown(self):
        self.assertEqual(os.readlink(self.current),"releases/v0.3.2")
        self.assertEqual(self.sentinel.read_text(),"never modify")
        self.assertEqual(list(self.runtime.iterdir()),[])
        self.assertEqual(list(self.config.iterdir()),[])

    def stage(self,optional=True,sha=None,code=0):
        args=[sys.executable,str(SOURCE/"stage_beta_cli.py"),"--directory",str(self.install)]
        if optional:args += ["--factory-desktop-sha256",sha or self.desktop_sha]
        p=subprocess.run(args,capture_output=True,text=True,timeout=30)
        self.assertEqual(p.returncode,code,p.stdout+p.stderr)
        return json.loads(p.stdout) if code==0 else p

    def run_cli(self,*args,code=0):
        p=subprocess.run([str(self.install/"tmk"),*map(str,args)],env=self.env,
            capture_output=True,text=True,timeout=30)
        self.assertEqual(p.returncode,code,p.stdout+p.stderr)
        return p

    def schema(self,admitted):
        s=json.loads(self.run_cli("schema","--json").stdout)
        ids={x["id"] for x in s["operations"]}
        self.assertEqual(ids&OPS,OPS if admitted else set())
        self.assertEqual(s["factory_component"],{"admitted":admitted,"source_only":True,"flash_authority":False})
        self.assertEqual(s["factory_source_template"]["packaged_verified"],admitted)
        self.assertTrue(all(x["argv"][0]==str(self.install/"tmk") for x in s["operations"]))
        self.assertFalse({"firmware.verify-device","config.write","config.plan","skill.install.confirm","upgrade"}&ids)
        return s

    def test_ordinary_refuses_even_with_exact_adjacent_checkout(self):
        self.assertFalse(self.stage(optional=False)["factory_source_component"])
        # Exact adjacent source must never activate an ordinary per-tag package.
        shutil.copytree(FACTORY,self.install.parent/"tmk-factory")
        self.schema(False)
        p=self.root/"blocked.json"
        self.run_cli("factory","new",p,code=1)
        self.assertFalse(p.exists())
        internal=subprocess.run([sys.executable,str(self.install/"tmk-agent-source"),"factory","new",str(p)],
            env=self.env,capture_output=True,text=True,timeout=30)
        self.assertNotEqual(internal.returncode,0)
        self.assertFalse(p.exists())
        for shell in ("bash","fish","zsh"):
            self.assertNotIn("factory",self.run_cli("completions",shell).stdout)

    def test_optional_source_component_exact_template_and_direct_stage(self):
        self.assertTrue(self.stage()["factory_source_component"])
        self.schema(True)
        self.assertIn("local source build only",self.run_cli("--help").stdout)
        self.assertIn("source-only factory component",self.run_cli("skill","show").stdout)
        public=json.loads(self.run_cli("factory","template").stdout)
        self.assertEqual(public["dependency_lock"]["package_count"],275)
        self.assertNotIn("keymap",json.dumps(public))
        p=self.root/"new.json"
        receipt=json.loads(self.run_cli("factory","new",p).stdout)
        self.assertFalse(receipt["flash_authority"])
        self.assertEqual(stat.S_IMODE(p.stat().st_mode),0o600)
        body={"schema":"tmk.factory-project.v1","base_source":"b7bfc341536534b39cb3c6bdeaca7bc186243cdc",
            "rmk_commit":"c803cdf737f6f0b3395a7a0021434176a7009082",
            "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,
                "part_number":"SYNTHETIC-DIRECT","name":"Synthetic direct package"},
            "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
            "identity":{"product_name":"direct-test"},
            "matrix":{"matrix_type":"direct_pin","direct_pin_low_active":True,"direct_pins":[["P1_06",None],["P1_11","P1_13"]]},
            "layout":{"positions":[[0,0],[1,0],[1,1]],"unlock_keys":[[0,0],[1,1]]},
            "features":{"ble_profiles":3,"layer_capacity":2},"keymap":[["A","B","C"]],"hardware_geometry":None}
        inp=self.root/"input.json";recipe=self.root/"recovery.json";out=self.root/"direct-source"
        inp.write_text(json.dumps(body))
        self.run_cli("factory","seal",inp,recipe)
        stage=json.loads(self.run_cli("factory","stage",recipe,"--output",out).stdout)
        self.assertEqual(stage["wiring_summary"]["holes"],1)
        self.assertFalse(stage["wiring_summary"]["physical_wiring_verified"])
        self.assertFalse(stage["flash_authority"])
        self.assertIn('matrix_type = "direct_pin"',(out/"keyboard.toml").read_text())
        self.assertTrue((out/"Cargo.lock").is_file())
        self.assertFalse(list(self.root.rglob("*.uf2")))
        self.run_cli("factory","flash",code=2)
        self.run_cli("upgrade","--version","v9.9.9",code=1)
        for shell in ("bash","fish","zsh"):
            self.assertIn("factory",self.run_cli("completions",shell).stdout)

    def test_component_tamper_and_extra_files_refused(self):
        self.stage();self.schema(True)
        p=self.install/"factory/template/Cargo.lock";raw=p.read_bytes()
        p.write_bytes(raw+b" ");self.schema(False)
        self.run_cli("factory","new",self.root/"blocked.json",code=1)
        self.assertFalse((self.root/"blocked.json").exists())
        p.write_bytes(raw);self.schema(True)
        extra=self.install/"factory/extra.py";extra.write_text("pass")
        self.schema(False);extra.unlink()
        self.schema(True)
        p.unlink();p.symlink_to(FACTORY/"template/Cargo.lock")
        self.schema(False)

    def test_wrong_feature_desktop_digest_refuses_before_writes(self):
        self.stage(sha="0"*64,code=1)
        self.assertFalse((self.install/"tmk").exists())
        self.assertFalse((self.install/"factory").exists())

if __name__=="__main__":unittest.main()
