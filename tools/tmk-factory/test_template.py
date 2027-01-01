#!/usr/bin/env python3
"""Exact public template/dependency receipt tests, no hardware or network."""
import hashlib,json,pathlib,shutil,sys,tempfile,unittest
import tmk_factory as project
import tmk_factory_build as compiler
TEMPLATE=pathlib.Path(__file__).resolve().parent/"template"
def body():
    return {"schema":project.SCHEMA,"base_source":project.SOURCE,"rmk_commit":project.RMK,
        "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC-3","name":"Synthetic three key"},
        "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
        "identity":{"product_name":"factory-test"},"matrix":{"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},
        "layout":{"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},"features":{"ble_profiles":3},
        "keymap":[["A","B","C"]],"hardware_geometry":None}
class TemplateTests(unittest.TestCase):
    def test_public_receipt_exact_lock(self):
        r=project.template_receipt(TEMPLATE);self.assertEqual(set(r["files"]),set(project.INPUTS))
        self.assertEqual({k:v["git_blob_sha1"] for k,v in r["files"].items()},project.INPUTS)
        d=r["dependency_lock"];self.assertEqual(d["package_count"],275)
        self.assertEqual(d["counts"],{"registry":246,"git":28,"local":1})
        self.assertEqual(d["cargo_lock_sha256"],"27eeb948e43e7f0330d4dbcec6b0fe306193e6743a30d6243f1fede928e827a3")
        self.assertEqual(d["package_inventory_sha256"],"4ad7f5002c16eb6fa6842908a23371e66af6ae3c590f69f6e77d3b6a256ff26b")
        self.assertEqual(len(d["exact_public_git_sources"]),6)
        self.assertNotIn("keymap",json.dumps(r));self.assertNotIn("project_sha256",r);self.assertFalse(r["flash_authority"])
    def test_tampered_or_symlinked_template_refuses_before_output(self):
        with tempfile.TemporaryDirectory() as d:
            root=pathlib.Path(d);source=root/"template";shutil.copytree(TEMPLATE,source)
            p=source/"Cargo.lock";p.write_bytes(p.read_bytes()+b"\n")
            out=root/"new-source"
            with self.assertRaises(ValueError):project.stage(body(),source,out)
            self.assertFalse(out.exists())
            p.unlink();p.symlink_to(TEMPLATE/"Cargo.lock")
            with self.assertRaises(ValueError):project.stage(body(),source,out)
            self.assertFalse(out.exists())
    def test_stage_and_cache_identity_unchanged(self):
        with tempfile.TemporaryDirectory() as d:
            out=pathlib.Path(d)/"source";stage=project.stage(body(),TEMPLATE,out)
            p=compiler.plan(out,"1.101.0","x86_64-unknown-linux-gnu","0.1.12")
            self.assertEqual(p["cache_key"],project.digest(p["inputs"]))
            self.assertEqual(stage["dependency_lock"],p["dependency_lock"])
            self.assertEqual(p["inputs"]["files"]["Cargo.lock"],stage["dependency_lock"]["cargo_lock_sha256"])
            self.assertFalse(p["flash_authority"])
            receipt=json.loads((out/"source-receipt.json").read_text());receipt["dependency_lock"]["counts"]["git"]=0
            (out/"source-receipt.json").write_text(json.dumps(receipt))
            with self.assertRaises(ValueError):compiler.plan(out,"1.101.0","x86_64-unknown-linux-gnu","0.1.12")
if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="fixture":
        project.write_new(sys.argv[2],project.seal(body()))
    else:unittest.main()
