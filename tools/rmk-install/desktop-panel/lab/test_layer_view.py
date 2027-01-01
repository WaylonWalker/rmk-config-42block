import importlib.machinery
import importlib.util
from pathlib import Path
import unittest
from copy import deepcopy

HERE=Path(__file__).resolve().parent
def load(name,path):
    spec=importlib.util.spec_from_loader(name,importlib.machinery.SourceFileLoader(name,str(path)))
    mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod);return mod
v=load("layer_view_lab",HERE/"layer-view.py")
trainer=load("existing_trainer",HERE.parent.parent/"tmk")

def fixture():
    status={"schema":1,"profile_id":"default","device":"tmk-sam","connected":True,
            "session_generation":11,"transport":"usb","error_present":False,"layer":0,"layer_name":"BASE"}
    keys=[{"row":0,"col":i,"rect":{"x":i,"y":0,"w":1,"h":1},"r":0,"rect2":None} for i in range(3)]
    single=lambda layer:{"kind":"single","target_gesture":"hold","activation":{"layer":layer,"builtin_tri":False}}
    ordinary={"kind":"single","target_gesture":"press_release"}
    trans={"kind":"transparent"}
    layout={**{k:status[k] for k in ("schema","profile_id","device","connected","session_generation","transport")},
        "access":"read-only","binding_labels_are_display_only":True,
        "capabilities":{"num_rows":1,"num_cols":3,"num_layers":3},
        "layout":{"keys":keys},"keymap":{"rows":1,"cols":3,"layers":3,"layer_names":["BASE","Nav","Fn"],
             "binding_labels":[["MO(1)","X","Y"],["Transparent","MO(2)","Z"],["Transparent","Transparent","F1"]]},
        "route_model":{"schema":1,"default_layer":0,"kinds":[[single(1),ordinary,ordinary],
            [trans,single(2),ordinary],[trans,trans,ordinary]]}}
    return status,layout

class ReadOnlyLayerView(unittest.TestCase):
    def run_view(self,s,l,target=None,age=0):
        result=v.present(s,l,target,age_ms=age,trainer=trainer)
        self.assertEqual(result["access"],"read-only")
        self.assertFalse(result["can_change_default"]);self.assertFalse(result["can_set_active_layer"])
        self.assertFalse(result["can_set_fork"]);self.assertFalse(result["physically_verified"])
        return result
    def test_direct_and_multihold_from_real_trainer(self):
        s,l=fixture();before=deepcopy(l)
        direct=self.run_view(s,l,1)
        self.assertEqual(direct["physical_guide"],[{"gesture":"hold","row":0,"col":0,"from_layer":0,"label":"MO(1)","activates_layer":1}])
        multi=self.run_view(s,l,2)
        self.assertEqual([(k["col"],k["activates_layer"]) for k in multi["physical_guide"]],[(0,1),(1,2)])
        self.assertEqual(l,before)
    def test_active_default_separate(self):
        s,l=fixture();s["layer"]=1;s["layer_name"]="Nav"
        r=self.run_view(s,l,2);self.assertEqual(r["active"]["index"],1)
        self.assertEqual(r["default"]["index"],0);self.assertEqual(r["physical_guide"],[])
    def test_generation_profile_transport_stale_and_offline(self):
        for key,value in (("session_generation",12),("profile_id","board-000000000000"),("device","other"),("transport","ble")):
            s,l=fixture();l[key]=value;r=self.run_view(s,l,2)
            self.assertIsNotNone(r["active"]);self.assertIsNone(r["default"]);self.assertFalse(r["physical_guide"])
        s,l=fixture();r=self.run_view(s,l,1,4001);self.assertIsNone(r["active"]);self.assertIsNone(r["default"])
        s["connected"]=False;r=self.run_view(s,l,1);self.assertIsNone(r["active"]);self.assertIsNone(r["default"])
    def test_legacy_missing_layout_and_bad_values(self):
        s,l=fixture();r=self.run_view(s,None,1);self.assertEqual(r["active"]["index"],0);self.assertIsNone(r["default"])
        l["route_model"]["default_layer"]=True;r=self.run_view(s,l,1);self.assertIsNone(r["default"])
        s,l=fixture();r=self.run_view(s,l,True);self.assertIsNone(r["requested"])
        s["layer"]=5;r=self.run_view(s,l,1);self.assertIsNone(r["active"]);self.assertFalse(r["physical_guide"])
        s,l=fixture();l["layout"]["keys"][1]["col"]=0;r=self.run_view(s,l,1);self.assertIsNone(r["default"])
    def test_noop_and_no_toggle_or_oneshot(self):
        s,l=fixture();self.assertFalse(self.run_view(s,l,0)["physical_guide"])
        for kind,gesture in (("toggle","tap_to_toggle"),("one_shot","tap_to_arm_layer"),("toggle_only","tap_to_toggle_only")):
            s,l=fixture();l["route_model"]["kinds"][0][0]={"kind":kind,"target_gesture":gesture,"activation":{"layer":1,"builtin_tri":False}}
            self.assertFalse(self.run_view(s,l,1)["physical_guide"])
    def test_dual_role_explicit_hold_and_malformed_activation(self):
        s,l=fixture();a=l["route_model"]["kinds"][0][0];a["kind"]="tap_hold";a.pop("target_gesture")
        self.assertEqual(self.run_view(s,l,1)["physical_guide"][0]["gesture"],"hold_wait_for_resolution")
        a["activation"]["layer"]=True
        self.assertFalse(self.run_view(s,l,1)["physical_guide"])
    def test_requested_below_default_no_current_claim(self):
        s,l=fixture();s["layer"]=1;l["route_model"]["default_layer"]=1
        self.assertFalse(self.run_view(s,l,0)["physical_guide"])

if __name__=="__main__":unittest.main()
