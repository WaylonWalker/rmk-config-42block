"""Explicit binding inspection through synthetic verified owner. No device I/O."""
import copy, hashlib, json, os, subprocess, sys, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
from test_macro_references import cli, owner, sample, CFG, ROOT

def typed_sample():
    value=sample()
    value["keymap"]["actions"]=[
        {"Single":{"Key":{"Hid":"A"}}},"No",{"Single":{"LayerOn":1}},
        {"Single":{"Key":{"Hid":"B"}}},
        "Transparent",{"TapHold":[{"Key":{"Hid":"A"}},{"LayerOn":1},0]},
        {"Single":{"TriggerMacro":1}}, "No"]
    return value

def read(value=None, coord=(0,0,0)):
    value=typed_sample() if value is None else value
    with patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",return_value={"default":CFG}),patch.object(owner,"peer_json",return_value=value) as peer:
        receipt=owner.enrolled_binding_inspect("default",*coord)
        peer.assert_called_once_with("layout",timeout=50)
        return receipt

class BindingInspect(unittest.TestCase):
    def test_exact_grammar_and_scope(self):
        for coord,old,hid in [((0,0,0),"Hid:A","A"),((0,0,1),"No",None),((0,0,2),"LayerOn:1",None),
                              ((1,0,0),"Transparent",None),((1,0,1),None,None),((1,0,2),None,None)]:
            with self.subTest(coord=coord):
                r=read(coord=coord)
                self.assertEqual(r["expected_old_layer_action"],old)
                self.assertEqual(r["expected_old_hid"],hid)
                self.assertEqual(r["status"],"supported" if old is not None else "unsupported")
                for k in ("device_writes","apply_authorized","effective_binding_inferred","plan_eligibility_checked"):self.assertFalse(r[k])
                self.assertNotIn("PRIVATE",json.dumps(r))
                self.assertEqual(cli.validate_binding_inspect(r,"default",dict(zip(("layer","row","col"),coord))),r)
                if old is not None:self.assertEqual(cli.layer_plan_spec(old,True),typed_sample()["keymap"]["actions"][coord[0]*4+coord[2]])
                if hid is not None:self.assertEqual(cli.ordinary_hid_name(hid),hid)
        for coord in ((0,0,3),(2,0,0),(0,1,0),(False,0,0)):
            with self.assertRaises(ValueError):read(coord=coord)
    def test_fail_closed_types_and_owner_race(self):
        for malformed in ({"Single":{"LayerOn":True}},{"Single":{"LayerOn":2}},{"Single":{"Key":{"Hid":"LShift"}}},
                          {"Single":{"Key":{"Hid":"A","extra":True}}},{"Single":{"Key":{"Hid":"A"}},"other":"bad"}):
            v=typed_sample();v["keymap"]["actions"][0]=malformed
            self.assertIsNone(read(v)["expected_old_layer_action"])
        v=typed_sample();v["keymap"]["actions"].pop()
        with self.assertRaises(ValueError):read(v)
        v=typed_sample();v["owner_identity"]="other"
        with self.assertRaises(ValueError):read(v)
        changed={"default":{**CFG,"owner_identity":"changed"}}
        with patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",side_effect=[{"default":CFG},{"default":CFG},changed]),patch.object(owner,"peer_json",return_value=typed_sample()):
            with self.assertRaises(ValueError):owner.enrolled_binding_inspect("default",0,0,0)
    def test_receipt_validation(self):
        base=read();position=base["position"]
        for change in ({"profile_id":"other"},{"position":{**position,"layer":False}},{"identity_verified":False},
                       {"expected_old_hid":"B"},{"expected_old_layer_action":"LayerOn:2","expected_old_hid":None},
                       {"expected_old_layer_action":"Hid:Bad","expected_old_hid":"Bad"},{"raw":"PRIVATE"},
                       {"effective_binding_inferred":True},{"apply_authorized":True},{"status":"unsupported"}):
            with self.subTest(change=change):
                with self.assertRaises((ValueError,cli.argparse.ArgumentTypeError)):cli.validate_binding_inspect({**base,**change},"default",position)
    def test_actual_cli_read_then_plan_and_checksum(self):
        base=read()
        with tempfile.TemporaryDirectory() as temp:
            data=Path(temp);root=data/"ticklemykeys/rmk";release=root/"releases/v0.4.0";release.mkdir(parents=True);(root/"current").symlink_to("releases/v0.4.0")
            (release/"tmk").write_bytes((ROOT/"tmk").read_bytes())
            (release/"VERSION").write_text("v0.4.0");(release/"SOURCE_REVISION").write_text("a"*40);(release/"archive.sha256").write_text("b"*64)
            (release/"manifest.json").write_text(json.dumps({"version":"v0.4.0","source_revision":"a"*40,"archive_sha256":"b"*64}))
            plan={"schema":1,"profile_id":"default","stage":"plan","ok":True,"eligible":True,"identity_verified":True,"write_attempted":False,"apply_authorized":False,
                "device":"fixture","session_generation":1,"transport":"usb","position":{"layer":0,"row":0,"col":0},"expected_old":"A","replacement":"B",
                "physical_confirmation_required":True,"requires_manual_bound_owner":True}
            h=release/"tmk-rmk-owner"
            h.write_text("#!/usr/bin/env python3\nimport sys,json\na=sys.argv[1:]\nassert a[1:9]==['--profile','default','--layer','0','--row','0','--col','0']\nif a[0]=='binding-inspect':\n assert len(a)==9\n print(json.dumps("+repr(base)+"))\nelif a[0]=='config-plan':\n assert a[9:]==['--expect','A','--set','B']\n print(json.dumps("+repr(plan)+"))\nelse: raise RuntimeError('unexpected operation')\n");h.chmod(0o700)
            (release/"SHA256SUMS").write_text("".join(hashlib.sha256((release/f).read_bytes()).hexdigest()+"  "+f+"\n" for f in ("tmk","tmk-rmk-owner")))
            def run(*args):return subprocess.run([sys.executable,str(release/"tmk"),*args],env={**os.environ,"XDG_DATA_HOME":str(data)},capture_output=True,text=True,timeout=5)
            pos=("--profile","default","--layer","0","--row","0","--col","0")
            r=run("config","inspect-binding",*pos,"--json");self.assertEqual(r.returncode,0,r.stderr)
            old=json.loads(r.stdout)["expected_old_hid"]
            r=run("config","plan",*pos,"--expect",old,"--set","B","--json");self.assertEqual(r.returncode,0,r.stderr)
            plan_result=json.loads(r.stdout);self.assertTrue(plan_result["eligible"]);self.assertFalse(plan_result["apply_authorized"]);self.assertFalse(plan_result["write_attempted"])
            self.assertIn("config.inspect-binding",[x["id"]for x in json.loads(run("schema","--json").stdout)["operations"]])
            self.assertIn("config inspect-binding",run("--skill").stdout)
            self.assertIn("inspect-binding",run("config","--help").stdout)
            self.assertEqual(run("skill","show").stdout,((ROOT/"SKILL.md")if(ROOT/"SKILL.md").exists()else(ROOT.parent.parent/"skills/tmk-agent/SKILL.md")).read_text())
            h.write_text("tampered")
            r=run("config","inspect-binding",*pos,"--json");self.assertEqual(r.returncode,1);self.assertEqual(json.loads(r.stdout)["status"],"refused")
            self.assertIn("config.inspect-binding",json.loads(run("schema","--json").stdout)["unavailable"])
if __name__=="__main__":unittest.main()
