"""Pure fixture over the exact existing public reference files; no hardware."""
import copy
import json
from pathlib import Path
import unittest
from unittest.mock import patch

import hardware_reference as hr

ROOT = Path(__file__).resolve().parents[2]
PATHS = (
    ROOT / "tools/firmware-catalog/catalog-source.json",
    ROOT / "tools/rmk-desktop/assets/wiring/setup-guide-proposal-v1.json",
    ROOT / "tools/rmk-desktop/assets/wiring/matrix-reference.json",
    ROOT / "tools/rmk-desktop/assets/wiring/catalog-v1.json",
)


def assets():
    return tuple(path.read_bytes() for path in PATHS)


class Reference(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = assets()

    def test_six_models(self):
        expected = {
            "shortblock": (42, "42-key", "source_matched_physical_unverified"),
            "portajohn": (42, "42-key", "source_matched_physical_unverified"),
            "ironhorse": (42, None, "no_reviewed_model_specific_guide"),
            "wyatt-macro15": (15, "wyatt-macro15", "source_matched_physical_unverified"),
            "tmk-sam": (21, "tmk-sam-rev1", "hold_population_mismatch"),
            "experimental": (42, None, "no_reviewed_model_specific_guide"),
        }
        catalog = json.loads(self.raw[0])
        for model, (count, reference_id, status) in expected.items():
            with self.subTest(model=model):
                out = hr.reference(model, *self.raw)
                self.assertEqual(out["requested_firmware_model"], model)
                self.assertEqual(out["physical_model_selection"], "explicit-user-required")
                self.assertIs(out["physical_model_verified"], False)
                self.assertIs(out["flash_authorized"], False)
                self.assertEqual(out["physical_compatibility"], "unverified")
                for key in ("physical_model_id", "assembly_part_number", "assembly_revision",
                            "bom_id", "installed_firmware_revision"):
                    self.assertIsNone(out[key])
                pin = next(e for e in catalog["entries"] if e["id"] == model)
                self.assertEqual(out["expected_firmware"]["intended_positions"], count)
                self.assertEqual(out["expected_firmware"]["uf2_sha256"], pin["uf2"]["sha256"])
                self.assertEqual(out["expected_firmware"]["source_revision"], catalog["source_sha"])
                self.assertEqual(out["wiring"]["reference_id"], reference_id)
                self.assertEqual(out["wiring"]["status"], status)
                for k in ("source_revision", "source_blob", "intended_positions"):
                    self.assertEqual(out["wiring"][k] is None, reference_id is None)
                self.assertNotIn("download_url", str(out))

    def test_generic_controller_refused_before_any_read(self):
        with patch.object(hr, "read_exact") as read, self.assertRaisesRegex(ValueError, "explicit_model_required"):
            hr.reference_from_files("nRF52840", *PATHS)
        read.assert_not_called()

    def test_all_four_exact_byte_pins(self):
        for i, raw in enumerate(self.raw):
            with self.subTest(asset=i):
                changed = list(self.raw)
                changed[i] = bytes((raw[0] ^ 1,)) + raw[1:]
                with self.assertRaisesRegex(ValueError, "exact_reference_source_mismatch"):
                    hr.reference("shortblock", *changed)

    def changed(self):
        return [json.loads(raw) for raw in self.raw]

    def test_duplicate_identity(self):
        c, g, m, p = self.changed()
        g["boards"][1] = copy.deepcopy(g["boards"][0])
        with self.assertRaisesRegex(ValueError, "reference_identity_set_mismatch"):
            hr._projection("shortblock", c, g, m, p)

    def test_conflicting_asset(self):
        c, g, m, p = self.changed()
        p["entries"][0]["uf2"]["sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "reference_disagreement"):
            hr._projection("shortblock", c, g, m, p)

    def test_sam_gate_cannot_be_upgraded(self):
        c, g, m, p = self.changed()
        next(b for b in g["boards"] if b["id"] == "tmk-sam")["wiring_status"] = "source_matched_physical_unverified"
        with self.assertRaisesRegex(ValueError, "wiring_gate_mismatch"):
            hr._projection("tmk-sam", c, g, m, p)

    def test_matrix_identity_mismatch(self):
        c, g, m, p = self.changed()
        m["boards"][0]["source_blob"] = "0" * 40
        with self.assertRaisesRegex(ValueError, "matrix_reference_mismatch"):
            hr._projection("shortblock", c, g, m, p)

    def test_ironhorse_guide_reuse_refused(self):
        c, g, m, p = self.changed()
        next(b for b in g["boards"] if b["id"] == "ironhorse")["wiring_reference_id"] = "42-key"
        with self.assertRaisesRegex(ValueError, "wiring_gate_mismatch"):
            hr._projection("ironhorse", c, g, m, p)

    def test_file_adapter_reads_only_explicit_files(self):
        with patch.object(hr, "read_exact", side_effect=self.raw) as read:
            out = hr.reference_from_files("portajohn", *PATHS)
        self.assertEqual(out, hr.reference("portajohn", *self.raw))
        self.assertEqual([call.args for call in read.call_args_list],
                         [(path, size) for path, (size, _) in zip(PATHS, hr.PINS)])


if __name__ == "__main__":
    unittest.main()
