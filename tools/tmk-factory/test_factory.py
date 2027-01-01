import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
import tmk_factory as f

ROOT=pathlib.Path(__file__).resolve().parents[2]
def example():
    d=f.draft()
    d.update(
      model={"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC-3","name":"Synthetic three key"},
      controller={"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
      identity={"product_name":"factory-test"},
      matrix={"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},
      layout={"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},
      features={"ble_profiles":3},keymap=[["A","B","C"]],
      hardware_geometry={"frame":f.FRAME,"catalog_manifest_sha256":"1"*64,"geometry_sha256":"2"*64,
          "usb_anchor":{"x_um":-2500,"y_um":30000,"z_um":None,"yaw_mdeg":90000,"kind":"usb-c"}})
    return d

class Tests(unittest.TestCase):
    def test_draft_and_strict_complete(self):
        self.assertEqual(f.open_project(f.seal(f.draft())),f.draft())
        with self.assertRaises(ValueError):f.render(f.draft())
    def test_pinned_inputs_and_deterministic_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            a=pathlib.Path(tmp)/"a";b=pathlib.Path(tmp)/"b"
            r1=f.stage(example(),ROOT,a);r2=f.stage(example(),ROOT,b)
            self.assertEqual(r1,r2)
            self.assertFalse(r1["flash_authority"])
            self.assertEqual(r1["build_status"],"not-built")
            self.assertEqual((a/"keyboard.toml").read_bytes(),(b/"keyboard.toml").read_bytes())
            self.assertEqual(f.tomllib.loads((a/"keyboard.toml").read_text())["host"]["write_requires_unlock"],True)
            with self.assertRaises(ValueError):f.stage(example(),ROOT,a)
    def test_corrupt_seal_and_extra(self):
        d=f.seal(example());d["body"]["identity"]["product_name"]="changed"
        with self.assertRaises(ValueError):f.open_project(d)
        d=example();d["hardware_geometry"]["svg_url"]="https://example.com"
        with self.assertRaises(ValueError):f.seal(d)
    def test_bad_wiring_and_actions(self):
        for mutate in [
            lambda d:d["matrix"]["col_pins"].__setitem__(0,"P1_06"),
            lambda d:d["matrix"]["col_pins"].__setitem__(0,"P0_01"),
            lambda d:d["layout"]["unlock_keys"].__setitem__(1,[0,0]),
            lambda d:d["keymap"][0].__setitem__(0,"Bootloader"),
            lambda d:d["controller"].__setitem__("wiring_confirmed",False),
            lambda d:d["identity"].__setitem__("product_name","bad\nvalue"),
            lambda d:d["hardware_geometry"]["usb_anchor"].__setitem__("yaw_mdeg",360000),
        ]:
            d=example();mutate(d)
            with self.assertRaises(ValueError):f.render(d)
    def test_cli(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=pathlib.Path(tmp)/"draft.json"
            script=pathlib.Path(f.__file__)
            def run(*a):return subprocess.run([sys.executable,"-B",str(script),*map(str,a)],capture_output=True)
            self.assertEqual(run("new",p).returncode,0)
            self.assertEqual(run("new",p).returncode,2)
            self.assertEqual(run("validate",p).returncode,0)
            self.assertEqual(run("validate",p,"--complete").returncode,2)

if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--stage-fixture":
        f.stage(example(), ROOT, sys.argv[2])
    else:
        unittest.main()
