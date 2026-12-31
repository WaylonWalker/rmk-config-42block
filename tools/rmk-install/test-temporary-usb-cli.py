#!/usr/bin/env python3
"""Synthetic, no hardware, no enrollment or services."""
import contextlib, importlib.machinery, importlib.util, io, json, pathlib, sys, tempfile, unittest
from unittest.mock import patch

HERE=pathlib.Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader("tmk_cli_usb",str(HERE/"tmk"))
spec=importlib.util.spec_from_loader(loader.name,loader)
tmk=importlib.util.module_from_spec(spec);loader.exec_module(tmk)
SERIAL="rynk:sam-fixture"
PRODUCT="tmk-sam"
def desc(product=PRODUCT,serial=SERIAL):
    return {"transport":"usb","name":product,"usb_serial":serial}
def registry(serial="rynk:other-fixture"):
    return {"profiles":[{"profile_id":"default","configured":True,"owner_identity":serial,"device":"other"}],"error":None}
def layout():
    return {"connected":True,"device":PRODUCT,"transport":"usb","error":None,"direct_serial":SERIAL,
            "device_info":{"product_name":PRODUCT,"serial_number":SERIAL,"private":"never-return"},
            "capabilities":{"num_rows":1,"num_cols":3,"num_layers":2},"default_layer":0,
            "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":2},{"row":0,"col":0}]}]},
            "keymap":{"rows":1,"cols":3,"layers":2,"layer_names":["base","nav"],"labels":["A","unused","Q","No","unused","Left"],"actions":["PRIVATE-RawAction"]},
            "lock":{"locked":True,"unlocking":False,"unlock_keys":[[0,2]]}}

