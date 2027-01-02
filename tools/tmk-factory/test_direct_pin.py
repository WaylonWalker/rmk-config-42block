#!/usr/bin/env python3
"""Explicit direct-pin source recipes, synthetic only, no actual Clutch pinout."""
import copy,hashlib,json,pathlib,sys,tempfile,tomllib,unittest
import tmk_factory as p
import tmk_factory_build as compiler
def legacy():
    return {"schema":p.SCHEMA,"base_source":p.SOURCE,"rmk_commit":p.RMK,
       "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC-DIRECT","name":"Synthetic wiring test"},
       "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
       "identity":{"product_name":"wire-test"},"matrix":{"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},
       "layout":{"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},"features":{"ble_profiles":3,"layer_capacity":2},
       "keymap":[["A","B","C"]],"hardware_geometry":None}
def direct(low=True):
    v=legacy()
    # Synthetic GPIOs only; never the user's actual Clutch wiring.
    v["matrix"]={"matrix_type":"direct_pin","direct_pin_low_active":low,
        "direct_pins":[["P1_06",None,"P1_11"],["P1_13","P1_15",None],[None,"P0_02","P0_29"]]}
    v["layout"]={"positions":[[0,0],[0,2],[1,0],[1,1],[2,1],[2,2]],"unlock_keys":[[0,0],[2,2]]}
    v["keymap"]=[list("ABCDEF")]
    return v
class DirectPin(unittest.TestCase):
    def test_existing_diode_matrix_recipe_and_exact_source_unchanged(self):
        v=legacy()
        # Independently captured from exact e154 helper before direct-pin edit.
        self.assertEqual(p.digest(v),"6ea0fcfeaa26ff8e9974d25ed20725e109750a88f078bbfe4df35172b5605861")
        self.assertEqual(hashlib.sha256(p.render(v)).hexdigest(),"d47942e3400fe17f0b54b40ef8f8968c2173b9d48035cc439a70b1d812182a1f")
        self.assertIsNone(p.wiring_summary(v))
    def test_typed_direct_gpio_grid_holes_and_polarity(self):
        lo,hi=direct(True),direct(False)
        for v in (lo,hi):
            t=tomllib.loads(p.render(v).decode())
            self.assertEqual(t["matrix"]["matrix_type"],"direct_pin")
            self.assertEqual(t["matrix"]["direct_pin_low_active"],v["matrix"]["direct_pin_low_active"])
            self.assertEqual(t["matrix"]["direct_pins"],[["P1_06","_","P1_11"],["P1_13","P1_15","_"],["_","P0_02","P0_29"]])
            self.assertNotIn("row_pins",t["matrix"]);self.assertNotIn("col_pins",t["matrix"])
            self.assertEqual(t["layout"]["map"],"(0,0) [1] (0,2)\n(1,0) (1,1) [1]\n[1] (2,1) (2,2)\n")
            self.assertEqual(t["keymap"]["layer"][0]["keys"],"A B\nC D\nE F\n")
            self.assertEqual(p.wiring_summary(v)["holes"],3)
        self.assertNotEqual(p.digest(lo),p.digest(hi));self.assertNotEqual(p.render(lo),p.render(hi))
    def test_invalid_direct_wiring_and_physical_mapping_fail_closed(self):
        def mutate_grid(v):v["matrix"]["direct_pins"][1][0]="P1_06"
        def reserved(v):v["matrix"]["direct_pins"][0][0]="P0_18"
        def raw_hole(v):v["matrix"]["direct_pins"][0][1]="_"
        def ragged(v):v["matrix"]["direct_pins"][1].pop()
        def emptyrow(v):v["matrix"]["direct_pins"][0]=[None,None,None]
        def emptycol(v):
            for row in v["matrix"]["direct_pins"]:row[0]=None
        def polarity_missing(v):del v["matrix"]["direct_pin_low_active"]
        def polarity_wrong(v):v["matrix"]["direct_pin_low_active"]=1
        def mismatch(v):v["layout"]["positions"][1]=[0,1]
        def unlock_hole(v):v["layout"]["unlock_keys"][0]=[0,1]
        def missing_key(v):v["keymap"][0].pop()
        def mixed(v):v["matrix"]["row2col"]=False
        def unconfirmed(v):v["controller"]["wiring_confirmed"]=False
        for mutate in (mutate_grid,reserved,raw_hole,ragged,emptyrow,emptycol,polarity_missing,polarity_wrong,mismatch,unlock_hole,missing_key,mixed,unconfirmed):
            v=direct();mutate(v)
            with self.subTest(mutate=mutate.__name__):
                with self.assertRaises(ValueError):p.render(v)
    def test_exact_direct_source_receipt_validated_by_compiler(self):
        with tempfile.TemporaryDirectory() as d:
            root=pathlib.Path(d)/"stage"
            p.stage(direct(),pathlib.Path(__file__).resolve().parent/"template",root)
            got=compiler.plan(root,"1.101.0","x86_64-unknown-linux-gnu","0.1.12")
            self.assertEqual(got["wiring_summary"],p.wiring_summary(direct()))
            receipt=root/"source-receipt.json";r=json.loads(receipt.read_text());r["wiring_summary"]["holes"]=0
            receipt.write_text(json.dumps(r))
            with self.assertRaises(ValueError):compiler.read_pinned_stage(root)
if __name__=="__main__":
    if len(sys.argv)==4 and sys.argv[1]=="fixture":
        body={"legacy":legacy(),"direct-low":direct(True),"direct-high":direct(False)}[sys.argv[3]]
        p.write_new(sys.argv[2],p.seal(body))
    else:unittest.main()
