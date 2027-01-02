#!/usr/bin/env python3
"""Physical-free independent factory loadable payload receipt checks."""
import hashlib
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import tmk_factory_build as compiler

def synthetic_elf():
    raw=bytearray(404)
    raw[:7]=b"\x7fELF\x01\x01\x01"
    struct.pack_into("<HHIIIIIHHHHHH",raw,16,2,40,1,0x1101,52,0,0,52,32,2,0,0,0)
    struct.pack_into("<8I",raw,52,1,128,0x1000,0x1000,0x110,0x110,5,4)
    struct.pack_into("<8I",raw,84,1,400,0x20000008,0x1120,4,4,6,4)
    struct.pack_into("<II",raw,128,0x20002000,0x1101)
    raw[136:400]=bytes([0x31])*264
    raw[400:404]=b"ABCD"
    return raw

class IndependentPayload(unittest.TestCase):
    def test_exact_file_backed_gaps_and_vector(self):
        raw=synthetic_elf()
        payload,spans=compiler.elf_flash_payload(bytes(raw))
        self.assertEqual(payload,bytes(raw[128:400])+bytes(16)+b"ABCD")
        self.assertEqual([x["start"] for x in spans],[0x1000,0x1120])
        self.assertEqual([x["end_exclusive"] for x in spans],[0x1110,0x1124])
        self.assertEqual(compiler.elf_memory_receipt(raw)["flash_high_water"],0x1124)

    def test_refuse_overlapping_out_of_range_and_invalid_vectors(self):
        for offset,value in [(84+12,0x1108),(84+12,0xA0000),(128+4,0xA0001),(16+8,0x1103),(52+4,500)]:
            raw=synthetic_elf();struct.pack_into("<I",raw,offset,value)
            with self.subTest(offset=offset,value=value),self.assertRaises(ValueError):
                compiler.elf_flash_payload(raw)
        with self.assertRaises(ValueError):compiler.elf_flash_payload(synthetic_elf()[:-1])

    def test_exact_independent_verifier_receipt_and_disagreement(self):
        raw=bytes(synthetic_elf());payload,_=compiler.elf_flash_payload(raw)
        with tempfile.TemporaryDirectory() as tmp:
            tool=Path(tmp)/"mock-objcopy";tool.write_bytes(b"mock tool")
            meta={"tool":"llvm-objcopy","tool_sha256":hashlib.sha256(tool.read_bytes()).hexdigest(),
                  "tool_version":"synthetic test double","rust_toolchain":"1.101.0"}
            with patch.object(compiler,"objcopy_payload",return_value=payload):
                receipt=compiler.loadable_payload_receipt(raw,tool,meta)
            self.assertEqual(receipt["sha256"],hashlib.sha256(payload).hexdigest())
            self.assertEqual(receipt["bytes"],len(payload))
            self.assertTrue(receipt["independent_objcopy_equal"])
            self.assertFalse(receipt["flash_authority"])
            self.assertEqual(receipt["allowed_flash_end_exclusive"],0xA0000)
            with patch.object(compiler,"objcopy_payload",return_value=payload+b"\0"),self.assertRaisesRegex(ValueError,"differ"):
                compiler.loadable_payload_receipt(raw,tool,meta)
            tool.write_bytes(b"changed")
            with patch.object(compiler,"objcopy_payload",return_value=payload),self.assertRaisesRegex(ValueError,"changed"):
                compiler.loadable_payload_receipt(raw,tool,meta)

    def test_objcopy_scratch_removed(self):
        raw=bytes(synthetic_elf());payload,_=compiler.elf_flash_payload(raw);seen=[]
        def fake_run(args,**kw):
            inp,out=Path(args[-2]),Path(args[-1])
            self.assertEqual(inp.read_bytes(),raw)
            seen.append(inp.parent)
            out.write_bytes(payload)
        with patch.object(compiler.subprocess,"run",side_effect=fake_run):
            self.assertEqual(compiler.objcopy_payload(raw,Path("/synthetic-objcopy")),payload)
        self.assertEqual(len(seen),1)
        self.assertFalse(seen[0].exists())

if __name__=="__main__":unittest.main()