class TemporaryUsbTests(unittest.TestCase):
    def test_parser_is_explicit_and_no_mutation_flags(self):
        for args in (["usb","inspect"],["usb","inspect","--product",PRODUCT,"--serial","rynk:RMK"],
                     ["usb","inspect","--product",PRODUCT,"--serial",SERIAL,"--watch"],
                     ["usb","inspect","--product",PRODUCT,"--serial",SERIAL,"--flash"]):
            with contextlib.redirect_stderr(io.StringIO()),self.assertRaises(SystemExit):tmk.parse(args)
        _,a=tmk.parse(["usb","inspect","--product",PRODUCT,"--serial",SERIAL,"--json"])
        self.assertEqual((a.product,a.serial),(PRODUCT,SERIAL))
    def test_version_marker_required_even_if_old_backend_has_usb_flag(self):
        with tempfile.TemporaryDirectory() as d:
            backend=pathlib.Path(d)/"rmk-status";owner=pathlib.Path(d)/"tmk-rmk-owner"
            owner.write_text("fixture")
            for marker,want in (("",False),("Rynk wire protocol 0.4",True)):
                backend.write_text("#!/bin/sh\nprintf '%s\\n' '--selected-usb-serial SERIAL' '"+marker+"'\n");backend.chmod(0o700)
                with patch.object(tmk,"OWNER",owner),patch.object(tmk,"BACKEND",backend):
                    self.assertEqual(tmk.usb_available(),want)
    def test_registry_capability_only_matching_help(self):
        with patch.object(tmk,"usb_available",return_value=False):
            result=tmk.native_schema()
            self.assertIn("usb.inspect",result["unavailable"])
            self.assertNotIn("usb.inspect",{o["id"] for o in result["operations"]})
        with patch.object(tmk,"usb_available",return_value=True):
            result=tmk.native_schema()
            self.assertEqual(result["wire_protocol"],"0.4")
            self.assertIn("usb.inspect",{o["id"] for o in result["operations"]})
    def test_exact_list_and_identity_projection(self):
        with patch.object(tmk,"small_json",side_effect=[registry(),{"devices":[desc(),desc("other","rynk:other-fixture"),{"transport":"ble","name":"ignore","ble_id":"secret"}],"errors":[]}]):
            d=tmk.usb_discover()
        self.assertEqual(d["devices"],[{"product":PRODUCT,"serial":SERIAL,"enrolled":False,"eligible":True},
            {"product":"other","serial":"rynk:other-fixture","enrolled":True,"eligible":False}])
        v=tmk.usb_layout_summary(layout(),PRODUCT,SERIAL)
        self.assertEqual(v["layout"]["coordinates"],[{"row":0,"col":0},{"row":0,"col":2}])
        self.assertEqual(v["keymap"]["binding_labels"],[["A","Q"],["No","Left"]])
        self.assertFalse(v["physical_model_verified"]);self.assertFalse(v["device_writes"])
        for forbidden in (SERIAL,"PRIVATE-RawAction","unlock_keys","never-return","session_generation"):
            self.assertNotIn(forbidden,json.dumps(v))
    def test_duplicate_even_invalid_product_ineligible(self):
        with patch.object(tmk,"small_json",side_effect=[registry(),{"devices":[desc(),desc(None)],"errors":[]}]):
            self.assertFalse(tmk.usb_discover()["devices"][0]["eligible"])
    def test_owned_and_malformed_registry_refuse_before_claim(self):
        with patch.object(tmk,"small_json",side_effect=[registry(SERIAL),{"devices":[desc()],"errors":[]}]),patch.object(tmk,"usb_capture_layout") as capture:
            with self.assertRaises(ValueError):tmk.usb_inspect(PRODUCT,SERIAL)
            capture.assert_not_called()
        with patch.object(tmk,"small_json",return_value={"profiles":[],"error":"unsafe"}),patch.object(tmk,"usb_capture_layout") as capture:
            with self.assertRaises(ValueError):tmk.usb_inspect(PRODUCT,SERIAL)
            capture.assert_not_called()
    def test_fresh_registry_gate_before_and_after(self):
        discovery={"devices":[desc()],"errors":[]}
        with patch.object(tmk,"small_json",side_effect=[registry(),discovery,registry(SERIAL)]),patch.object(tmk,"usb_capture_layout") as capture:
            with self.assertRaises(ValueError):tmk.usb_inspect(PRODUCT,SERIAL)
            capture.assert_not_called()
        with patch.object(tmk,"small_json",side_effect=[registry(),discovery,registry(),registry(SERIAL)]),patch.object(tmk,"usb_capture_layout",return_value=layout()) as capture:
            with self.assertRaises(ValueError):tmk.usb_inspect(PRODUCT,SERIAL)
            capture.assert_called_once_with(PRODUCT,SERIAL)
        with patch.object(tmk,"small_json",side_effect=[registry(),discovery,registry(),registry()]),patch.object(tmk,"usb_capture_layout",return_value=layout()):
            self.assertTrue(tmk.usb_inspect(PRODUCT,SERIAL)["identity_verified"])
    def test_wrong_live_identity_and_invalid_geometry_refuse(self):
        for key,value in (("direct_serial","rynk:wrong"),("device","other"),("transport","ble"),("connected",False)):
            x=layout();x[key]=value
            with self.assertRaises(ValueError):tmk.usb_layout_summary(x,PRODUCT,SERIAL)
        x=layout();x["layout"]["variants"][0]["keys"].append({"row":0,"col":0})
        with self.assertRaises(ValueError):tmk.usb_layout_summary(x,PRODUCT,SERIAL)
    def test_exact_subprocess_stdin_open_and_protocol_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            p=pathlib.Path(d)/"rmk-status"
            expected=["--transport","usb","--device",PRODUCT,"--exact-device","--selected-usb-serial",SERIAL,"--layout"]
            code="#!/usr/bin/env python3\nimport json,select,sys\nassert sys.argv[1:] == "+repr(expected)+"\nassert not select.select([sys.stdin],[],[],0)[0], 'stdin prematurely closed'\nprint("+repr(json.dumps(layout()))+")\n"
            p.write_text(code);p.chmod(0o700)
            with patch.object(tmk,"BACKEND",p):
                self.assertTrue(tmk.usb_capture_layout(PRODUCT,SERIAL)["connected"])
            mismatch={"connected":False,"error":"tmk-sam: protocol version mismatch: firmware speaks v0.3, this tool speaks v0.4. Use a matching configurator."}
            p.write_text("#!/usr/bin/env python3\nprint("+repr(json.dumps(mismatch))+")\n")
            with patch.object(tmk,"BACKEND",p),self.assertRaises(tmk.UsbRefusal) as got:tmk.usb_capture_layout(PRODUCT,SERIAL)
            self.assertEqual((got.exception.code,got.exception.firmware,got.exception.host),("RYNK_PROTOCOL_MISMATCH","0.3","0.4"))
    def test_cli_protocol_refusal_json_no_side_effect(self):
        out=io.StringIO()
        with patch.object(tmk,"usb_available",return_value=True),patch.object(tmk,"usb_inspect",side_effect=tmk.UsbRefusal("RYNK_PROTOCOL_MISMATCH","0.3","0.4")),contextlib.redirect_stdout(out):
            self.assertEqual(tmk.main(["usb","inspect","--product",PRODUCT,"--serial",SERIAL,"--json"]),1)
        result=json.loads(out.getvalue())
        self.assertEqual(result["error_code"],"RYNK_PROTOCOL_MISMATCH")
        self.assertFalse(result["device_writes"])
        self.assertNotIn(SERIAL,out.getvalue())

if __name__=="__main__":unittest.main()
