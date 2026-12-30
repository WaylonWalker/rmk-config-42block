"""Read-only firmware preflight tests. Optional actual green-run UF2 fixture."""
import contextlib
import io
import json
import os
from pathlib import Path
import tempfile
import unittest

import preflight as p


class Fixture(unittest.TestCase):
    def setUp(self):
        self.catalog = p.source_catalog()
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def invoke(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = p.preflight(list(args))
        return code, json.loads(out.getvalue())

    def test_exact_six_models_no_hardware_inference(self):
        code, data = self.invoke("catalog")
        self.assertEqual(code, 0)
        self.assertFalse(data["network_used"])
        self.assertFalse(data["device_writes"])
        models = {e["id"]: e for e in data["result"]["entries"]}
        expected = {
            "shortblock": ("shortblock", 4, 12, 42, 12, "d3ed8d305cfd0865eca3b1ac934ada484911ddfb208d1cd5841805b2837b7a78"),
            "portajohn": ("portajohn", 4, 12, 42, 12, "1cabcd248de559cbbd9076e08debdcfc6aafe0d93638f2d094ddf4dd2172a4d3"),
            "ironhorse": ("ironhorse", 4, 12, 42, 12, "0e0d68cc8df52a602ee01ef6cf0feeb221382f7dc2512b4923630e9e9b0433a2"),
            "wyatt-macro15": ("wyatt-macro15", 3, 5, 15, 5, "bae49a5fc2c7c11c15ff21d8e0104cd36572d2202f7b86ca4c17e4f445541b4a"),
            "tmk-sam": ("tmk-sam", 4, 6, 21, 1, "ef0d350655736d2add74cd1e5346119729d784398bd256ca9f145f479f136068"),
            "experimental": ("42block-RMK", 4, 12, 42, 12, "84994dc849de753ef47fd566b0a9c1c80942c6b68b653d80e27d6e9ad191012e"),
        }
        self.assertEqual(set(models), set(expected))
        for key, e in models.items():
            layout = e["layout"]
            self.assertEqual((e["product"], layout["rows"], layout["columns"], layout["intended_positions"],
                              layout["layers"], e["uf2"]["sha256"]), expected[key])
            self.assertIsNone(e["download_url"])
            self.assertFalse(e["test_status"]["qualified_for_production"])
            self.assertEqual(e["physical_model_selection"], "manual-required")
        for invalid in ("Shortblock", "SAM", "wyatt-macro18", "low-profile", "../shortblock"):
            code, row = self.invoke("model", invalid)
            self.assertEqual(code, 1)
            self.assertEqual(row["status"], "refused")

    def test_sam_current_display_keeps_immutable_release_evidence(self):
        before = p.expected_release(self.catalog)[1:]
        entry = p.model_for(self.catalog, "tmk-sam")
        historical = dict(entry["layout"])
        self.assertIn("user-confirmed", historical["caveat"])
        code, row = self.invoke("model", "tmk-sam")
        self.assertEqual(code, 0)
        current = row["result"]["layout"]
        self.assertEqual(current["intended_positions"], 21)
        self.assertIn("Actual populated switches and wiring are unconfirmed", current["caveat"])
        self.assertIn("Flash HOLD", current["caveat"])
        self.assertEqual(row["result"]["physical_qualification"], "unverified")
        self.assertFalse(row["result"]["test_status"]["qualified_for_production"])
        self.assertEqual(p.projected_layout(entry), current)
        self.assertEqual(entry["layout"], historical)
        self.assertEqual(p.expected_release(self.catalog)[1:], before)
        other = p.model_for(self.catalog, "wyatt-macro15")
        self.assertEqual(p.projected_layout(other), other["layout"])

    def test_pinned_release_metadata_exact(self):
        _, raw, sums = p.expected_release(self.catalog)
        manifest = self.root / "manifest.json"
        checksums = self.root / "SHA256SUMS"
        manifest.write_bytes(raw)
        checksums.write_bytes(sums)
        code, row = self.invoke("verify-release", str(manifest), str(checksums))
        self.assertEqual(code, 0)
        self.assertTrue(row["result"]["exact_local_release_metadata_verified"])
        self.assertFalse(row["result"]["current_remote_availability_verified"])
        manifest.write_bytes(raw.replace(b"physical_compatibility", b"physical_compatibilitY", 1))
        self.assertEqual(self.invoke("verify-release", str(manifest), str(checksums))[0], 1)
        manifest.write_bytes(raw)
        checksums.write_bytes(sums.replace(b"shortblock", b"Shortblock", 1))
        self.assertEqual(self.invoke("verify-release", str(manifest), str(checksums))[0], 1)

    def test_local_nonregular_and_mismatch_refused(self):
        f = self.root / "shortblock-rmk.uf2"
        f.write_bytes(b"wrong")
        self.assertEqual(self.invoke("verify", "shortblock", str(f))[0], 1)
        f.write_bytes(b"\0" * p.model_for(self.catalog, "shortblock")["uf2"]["size_bytes"])
        self.assertEqual(self.invoke("verify", "shortblock", str(f))[0], 1)
        symlink = self.root / "link.uf2"
        symlink.symlink_to(f)
        self.assertEqual(self.invoke("verify", "shortblock", str(symlink))[0], 1)
        fifo = self.root / "fifo.uf2"
        os.mkfifo(fifo)
        self.assertEqual(self.invoke("verify", "shortblock", str(fifo))[0], 1)

    def test_boot_metadata_never_authorizes_or_identifies_model(self):
        f = self.root / "INFO_UF2.TXT"
        valid = b"UF2 Bootloader 0.9.2 test\r\nModel: nice!nano\r\nBoard-ID: nRF52840-nicenano\r\nSoftDevice: S140 6.1.1\r\n"
        f.write_bytes(valid)
        code, data = self.invoke("boot-info", str(f))
        self.assertEqual(code, 0)
        result = data["result"]
        self.assertTrue(result["matches_reviewed_info_profile"])
        for field in ("usb_identity_verified", "live_mount_verified", "flash_authorized"):
            self.assertFalse(result[field])
        self.assertIsNone(result["physical_keyboard_model"])
        for raw in (valid.replace(b"nicenano", b"other"), valid + b"Board-ID: nRF52840-nicenano\n",
                    b"Board-ID: nRF52840-nicenano\n", valid + b"\0" * 4096,
                    valid.replace(b"test", b"bad\x1b[2J")):
            f.write_bytes(raw)
            self.assertEqual(self.invoke("boot-info", str(f))[0], 1)
        f.unlink()
        target = self.root / "other"
        target.write_bytes(valid)
        f.symlink_to(target)
        self.assertEqual(self.invoke("boot-info", str(f))[0], 1)

    @unittest.skipUnless(os.environ.get("TMK_UF2_FIXTURE_DIR"), "exact UF2 bytes required")
    def test_actual_six_assets_and_wrong_model_matrix(self):
        root = Path(os.environ["TMK_UF2_FIXTURE_DIR"])
        entries = self.catalog["entries"]
        for entry in entries:
            file = root / entry["uf2"]["asset"]
            for model in entries:
                code, row = self.invoke("verify", model["id"], str(file))
                self.assertEqual(code, 0 if model["id"] == entry["id"] else 1)
                if code == 0:
                    self.assertEqual(row["result"]["uf2_sha256"], entry["uf2"]["sha256"])
                    self.assertFalse(row["result"]["flash_authorized"])
                    if model["id"] == "tmk-sam":
                        self.assertIn("Flash HOLD", row["result"]["expected_layout"]["caveat"])


if __name__ == "__main__":
    unittest.main()
