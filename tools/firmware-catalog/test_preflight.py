"""Read-only firmware preflight tests. Optional actual green-run UF2 fixture."""
import contextlib
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
import copy, struct, warnings, zipfile, stat
from unittest.mock import patch
import firmware_evidence as e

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


def sample_uf2():
    block=bytearray(512)
    struct.pack_into("<8I",block,0,0x0A324655,0x9E5D5157,0x2000,e.START,256,0,1,e.FAMILY)
    struct.pack_into("<II",block,32,0x20001000,e.START+1)
    struct.pack_into("<I",block,508,0x0AB16F30)
    return bytes(block)

def sample():
    data=sample_uf2(); lock=b"synthetic lock"
    entry={"id":"tmk-sam","product":"tmk-sam","layout":{"intended_positions":21,"caveat":"old"},
           "artifact":{},"uf2":{"asset":"tmk-sam-rmk.uf2","member":"dist/tmk-sam-rmk.uf2",
           "sha256":e.digest(data),"size_bytes":512,"blocks":1,"start_address":e.START,
           "allowed_end_exclusive":e.END,"end_exclusive":e.START+256}}
    files=[(entry["uf2"]["member"],data),("dist/SHA256SUMS",(e.digest(data)+"  "+entry["uf2"]["member"]+"\n").encode()),("Cargo.lock",lock)]
    return entry,files,e.digest(lock)

def archive(files,kind=None):
    buf=io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore",UserWarning)
        with zipfile.ZipFile(buf,"w",compression=zipfile.ZIP_DEFLATED) as z:
            for name,data in files:
                i=zipfile.ZipInfo(name); i.compress_type=zipfile.ZIP_DEFLATED
                if kind and name=="Cargo.lock":i.create_system=3;i.external_attr=kind<<16
                z.writestr(i,data)
    return buf.getvalue()

def pin(entry,raw):
    entry=copy.deepcopy(entry)
    entry["artifact"]={"zip_size_bytes":len(raw),"zip_sha256":e.digest(raw)}
    return entry

class Artifact(unittest.TestCase):
    def test_exact_uf2_sidecar_and_lock_from_same_zip_bytes(self):
        entry,files,lock=sample();raw=archive(files);entry=pin(entry,raw)
        self.assertEqual(e.validate_archive(raw,entry,lock),sample_uf2())
        for key,val in (("zip_size_bytes",len(raw)+1),("zip_sha256","0"*64)):
            bad=copy.deepcopy(entry);bad["artifact"][key]=val
            with self.assertRaises(ValueError):e.validate_archive(raw,bad,lock)
        with self.assertRaises(ValueError):e.validate_archive(raw,entry,"0"*64)
        self.assertEqual(e.digest(e.validate_archive(raw,entry,lock)),entry["uf2"]["sha256"])

    def test_repin_synthetic_malformed_archives(self):
        entry,files,lock=sample()
        corrupted=bytearray(files[0][1]);corrupted[0]=0
        variants=[
            archive(files+[files[0]]),archive([("../evil",files[0][1]),*files[1:]]),
            archive(files+[("other.uf2",files[0][1])]),archive(files[1:]),
            archive([files[0],("dist/SHA256SUMS",b"bad"),files[2]]),
            archive([files[0],files[1],("Cargo.lock",b"bad")]),
            archive([("dist/tmk-sam-rmk.uf2",bytes(corrupted)),*files[1:]]),
            archive(files,stat.S_IFLNK),archive(files,stat.S_IFIFO),
            archive([files[0],("dist/SHA256SUMS",b"X"*4097),files[2]]),
            archive(files)[:-16]]
        encrypted=bytearray(archive(files))
        offset=encrypted.index(b"PK\x01\x02"); flags=struct.unpack_from("<H",encrypted,offset+8)[0]
        struct.pack_into("<H",encrypted,offset+8,flags|1);variants.append(bytes(encrypted))
        for raw in variants:
            with self.subTest(size=len(raw)):
                with self.assertRaises(ValueError):e.validate_archive(raw,pin(entry,raw),lock)

    def test_preflight_uses_explicit_local_path_and_redacted_manual_hold(self):
        entry,files,lock=sample();raw=archive(files);entry=pin(entry,raw)
        catalog={"entries":[entry],"cargo_lock_sha256":lock}
        out=io.StringIO()
        with patch.object(p,"source_catalog",return_value=catalog),patch.object(p,"read_regular",return_value=raw) as read,contextlib.redirect_stdout(out):
            self.assertEqual(p.preflight(["verify-artifact","tmk-sam","/private/local.zip"]),0)
        read.assert_called_once_with(Path("/private/local.zip"),len(raw),len(raw))
        row=json.loads(out.getvalue());self.assertNotIn("/private",out.getvalue())
        self.assertEqual(row["result"]["zip_sha256"],entry["artifact"]["zip_sha256"])
        self.assertTrue(row["result"]["sam_flash_hold"])
        for key in ("flash_authorized","extraction_performed","release_publication_verified"):self.assertFalse(row["result"][key])
        self.assertFalse(row["device_writes"]);self.assertFalse(row["network_used"])
        for bad in ("SAM","wyatt-macro15"):
            out=io.StringIO()
            with patch.object(p,"source_catalog",return_value=catalog),patch.object(p,"read_regular",return_value=raw) as read,contextlib.redirect_stdout(out):
                self.assertEqual(p.preflight(["verify-artifact",bad,"/private/local.zip"]),1)
            read.assert_not_called();self.assertNotIn("/private",out.getvalue())
            self.assertFalse(json.loads(out.getvalue())["flash_authorized"])

if __name__ == "__main__":
    unittest.main()
