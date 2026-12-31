#!/usr/bin/env python3
"""Verify generated SAM UF2 containment, not a hardware flash qualification."""
import hashlib
import json
import struct
import sys
from pathlib import Path

def verify(raw, binary):
    assert raw and len(raw) % 512 == 0
    n = len(raw) // 512
    assert n == (len(binary) + 255) // 256
    assert 0 < len(binary) <= 0xA0000 - 0x1000
    for i in range(n):
        block = raw[i*512:(i+1)*512]
        header = struct.unpack_from("<8I", block)
        expected = (0x0A324655,0x9E5D5157,0x2000,0x1000+256*i,256,i,n,0xADA52840)
        assert header == expected
        assert header[3] + 256 <= 0xA0000 < 0xAD000
        assert block[32:288] == binary[i*256:(i+1)*256].ljust(256, b"\0")
        assert block[288:508] == bytes(220)
        assert struct.unpack_from("<I", block, 508)[0] == 0x0AB16F30
    sp,reset=struct.unpack_from("<II",binary)
    assert 0x20000000 <= sp <= 0x20040000 and reset & 1
    assert 0x1000 <= (reset & ~1) < 0x1000 + len(binary)
    return {"sha256":hashlib.sha256(raw).hexdigest(),"bytes":len(raw),
       "application_bytes":len(binary),"first_address":hex(0x1000),
       "end_exclusive":hex(0x1000+n*256),"storage_start":"0xa0000",
       "storage_end_exclusive":"0xc0000","hardware_qualification":"HOLD"}

if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]).read_bytes(),
                            Path(sys.argv[2]).read_bytes()), sort_keys=True))
