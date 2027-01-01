#!/usr/bin/env python3
"""Optional firmware-review admission and coexistence; no live controller access."""
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE=Path(__file__).resolve().parent
POLICY=runpy.run_path(str(HERE/"beta_cli.py"))
STAGE=HERE/"stage_beta_cli.py"
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()

class ReviewComponent(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmk-review-component-")
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.home=self.root/"home";self.home.mkdir(mode=0o700)
        self.data=self.root/"data";self.data.mkdir(mode=0o700)
        base=self.data/"ticklemykeys/rmk"
        self.stable=base/"releases/v0.3.3";self.stable.mkdir(parents=True)
        (self.stable/"keep").write_text("stable")
        self.current=base/"current";self.current.symlink_to("releases/v0.3.3")
        self.source="b"*40
        self.install=base/"beta/releases"/("tmk-workbench-beta-"+self.source[:12]);self.install.mkdir(parents=True)
        for name,source in (("owner-inspect-source","tmk-rmk-owner"),("tmk-rmk-owner.service","tmk-rmk-owner.service"),("tmk-rmk-owner@.service","tmk-rmk-owner@.service")):
            shutil.copy2(HERE/source,self.install/name)
        (self.install/"owner-inspect-source").chmod(0o755)
        (self.install/"rmk-status").write_text("#!/bin/sh\nexit 127\n");(self.install/"rmk-status").chmod(0o755)
        (self.install/"SOURCE-COMMIT").write_text(self.source+"\n")
        (self.install/"VERSION").write_text("0.3.2\n")
        # Test-only marker bytes, not an executable implementation. The
        # separate exact native archive gate exercises real ELF descriptor exec.
        (self.install/"rmk-desktop").write_bytes(b"\x7fELF synthetic Firmware review")
        (self.install/"rmk-desktop").chmod(0o755)
        self.component=self.root/"component";self.component.mkdir(mode=0o700)
        (self.component/"tmk-firmware-review").write_bytes(b"\x7fELF synthetic read-only")
        (self.component/"tmk-firmware-review").chmod(0o755)
        shutil.copy2(HERE.parent/"firmware-catalog/rynk04-review-source.json",self.component/"rynk04-review-source.json")
        shutil.copy2(HERE.parent/"rmk-desktop/firmware-review-README.md",self.component/"README.md")
        (self.component/"THIRD-PARTY-NOTICES.txt").write_text("synthetic notice fixture")
        notice={"schema":"tmk.firmware-review.notices.v1","direct_roots":["libc","serde","serde_json"],
                "missing":[],"linked_archive_crates":["serde_json"],"unique_notice_texts":1,
                "dependency_packages":[{"name":name,"text_sha256":["a"*64]} for name in ("libc","serde","serde_json")]}
        (self.component/"NOTICE-INVENTORY.json").write_text(json.dumps(notice))
        self.env=dict(os.environ,HOME=str(self.home),XDG_DATA_HOME=str(self.data))
    def tearDown(self):
        self.assertEqual(os.readlink(self.current),"releases/v0.3.3")
        self.assertEqual((self.stable/"keep").read_text(),"stable")
        self.assertEqual({p.name for p in self.stable.iterdir()},{"keep"})
    def stage(self,*args,ok=True):
        p=subprocess.run([sys.executable,str(STAGE),"--directory",str(self.install),*args],capture_output=True,text=True)
        self.assertEqual(p.returncode==0,ok,p.stdout+p.stderr)
        return p
    def flags(self):
        return ["--firmware-review-component-dir",str(self.component),
                "--firmware-review-desktop-sha256",sha(self.install/"rmk-desktop"),
                "--firmware-review-binary-sha256",sha(self.component/"tmk-firmware-review")]
    def call(self,*args,ok=True):
        p=subprocess.run([str(self.install/"tmk"),*args],env=self.env,capture_output=True,text=True,timeout=30)
        self.assertEqual(p.returncode==0,ok,p.stdout+p.stderr)
        return p
    def schema(self):return json.loads(self.call("schema","--json").stdout)
    def assert_review(self,admitted):
        s=self.schema();self.assertEqual(s["firmware_review_component"]["admitted"],admitted)
        ids={x["id"] for x in s["operations"]};wanted=POLICY["REVIEW_OPERATIONS"]
        self.assertEqual(ids&wanted,wanted if admitted else set())
        self.assertEqual(set(s["unavailable"])&wanted,set() if admitted else wanted)
        self.assertFalse(s["firmware_review_component"]["transfer_admitted"])
        self.assertFalse({"firmware.verify","firmware.verify-device","flash","config.write","upgrade"}&ids)
        return s
    def test_default_excludes_both_and_refuses_firmware(self):
        before={p.name for p in self.install.iterdir()}
        self.stage()
        self.assertEqual({p.name for p in self.install.iterdir()}-before,{"tmk","tmk-beta-owner-read","tmk-agent-source","keymap_inventory.py","KEYMAP-INVENTORY.md","BETA-CLI-MANIFEST.json","SHA256SUMS"})
        self.assertFalse(self.assert_review(False)["factory_component"]["admitted"])
        for args in (("firmware","catalog","--json"),("firmware","scan","--json"),("firmware","review","--json"),("help","firmware")):
            self.call(*args,ok=False)
        for shell in ("bash","fish","zsh"):
            self.assertNotIn("firmware",self.call("completions",shell).stdout)
    def test_both_markers_exact_and_tamper_disables_only_review(self):
        self.stage("--factory-desktop-sha256",sha(self.install/"rmk-desktop"),*self.flags())
        factory_available=sys.version_info >= (3,11)
        s=self.assert_review(True);self.assertEqual(s["factory_component"]["admitted"],factory_available)
        self.assertEqual(s["factory_runtime"]["available"],factory_available)
        manifest=json.loads((self.install/"BETA-CLI-MANIFEST.json").read_text())
        self.assertEqual(set(manifest["files"]),set(POLICY["LIMITS"]))
        sums={line.split("  ",1)[1]:line.split("  ",1)[0] for line in (self.install/"SHA256SUMS").read_text().splitlines()}
        self.assertEqual(sums["FACTORY-COMPONENT.json"],sha(self.install/"FACTORY-COMPONENT.json"))
        self.assertEqual(sums["FIRMWARE-REVIEW-COMPONENT.json"],sha(self.install/"FIRMWARE-REVIEW-COMPONENT.json"))
        self.assertNotIn("factory",sums);self.assertNotIn("firmware-review",sums)
        self.assertIn("review",self.call("help","firmware").stdout.lower())
        self.assertIn("--receipt",self.call("help","firmware","review").stdout)
        self.assertIn("private local",self.call("skill","show").stdout)
        for shell in ("bash","fish","zsh"):
            text=self.call("completions",shell).stdout
            self.assertIn("firmware",text);self.assertIn("review",text)
            self.assertEqual("factory" in text,factory_available)
            self.assertNotIn("verify-device",text)
        for args in (("firmware","transfer","--yes"),("firmware","verify","ironhorse","/tmp/a"),("firmware","scan","--json","--receipt","/tmp/file"),("firmware","review","--model","ironhorse","--candidate","mount-1-usb-1-2","--uf2","/tmp/a","--json","--yes")):
            self.call(*args,ok=False)
        private=subprocess.run([sys.executable,str(self.install/"tmk-agent-source"),"firmware","catalog","--json"],env=self.env,capture_output=True,text=True)
        self.assertNotEqual(private.returncode,0)
        binary=self.install/"firmware-review/tmk-firmware-review";old=binary.read_bytes();binary.write_bytes(old+b"changed")
        self.assertEqual(self.assert_review(False)["factory_component"]["admitted"],factory_available)
        self.call("firmware","catalog","--json",ok=False)
        binary.write_bytes(old)
        self.assertEqual(self.assert_review(True)["factory_component"]["admitted"],factory_available)
        cat=self.install/"firmware-review/rynk04-review-source.json";cat.write_text("{}")
        self.assertEqual(self.assert_review(False)["factory_component"]["admitted"],factory_available)
    def test_partial_flags_and_preexisting_optional_dir_refused_before_stage(self):
        self.stage("--firmware-review-component-dir",str(self.component),ok=False)
        self.assertFalse((self.install/"tmk").exists())
        (self.install/"firmware-review").mkdir()
        self.stage(ok=False)
        self.assertFalse((self.install/"tmk").exists())

if __name__=="__main__":unittest.main()
