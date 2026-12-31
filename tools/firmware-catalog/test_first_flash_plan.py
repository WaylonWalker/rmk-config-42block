"""Offline composition fixtures: actual scanner/pinned catalog, no live scan."""
from copy import deepcopy
from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import first_flash_plan as p

scanner = p.discovery_module()
INFO = b"UF2 Bootloader 0.9.2 secret-banner\r\nModel: nice!nano\r\nBoard-ID: nRF52840-nicenano\r\nSoftDevice: S140 6.1.1\r\n"
MODEL = "tmk-sam"
FILE = Path("/private/selected.uf2")


class FakeProbe:
    def __init__(self, writable=True):
        self.mount = scanner.Mount(11, 8, 1, Path("/private/boot"), writable)
        self.device = scanner.Usb(Path("/sys/devices/private"), 1, 7,
                                  "private-serial", (1, 2))

    def mounts(self):
        return [self.mount]

    def usb(self, mount):
        assert mount == self.mount
        return self.device

    def info(self, mount):
        assert mount == self.mount
        return scanner.parse_info(INFO)


class FirstFlashPlan(unittest.TestCase):
    def setUp(self):
        self.observed = scanner.scan(FakeProbe())
        self.cid = self.observed["candidates"][0]["candidate_id"]
        cat = p.preflight.source_catalog()
        self.entry = p.preflight.model_for(cat, MODEL)
        self.result = {"model_id": MODEL, "uf2_sha256": self.entry["uf2"]["sha256"],
                       "uf2_bytes": self.entry["uf2"]["size_bytes"],
                       "exact_asset_verified": True, "structure_verified": True,
                       "flash_authorized": False, "physical_compatibility": "unverified"}

    def run_plan(self, *snapshots, observed=None, model=MODEL, candidate=None, result=None):
        calls = Mock(side_effect=list(snapshots))
        with patch.object(p.preflight, "local_verify", return_value=self.result if result is None else result) as verify:
            receipt = p.plan(model, self.cid if candidate is None else candidate, FILE,
                             self.observed if observed is None else observed, calls)
            verify.assert_called_once()
            self.assertEqual(verify.call_args.args[1:], (model, FILE))
        self.assertEqual(calls.call_count, 2)
        return receipt

    def test_honest_plan_and_private_redaction(self):
        plan = self.run_plan(scanner.scan(FakeProbe()), scanner.scan(FakeProbe()))
        self.assertTrue(plan["exact_local_asset_verified"])
        self.assertTrue(plan["selected_public_snapshot_equal"])
        self.assertEqual(plan["uf2_sha256"], self.entry["uf2"]["sha256"])
        self.assertEqual(plan["candidate_id"], self.cid)
        self.assertIsNone(plan["physical_keyboard_model"])
        for key in ("device_writes", "network_used", "flash_authorized", "transfer_attempted",
                    "reusable_authorization", "recovery_verified", "continuous_physical_identity_proven",
                    "bootloader_to_runtime_identity_verified", "runtime_wiring_verified"):
            self.assertIs(plan[key], False)
        output = json.dumps(plan)
        for private in ("/private", "/sys/devices", "private-serial", "secret-banner", "transfer_token"):
            self.assertNotIn(private, output)

    def test_explicit_model_and_candidate_required_before_live_discovery(self):
        for model, candidate in (("not-a-model", self.cid), (MODEL, ""), (MODEL, "unknown")):
            discover = Mock()
            with self.assertRaises(ValueError):
                p.plan(model, candidate, FILE, self.observed, discover)
            discover.assert_not_called()

    def test_old_snapshot_change_prevents_verification(self):
        changed = scanner.scan(FakeProbe(writable=False))
        discover = Mock(return_value=changed)
        with patch.object(p.preflight, "local_verify") as verify, self.assertRaises(ValueError):
            p.plan(MODEL, self.cid, FILE, self.observed, discover)
        verify.assert_not_called()
        discover.assert_called_once()

    def test_snapshot_change_during_verification_refused(self):
        absent = dict(self.observed, candidates=[])
        for changed in (scanner.scan(FakeProbe(writable=False)), absent):
            with self.assertRaises(ValueError):
                self.run_plan(self.observed, changed)

    def test_exact_public_types_and_extra_fields_cannot_match(self):
        for key, value in (("mount_id", 11.0), ("usb_bus", True), ("extra_private", "/private/path")):
            observed = deepcopy(self.observed)
            observed["candidates"][0][key] = value
            with self.assertRaises(ValueError):
                self.run_plan(self.observed, self.observed, observed=observed)

    def test_duplicate_candidate_refused(self):
        dup = deepcopy(self.observed)
        dup["candidates"].append(deepcopy(dup["candidates"][0]))
        with self.assertRaises(ValueError):
            self.run_plan(self.observed, self.observed, observed=dup)
        with self.assertRaises(ValueError):
            self.run_plan(dup, self.observed)

    def test_read_only_mount_stays_review_only(self):
        observed = scanner.scan(FakeProbe(writable=False))
        result = self.run_plan(observed, observed, observed=observed)
        self.assertIs(result["mount_writable"], False)
        self.assertIs(result["flash_authorized"], False)

    def test_asset_mismatch_or_invalid_verification_cannot_pass(self):
        for key, value in (("uf2_sha256", "0"*64), ("model_id", "other"), ("flash_authorized", True),
                           ("physical_compatibility", "verified"), ("exact_asset_verified", False)):
            result = dict(self.result, **{key: value})
            discover = Mock(return_value=self.observed)
            with patch.object(p.preflight, "local_verify", return_value=result), self.assertRaises(ValueError):
                p.plan(MODEL, self.cid, FILE, self.observed, discover)
            discover.assert_called_once()

    def test_live_checks_bracket_asset_verification(self):
        events = []
        def discover():
            events.append("discover")
            return self.observed
        def verify(*_args):
            events.append("verify")
            return self.result
        with patch.object(p.preflight, "local_verify", side_effect=verify):
            p.plan(MODEL, self.cid, FILE, self.observed, discover)
        self.assertEqual(events, ["discover", "verify", "discover"])

    def test_actual_validator_rejects_nonregular_or_missing_asset(self):
        discover = Mock(return_value=self.observed)
        with self.assertRaises((ValueError, OSError)):
            p.plan(MODEL, self.cid, Path("/dev/null"), self.observed, discover)
        discover.assert_called_once()

    @unittest.skipUnless(os.environ.get("TMK_UF2_FIXTURE_DIR"), "exact UF2 fixtures not supplied")
    def test_six_real_pinned_uf2s_with_fake_bootloader(self):
        root = Path(os.environ["TMK_UF2_FIXTURE_DIR"])
        for entry in p.preflight.source_catalog()["entries"]:
            with self.subTest(model=entry["id"]):
                calls = Mock(side_effect=[self.observed, self.observed])
                receipt = p.plan(entry["id"], self.cid, root / entry["uf2"]["asset"],
                                 self.observed, calls)
                self.assertEqual(receipt["uf2_sha256"], entry["uf2"]["sha256"])
                self.assertIs(receipt["flash_authorized"], False)
                self.assertEqual(calls.call_count, 2)

    def test_snapshot_json_rejects_duplicate_and_nan(self):
        for raw in (b'{"schema":1,"schema":1}', b'{"n":NaN}'):
            with patch.object(p.preflight, "read_regular", return_value=raw), self.assertRaises(ValueError):
                p.read_snapshot(Path("/private/snapshot.json"))

    def test_cli_generic_error_does_not_echo_paths(self):
        output = io.StringIO()
        with patch.object(p, "read_snapshot", side_effect=OSError("/secret/serial")), redirect_stdout(output):
            rc = p.main([MODEL, str(FILE), "--candidate", self.cid,
                         "--observed-snapshot", "/private/snapshot.json"])
        self.assertEqual(rc, 1)
        result = json.loads(output.getvalue())
        self.assertEqual(result["status"], "refused")
        self.assertIs(result["flash_authorized"], False)
        self.assertNotIn("/secret", output.getvalue())
        self.assertNotIn("/private", output.getvalue())


    def test_explicit_zip_same_bytes_no_extraction_and_sam_hold(self):
        # Reuse v2 artifact verifier's real synthetic UF2 and archive fixtures.
        from test_preflight import sample, archive, pin
        entry, members, lock = sample()
        raw = archive(members)
        entry = pin(entry, raw)
        catalog = {"entries": [entry], "cargo_lock_sha256": lock}
        archive_path = Path("/private/explicit.zip")
        calls = Mock(side_effect=[self.observed, self.observed])
        with patch.object(p.preflight, "source_catalog", return_value=catalog), \
             patch.object(p.preflight, "read_regular", return_value=raw) as read, \
             patch.object(p.preflight, "local_verify") as raw_verify:
            receipt = p.plan(MODEL, self.cid, archive_path, self.observed, calls, artifact_zip=True)
        read.assert_called_once_with(archive_path, len(raw), len(raw))
        raw_verify.assert_not_called()
        self.assertEqual(calls.call_count, 2)
        self.assertEqual(receipt["zip_sha256"], entry["artifact"]["zip_sha256"])
        self.assertEqual(receipt["uf2_sha256"], entry["uf2"]["sha256"])
        self.assertIs(receipt["sam_flash_hold"], True)
        self.assertIs(receipt["exact_archive_verified"], True)
        for k in ("extraction_performed","release_publication_verified","flash_authorized",
                  "device_writes","transfer_attempted","reusable_authorization"):
            self.assertIs(receipt[k], False)
        self.assertNotIn("/private", json.dumps(receipt))
        for model, blob in (("wyatt-macro15", raw), (MODEL, raw[:-1]+b"X")):
            calls = Mock(return_value=self.observed)
            with patch.object(p.preflight, "source_catalog", return_value=catalog), \
                 patch.object(p.preflight, "read_regular", return_value=blob), self.assertRaises(ValueError):
                p.plan(model, self.cid, archive_path, self.observed, calls, artifact_zip=True)
            self.assertLess(calls.call_count, 2)
        calls = Mock(side_effect=[self.observed, dict(self.observed, candidates=[])])
        with patch.object(p.preflight, "source_catalog", return_value=catalog), \
             patch.object(p.preflight, "read_regular", return_value=raw), self.assertRaises(ValueError):
            p.plan(MODEL, self.cid, archive_path, self.observed, calls, artifact_zip=True)
        self.assertEqual(calls.call_count, 2)

if __name__ == "__main__":
    unittest.main()
