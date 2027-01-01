#!/usr/bin/env python3
"""Exact alternate 0.4 wiring reference gate. Presentation only."""
import hashlib
import json
from pathlib import Path
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1] / "assets" / "wiring" / "rynk04-review"
PINS = {
    "review-v1.json": "354b6804674a949847bd3e28f1c27a152f73fc965b7a2383ae0bb944d662d10d",
    "wyatt-macro15-rynk04-schematic.svg": "a94e048c5958e7587a54ba4588f969d3ce9bdf68727dc3d16b7341766e56ac3c",
    "ironhorse-rynk04-schematic.svg": "5235cf6aa51595fb021ead8a93079d5e30051983d02007c23290e1fd30d321b1"
}
SOURCE = "5526b868575ce5e3630d893e89c477aa03045f27"
TREE = "1080750e3e209470beb1e01ea8e9c736551056e2"
EXPECT = {
    "wyatt-macro15": (3, 5, list(range(5)), "P1.06 P1.04 P0.11",
        "P0.09 P0.10 P1.11 P1.13 P1.15", [(0,0),(1,4)],
        "2fde013559a5cecfd19f50dcc651daa881d3df6a9cf98089258ff223db835975"),
    "ironhorse": (4, 12, list(range(11,-1,-1)), "P0.10 P0.09 P1.04 P1.06",
        "P1.11 P1.13 P1.15 P0.02 P0.29 P0.31 P0.17 P0.20 P0.22 P0.24 P1.00 P0.11",
        [(0,9),(0,1)], "687172691694a06eaa1a05b184f4111f60793dbd27232511da72a8e5cb1fbbfe")
}


def need(condition, reason):
    if not condition:
        raise ValueError(reason)


def validate(bundle):
    need(set(bundle) == set(PINS), "Reference inventory mismatch")
    for name, digest in PINS.items():
        need(hashlib.sha256(bundle[name]).hexdigest() == digest, "Immutable reference digest mismatch")
    data = json.loads(bundle["review-v1.json"])
    need(data["schema"] == "tmk.rynk04-wiring-review.v1"
         and data["source_commit"] == SOURCE and data["source_tree"] == TREE
         and data["build_run_id"] == 53202122568 and data["protocol"] == "Rynk 0.4"
         and data["physical_qualification"] == "HOLD" and data["flash_action"] == "none"
         and data["transfer_admitted"] is False, "Review provenance/authority mismatch")
    need([b["id"] for b in data["boards"]] == list(EXPECT), "Unexpected model identity")
    for b in data["boards"]:
        r,c,order,rows,cols,unlock,config=EXPECT[b["id"]]
        need((b["matrix_rows"],b["matrix_columns"]) == (r,c) and b["row2col"] is False
             and b["row_gpios"] == rows.split() and b["column_gpios"] == cols.split()
             and b["typing_side_column_order"] == order and b["config_sha256"] == config,
             "Exact source pin/transform mismatch")
        positions = [(p["row"],p["col"]) for p in b["positions"]]
        expected = [(i,j) for i in range(r) for j in order if
                    b["id"]!="ironhorse" or i<3 or 3<=j<=8]
        need(positions == expected and len(positions)==len(set(positions)), "Ordered position mismatch")
        need([(p["row"],p["col"]) for p in b["unlock_positions"]] == unlock,
             "Unlock source mismatch")
        need(b["physical_qualification"] == "HOLD" and b["transfer_admitted"] is False
             and b["firmware_image"]["download_url"] is None
             and b["geometry"] == {"kind":"electrical_schematic","case_outline":None,
                                    "cad_registration":None,"usb_anchor":None},
             "Physical claim or transfer authority introduced")
        need(len(b["wire_order"])==r+c, "Incomplete net list")
        for i,w in enumerate(b["wire_order"]):
            row=i<r; index=i if row else i-r
            need(w == {"step":i+1,"net":("R" if row else "C")+str(index),
                       "gpio":(rows if row else cols).split()[index],
                       "terminal":"diode_cathode" if row else "switch",
                       "positions":sum((x if row else y)==index for x,y in positions)},
                 "Net order/count/polarity mismatch")
        need(b["diagram_sha256"] == PINS[b["diagram"]], "Diagram pin mismatch")
        svg=ET.fromstring(bundle[b["diagram"]])
        need(svg.tag=="{http://www.w3.org/2000/svg}svg" and "viewBox" in svg.attrib, "Invalid SVG")
        for e in svg.iter():
            need(e.tag.rsplit("}",1)[-1] not in {"script","foreignObject","iframe","object"},
                 "Active diagram prohibited")
            for k,v in e.attrib.items():
                local=k.rsplit("}",1)[-1].lower()
                need(not local.startswith("on") and local not in {"href","src"} and "url(" not in v,
                     "External or active diagram prohibited")
        # SVG labels and attributes must follow the exact source order:
        # columns, then populated cells ordered by row, including unused holes.
        need([int(e.attrib["data-col"]) for e in svg.iter() if "data-col" in e.attrib]==order,
             "Rendered column order mismatch")
        need([int(e.attrib["data-row"]) for e in svg.iter() if "data-row" in e.attrib]==list(range(r)),
             "Rendered row order mismatch")
        rendered=[tuple(map(int,e.attrib["data-position"].split(","))) for e in svg.iter()
                  if "data-position" in e.attrib]
        need(rendered==expected,"Rendered populated positions mismatch")
        rendered_unlock=[tuple(map(int,e.attrib["data-position"].split(","))) for e in svg.iter()
                         if e.attrib.get("data-unlock")=="true"]
        need(set(rendered_unlock)==set(unlock),"Rendered unlock positions mismatch")
        missing=[tuple(map(int,e.attrib["data-empty"].split(","))) for e in svg.iter()
                 if "data-empty" in e.attrib]
        need(set(missing)==set((x,y) for x in range(r) for y in range(c))-set(expected),
             "Rendered empty cells mismatch")
        text=" ".join(e.text or "" for e in svg.iter())
        for label in rows.split()+cols.split()+["HARDWARE HOLD","NOT CAD","banded cathode"]:
            need(label in text,"Diagram source label absent")
    return data


class ReviewTests(unittest.TestCase):
    def setUp(self):
        self.bundle = {name: (ROOT/name).read_bytes() for name in PINS}
    def test_exact_reference(self):
        result=validate(self.bundle)
        self.assertEqual([len(b["positions"]) for b in result["boards"]],[15,42])
        self.assertEqual([len(b["wire_order"]) for b in result["boards"]],[8,16])
    def test_tamper_refused(self):
        for name in PINS:
            with self.subTest(name=name):
                broken=dict(self.bundle);broken[name]+=b" "
                with self.assertRaisesRegex(ValueError,"digest mismatch"):
                    validate(broken)
    def test_coordinated_scope_change_refused(self):
        data=json.loads(self.bundle["review-v1.json"])
        data["boards"][1]["transfer_admitted"]=True
        data["boards"][1]["geometry"]["usb_anchor"]=[1,2,3]
        self.bundle["review-v1.json"]=json.dumps(data).encode()
        with self.assertRaisesRegex(ValueError,"digest mismatch"):
            validate(self.bundle)


if __name__ == "__main__":
    unittest.main()
