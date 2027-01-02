#!/usr/bin/env python3
"""Pure byte-level native QA archive adversarial tests; no devices or filesystem."""
import io
import json
import stat
import unittest
import zipfile
import native_qa_pair as pair


def elf(fill):
    value=bytearray(96)
    value[:6]=b"\x7fELF\x02\x01"
    value[18:20]=b"\x3e\x00"
    value[64:]=bytes([fill])*32
    return bytes(value)


class NativePair(unittest.TestCase):
    def setUp(self):
        self.ctx=pair.context("1"*40,"2"*40,"3"*40,"42")
        self.data={"rmk-desktop":elf(4),"rmk-status":elf(5)}
        self.pins={k:pair.sha(v) for k,v in self.data.items()}
        self.archive,self.receipt=pair.seal_bytes(self.ctx,self.data)

    def verify(self,archive=None,ctx=None,pins=None):
        archive=self.archive if archive is None else archive
        return pair.verify_bytes(archive,ctx or self.ctx,pair.sha(archive),len(archive),pins or self.pins)

    def rewrite(self,transform):
        out=io.BytesIO()
        with zipfile.ZipFile(io.BytesIO(self.archive)) as old,zipfile.ZipFile(out,"w") as new:
            for info in old.infolist():
                for member,value in transform(info,old.read(info)):
                    new.writestr(member,value)
        return out.getvalue()

    def test_exact_receipt_and_repeatable_bytes(self):
        self.assertEqual(pair.seal_bytes(self.ctx,self.data)[0],self.archive)
        values,receipt=self.verify()
        self.assertEqual(values,self.data)
        self.assertEqual(json.loads(receipt),self.receipt)

    def test_archive_pins_and_context(self):
        for sha,size in [("0"*64,len(self.archive)),(pair.sha(self.archive),len(self.archive)-1)]:
            with self.assertRaises(ValueError):
                pair.verify_bytes(self.archive,self.ctx,sha,size,self.pins)
        for key in ["source_commit","source_tree","qa_commit","run_id"]:
            with self.assertRaises(ValueError):
                self.verify(ctx={**self.ctx,key:"wrong"})

    def test_binary_pin_rejects_new_internally_consistent_product(self):
        archive,_=pair.seal_bytes(self.ctx,{**self.data,"rmk-status":elf(6)})
        with self.assertRaises(ValueError):
            self.verify(archive)

    def test_receipt_extra_field_and_symlink(self):
        def add(info,value):
            if info.filename==pair.RECEIPT:
                value=pair.encode_receipt({**json.loads(value),"extraneous":True})
            return [(info,value)]
        with self.assertRaises(ValueError):
            self.verify(self.rewrite(add))
        def link(info,value):
            if info.filename=="rmk-status":
                info.external_attr=(stat.S_IFLNK|0o777)<<16
            return [(info,value)]
        with self.assertRaises(ValueError):
            self.verify(self.rewrite(link))

    def test_duplicate_extra_path_and_missing_member(self):
        with self.assertRaises(ValueError):
            self.verify(self.rewrite(lambda i,v: [(i,v),(zipfile.ZipInfo("../unexpected"),b"x")]
                if i.filename==pair.RECEIPT else [(i,v)]))
        with self.assertRaises(ValueError):
            self.verify(self.rewrite(lambda i,v: [] if i.filename=="rmk-status" else [(i,v)]))
        with self.assertWarns(UserWarning):
            duplicate=self.rewrite(lambda i,v: [(i,v),(i,v)] if i.filename=="rmk-status" else [(i,v)])
        with self.assertRaises(ValueError):
            self.verify(duplicate)

    def test_non_elf_and_truncated_archive(self):
        with self.assertRaises(ValueError):
            pair.seal_bytes(self.ctx,{**self.data,"rmk-status":b"bad"})
        with self.assertRaises((ValueError,zipfile.BadZipFile)):
            self.verify(self.archive[:-10])


if __name__=="__main__":
    unittest.main()
