import copy
import hashlib
import json
from pathlib import Path
import shutil
import struct
import tempfile
import unittest
from unittest.mock import patch

import repair_passport as rp
import review_build as rb
from test_repair_passport import ROOT, synthetic_body

class FakeRunner:
    def __init__(self):
        self.calls=[]
        self.dirty=False
        self.wrong_head=False
        self.bad_layout=False
        self.bad_containment=False
    def __call__(self, args, cwd, timeout):
        self.calls.append(list(args))
        if "HEAD^{commit}" in args: return ("wrong" if self.wrong_head else rp.BASE)+"\n"
        if "HEAD^{tree}" in args: return rb.TREE+"\n"
        if "status" in args: return "?? unreviewed\n" if self.dirty else ""
        if any(x.endswith("/scripts/validate_tmk_sam.py") for x in args):
            return "PASS: source-pinned SAM synthetic fake runner\n"
        if any(x.endswith("/scripts/verify_tmk_sam_compiled_layout.py") for x in args):
            return "BAD" if self.bad_layout else "PASS: decoded exact compiled Rynk layout synthetic fake runner\n"
        if any(x.endswith("/scripts/verify_rynk04_sam_beta.py") for x in args):
            uf2,binary=map(Path,args[-2:])
            a=uf2.read_bytes(); b=binary.read_bytes()
            return json.dumps({"sha256":("0"*64 if self.bad_containment else hashlib.sha256(a).hexdigest()),
                               "application_bytes":len(b),"bytes":len(a),"hardware_qualification":"HOLD"})
        raise AssertionError("unexpected command")

class TestBuildReview(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        td=Path(self.tmp.name)
        self.rollback=td/"rollback.uf2"
        # Framing only; no real board image. Identity is injected only by test.
        raw=struct.pack("<8I",0x0A324655,0x9E5D5157,0x2000,0x1000,256,0,1,0xADA52840)+bytes(476)+struct.pack("<I",0x0AB16F30)
        self.rollback.write_bytes(raw)
        self.passport=rp.seal(synthetic_body(raw),ROOT)
        self.known={hashlib.sha256(raw).hexdigest():{"model":"tmk-sam","protocol":"synthetic fixture","bytes":len(raw),"source":None,"run":None}}
        self.runner=FakeRunner()
        self.binary=td/"candidate.bin"; self.binary.write_bytes(b"tmk-sam SYNTHETIC NOT A FIRMWARE")
        self.uf2=td/"candidate.uf2"; self.uf2.write_bytes(b"fake runner fixture, not a UF2")
    def review(self):
        with patch.object(rb,"ROLLBACK",self.known):
            out=rb.review(self.passport,ROOT,self.rollback,self.runner)
        self.addCleanup(shutil.rmtree,out["stage_dir"],ignore_errors=True)
        return out
    def verify(self,info,review_sha=None,config=None):
        with patch.object(rb,"ROLLBACK",self.known):
            return rb.verify_candidate(self.passport,ROOT,self.rollback,review_sha or info["review_sha256"],
                config or Path(info["stage_dir"])/"keyboard.toml",self.binary,self.uf2,self.runner)
    def test_review_portable_and_hold(self):
        a=self.review();b=self.review()
        self.assertEqual(a["review_sha256"],b["review_sha256"])
        self.assertNotEqual(a["stage_dir"],b["stage_dir"])
        plan=a["plan"]
        self.assertEqual(plan["corrected_build_admission"],"HOLD")
        self.assertEqual(plan["blocker"],rb.BLOCKER)
        self.assertFalse(plan["flash_authorized"])
        self.assertIn("--offline",plan["future_offline_args"])
        self.assertEqual(plan["future_offline_env"]["CARGO_NET_OFFLINE"],"true")
        self.assertTrue(any("validate_tmk_sam.py" in " ".join(c) for c in self.runner.calls))
        self.assertFalse(any("cargo" in c or "build.sh" in c for c in self.runner.calls))
    def test_dirty_and_wrong_commit_refused(self):
        self.runner.dirty=True
        with self.assertRaisesRegex(rp.Invalid,"source_checkout_not_clean"):
            self.review()
        self.runner.dirty=False; self.runner.wrong_head=True
        with self.assertRaisesRegex(rp.Invalid,"base_commit_mismatch"):
            self.review()
    def test_unknown_rollback_refused_real_allowlist(self):
        with self.assertRaisesRegex(rp.Invalid,"unknown_sam_rollback_identity"):
            rb.review(self.passport,ROOT,self.rollback,self.runner)
    def test_candidate_review_and_artifacts(self):
        info=self.review()
        out=self.verify(info)
        self.assertEqual(out["compiled_layout"],"PASS")
        self.assertEqual(out["compiled_gpio_map"],"UNPROVEN")
        self.assertEqual(out["source_to_binary_provenance"],"UNPROVEN")
        self.assertFalse(out["flash_authorized"])
        self.assertFalse(out["build_executed"])
        self.assertFalse(out["release_authorized"])
        self.assertEqual(out["physical_qualification"],"HOLD")
        self.assertTrue(any("verify_tmk_sam_compiled_layout.py" in " ".join(c) for c in self.runner.calls))
        self.assertTrue(any("verify_rynk04_sam_beta.py" in " ".join(c) for c in self.runner.calls))
        self.assertFalse(any("cargo" in c for c in self.runner.calls))
    def test_bad_review_config_identity_layout_or_containment(self):
        info=self.review()
        with self.assertRaisesRegex(rp.Invalid,"review_digest_mismatch"):
            self.verify(info,review_sha="0"*64)
        cfg=Path(self.tmp.name)/"bad.toml";cfg.write_text("wrong")
        with self.assertRaisesRegex(rp.Invalid,"candidate_config_mismatch"):
            self.verify(info,config=cfg)
        self.binary.write_bytes(b"wrong board identity")
        with self.assertRaisesRegex(rp.Invalid,"candidate_product_identity_mismatch"):
            self.verify(info)
        self.binary.write_bytes(b"tmk-sam synthetic")
        self.runner.bad_layout=True
        with self.assertRaisesRegex(rp.Invalid,"compiled_layout_evidence_missing"):
            self.verify(info)
        self.runner.bad_layout=False;self.runner.bad_containment=True
        with self.assertRaisesRegex(rp.Invalid,"containment_receipt_mismatch"):
            self.verify(info)
 
if __name__=="__main__":
    unittest.main()
