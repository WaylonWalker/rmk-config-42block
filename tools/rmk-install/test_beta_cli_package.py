#!/usr/bin/env python3
"""Physical-free installed beta package boundary with actual Unix socket fixtures."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import test_behavior_cli as fixture

SOURCE=Path(__file__).resolve().parent

class BetaInstalledCLI(fixture.ActualCLI):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmk-beta-cli-")
        self.root=Path(self.temp.name)
        self.home=self.root/"home";self.home.mkdir(mode=0o700)
        self.runtime=self.root/"run";self.runtime.mkdir(mode=0o700)
        self.config=self.root/"config";self.config.mkdir(mode=0o700)
        self.data=self.root/"data";self.data.mkdir(mode=0o700)
        base=self.data/"ticklemykeys/rmk"
        self.stable=base/"releases/v0.3.1";self.stable.mkdir(parents=True)
        self.stable_marker=self.stable/"sentinel";self.stable_marker.write_text("unchanged")
        self.current=base/"current";self.current.symlink_to("releases/v0.3.1")
        self.source="b"*40
        self.install=base/"beta/releases"/("tmk-workbench-beta-"+self.source[:12]);self.install.mkdir(parents=True)
        shutil.copy2(SOURCE/"tmk-rmk-owner",self.install/"owner-inspect-source")
        (self.install/"owner-inspect-source").chmod(0o755)
        for name in ("tmk-rmk-owner.service","tmk-rmk-owner@.service"):
            shutil.copy2(SOURCE/name,self.install/name)
        shutil.copy2(fixture.__file__,self.install/"rmk-status");(self.install/"rmk-status").chmod(0o755)
        (self.install/"VERSION").write_text("0.3.2\n")
        (self.install/"SOURCE-COMMIT").write_text(self.source+"\n")
        p=subprocess.run([sys.executable,str(SOURCE/"stage_beta_cli.py"),"--directory",str(self.install)],capture_output=True,text=True)
        self.assertEqual(p.returncode,0,p.stdout+p.stderr)
        self.assertTrue(json.loads(p.stdout)["stage_only"])
        self.log=self.root/"events"
        self.env=dict(os.environ,HOME=str(self.home),XDG_RUNTIME_DIR=str(self.runtime),XDG_CONFIG_HOME=str(self.config),XDG_DATA_HOME=str(self.data),FIXTURE_LOG=str(self.log))

    def tearDown(self):
        try:
            self.assertEqual(os.readlink(self.current),"releases/v0.3.1")
            self.assertEqual(self.stable_marker.read_text(),"unchanged")
            self.assertEqual({p.name for p in self.stable.iterdir()},{"sentinel"})
        finally:super().tearDown()

    def raw_call(self,*args,entry="tmk"):
        return subprocess.run([str(self.install/entry),*args],env=self.env,capture_output=True,text=True,timeout=120)

    def test_registry_and_skill_real_package(self):
        rc,v=self.call("schema","--json");self.assertEqual(rc,0)
        ids={x["id"] for x in v["operations"]}
        self.assertTrue({"behaviors.inspect","behaviors.inspect-usb","behaviors.usb-devices","devices","status","inventory","macro.references","config.inspect-layer","config.inspect-binding"}<=ids)
        self.assertFalse({"update.check","upgrade","uninstall","restart","config.plan","config.write","firmware.verify-device","skill.install.confirm"}&ids)
        self.assertTrue(all(x["argv"][0]==str(self.install/"tmk") for x in v["operations"]))
        p=self.raw_call("skill","show");self.assertEqual(p.returncode,0,p.stderr);self.assertIn("temporary read-only lease",p.stdout)
        with (self.install/"rmk-status").open("a") as f:f.write("# modified\n")
        for args in (("schema","--json"),("behaviors","inspect","--usb-device",fixture.PRODUCT,"--serial",fixture.SERIAL,"--json")):
            p=self.raw_call(*args);self.assertEqual(p.returncode,1);self.assertIn("checksum mismatch",p.stderr)
        self.assertEqual(self.events(),[])

    def test_refuse_all_management_and_unverified_helper(self):
        for args in (("upgrade","--version","v0.9.0","--yes"),("rollback","--yes"),("uninstall","--yes"),
                     ("restart","--profile","default","--yes"),("skill","install","--dest","/tmp/no","--confirm","x"),
                     ("config","plan","--profile","default"),("firmware","verify-device","tmk-sam"),
                     ("update","--check","--json"),("setup","inspect","--profile","default","--check-stale")):
            p=self.raw_call(*args);self.assertNotEqual(p.returncode,0,args)
        for args in (("start","--profile","default"),("stop","--profile","default"),("recover-stale",),
                     ("behaviors","--usb-device",fixture.PRODUCT),("macro-references",),("binding-inspect","--profile","default")):
            p=self.raw_call(*args,entry="tmk-beta-owner-read");self.assertNotEqual(p.returncode,0,args)
        self.assertEqual(self.events(),[])
        with (self.install/"owner-inspect-source").open("a") as f:f.write("# tampered\n")
        p=self.raw_call("behaviors","usb-devices","--json");self.assertEqual(p.returncode,1);self.assertIn("checksum mismatch",p.stderr)
        p=self.raw_call("behavior-usb-devices",entry="tmk-beta-owner-read");self.assertEqual(p.returncode,1)
        self.assertEqual(self.events(),[])

    def test_version_help_completions_and_not_unverified_other_tag(self):
        p=self.raw_call("--version-json");self.assertEqual(p.returncode,0,p.stderr)
        self.assertEqual(json.loads(p.stdout)["source_commit"],self.source)
        self.assertEqual(self.raw_call("--version").stdout.strip(),"0.3.2")
        p=self.raw_call("--help");self.assertEqual(p.returncode,0);self.assertIn("beta",p.stdout);self.assertIn("behaviors inspect",p.stdout)
        p=self.raw_call("help","config");self.assertEqual(p.returncode,0);self.assertNotIn("config plan",p.stdout)
        for shell in ("bash","fish","zsh"):
            p=self.raw_call("completions",shell);self.assertEqual(p.returncode,0,p.stderr);self.assertIn("behaviors",p.stdout);self.assertNotIn("upgrade",p.stdout)
        target=self.install.with_name("tmk-workbench-beta-"+"a"*12)
        self.install.rename(target)
        p=subprocess.run([str(target/"tmk"),"--version"],env=self.env,capture_output=True,text=True)
        self.assertEqual(p.returncode,1);self.assertIn("source/tag/version mismatch",p.stderr)

if __name__=="__main__":unittest.main()
