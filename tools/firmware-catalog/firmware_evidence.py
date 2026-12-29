"""Pure, read-only exact catalog and UF2 structure validation.

Shared by CI verification and the packaged native preflight; no subprocess,
network, staging, or device interface.
"""
import hashlib, json, re, struct
from pathlib import Path

ROOT=Path(__file__).resolve().parent
MODELS={"shortblock","portajohn","ironhorse","wyatt-macro15","tmk-sam","experimental"}
REPO="WaylonWalker/rmk-config-42block"
FAMILY=0xADA52840
START,END=0x1000,0xA0000

def need(ok,msg):
    if not ok: raise ValueError(msg)
def digest(data): return hashlib.sha256(data).hexdigest()
def valid_sha(s,n=64): return isinstance(s,str) and re.fullmatch(r"[a-f0-9]{"+str(n)+r"}",s) is not None
def read_manifest():
    m=json.loads((ROOT/"catalog-source.json").read_text())
    need(m["schema_version"]==1 and m["source_repository"]==REPO and valid_sha(m["source_sha"],40),"source pin")
    need(m["publication_status"]=="private-draft-not-published" and m["release_asset_base"] is None,"publication disabled")
    need(m["proposed_release_tag"]=="tmk-firmware-"+m["release_version"] and re.fullmatch(r"\d{4}\.\d{2}\.\d{2}\.\d+",m["release_version"]),"release version")
    es=m["entries"]; need(len(es)==6 and {e["id"] for e in es}==MODELS,"exact six distinct presets")
    need(len({e["artifact"]["id"] for e in es})==6 and len({e["artifact"]["job_id"] for e in es})==6 and len({e["uf2"]["asset"] for e in es})==6,"unique artifacts/jobs/assets")
    for e in es:
        u=e["uf2"]
        name=("42block" if e["id"]=="experimental" else e["id"])+"-rmk.uf2"
        need(u["asset"]==name and u["member"]=="dist/"+name and valid_sha(u["sha256"]) and valid_sha(e["artifact"]["zip_sha256"]),"exact asset paths and hashes")
        need(u["family_id"]=="0xADA52840" and u["payload_bytes_per_block"]==256 and isinstance(u["blocks"],int) and u["blocks"]>0 and u["size_bytes"]==u["blocks"]*512 and u["start_address"]==START and u["allowed_end_exclusive"]==END and u["end_exclusive"]==START+u["blocks"]*256<=END,"exact declared UF2 family/payload/partition")
        need(isinstance(e["artifact"]["zip_size_bytes"],int) and 0<e["artifact"]["zip_size_bytes"]<=2_000_000,"bounded exact ZIP size")
        need(e["download_url"] is None and e["test_status"]["compiled_ci"]=="pass" and e["test_status"]["structure_and_checksum"]=="pass" and e["test_status"]["physical_compatibility"]=="unverified" and e["test_status"]["qualified_for_production"] is False,"no compatibility claim")
    return m

def validate(data,entry):
    u=entry["uf2"]; n=u["blocks"]
    need(digest(data)==u["sha256"],"UF2 SHA mismatch")
    need(len(data)==u["size_bytes"]==n*512 and n>0,"UF2 length")
    need(u["start_address"]==START and u["allowed_end_exclusive"]==END and u["end_exclusive"]==START+n*256<=END,"application partition")
    for i in range(n):
        block=data[i*512:(i+1)*512]
        actual=struct.unpack_from("<8I",block)
        need(actual==(0x0A324655,0x9E5D5157,0x2000,START+i*256,256,i,n,FAMILY),f"UF2 header block {i}")
        need(not any(block[288:508]) and struct.unpack_from("<I",block,508)[0]==0x0AB16F30,f"UF2 padding/magic {i}")
    sp,reset=struct.unpack_from("<II",data,32)
    need(0x20000000<=sp<=0x20040000 and reset&1 and START<=(reset&~1)<u["end_exclusive"],"Cortex M vector table")
