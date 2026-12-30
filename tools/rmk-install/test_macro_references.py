"""Source-only typed macro-reference fixtures; no controller, service or writes."""
import contextlib, copy, hashlib, importlib.machinery, importlib.util, io, json, os
from pathlib import Path
import subprocess, sys, tempfile, unittest
from unittest.mock import patch
ROOT=Path(__file__).resolve().parent
def load(name,path):
    l=importlib.machinery.SourceFileLoader(name,str(path));s=importlib.util.spec_from_loader(name,l);m=importlib.util.module_from_spec(s);l.exec_module(m);return m
cli=load("macro_cli",ROOT/"tmk")
owner=load("macro_owner",ROOT/"tmk-rmk-owner")
inventory=load("macro_inventory",ROOT/"keymap_inventory.py")
CFG={"device":"fixture","owner_identity":"rynk:PRIVATE","alias":"PRIVATE_ALIAS"}
def macro(n):return {"TriggerMacro":n}
def sample():
    # Only first 3 matrix cells physically populated; unused fourth is ignored.
    actions=[{"Single":macro(1)},{"TapHold":[macro(1),macro(1),0]},{"Sticky":[macro(1),0]},{"Single":macro(1)},
             {"Tap":macro(1)},{"Single":macro(0)},"No",{"Single":macro(1)}]
    keys=[{"row":0,"col":c,"rect":{"x":c,"y":0,"w":1,"h":1},"r":0,"rect2":None} for c in range(3)]
    caps={k:0 for k in ("num_encoders","max_combos","max_combo_keys","max_macros","macro_space_size","max_morses","max_patterns_per_key","max_forks","num_split_peripherals","num_ble_profiles","max_connections","max_payload_size","max_bulk_keys","max_bulk_items")}
    caps.update(num_rows=1,num_cols=4,num_layers=2,max_macros=2,macro_space_size=128,macros_writable=False,
      storage_enabled=True,lighting_enabled=False,is_split=False,ble_enabled=True,bulk_transfer_supported=True,dongle_profile=None)
    return {"connected":True,"device":"fixture","owner_identity":"rynk:PRIVATE","transport":"usb","session_generation":1,"error":None,
      "device_info":{"product_name":"fixture","serial_number":"rynk:PRIVATE"},"capabilities":caps,
      "keymap":{"rows":1,"cols":4,"layers":2,"layer_names":["Base","Symbols"],"labels":["PRIVATE_LABEL"]*8,"actions":actions},
      "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":keys}]},"lock":{"locked":True,"unlocking":False}}
def projected(raw=None,slot=1,limit=100):
    raw=sample() if raw is None else raw
    return inventory.project_macro_references(raw["keymap"]["actions"],raw["layout"]["variants"][0]["keys"],1,4,2,2,128,slot,limit)
def receipt():
    r=projected();r.update(profile_id="default",device="fixture",transport="usb",session_generation=1,access="read-only",identity_verified=True);return r

