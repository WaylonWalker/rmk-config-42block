#!/usr/bin/env python3
"""Explicit capacity reservation and pinned ELF memory-map bounds (synthetic)."""
import copy,json,pathlib,struct,sys,tomllib,unittest
import tmk_factory as p
import tmk_factory_build as compiler
def body(capacity=None):
    pins=sorted(p.PINS);assert len(pins)==16
    v={"schema":p.SCHEMA,"base_source":p.SOURCE,"rmk_commit":p.RMK,
       "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC64","name":"Synthetic matrix capacity"},
       "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
       "identity":{"product_name":"capacity-test"},"matrix":{"row_pins":pins[:8],"col_pins":pins[8:],"row2col":False},
       "layout":{"positions":[[r,c] for r in range(8) for c in range(8)],"unlock_keys":[[0,0],[7,7]]},
       "features":{"ble_profiles":3},"keymap":[["A"]*64],"hardware_geometry":None}
    if capacity is not None:v["features"]["layer_capacity"]=capacity
    return v
class Layers(unittest.TestCase):
    def test_omitted_capacity_preserves_defined_keymap(self):
        a,b=body(),body(8);am,bm=map(lambda v:tomllib.loads(p.render(v).decode())["keymap"],(a,b))
        self.assertEqual(am["layers"],1);self.assertEqual(bm["layers"],8);self.assertEqual(am["layer"],bm["layer"])
        self.assertEqual(len(bm["layer"]),1)
        self.assertEqual(p.layer_allocation(b)["reserved_transparent_layers"],7)
        self.assertFalse(p.layer_allocation(b)["runtime_reallocation"])
        self.assertNotEqual(p.digest(a),p.digest(b))
    def test_capacity_bounds_and_no_silent_shrink(self):
        for n in (0,9,True):
            with self.assertRaises(ValueError):p.validate(body(n),True)
        v=body(1);v["keymap"].append(["B"]*64)
        with self.assertRaises(ValueError):p.render(v)
        self.assertFalse(p.layer_allocation(body())["runtime_reallocation"])
    def test_elf_segment_bounds_independent(self):
        raw=bytearray(512);raw[:6]=b"\x7fELF\x01\x01"
        struct.pack_into("<H",raw,18,40);struct.pack_into("<I",raw,28,52);struct.pack_into("<HH",raw,42,32,2)
        struct.pack_into("<8I",raw,52,1,128,0x1000,0x1000,16,16,5,4)
        struct.pack_into("<8I",raw,84,1,144,0x20000008,0x1010,16,64,6,4)
        r=compiler.elf_memory_receipt(bytes(raw));self.assertEqual(r["flash_high_water"],0x1020);self.assertEqual(r["ram_high_water"],0x20000048)
        struct.pack_into("<I",raw,84+12,0xA0000)
        with self.assertRaises(ValueError):compiler.elf_memory_receipt(bytes(raw))
if __name__=="__main__":
    if len(sys.argv)==4 and sys.argv[1]=="fixture":
        p.write_new(sys.argv[2],p.seal(body(None if sys.argv[3]=="default" else int(sys.argv[3]))))
    else:unittest.main()
