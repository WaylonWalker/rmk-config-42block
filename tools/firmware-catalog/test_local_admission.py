"""Pure source fixtures; no real controller, mount, or file transfer."""
from copy import deepcopy
from pathlib import Path
from unittest.mock import Mock, patch
import json
import unittest

import local_admission as a
import preflight as p
from firmware_evidence import digest,START,END,FAMILY
from test_preflight import sample_uf2
from test_first_flash_plan import FakeProbe,scanner

PATH=Path("/private/recovery.uf2")
MODEL="shortblock"

class LocalEvidence(unittest.TestCase):
    def setUp(self):
        self.catalog=p.source_catalog()
        self.bundle=a.guide_bundle()
        g,m,pins=self.bundle
        guide=next(b for b in g["boards"] if b["id"]==MODEL)
        board=next(b for b in m["boards"] if b["id"]==guide["wiring_reference_id"])
        self.raw=sample_uf2()
        # Synthetic policy, intentionally NOT an admitted real controller.
        self.profile=a.Profile("fixture-only","Fixture manufacturer","Fixture controller","fixture-rev",
            p.BOARD_ID,"0.9.2 secret-banner","nice!nano","S140 6.1.1","239a","00b3",FAMILY,START,END,(MODEL,),"a"*64,"b"*64)
        self.snapshot=scanner.scan(FakeProbe())
        self.cid=self.snapshot["candidates"][0]["candidate_id"]
        self.live=a.PrivateObservation(self.snapshot,("/private/mount","private-serial",11,1,7,123),
            self.profile.bootloader,self.profile.boot_model,self.profile.softdevice)
        self.record={"schema":"tmk-local-first-board-evidence.v1","model_id":MODEL,
            "populated_positions":guide["intended_positions"],"guide_sha256":pins["setup-guide-proposal-v1.json"],
            "matrix_sha256":pins["matrix-reference.json"],"wiring_source_blob":guide["source_blob"],
            "observed_cells":[{"row":c["row"],"col":c["col"]} for c in board["positions"]],
            "checked_wire_nets":[{k:w[k] for k in ("net","gpio","terminal")} for w in board["wire_order"]],
            "manual_model_confirmed":True,"diode_direction_checked":True,"passive_checks_isolated":True,"battery_disconnected":True,
            "profile_id":self.profile.id,"manufacturer":self.profile.manufacturer,
            "controller_model":self.profile.controller_model,"pcb_revision":self.profile.pcb_revision,
            "recovery_kind":"previous-working-local","recovery_size_bytes":len(self.raw),"recovery_sha256":digest(self.raw),
            "recovery_entry_confirmed":True,"actual_controller_recovery_confirmed":True,"same_board_previously_worked":True}
    def review(self,record=None,blob=None,observe=None,profiles=None,clock=None):
        observe=observe or Mock(return_value=self.live)
        with patch.object(p,"source_catalog",return_value=self.catalog),patch.object(a,"guide_bundle",return_value=self.bundle),patch.object(p,"read_regular",return_value=self.raw if blob is None else blob):
            return a._review(self.record if record is None else record,PATH,self.cid,self.snapshot,observe,
                             (self.profile,) if profiles is None else profiles,clock or (lambda:100.))
    def refusal(self,record,code,**kwargs):
        with self.assertRaisesRegex(a.Refused,code):self.review(record,**kwargs)

    def test_exact_review_only_and_private_recovery_evidence(self):
        observer=Mock(return_value=self.live)
        review=self.review(observe=observer)
        self.assertEqual(observer.call_count,2)
        receipt=review.receipt();self.assertEqual(receipt["recovery_sha256"],digest(self.raw))
        self.assertTrue(receipt["user_attestations_only"])
        for k in ("actual_recovery_proven","physical_wiring_verified","physical_identity_continuity_proven","transfer_authorized","ready_for_confirmation","beta_admitted","device_writes","reusable_authorization"):
            self.assertIs(receipt[k],False)
        self.assertNotIn("/private",json.dumps(receipt));self.assertNotIn("private-serial",json.dumps(receipt))
        with patch.object(p,"read_regular",return_value=self.raw):
            self.assertTrue(review.still_current(self.record,PATH,observer,clock=lambda:101.))
            self.assertFalse(review.still_current(self.record,PATH,observer,clock=lambda:221.))
            self.assertFalse(review.still_current(self.record,Path("/private/other"),observer,clock=lambda:101.))
            self.assertFalse(review.still_current(dict(self.record,battery_disconnected=False),PATH,observer,clock=lambda:101.))
        with patch.object(p,"read_regular",return_value=b"wrong"):
            self.assertFalse(review.still_current(self.record,PATH,observer,clock=lambda:101.))

    def test_private_reprs_do_not_expose_observation_or_recovery(self):
        review=self.review()
        for private in ("/private", "private-serial", "secret-banner",
                        repr(self.raw), self.record["recovery_sha256"]):
            self.assertNotIn(private,repr(self.live))
            self.assertNotIn(private,repr(review))

    def test_verifier_exact_bytes_required_before_execution(self):
        raw=a.GUIDE_VERIFIER.read_bytes()
        self.assertEqual(len(raw),a.GUIDE_VERIFIER_SIZE)
        self.assertEqual(digest(raw),a.GUIDE_VERIFIER_SHA256)
        altered=bytes([raw[0]^1])+raw[1:]
        with patch.object(p,"read_regular",return_value=altered) as read, \
             patch("builtins.exec") as execute, \
             self.assertRaisesRegex(a.Refused,"wiring_reference_unavailable"):
            a.guide_bundle()
        read.assert_called_once_with(a.GUIDE_VERIFIER,a.GUIDE_VERIFIER_SIZE,a.GUIDE_VERIFIER_SIZE)
        execute.assert_not_called()

    def test_production_policy_still_empty_and_unsupported_models_hold(self):
        self.assertEqual(a.REVIEWED_PROFILES,())
        observer=Mock()
        with patch.object(p,"source_catalog",return_value=self.catalog),patch.object(a,"guide_bundle",return_value=self.bundle),patch.object(p,"read_regular") as read,self.assertRaisesRegex(a.Refused,"controller_profile_unsupported"):
            a.validate_local_record(self.record,PATH,self.cid,self.snapshot,observer)
        read.assert_not_called();observer.assert_not_called()
        for model in ("tmk-sam","ironhorse","experimental","SAM",None):
            self.refusal(dict(self.record,model_id=model),"model_hold_or_unsupported")

    def test_mismatched_guide_population_cells_nets_and_manual_attestation(self):
        for k,v,code in (("guide_sha256","0"*64,"wiring_reference_unavailable"),
             ("wiring_source_blob","0"*40,"wiring_reference_unavailable"),("populated_positions",True,"model_population_mismatch"),
             ("populated_positions",41,"model_population_mismatch"),("diode_direction_checked","yes","wiring_check_mismatch"),
             ("battery_disconnected",False,"wiring_check_mismatch"),("pcb_revision","other","controller_profile_unsupported")):
            self.refusal(dict(self.record,**{k:v}),code)
        r=deepcopy(self.record);r["observed_cells"][-1]=r["observed_cells"][0];self.refusal(r,"model_population_mismatch")
        r=deepcopy(self.record);r["checked_wire_nets"][0]["gpio"]="P0.99";self.refusal(r,"wiring_check_mismatch")

    def test_replaced_private_identity_and_stale_public_candidate(self):
        changed=a.PrivateObservation(self.snapshot,("/private/other","private-serial",11,1,7,124),
            self.profile.bootloader,self.profile.boot_model,self.profile.softdevice)
        self.refusal(self.record,"review_stale",observe=Mock(side_effect=[self.live,changed]))
        absent=a.PrivateObservation(dict(self.snapshot,candidates=[]),self.live.identity,
            self.profile.bootloader,self.profile.boot_model,self.profile.softdevice)
        self.refusal(self.record,"candidate_ambiguous",observe=Mock(side_effect=[self.live,absent]))
        wrong=a.PrivateObservation(self.snapshot,self.live.identity,"0.0.0",self.profile.boot_model,self.profile.softdevice)
        self.refusal(self.record,"controller_profile_unsupported",observe=Mock(return_value=wrong))
        self.refusal(self.record,"review_stale",clock=Mock(side_effect=[100.,221.]))
        review=self.review()
        with patch.object(p,"read_regular",return_value=self.raw):
            self.assertFalse(review.still_current(self.record,PATH,Mock(return_value=changed),clock=lambda:101.))

    def test_recovery_known_working_attestation_and_exact_reviewed_app(self):
        self.refusal(dict(self.record,recovery_kind="unknown"),"recovery_missing")
        self.refusal(dict(self.record,same_board_previously_worked=False),"recovery_missing")
        self.refusal(dict(self.record,recovery_sha256="0"*64),"file_mismatch")
        bad=bytearray(self.raw);bad[0]=0;bad=bytes(bad)
        self.refusal(dict(self.record,recovery_sha256=digest(bad)),"recovery_unknown",blob=bad)
        fresh=dict(self.record,recovery_kind="reviewed-recovery-app",same_board_previously_worked=False)
        self.refusal(fresh,"recovery_unknown")
        from dataclasses import replace
        pin=a.RecoveryPin(MODEL,digest(self.raw),len(self.raw))
        profile=replace(self.profile,recovery_apps=(pin,))
        self.assertFalse(self.review(fresh,profiles=(profile,)).receipt()["transfer_authorized"])
        self.refusal(fresh,"recovery_unknown",profiles=(replace(self.profile,models=(MODEL,"portajohn"),recovery_apps=(replace(pin,model_id="portajohn"),)),))

if __name__=="__main__":
    unittest.main()
