"""Test-only guided evidence state projection; never packaged or called by native app.
The only review provider used by tests is the existing synthetic LocalEvidence.
No live device, worker, file read, Plan, writer, approval, or runtime bridge.
"""
from copy import deepcopy
import unittest, math
import local_admission as a
from test_local_admission import LocalEvidence

class EnrollmentFixture:
    """Offline state model, not a validator or UI runtime."""
    def __init__(self,bundle):
        self.bundle=bundle
        self.suggestion=None
        self.generation=0
        self.clear()
    def clear(self):
        self.generation+=1;self.model=None;self.candidate=None;self.controller=None
        self.cells=set();self.nets=set();self.safe=False;self.diode=False
        self.recovery=None;self.review=None
    def changed(self):
        self.generation+=1;self.review=None
    def suggest(self,model):
        self.suggestion=model if model in a.GUIDED else None
    def choose(self,model):
        self.clear();self.suggestion=None
        if model not in a.GUIDED:return False
        self.model=model;return True
    def reference(self):
        g,m,pins=self.bundle
        guide=next(b for b in g["boards"] if b["id"]==self.model)
        board=next(b for b in m["boards"] if b["id"]==guide["wiring_reference_id"])
        return guide,board,pins
    def controller_selected(self,candidate,controller):
        # This is an explicit synthetic UI action, not discovery or proof.
        if self.model is None or not candidate or set(controller)!={"profile_id","manufacturer","controller_model","pcb_revision"} or not all(type(v)is str and v for v in controller.values()):
            return False
        self.changed();self.candidate=candidate;self.controller=deepcopy(controller)
        self.cells=set();self.nets=set();self.safe=False;self.diode=False;self.recovery=None
        return True
    def safety(self,isolated,battery_disconnected,diodes_checked):
        self.changed();self.safe=isolated is True and battery_disconnected is True
        self.diode=diodes_checked is True
        if not self.safe or not self.diode:self.cells.clear();self.nets.clear()
        self.recovery=None
    def expected(self):
        _,board,_=self.reference()
        return ({(v["row"],v["col"]) for v in board["positions"]},
                {(v["net"],v["gpio"],v["terminal"]) for v in board["wire_order"]})
    def check_cell(self,cell):
        if not self.candidate or not self.safe or not self.diode or cell not in self.expected()[0]:return False
        self.changed();self.cells.add(cell);return True
    def check_net(self,net):
        if not self.candidate or not self.safe or not self.diode or net not in self.expected()[1]:return False
        self.changed();self.nets.add(net);return True
    @property
    def step(self):
        if not self.model or not self.candidate:return 1
        if not self.safe or not self.diode or (self.cells,self.nets)!=self.expected():return 2
        return 3 if self.recovery is None else 4
    def recover(self,recovery):
        fields={"recovery_kind","recovery_size_bytes","recovery_sha256","recovery_entry_confirmed",
                "actual_controller_recovery_confirmed","same_board_previously_worked"}
        if self.step<3:return False
        self.changed();self.recovery=None
        if type(recovery)is not dict or set(recovery)!=fields:return False
        r=recovery
        if r["recovery_kind"] not in ("previous-working-local","reviewed-recovery-app") or not a.exact_sha(r["recovery_sha256"]) or type(r["recovery_size_bytes"]) is not int or r["recovery_size_bytes"]<=0 or r["recovery_size_bytes"]%512 or r["recovery_entry_confirmed"] is not True or r["actual_controller_recovery_confirmed"] is not True:return False
        if r["same_board_previously_worked"] is not (r["recovery_kind"]=="previous-working-local"):return False
        self.recovery=deepcopy(r);return True
    def request(self):
        if self.step!=4:return None
        guide,_,pins=self.reference()
        record={"schema":"tmk-local-first-board-evidence.v1","model_id":self.model,
                "populated_positions":len(self.cells),"guide_sha256":pins["setup-guide-proposal-v1.json"],
                "matrix_sha256":pins["matrix-reference.json"],"wiring_source_blob":guide["source_blob"],
                "manual_model_confirmed":True,"diode_direction_checked":self.diode,
                "passive_checks_isolated":self.safe,"battery_disconnected":self.safe,
                "observed_cells":[{"row":r,"col":c} for r,c in sorted(self.cells)],
                "checked_wire_nets":[dict(zip(("net","gpio","terminal"),n)) for n in sorted(self.nets)],
                **self.controller,**self.recovery}
        assert set(record)==a.FIELDS
        return self.generation,record
    def complete_fixture(self,generation,review,now):
        # Only local synthetic tests may deliver in-process EvidenceReview.
        # Never accept an exported receipt and never emit a transfer token.
        req=self.request()
        if req is None or generation!=self.generation or not isinstance(review,a.EvidenceReview):return False
        if type(now) not in (int,float) or not math.isfinite(now) or not 0<=now-review._created<=a.MAX_AGE_SECONDS:return False
        if review._record_bytes!=a.canonical(req[1]) or review._candidate!=self.candidate:return False
        receipt=review.receipt()
        if receipt["status"]!="evidence-reviewed-not-transfer-admission" or any(receipt[k] is not False for k in ("transfer_authorized","ready_for_confirmation","beta_admitted","device_writes","reusable_authorization")):return False
        self.review="Synthetic evidence reviewed; HOLD: no approved physical controller"
        return True

