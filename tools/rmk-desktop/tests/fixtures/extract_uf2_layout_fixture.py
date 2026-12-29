#!/usr/bin/env python3
"""Test-only actual linked default layout fixture from exact reviewed UF2s.

Only the physical layout is decoded from firmware. Later USB identity and
keymap-shape envelopes are synthetic for read-only verifier tests. No flash.
"""
import hashlib
import json
import math
import struct
import sys
import zlib
from pathlib import Path

source, output = map(Path, sys.argv[1:])
output.mkdir()
header = bytes([0, 1, 7]) + b"default"
for file in sorted(source.glob("*.uf2")):
    uf2 = file.read_bytes()
    assert len(uf2) % 512 == 0
    binary = b"".join(uf2[i + 32:i + 288] for i in range(0, len(uf2), 512))
    hits = []
    for offset in range(len(binary)):
        if binary[offset] & 6 == 6:
            continue
        try:
            probe = zlib.decompressobj(-15)
            prefix = probe.decompress(binary[offset:offset + 512], len(header) + 1)
            if not prefix.startswith(header) or len(prefix) != len(header) + 1:
                continue
            count = prefix[-1]
            if not 1 <= count < 128:
                continue
            full = zlib.decompressobj(-15)
            raw = full.decompress(binary[offset:offset + 4096], 8192)
            if not full.eof:
                continue
            j = len(header) + 1
            keys = []
            rc = set()
            for _ in range(count):
                row, col, x, y, w, h, r = struct.unpack_from("<BBfffff", raw, j)
                j += 22
                assert (row, col) not in rc and row < 32 and col < 32
                rc.add((row, col))
                assert all(math.isfinite(v) for v in (x, y, w, h, r)) and w > 0 and h > 0
                key = {"row": row, "col": col, "rect": {"x": x, "y": y, "w": w, "h": h}, "r": r, "rect2": None, "pivot": None}
                tag = raw[j]
                j += 1
                if tag == 1:
                    a, b, c, d = struct.unpack_from("<ffff", raw, j)
                    j += 16
                    assert all(math.isfinite(v) for v in (a, b, c, d)) and c > 0 and d > 0
                    key["rect2"] = {"x": a, "y": b, "w": c, "h": d}
                else:
                    assert tag == 0
                tag = raw[j]
                j += 1
                if tag == 1:
                    deg, px, py = struct.unpack_from("<fff", raw, j)
                    j += 12
                    assert all(math.isfinite(v) for v in (deg, px, py))
                    key["pivot"] = {"deg": deg, "px": px, "py": py}
                else:
                    assert tag == 0
                keys.append(key)
            assert raw[j:] == b"\x00"
            hits.append((raw, keys))
        except (zlib.error, ValueError, struct.error, AssertionError, IndexError):
            continue
    assert len(hits) == 1, (file.name, len(hits))
    raw, keys = hits[0]
    result = {"layout_postcard_sha256": hashlib.sha256(raw).hexdigest(), "layout": {"default_variant": 0, "variants": [{"name": "default", "keys": keys, "encoders": []}]}}
    (output / (file.name + ".json")).write_text(json.dumps(result))
    print(file.name, len(keys), result["layout_postcard_sha256"])
assert len(list(output.glob("*.json"))) == 6
