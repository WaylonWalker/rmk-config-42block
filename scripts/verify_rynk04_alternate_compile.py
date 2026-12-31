#!/usr/bin/env python3
"""Build-only diagnostic: verify actual binary's configured physical scan map.

Only the one-default-layout, <=127 key, zero-encoder postcard/DEFLATE
encoding of current 0.4 pin is supported. No guessed fallback, no UF2
generation and no physical or firmware behavior qualification.
"""
import hashlib, json, math, re, struct, sys, tomllib, zlib
from pathlib import Path

NAME, CONFIG, BINARY = sys.argv[1:]
cfg=tomllib.loads(Path(CONFIG).read_text())
rawbin=Path(BINARY).read_bytes()
assert NAME in {"experimental","shortblock","portajohn","ironhorse","wyatt-macro15"}
product=cfg["keyboard"]["product_name"]
assert product == ("42block-RMK" if NAME=="experimental" else NAME)
assert cfg["keyboard"]["chip"]=="nrf52840"
assert product.encode() in rawbin
if NAME!="experimental":
    assert b"42block-RMK" not in rawbin
assert 8<=len(rawbin)<=0xA0000-0x1000
sp,reset=struct.unpack_from("<II",rawbin)
assert 0x20000000<=sp<=0x20040000 and reset&1 and 0x1000<=(reset&~1)<0x1000+len(rawbin)
assert cfg["storage"]["start_addr"]==0xA0000 and cfg["storage"]["num_sectors"]==32
assert cfg["storage"]["enabled"] and not cfg["storage"]["clear_storage"]
assert cfg["host"]["rynk_enabled"] and cfg["host"]["write_requires_unlock"]
assert not cfg["host"]["vial_enabled"] and not cfg["host"].get("insecure",False)
assert cfg["ble"]["max_connections"]==cfg["rmk"]["num_ble_profiles"]==10
expected=[tuple(map(int,m)) for m in re.findall(r"\((\d+),(\d+)(?:,|\))",cfg["layout"]["map"])]
assert len(expected)==len(set(expected))==(15 if NAME=="wyatt-macro15" else 42)
assert all(0<=r<cfg["layout"]["rows"] and 0<=c<cfg["layout"]["cols"] for r,c in expected)
header=bytes([0,1,7])+b"default"+bytes([len(expected)])
def verify_layout(data):
    assert data.startswith(header)
    pos=len(header); found=[]
    for expected_rc in expected:
        r,c,x,y,w,h,angle,rect2,pivot=struct.unpack_from("<BBfffffBB",data,pos)
        pos+=struct.calcsize("<BBfffffBB")
        assert (r,c)==expected_rc
        assert all(math.isfinite(v) for v in (x,y,w,h,angle))
        assert w>0 and h>0 and rect2==0
        assert pivot in (0,1)
        if pivot:
            deg,px,py=struct.unpack_from("<fff",data,pos);pos+=12
            assert all(math.isfinite(v) for v in (deg,px,py))
        found.append((r,c))
    assert data[pos:]==b"\0", "Expected zero encoders"
    return found
hits=[]
for offset in range(len(rawbin)):
    if rawbin[offset]&6==6:continue
    try:
        d=zlib.decompressobj(-15)
        if d.decompress(rawbin[offset:offset+512],len(header))!=header:continue
        d=zlib.decompressobj(-15)
        data=d.decompress(rawbin[offset:offset+8192],8192)
        assert d.eof and len(data)<8192
        hits.append((offset,verify_layout(data)))
    except zlib.error:continue
assert len(hits)==1, f"Expected exactly one decoded layout, found {len(hits)}"
print(json.dumps({"variant":NAME,"product":product,"physical_positions":len(expected),
    "geometry_verification":"exact ordered matrix coordinates; physical dimensions not qualified",
    "layout_offset":hex(hits[0][0]),"layers":len(cfg["keymap"]["layer"]),
    "ble_profiles":10,"application_bytes":len(rawbin),"application_end_exclusive":hex(0x1000+len(rawbin)),
    "storage_start":"0xa0000","storage_end_exclusive":"0xc0000",
    "binary_sha256":hashlib.sha256(rawbin).hexdigest(),
    "physical_qualification":"HOLD","publication":"none"},sort_keys=True))