class MacroReferences(unittest.TestCase):
    def test_exact_roles_and_physical_only(self):
        r=projected();self.assertEqual(r["total"],5)
        self.assertEqual([x["role"] for x in r["matches"]],["Single","TapHold.tap","TapHold.hold","Sticky","Tap"])
        self.assertTrue(all(x["col"]<3 for x in r["matches"]))
        self.assertFalse(r["contents_read"]);self.assertIsNone(r["occupancy"]);self.assertFalse(r["physically_verified"])
        self.assertEqual(projected(slot=0)["total"],1)
        self.assertTrue(projected(limit=2)["truncated"]);self.assertEqual(len(projected(limit=2)["matches"]),2)
        for bad in (-1,2,True):
            with self.assertRaises(ValueError):projected(slot=bad)
        bad=sample();bad["layout"]["variants"][0]["keys"].append(bad["layout"]["variants"][0]["keys"][0])
        with self.assertRaises(ValueError):projected(bad)
    def test_owner_one_verified_read_and_race_refusal(self):
        calls=[]
        def peer(command,timeout):calls.append((command,timeout));return sample()
        with patch.object(owner,"inventory_projector",return_value=inventory.project_macro_references),patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",return_value={"default":CFG}),patch.object(owner,"peer_json",side_effect=peer):
            out=io.StringIO()
            with contextlib.redirect_stdout(out):owner.enrolled_macro_references("default",1,100)
            self.assertEqual(calls,[("layout",50)]);result=json.loads(out.getvalue())
            self.assertEqual(result,receipt());self.assertNotIn("PRIVATE",out.getvalue())
        changed={"default":{**CFG,"owner_identity":"rynk:changed"}}
        with patch.object(owner,"inventory_projector",return_value=inventory.project_macro_references),patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",side_effect=[{"default":CFG},{"default":CFG},changed]),patch.object(owner,"peer_json",side_effect=peer):
            with self.assertRaises(ValueError):owner.enrolled_macro_references("default",1,100)
    def test_receipt_refuses_spoofed_or_malformed(self):
        base=receipt();self.assertEqual(cli.validate_macro_references(base,"default",1,100),base)
        for change in ({"profile_id":"other"},{"slot":0},{"contents_read":True},{"occupancy":0},{"device_writes":True},
                       {"matches":base["matches"][:-1]},{"matches":[base["matches"][0]]*5},
                       {"matches":[{**base["matches"][0],"body":"PRIVATE"}]+base["matches"][1:]},
                       {"matches":[base["matches"][0],{**base["matches"][0],"role":"Tap"}]+base["matches"][2:]},
                       {"declared_slots":1},{"total":False}):
            with self.subTest(change=change):
                with self.assertRaises(ValueError):cli.validate_macro_references({**base,**change},"default",1,100)
    def test_actual_cli_checksum_gate_and_schema(self):
        with tempfile.TemporaryDirectory() as temp:
            data=Path(temp);root=data/"ticklemykeys/rmk";release=root/"releases/v0.4.0";release.mkdir(parents=True);(root/"current").symlink_to("releases/v0.4.0")
            (release/"tmk").write_bytes((ROOT/"tmk").read_bytes());(release/"keymap_inventory.py").write_bytes((ROOT/"keymap_inventory.py").read_bytes())
            (release/"KEYMAP-INVENTORY.md").write_text("fixture")
            (release/"VERSION").write_text("v0.4.0");(release/"SOURCE_REVISION").write_text("a"*40);(release/"archive.sha256").write_text("b"*64)
            (release/"manifest.json").write_text(json.dumps({"version":"v0.4.0","source_revision":"a"*40,"archive_sha256":"b"*64}))
            h=release/"tmk-rmk-owner";h.write_text("#!/usr/bin/env python3\nimport sys,json\nassert sys.argv[1:]==['macro-references','--profile','default','--slot','1','--limit','100']\nprint(json.dumps("+repr(receipt())+"))\n");h.chmod(0o700)
            files=("tmk","keymap_inventory.py","KEYMAP-INVENTORY.md","tmk-rmk-owner")
            (release/"SHA256SUMS").write_text("".join(hashlib.sha256((release/f).read_bytes()).hexdigest()+"  "+f+"\n" for f in files))
            def run(*args):return subprocess.run([sys.executable,str(release/"tmk"),*args],env={**os.environ,"XDG_DATA_HOME":str(data)},capture_output=True,text=True,timeout=5)
            r=run("macro","references","--profile","default","--slot","1","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(json.loads(r.stdout),receipt())
            ids=[x["id"]for x in json.loads(run("schema","--json").stdout)["operations"]];self.assertIn("macro.references",ids)
            self.assertIn("macro references",run("--skill").stdout)
            self.assertEqual(run("skill","show").stdout,((ROOT/"SKILL.md")if(ROOT/"SKILL.md").exists()else(ROOT.parent.parent/"skills/tmk-agent/SKILL.md")).read_text())
            (release/"keymap_inventory.py").write_text("tampered")
            r=run("macro","references","--profile","default","--slot","1","--json");self.assertEqual(r.returncode,1);self.assertFalse(json.loads(r.stdout)["device_writes"])
            self.assertIn("macro.references",json.loads(run("schema","--json").stdout)["unavailable"])
if __name__=="__main__":unittest.main()
