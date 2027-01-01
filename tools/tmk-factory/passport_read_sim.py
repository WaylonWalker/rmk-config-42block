#!/usr/bin/env python3
"""Symbolic source-only public passport reader contract and legacy simulation.

No actual numeric Rynk opcode, transport, production feature flag, private
data query, unlock or write is implemented. Namespace assignments must be
reviewed separately; this fixture will never send a wire command.
"""
import dataclasses, hashlib, math, re
import passport_elf_lab as codec

SIZE=codec.SIZE
MIN_RESPONSE_PAYLOAD=48
OVERHEAD=8
MAX_CHUNK=64
MIN_CHUNK=16
SUPPORTED_BASE={(0,4)}
FIXTURE_NAMESPACE="synthetic-immutable-hardware-passport-v1"

class UnknownCommand(Exception):pass
class SessionChanged(Exception):pass
class Malformed(Exception):pass

@dataclasses.dataclass(frozen=True)
class Session:
    # Opaque local owner-issued binding, never a raw USB/BLE ID or passport ID.
    binding:str
    protocol_major:int
    protocol_minor:int
    max_payload:int
    # Test-only reviewed adapter table; no numeric command currently assigned.
    namespace:str|None

class SyntheticTransport:
    """Pure test harness. Records only symbolic read calls; no hardware."""
    def __init__(self,session,record=None,legacy=False):
        self.session=session;self.record=record;self.legacy=legacy;self.calls=[]
    def current(self):return self.session
    def info(self,namespace):
        if namespace!=FIXTURE_NAMESPACE:raise UnknownCommand()
        self.calls.append(("symbolic-info",namespace))
        if self.legacy:raise UnknownCommand()
        rec=self.record
        if type(rec) is not bytes or len(rec)!=SIZE:raise Malformed()
        return {"extension_major":1,"extension_minor":0,"record_schema":1,"record_bytes":SIZE,
                "record_sha256":hashlib.sha256(rec).hexdigest(),"max_chunk":min(MAX_CHUNK,self.session.max_payload-OVERHEAD)}
    def chunk(self,namespace,offset,length):
        self.calls.append(("symbolic-chunk",offset,length))
        if namespace!=FIXTURE_NAMESPACE:raise UnknownCommand()
        if type(offset) is not int or type(length) is not int or not 0<length<=min(MAX_CHUNK,self.session.max_payload-OVERHEAD) or not 0<=offset<offset+length<=SIZE:raise Malformed()
        return {"offset":offset,"total_bytes":SIZE,"bytes":self.record[offset:offset+length]}

def unavailable(reason):
    return {"schema":"tmk.public-passport-read-simulation.v1","status":"unavailable","reason":reason,"metadata":None,
            "device_identity_verified":False,"flash_authority":False,"device_writes":False}
def held(reason):
    return {**unavailable(reason),"status":"hold"}
def integer(v,lo,hi):return type(v) is int and lo<=v<=hi
def read_passport(transport):
    # Never expose a general transport interface or choose an opcode from a
    # product name. A future actual adapter must be a separately reviewed
    # namespace registration; this lab accepts only the synthetic type.
    if not isinstance(transport,SyntheticTransport):return unavailable("no_reviewed_runtime_adapter")
    initial=transport.current()
    if not isinstance(initial,Session) or not isinstance(initial.binding,str) or not initial.binding:return held("invalid_local_session")
    if not(integer(initial.protocol_major,0,255) and integer(initial.protocol_minor,0,255)) or (initial.protocol_major,initial.protocol_minor) not in SUPPORTED_BASE:
        return unavailable("unsupported_base_protocol")
    if initial.namespace!=FIXTURE_NAMESPACE:return unavailable("namespace_not_assigned")
    if not integer(initial.max_payload,MIN_RESPONSE_PAYLOAD,65535):return unavailable("payload_limit")
    def same():
        if transport.current()!=initial:raise SessionChanged()
    def info():
        same()
        value=transport.info(initial.namespace)
        same()
        return value
    try:
        i=info()
    except UnknownCommand:
        # Ordinary legacy firmware: optional feature unavailable, no retry,
        # no unlock/upgrade/second device claim or raw fallback.
        return unavailable("legacy_unknown_command")
    except SessionChanged:return held("session_changed")
    except (Malformed,TimeoutError):return held("discovery_failed")
    required={"extension_major","extension_minor","record_schema","record_bytes","record_sha256","max_chunk"}
    if not isinstance(i,dict) or set(i)!=required:return held("malformed_info")
    if not(integer(i["extension_major"],0,255) and integer(i["extension_minor"],0,255) and integer(i["record_schema"],0,65535)):
        return held("malformed_info")
    if (i["extension_major"],i["extension_minor"],i["record_schema"])!=(1,0,1):return unavailable("unsupported_extension_or_record_version")
    if not integer(i["record_bytes"],SIZE,SIZE) or not isinstance(i["record_sha256"],str) or not re.fullmatch(r"[0-9a-f]{64}",i["record_sha256"]) or int(i["record_sha256"],16)==0 or not integer(i["max_chunk"],MIN_CHUNK,MAX_CHUNK):
        return held("malformed_info")
    stride=min(i["max_chunk"],initial.max_payload-OVERHEAD,MAX_CHUNK)
    # At most 14 sequential requests with the minimum accepted stride of 16;
    # fixed total size and exact bounds, never arbitrary device addresses.
    maximum=math.ceil(SIZE/stride);buf=bytearray()
    try:
        for _ in range(maximum):
            same();offset=len(buf);count=min(stride,SIZE-offset)
            page=transport.chunk(initial.namespace,offset,count);same()
            if not isinstance(page,dict) or set(page)!={"offset","total_bytes","bytes"} or not integer(page["offset"],offset,offset) or not integer(page["total_bytes"],SIZE,SIZE) or type(page["bytes"]) is not bytes or len(page["bytes"])!=count:
                return held("malformed_chunk")
            buf.extend(page["bytes"])
        # A final info read ensures the same immutable digest/version and same
        # local connection. Still not proof of physical controller or catalog.
        if info()!=i:return held("record_changed")
    except SessionChanged:return held("session_changed")
    except (UnknownCommand,Malformed,TimeoutError):return held("read_interrupted")
    raw=bytes(buf)
    if len(raw)!=SIZE or hashlib.sha256(raw).hexdigest()!=i["record_sha256"]:return held("record_integrity_mismatch")
    try:metadata=codec.decode(raw)
    except (ValueError,TypeError):return held("invalid_record_schema_or_crc")
    return {"schema":"tmk.public-passport-read-simulation.v1","status":"read-synthetic-only","metadata":metadata,
            "record_sha256":i["record_sha256"],"record_bytes":SIZE,"chunk_count":maximum,"device_identity_verified":False,
            "flash_authority":False,"device_writes":False,"catalog_authority":"lookup pair only; exact trusted site manifest required"}
