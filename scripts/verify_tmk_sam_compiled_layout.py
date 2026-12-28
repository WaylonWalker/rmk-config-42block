#!/usr/bin/env python3
"""Check actual Rynk GetLayout DEFLATE/postcard bytes in the built SAM firmware.

Pinned RMK rmk-config/src/layout.rs (357ec559) generates LayoutInfo with
postcard, then raw DEFLATE. Firmware serves these exact bytes unmodified.
Only the one-variant, 21-key, zero-encoder SAM schema is supported here;
a changed schema or unexpected layout fails closed rather than guessing.
"""
import json
import math
import struct
import sys
import zlib
from pathlib import Path

root = Path(__file__).resolve().parents[1]
expected = json.loads((root / "source/tmk-sam-port-audit.json").read_text())["geometry"]["positions"]
binary = Path(sys.argv[1]).read_bytes()
header = bytes([0, 1, 7]) + b"default" + bytes([21])

def close(a, b):
    assert math.isfinite(a) and abs(a-b) < 0.00001, (a,b)

def verify(raw):
    assert raw.startswith(header)
    i = len(header)
    result = []
    for k in expected:
        row, col, x, y, w, h, rotation, rect2, pivot = struct.unpack_from("<BBfffffBB", raw, i)
        i += struct.calcsize("<BBfffffBB")
        assert (row,col) == (k["row"],k["col"])
        close(x,k["cx"])
        close(y,k["cy"])
        close(w,1)
        close(h,1)
        close(rotation,k["rotation_deg"])
        assert rect2 == 0
        if rotation == 0:
            assert pivot == 0
        else:
            assert pivot == 1
            deg, px, py = struct.unpack_from("<fff", raw, i)
            i += 12
            close(deg,rotation)
            close(px,x)
            close(py,y)
        result.append((row,col,x,y,rotation))
    assert raw[i:] == b"\x00", "Expected exactly zero encoders"
    return result

# Raw DEFLATE streams have no magic bytes. Probe every offset, requesting
# only the small unique schema prefix before attempting a bounded decode.
# This reads the linked binary, not a reimplementation of the TOML parser.
hits = []
for offset in range(len(binary)):
    # DEFLATE block type 3 is reserved.
    if binary[offset] & 6 == 6:
        continue
    try:
        probe = zlib.decompressobj(-15)
        prefix = probe.decompress(binary[offset:offset+512], len(header))
        if prefix != header:
            continue
        full = zlib.decompressobj(-15)
        raw = full.decompress(binary[offset:offset+4096], 4096)
        assert full.eof and len(raw) < 4096, "Incomplete or oversized layout stream"
        hits.append((offset,verify(raw)))
    except zlib.error:
        continue
assert len(hits) == 1, f"Expected exactly one compiled SAM Rynk layout, found {len(hits)}"
offset, keys = hits[0]
print(f"PASS: decoded exact compiled Rynk layout at binary offset {offset:#x}")
for row,col,x,y,r in keys:
    print(f"  ({row},{col}) x={x:.6f}u y={y:.6f}u r={r:.1f}deg")
