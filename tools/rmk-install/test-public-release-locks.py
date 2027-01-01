#!/usr/bin/env python3
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("locks", Path(__file__).with_name("public-release-locks.py"))
locks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(locks)


class PublicReleaseLocks(unittest.TestCase):
    def test_reject_unpinned_and_malformed_before_network(self):
        with patch.object(locks, "get") as net:
            for version in ("v99.0.0", "v0.3.1", "v0.3.3/../../", "https://example.com", "v00.3.3"):
                with self.assertRaises(ValueError, msg=version):
                    locks.receipt(version)
            for prior, target in (("v0.3.3", "v0.3.2"), ("v0.3.3", "v0.3.3")):
                with self.assertRaises(ValueError):
                    locks.main(["locks", "pair", prior, target])
            net.assert_not_called()

    def test_candidate_gate_requires_pinned_prior_and_strictly_newer_version(self):
        with patch.object(locks, "get") as net:
            for candidate, expected in (("v0.3.2","skip"),("v0.3.3","skip"),("v0.3.4","run"),("v0.10.0","run")):
                output=io.StringIO()
                with contextlib.redirect_stdout(output):
                    locks.main(["locks","candidate-gate","v0.3.3",candidate])
                self.assertEqual(output.getvalue().strip(),expected)
            for prior,candidate in (("v9.9.9","v10.0.0"),("v0.3.3","v0.3.4/../"),("v0.3.3","garbage")):
                with self.assertRaises(ValueError):
                    locks.main(["locks","candidate-gate",prior,candidate])
            net.assert_not_called()

    def test_identity_metadata_drift_rejected(self):
        version = "v0.3.3"
        row = locks.receipt(version)
        assets = [{"name": n, "id": a["id"], "size": a["bytes"],
                   "digest": "sha256:" + a["sha256"], "state": "uploaded"} for n, a in row["assets"].items()]
        release = {"id": row["release_id"], "tag_name": "tmk-tools-"+version,
                   "draft": False, "prerelease": False, "assets": assets}
        tag = {"ref": "refs/tags/tmk-tools-"+version,
               "object": {"type": "commit", "sha": row["source_revision"]}}
        with patch.object(locks, "get", side_effect=[release, tag]) as net:
            locks.verify_public_metadata(version, row)
            self.assertEqual(net.call_args_list[0].args[0], locks.API + "releases/" + str(row["release_id"]))
            self.assertEqual(net.call_args_list[1].args[0], locks.API + "git/ref/tags/tmk-tools-"+version)
        for changed in ({**release, "draft": True}, {**release, "assets": [*assets, assets[0]]},
                        {**release, "assets": [{**assets[0], "id": 1}, *assets[1:]]}):
            with patch.object(locks, "get", return_value=changed):
                with self.assertRaises(ValueError):
                    locks.verify_public_metadata(version, row)
        with patch.object(locks, "get", side_effect=[release, {**tag, "object": {"type": "commit", "sha": "0"*40}}]):
            with self.assertRaises(ValueError):
                locks.verify_public_metadata(version, row)

    def test_refuse_existing_output_and_bad_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder/"existing").write_text("keep")
            with patch.object(locks, "verify_public_metadata"), patch.object(locks, "get") as net:
                with self.assertRaises(ValueError):
                    locks.download("v0.3.3", folder)
                net.assert_not_called()
            with self.assertRaises(ValueError):
                locks.check("v0.3.3", folder)
            self.assertEqual((folder/"existing").read_text(), "keep")


if __name__ == "__main__":
    unittest.main()
