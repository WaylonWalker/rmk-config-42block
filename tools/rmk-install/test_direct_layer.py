"""Synthetic typed owner projection, real native CLI parser and router."""
import copy,json,os,pathlib,shutil,subprocess,sys,tempfile,unittest
ROOT=pathlib.Path(__file__).parent

def sample():
    keys=[{"row":r,"col":c,"rect":{"x":c,"y":r,"w":1,"h":1},"r":0,"rect2":None} for r in range(2) for c in range(4)]
    activation=lambda layer,tri=False:{"layer":layer,"builtin_tri":tri}
    base=[
      {"kind":"single","target_gesture":"hold","activation":activation(1)},
      {"kind":"tap_hold","tap_hid":"A","hold_hid":None,"activation":activation(1)},
      {"kind":"toggle","target_gesture":"tap_to_toggle","activation":activation(1)},
      {"kind":"toggle_only","target_gesture":"tap_to_toggle_only","activation":activation(1)},
      {"kind":"one_shot","target_gesture":"tap_to_arm_layer","activation":activation(1)},
      {"kind":"single","target_gesture":"hold","activation":activation(1,True)},
      {"kind":"unsupported"}, # plausible label is not typed proof
      {"kind":"single","target_gesture":"hold","activation":activation(2,True)}]
    l1=[{"kind":"transparent"} for _ in keys];l1[7]={"kind":"single","target_gesture":"hold","activation":activation(1)}
    kinds=[base,l1,[{"kind":"transparent"} for _ in keys],[{"kind":"transparent"} for _ in keys]]
    return {"schema":1,"profile_id":"default","device":"fixture","connected":True,"transport":"usb","session_generation":1,
       "layout":{"default_variant":0,"variant_name":"fixture","keys":keys},
       "keymap":{"rows":2,"cols":4,"layers":4,"layer_names":["Base","Symbols","Numbers","Tri"],
       "binding_labels":[["LayerOn(1)","TapHold A","toggle","toggle only","one shot","TriLayerLower","LayerOn(1)","TriLayerUpper"],["Transparent"]*7+["another activation"],["Transparent"]*8,["Transparent"]*8]},
       "capabilities":{},"lock":{},"access":"read-only","binding_labels_are_display_only":True,
       "route_model":{"schema":1,"default_layer":0,"kinds":kinds}}

