#!/usr/bin/env python3
import dataclasses,struct,unittest
import passport_elf_lab as codec
import passport_read_sim as read

def session(**kw):
    return dataclasses.replace(read.Session("opaque-fixture-owner",0,4,256,read.FIXTURE_NAMESPACE),**kw)
def trans(meta=None,**kw):
    return read.SyntheticTransport(session(),codec.encode(meta or codec.synthetic_pair()[1]),**kw)

class OptionalRead(unittest.TestCase):
    def test_legacy_unknown_is_unavailable_and_only_one_safe_discovery(self):
        t=trans(legacy=True);r=read.read_passport(t)
        self.assertEqual((r["status"],r["reason"]),("unavailable","legacy_unknown_command"))
        self.assertEqual(t.calls,[("symbolic-info",read.FIXTURE_NAMESPACE)])
        self.assertIsNone(r["metadata"]);self.assertFalse(r["device_writes"])
    def test_no_namespace_no_query_and_no_arbitrary_transport(self):
        t=trans();t.session=session(namespace=None)
        self.assertEqual(read.read_passport(t)["reason"],"namespace_not_assigned")
        self.assertEqual(t.calls,[])
        self.assertEqual(read.read_passport(object())["reason"],"no_reviewed_runtime_adapter")
    def test_exact_version_and_payload_before_optional_discovery(self):
        for options,reason in [({"protocol_minor":3},"unsupported_base_protocol"),({"protocol_major":1},"unsupported_base_protocol"),({"max_payload":47},"payload_limit"),({"max_payload":True},"payload_limit")]:
            t=trans();t.session=session(**options);self.assertEqual(read.read_passport(t)["reason"],reason);self.assertEqual(t.calls,[])
    def test_known_and_unknown_public_metadata_roundtrip(self):
        for meta in codec.synthetic_pair():
            for payload in (48,72,256):
                t=trans(meta);t.session=session(max_payload=payload);r=read.read_passport(t)
                self.assertEqual(r["status"],"read-synthetic-only");self.assertEqual(r["metadata"],meta)
                self.assertFalse(r["device_identity_verified"]);self.assertFalse(r["flash_authority"])
                self.assertEqual(len(t.calls),r["chunk_count"]+2)
                self.assertTrue(all(0<n<=min(64,payload-8) for _,_,n in t.calls[1:-1]))
                self.assertLessEqual(r["chunk_count"],14)
    def test_unknown_extension_or_schema_never_reads_chunks(self):
        class Future(read.SyntheticTransport):
            def info(self,ns):return {**super().info(ns),"record_schema":2}
        t=Future(session(),codec.encode(codec.synthetic_pair()[1]));r=read.read_passport(t)
        self.assertEqual(r["reason"],"unsupported_extension_or_record_version")
        self.assertEqual(len(t.calls),1)
    def test_inert_invalid_info_never_reads_chunks(self):
        for extra in ({"record_bytes":225},{"max_chunk":1},{"max_chunk":65},{"record_sha256":"0"*64},{"private":"no"}):
            class BadInfo(read.SyntheticTransport):
                def info(self,ns):return {**super().info(ns),**extra}
            t=BadInfo(session(),codec.encode(codec.synthetic_pair()[1]));self.assertEqual(read.read_passport(t)["reason"],"malformed_info");self.assertEqual(len(t.calls),1)
    def test_bad_offsets_short_chunks_and_wrong_total_discard_all(self):
        for mode in ("offset","short","total"):
            class BadChunk(read.SyntheticTransport):
                def chunk(self,ns,offset,length):
                    p=super().chunk(ns,offset,length)
                    if offset:
                        if mode=="offset":p["offset"]=0
                        elif mode=="short":p["bytes"]=p["bytes"][:-1]
                        else:p["total_bytes"]=227
                    return p
            t=BadChunk(session(),codec.encode(codec.synthetic_pair()[1]))
            result=read.read_passport(t);self.assertEqual(result["reason"],"malformed_chunk");self.assertIsNone(result["metadata"])
    def test_session_change_between_pages_discards_record(self):
        class Moved(read.SyntheticTransport):
            def chunk(self,ns,offset,length):
                p=super().chunk(ns,offset,length);self.session=session(binding="other-owner");return p
        t=Moved(session(),codec.encode(codec.synthetic_pair()[1]))
        self.assertEqual(read.read_passport(t)["reason"],"session_changed")
    def test_digest_and_crc_independent_guards(self):
        class CorruptPage(read.SyntheticTransport):
            def chunk(self,ns,offset,length):
                p=super().chunk(ns,offset,length);p["bytes"]=bytes([p["bytes"][0]^1])+p["bytes"][1:];return p
        t=CorruptPage(session(),codec.encode(codec.synthetic_pair()[1]))
        self.assertEqual(read.read_passport(t)["reason"],"record_integrity_mismatch")
        raw=bytearray(codec.encode(codec.synthetic_pair()[1]));raw[80]^=1
        t=read.SyntheticTransport(session(),bytes(raw));self.assertEqual(read.read_passport(t)["reason"],"invalid_record_schema_or_crc")
    def test_final_info_change_and_interrupted_optional_read_hold(self):
        class Changed(read.SyntheticTransport):
            def info(self,ns):
                i=super().info(ns)
                if len(self.calls)>1:i["record_sha256"]="1"*64
                return i
        t=Changed(session(),codec.encode(codec.synthetic_pair()[1]))
        self.assertEqual(read.read_passport(t)["reason"],"record_changed")
        class Offline(read.SyntheticTransport):
            def chunk(self,ns,offset,length):raise TimeoutError()
        t=Offline(session(),codec.encode(codec.synthetic_pair()[1]))
        self.assertEqual(read.read_passport(t)["reason"],"read_interrupted")
if __name__=="__main__":unittest.main()
