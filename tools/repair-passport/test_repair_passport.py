import copy
import hashlib
import json
import pathlib
import tempfile
import tomllib
import unittest
import contextlib
import io
import sys
import struct
from unittest.mock import patch

import repair_passport as r

ROOT=pathlib.Path(__file__).resolve().parents[2]

def synthetic_body(rollback):
    # SYNTHETIC evidence only, never a real SAM correction.
    # P0.17 is a reference header pin, not claimed to be this board's thumb row.
    new_rows=list(r.ROWS); new_rows[3]="P0_17"
    return {
        "schema":r.SCHEMA,
        "base":{"commit":r.BASE,"files":dict(r.PINS),"variant":"tmk-sam"},
        "assembly":{"uuid":"12345678-1234-4234-8234-123456789abc","model":"tmk-sam",
                    "part_number":None,"revision":None,"bom_id":None},
        "controller":{"reference":r.REFERENCE,"reference_sha256":r.reference(),
                      "physical_verification":"owner-confirmed-clone-and-free-data-pins",
                      "verified_data_pins":r.ROWS+r.COLS+["P0_17"]},
        "repair":{"row_pins":new_rows,"col_pins":list(r.COLS),"row2col":False,
                  "active_positions":copy.deepcopy(r.POSITIONS),
                  "evidence":{"method":"owner-confirmed-unpowered-continuity",
                              "correction":{"role":"row_pins","index":3,"from":"P1_06","to":"P0_17"}}},
        "rollback":{"firmware_sha256":hashlib.sha256(rollback).hexdigest(),
                    "settings_backup":"not-available-acknowledged"},
    }

class TestRecipe(unittest.TestCase):
    def setUp(self):
        self.rollback=struct.pack("<8I",0x0A324655,0x9E5D5157,0x2000,0x1000,256,0,1,0xADA52840)+bytes(476)+struct.pack("<I",0x0AB16F30)
        self.body=synthetic_body(self.rollback)

    def reject(self, change):
        a=copy.deepcopy(self.body); change(a)
        with self.assertRaises((r.Invalid,ValueError)):
            r.seal(a,ROOT)

    def test_pinned_source_and_deterministic(self):
        a=r.seal(self.body,ROOT)
        b=r.seal(dict(reversed(list(self.body.items()))),ROOT)
        self.assertEqual(r.canonical(a),r.canonical(b))
        self.assertEqual(r.verify(a,ROOT)[2],[self.body["repair"]["evidence"]["correction"]])
        self.assertFalse(r.verify(a,ROOT)[2][0]["to"] == "P1_06")

    def test_integrity_and_strict_json(self):
        p=r.seal(self.body,ROOT)
        p["body"]["assembly"]["revision"]="falsified"
        with self.assertRaises(r.Invalid): r.verify(p,ROOT)
        for raw in (b'{"a":1,"a":2}',b'{"a":NaN}',b" "*65537):
            with self.assertRaises(ValueError): r.parse(raw)

    def test_reject_unsafe_role_and_pin(self):
        for pin in ("P0_04","P0_13","P0_15","P0_18","P1_99","GND","P0_06"):
            self.reject(lambda a:a["repair"]["row_pins"].__setitem__(3,pin))
        self.reject(lambda a:a["repair"]["row_pins"].__setitem__(3,"P0_10"))
        self.reject(lambda a:a["repair"]["row_pins"].__setitem__(3,"P1_11"))
        self.reject(lambda a:a["controller"].__setitem__("physical_verification","inferred"))
        self.reject(lambda a:a["controller"]["verified_data_pins"].remove("P0_17"))

    def test_reject_changed_transform_and_type(self):
        self.reject(lambda a:a["repair"].__setitem__("row2col",True))
        self.reject(lambda a:a["repair"]["active_positions"][18].__setitem__(1,0))
        self.reject(lambda a:a["repair"]["active_positions"][0].__setitem__(0,False))
        self.reject(lambda a:a["repair"]["evidence"]["correction"].__setitem__("index",True))
        self.reject(lambda a:a["repair"]["row_pins"].__setitem__(3,"P1_06"))
        self.reject(lambda a:a["repair"]["evidence"].__setitem__("method","guess"))
        self.reject(lambda a:a["base"].__setitem__("commit","other"))
        self.reject(lambda a:a["base"].__setitem__("variant","ironhorse"))
        self.reject(lambda a:a["assembly"].__setitem__("owner_name","not allowed"))
        self.reject(lambda a:a["controller"].__setitem__("reference_sha256","0"*64))

    def test_stage_no_actual_build_rollback_and_exact_change(self):
        import shutil
        with tempfile.TemporaryDirectory() as td:
            rb=pathlib.Path(td)/"rollback.uf2"; rb.write_bytes(self.rollback)
            packet=r.seal(self.body,ROOT)
            result=r.stage(packet,ROOT,rb)
            try:
                d=pathlib.Path(result["stage_dir"])
                config=tomllib.loads((d/"keyboard.toml").read_text())
                expected=tomllib.loads((ROOT/"variants/tmk-sam.toml").read_text())
                expected["matrix"]["row_pins"][3]="P0_17"
                self.assertEqual(config,expected)
                receipt=json.loads((d/"receipt.json").read_text())
                self.assertFalse(receipt["build_executed"])
                self.assertFalse(receipt["flash_authorized"])
                self.assertFalse(receipt["device_passport_embedded"])
                self.assertEqual(receipt["qualification"],"HOLD")
                self.assertFalse((d/"target").exists())
                self.assertEqual(json.loads((d/"passport.json").read_text()),packet)
            finally:
                shutil.rmtree(result["stage_dir"])
            malformed=b"not uf2"; rb.write_bytes(malformed)
            body=copy.deepcopy(self.body); body["rollback"]["firmware_sha256"]=hashlib.sha256(malformed).hexdigest()
            with self.assertRaises(r.Invalid): r.stage(r.seal(body,ROOT),ROOT,rb)
            rb.write_bytes(b"wrong digest")
            with self.assertRaises(r.Invalid): r.stage(packet,ROOT,rb)
 
    def test_cli_and_base_drift(self):
        with tempfile.TemporaryDirectory() as td:
            f=pathlib.Path(td)/"passport.json"; f.write_bytes(r.canonical(r.seal(self.body,ROOT)))
            with patch.object(sys,"argv",["repair_passport","--source-root",str(ROOT),"validate",str(f)]),contextlib.redirect_stdout(io.StringIO()) as s:
                self.assertEqual(r.main(),0)
                self.assertEqual(json.loads(s.getvalue())["qualification"],"HOLD")
            with self.assertRaises((OSError,r.Invalid)): r.seal(self.body,pathlib.Path(td))

if __name__=="__main__":
    unittest.main()