class DirectLayer(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.root=pathlib.Path(self.tmp.name);shutil.copyfile(ROOT/"tmk",self.root/"tmk")
        h=self.root/"tmk-rmk-owner";h.write_text("""#!/usr/bin/env python3
import os,sys
if sys.argv[1:]!=['layout','--profile','default']:sys.exit(19)
print(os.environ['DATA'])
""");h.chmod(0o700)
    def tearDown(self):self.tmp.cleanup()
    def call(self,args,data=None):
        return subprocess.run([sys.executable,str(self.root/"tmk"),*args],capture_output=True,text=True,timeout=5,
          env={**os.environ,"DATA":json.dumps(sample() if data is None else data)})
    def find(self,*args,data=None):
        r=self.call(["find","--profile","default","--json",*args],data)
        self.assertEqual(r.returncode,0,r.stderr);return json.loads(r.stdout)
    def test_direct_types_and_layer_filter(self):
        r=self.find("--to-layer","symbols")
        self.assertEqual(r["total"],7);self.assertFalse(r["physically_verified"])
        self.assertEqual([x["direct_layer_access"]["gesture"] for x in r["matches"]],
                         ["hold","hold_wait_for_resolution","tap_to_toggle","tap_to_toggle_only","tap_to_arm_layer","hold","hold"])
        self.assertTrue(r["matches"][5]["direct_layer_access"]["builtin_tri"])
        self.assertNotIn((1,2),[(x["row"],x["col"]) for x in r["matches"]])
        self.assertEqual(self.find("--to-layer","1","--layer","Base")["total"],6)
        self.assertEqual(self.find("--to-layer","1","--layer","Symbols")["total"],1)
        limited=self.find("--to-layer","1","--limit","2");self.assertEqual(limited["total"],7);self.assertTrue(limited["truncated"])
        self.assertEqual(self.find("--query","LayerOn(1)")["total"],2)
        self.assertEqual(self.find("--to-layer","1","--query","LayerOn(1)")["total"],1)
    def test_route_hold_branch_and_no_inferred_tri(self):
        r=self.find("--to-layer","1","--row","0","--col","1","--paths")
        self.assertEqual(r["total"],1)
        p=r["matches"][0]["access_path"];self.assertEqual(p["status"],"candidate")
        self.assertEqual(p["steps"][0]["gesture"],"hold_wait_for_resolution");self.assertFalse(p["physically_verified"])
        self.assertEqual(self.find("--to-layer","Tri")["total"],0)
    def test_refuse_missing_malformed_and_ambiguous_projection(self):
        for data,target in [(dict(sample(),route_model=None),"1"),(dict(sample(),route_model={"schema":True}),"1"),(sample(),"bad"),(sample(),"9")]:
            r=self.call(["find","--profile","default","--to-layer",target],data);self.assertNotEqual(r.returncode,0)
        data=sample();data["route_model"]["kinds"][0][0]["activation"]["layer"]=True
        self.assertNotEqual(self.call(["find","--profile","default","--to-layer","1"],data).returncode,0)
        data=sample();data["route_model"]["kinds"][0][0]["kind"]=[]
        self.assertNotEqual(self.call(["find","--profile","default","--to-layer","1"],data).returncode,0)
        data=sample();data["route_model"]["kinds"][0][2]["activation"]["builtin_tri"]=True
        self.assertNotEqual(self.call(["find","--profile","default","--to-layer","1"],data).returncode,0)
        data=sample();data["keymap"]["layer_names"][2]="Symbols"
        self.assertNotEqual(self.call(["find","--profile","default","--to-layer","Symbols"],data).returncode,0)
        self.assertNotEqual(self.call(["find","--profile","default","--to-layer","1","--paths","--gesture","tap"]).returncode,0)
    def test_inconsistent_gesture_and_direct_path_state(self):
        for value in ("tap",None,False,[]):
            data=sample();data["route_model"]["kinds"][0][0]["target_gesture"]=value
            result=self.call(["find","--profile","default","--to-layer","1","--paths"],data)
            self.assertEqual(result.returncode,1);self.assertEqual(result.stdout,"")
            self.assertIn("Inconsistent typed direct activation gesture",result.stderr)
        data=sample();data["keymap"]["layer_names"][2]=False
        result=self.call(["find","--profile","default","--to-layer","Symbols"],data)
        self.assertEqual(result.returncode,1);self.assertEqual(result.stdout,"")
        r=self.find("--to-layer","1","--row","0","--col","2","--paths")
        path=r["matches"][0]["access_path"]
        self.assertEqual(path["steps"][0]["gesture"],"tap_to_toggle")
        self.assertEqual(path["persistent_layers_before_target"],[])
        self.assertNotIn("persistent_layers_after_target",path)
        self.assertTrue(all("persistent_layers_before_target" in x and "persistent_layers_after_target" not in x for x in r["matches"][0]["access_paths"]))
        old=self.find("--query","toggle","--row","0","--col","2","--paths")
        self.assertIn("persistent_layers_after_target",old["matches"][0]["access_path"])
        self.assertNotIn("persistent_layers_before_target",old["matches"][0]["access_path"])
    def test_help_schema_skill(self):
        self.assertIn("--to-layer",self.call(["find","--help"]).stdout)
        op=[o for o in json.loads(self.call(["schema","--json"]).stdout)["operations"] if o["id"]=="find"][0]
        self.assertIn("--to-layer INDEX_OR_NAME",op["optional_flags"])
        skill=(ROOT/"SKILL.md") if (ROOT/"SKILL.md").is_file() else ROOT.parent.parent/"skills/tmk-agent/SKILL.md"
        self.assertEqual(self.call(["skill","show"]).stdout,skill.read_text())
if __name__=="__main__":unittest.main()