class FlowTests(unittest.TestCase):
    def setUp(self):
        self.fixture=LocalEvidence()
        self.fixture.setUp()
        self.s=EnrollmentFixture(self.fixture.bundle)
    def fill(self):
        s=self.s;r=self.fixture.record
        self.assertTrue(s.choose(r["model_id"]))
        self.assertTrue(s.controller_selected(self.fixture.cid,{k:r[k] for k in ("profile_id","manufacturer","controller_model","pcb_revision")}))
        s.safety(True,True,True)
        for item in r["observed_cells"]:self.assertTrue(s.check_cell((item["row"],item["col"])))
        for item in r["checked_wire_nets"]:self.assertTrue(s.check_net(tuple(item[k] for k in ("net","gpio","terminal"))))
        self.assertEqual(s.step,3)
        self.assertTrue(s.recover({k:r[k] for k in r if k.startswith("recovery_") or k in ("same_board_previously_worked","actual_controller_recovery_confirmed")}))
        return s.request()
    def test_suggestion_never_selects_or_scans_and_held_models_refuse(self):
        s=self.s;s.suggest("shortblock")
        self.assertEqual(s.suggestion,"shortblock");self.assertIsNone(s.model);self.assertEqual(s.step,1);self.assertIsNone(s.request())
        for m in ("tmk-sam","ironhorse","experimental","unknown"):self.assertFalse(s.choose(m));self.assertEqual(s.step,1)
    def test_exact_cells_nets_and_isolation(self):
        s=self.s;g,r=self.fill();self.assertEqual(s.step,4)
        self.assertFalse(s.check_cell((99,99)));self.assertFalse(s.check_net(("R0","P0.99","switch")))
        self.assertEqual(s.request()[0],g)
        s.safety(False,True,True);self.assertEqual(s.step,2);self.assertFalse(s.cells);self.assertFalse(s.nets);self.assertIsNone(s.request())
    def test_same_42_matrix_still_invalidates_new_model(self):
        g,r=self.fill()
        self.assertTrue(self.s.choose("portajohn"));self.assertEqual(self.s.step,1)
        self.assertIsNone(self.s.request());self.assertIsNone(self.s.review)
    def test_recovery_attestation_and_exact_record(self):
        g,r=self.fill();bad=deepcopy(self.s.recovery);bad["same_board_previously_worked"]=False
        self.assertFalse(self.s.recover(bad));self.assertIsNone(self.s.request());self.assertEqual(self.s.step,3)
        g,r=self.fill()
        self.assertEqual(set(r),a.FIELDS)
        review=self.fixture.review(record=r)
        self.assertTrue(self.s.complete_fixture(g,review,101.));self.assertIn("HOLD",self.s.review)
        self.assertFalse(review.receipt()["transfer_authorized"])
    def test_stale_result_and_close_and_no_serialized_receipt(self):
        g,r=self.fill();review=self.fixture.review(record=r)
        self.assertFalse(self.s.complete_fixture(g,review.receipt(),101.))
        self.assertFalse(self.s.complete_fixture(g,review,221.))
        self.s.clear()
        self.assertFalse(self.s.complete_fixture(g,review,101.));self.assertEqual(self.s.step,1);self.assertIsNone(self.s.review)
    def test_reviewed_app_requires_actual_profile_pin_not_checkbox(self):
        g,r=self.fill();other=dict(self.s.recovery,recovery_kind="reviewed-recovery-app",same_board_previously_worked=False)
        self.assertTrue(self.s.recover(other));g,r=self.s.request()
        with self.assertRaisesRegex(a.Refused,"recovery_unknown"):self.fixture.review(record=r)
        self.assertIsNone(self.s.review)

if __name__=="__main__":unittest.main()
