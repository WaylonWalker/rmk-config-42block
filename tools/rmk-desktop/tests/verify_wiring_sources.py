#!/usr/bin/env python3
"""Immutable native wiring dataset gate; independently pinned exact reviewed bytes.

Executed by native desktop and native release CI before any viewer build.
Changing the data requires review of these independent pins, not just the
self-reported source digests in the app's guide JSON.
"""
from pathlib import Path
from hashlib import sha256
import json
import unittest

ROOT = Path(__file__).resolve().parents[1] / "assets" / "wiring"
PINS = {
    "matrix-reference.json": "1a40724ed2654d97bf8d3821f55ed5a4b9c126bb7d72346ea6f85a8a2e82487c",
    "catalog-v1.json": "f8c31e0557eee142f33e6c8993106992933286041bc6d0f112ad26fc814f9164",
    "setup-guide-proposal-v1.json": "ba162c9468a9086109c55dad77367e47594d75634903a6aef81bf2e333322d5f",
    "LICENSE": "1eb9882bd3e08db92ac9ef1e3be7bb8eef9e8468ab0cbecfe69f190fbc0b7dd0",
}
def verify(bundle):
    if set(bundle) != set(PINS):
        raise ValueError("Wiring source inventory mismatch")
    for file, expected in PINS.items():
        if sha256(bundle[file]).hexdigest() != expected:
            raise ValueError(f"Immutable wiring source digest mismatch: {file}")
    m=json.loads(bundle["matrix-reference.json"])
    g=json.loads(bundle["setup-guide-proposal-v1.json"])
    c=json.loads(bundle["catalog-v1.json"])
    if g["matrix"]["sha256"]!=PINS["matrix-reference.json"] or g["catalog"]["sha256"]!=PINS["catalog-v1.json"]:
        raise ValueError("Guide digest mismatch")
    mats={x["id"]:x for x in m["boards"]}
    entries={e["id"]:e for e in c["entries"]}
    if set(entries)!={b["id"] for b in g["boards"]} or len(entries)!=6 or len(mats)!=3:
        raise ValueError("Model identity mismatch")
    for board in mats.values():
        gpios=board["row_gpios"]+board["column_gpios"]
        if len(gpios)!=len(set(gpios)):
            raise ValueError("Duplicate GPIO")
        cells={(p["row"],p["col"]) for p in board["positions"]}
        if len(cells)!=len(board["positions"]) or board["row2col"]:
            raise ValueError("Matrix mismatch")
        for i,w in enumerate(board["wire_order"]):
            idx=int(w["net"][1:]); row=w["net"].startswith("R")
            if not (w["step"]==i+1 and w["gpio"]==(board["row_gpios"] if row else board["column_gpios"])[idx] and
                    w["positions"]==sum((r if row else col)==idx for r,col in cells)):
                raise ValueError("Wire step mismatch")
    for b in g["boards"]:
        if b["flash_action"]!="none" or b["physical_compatibility"]!="unverified":
            raise ValueError("Unsafe setup action")
        if b["intended_positions"]!=entries[b["id"]]["layout"]["intended_positions"]:
            raise ValueError("Model position mismatch")
        if b["wiring_reference_id"] and len(mats[b["wiring_reference_id"]]["positions"])!=b["intended_positions"]:
            raise ValueError("Matrix population mismatch")
        if b["id"]=="tmk-sam" and b["wiring_status"]!="hold_population_mismatch":
            raise ValueError("SAM hold missing")

class WiringSourceTests(unittest.TestCase):
    def setUp(self):
        self.bundle={name:(ROOT/name).read_bytes() for name in PINS}
    def test_exact_reviewed_bundle(self):
        verify(self.bundle)
    def test_wrong_pin_refused(self):
        self.bundle["matrix-reference.json"]=self.bundle["matrix-reference.json"].replace(b"P0.10",b"P0.12",1)
        with self.assertRaisesRegex(ValueError,"Immutable wiring"):
            verify(self.bundle)
    def test_duplicate_pin_refused(self):
        self.bundle["matrix-reference.json"]=self.bundle["matrix-reference.json"].replace(b"P0.10",b"P0.09")
        with self.assertRaisesRegex(ValueError,"Immutable wiring"):
            verify(self.bundle)
    def test_coordinated_source_and_receipt_edits_refused(self):
        m=self.bundle["matrix-reference.json"].replace(b"P0.10",b"P0.12")
        self.bundle["matrix-reference.json"]=m
        g=json.loads(self.bundle["setup-guide-proposal-v1.json"])
        g["matrix"]["sha256"]=sha256(m).hexdigest()
        self.bundle["setup-guide-proposal-v1.json"]=json.dumps(g).encode()
        with self.assertRaisesRegex(ValueError,"Immutable wiring"):
            verify(self.bundle)
    def test_license_mutation_refused(self):
        self.bundle["LICENSE"]=b"unverified notice"
        with self.assertRaisesRegex(ValueError,"Immutable wiring"):
            verify(self.bundle)
if __name__=="__main__":
    unittest.main()
