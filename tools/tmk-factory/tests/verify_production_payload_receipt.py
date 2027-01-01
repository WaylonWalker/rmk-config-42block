#!/usr/bin/env python3
"""Synthetic factory path reproducibility diagnostic. No UF2/flash/export."""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

BODY = json.loads("{\"schema\":\"tmk.factory-project.v1\",\"base_source\":\"b7bfc341536534b39cb3c6bdeaca7bc186243cdc\",\"rmk_commit\":\"c803cdf737f6f0b3395a7a0021434176a7009082\",\"model\":{\"model_uuid\":\"bf892d96-f23b-4399-bd60-1ad137ee5899\",\"revision\":1,\"part_number\":\"SYNTHETIC-DIRECT\",\"name\":\"Synthetic six GPIO switches\"},\"controller\":{\"chip\":\"nrf52840\",\"bootloader\":\"adafruit-compatible-uf2\",\"wiring_confirmed\":true},\"identity\":{\"product_name\":\"factory-test\"},\"matrix\":{\"matrix_type\":\"direct_pin\",\"direct_pin_low_active\":true,\"direct_pins\":[[\"P1_06\",null,\"P1_11\"],[\"P1_13\",\"P1_15\",null],[null,\"P0_02\",\"P0_29\"]]},\"layout\":{\"positions\":[[0,0],[0,2],[1,0],[1,1],[2,1],[2,2]],\"unlock_keys\":[[0,0],[2,2]]},\"features\":{\"ble_profiles\":3,\"layer_capacity\":2},\"keymap\":[[\"A\",\"B\",\"C\",\"D\",\"E\",\"F\"]],\"hardware_geometry\":null}")
EXPECTED_PROJECT = "ba0acea4019b11faac48a1291fcdcd42fd202bba7e668567d4e19aac1a1486c7"

def sha(raw): return hashlib.sha256(raw).hexdigest()
def must(ok,message):
    if not ok: raise ValueError(message)

def command(*args):
    out=subprocess.check_output([sys.executable,"-B","tools/tmk-factory/tmk_factory_cli.py",*map(str,args)],text=True)
    return json.loads(out)

def elf(path):
    raw=path.read_bytes()
    must(len(raw)>=52 and raw[:7]==b"\x7fELF\x01\x01\x01","ELF32 little-endian required")
    et,machine,version,entry,phoff,shoff,flags,eh,phsize,phnum,shsize,shnum,shstr=struct.unpack_from("<HHIIIIIHHHHHH",raw,16)
    must(et==2 and machine==40 and version==1 and eh==52 and phsize==32
         and 0<phnum<=64 and phoff+phsize*phnum<=len(raw),"ARM header")
    must(shsize==40 and 0<shnum<=4096 and shstr<shnum and shoff+shsize*shnum<=len(raw),"Section header")
    loads=[]
    for i in range(phnum):
        typ,offset,va,pa,fs,ms,fl,align=struct.unpack_from("<8I",raw,phoff+i*phsize)
        if typ!=1:continue
        must(fs<=ms and offset+fs<=len(raw),"Invalid LOAD extent")
        if fs:must(4096<=pa and pa+fs<=655360,"LOAD outside app flash")
        loads.append({"virtual":va,"physical":pa,"file_bytes":fs,"memory_bytes":ms,"flags":fl,
                      "sha256":sha(raw[offset:offset+fs]) if fs else None})
    entries=[struct.unpack_from("<10I",raw,shoff+i*shsize) for i in range(shnum)]
    n=entries[shstr];must(n[4]+n[5]<=len(raw),"String table extent")
    names=raw[n[4]:n[4]+n[5]]
    sections={}
    for i,(name,typ,fl,addr,offset,size,link,info,align,entsize) in enumerate(entries):
        must(name<len(names),"Section name offset")
        end=names.find(b"\0",name);must(end>=0,"Section name termination")
        label=names[name:end].decode("utf-8")
        key=f"{i}:{label}"
        data=None
        if typ!=8:
            must(offset+size<=len(raw),"Section file extent")
            data=raw[offset:offset+size]
        sections[key]={"type":typ,"flags":fl,"address":addr,"size":size,
                       "sha256":sha(data) if data is not None else None}
    return raw,entry,loads,sections

def main():
    root=Path(sys.argv[1]);root.mkdir()
    recipe=root/"recovery.json";body=root/"body.json"
    body.write_text(json.dumps(BODY))
    sealed=command("seal",body,recipe)
    must(sealed["project_sha256"]==EXPECTED_PROJECT,"Not exact synthetic recipe")
    aroot=root/"managed"/"long-native-style-source";aroot.parent.mkdir()
    broot=root/"cli-source";cache=root/"private-cache"
    a=command("prepare",recipe,"--output",aroot,"--cache",cache)
    b=command("prepare",recipe,"--output",broot,"--cache",cache,"--offline")
    c=command("build",broot,"--cache",cache,"--offline")
    receipts=[a,b,c];images=[]
    host=subprocess.check_output(["rustc","+1.101.0","-vV"],text=True).splitlines()
    triple=next(line.split(": ",1)[1] for line in host if line.startswith("host: "))
    sysroot=subprocess.check_output(["rustc","+1.101.0","--print","sysroot"],text=True).strip()
    objcopy=Path(sysroot)/"lib/rustlib"/triple/"bin/llvm-objcopy"
    for i,r in enumerate(receipts):
        must(r["build_status"]=="compiled-local-unqualified" and not r["flash_authority"]
             and r["inputs"]["project_sha256"]==EXPECTED_PROJECT,"Build-only receipt")
        path=Path(r["elf_path"]);must(path.is_file() and not path.is_symlink(),"Missing ELF")
        raw,entry,loads,sections=elf(path)
        must(len(raw)==r["elf_bytes"] and sha(raw)==r["elf_sha256"],"ELF receipt hash")
        output=root/f"compare-{i}.bin"
        subprocess.check_call([str(objcopy),"-O","binary",str(path),str(output)])
        binary=output.read_bytes();output.unlink()
        must(8<=len(binary)<=655360-4096,"Raw image extent")
        sp,reset=struct.unpack_from("<II",binary)
        must(0x20000008<=sp<=0x20040000 and reset&1 and 4096<=(reset&~1)<4096+len(binary),"Raw image vector")
        receipt=r["loadable_payload"]
        must(receipt["schema"]=="tmk.factory-loadable-payload.v1"
             and receipt["sha256"]==sha(binary) and receipt["bytes"]==len(binary)
             and receipt["flash_start"]==4096 and receipt["flash_end_exclusive"]==4096+len(binary)
             and receipt["allowed_flash_end_exclusive"]==655360 and receipt["zero_gap_fill"]
             and receipt["independent_objcopy_equal"] and not receipt["flash_authority"]
             and receipt["verifier"]["tool"]=="llvm-objcopy"
             and receipt["verifier"]["tool_sha256"]==sha(objcopy.read_bytes())
             and receipt["verifier"]["rust_toolchain"]=="1.101.0"
             and r["payload_verification_ms"]>=0,"New independent payload receipt mismatch")
        segments=[{"start":l["physical"],"end_exclusive":l["physical"]+l["file_bytes"],"sha256":l["sha256"]}
                  for l in loads if l["file_bytes"]]
        must(receipt["file_backed_segments"]==sorted(segments,key=lambda x:x["start"]),
             "Receipt segment digests differ from independent parser")
        images.append((raw,entry,loads,sections,sha(binary),len(binary)))
    x,y,z=images
    changed=[k for k in (x[3].keys()|y[3].keys()) if x[3].get(k)!=y[3].get(k)]
    changed.sort()
    alloc_changed=[k for k in changed if ((x[3].get(k) or y[3][k])["flags"]&2)]
    full_equal=sha(x[0])==sha(y[0])
    load_equal=x[1]==y[1] and x[2]==y[2]
    raw_equal=x[4:]==y[4:]
    same_path_equal=sha(y[0])==sha(z[0])
    output={
        "schema":"tmk.factory-path-repro-diagnostic.v1","source_commit":subprocess.check_output(["git","rev-parse","HEAD^"],text=True).strip(),
        "project_sha256":EXPECTED_PROJECT,"same_exact_inputs":all(r["inputs"]==a["inputs"] for r in receipts),
        "same_toolchain":all(r["actual_tools"]==a["actual_tools"] for r in receipts),
        "same_actual_recipe_key":all(r["actual_cache_key"]==a["actual_cache_key"] for r in receipts),
        "different_path_full_elf_equal":full_equal,"different_path_pt_load_equal":load_equal,
        "different_path_alloc_sections_equal":not alloc_changed,"different_path_objcopy_payload_equal":raw_equal,
        "same_path_offline_full_elf_equal":same_path_equal,"changed_sections":changed,
        "changed_alloc_sections":alloc_changed,
        "path_markers":{"native_path_in_native_elf":str(aroot).encode() in x[0],
                        "cli_path_in_cli_elf":str(broot).encode() in y[0],
                        "native_path_in_cli_elf":str(aroot).encode() in y[0],
                        "cli_path_in_native_elf":str(broot).encode() in x[0]},
        "builds":[{"label":label,"elf_sha256":r["elf_sha256"],"elf_bytes":r["elf_bytes"],
                   "objcopy_payload_sha256":i[4],"objcopy_payload_bytes":i[5],"elapsed_ms":r["elapsed_ms"],
                   "root_rebuild_forced":r["root_rebuild_forced"],"offline_requested":r["offline_requested"],
                   "receipt_payload_sha256":r["loadable_payload"]["sha256"],"payload_verification_ms":r["payload_verification_ms"]}
                   for label,r,i in zip(("cold-native-style","offline-new-path","offline-same-path"),receipts,images)],
        "comparison_scope":"synthetic exact path comparison only; no transfer/production/physical authority",
        "flash_authority":False,"payload_receipts_verified":True,
        "temporary_payload_scratch_clean":not list(Path(os.environ["TMPDIR"]).glob("tmk-factory-payload-*"))}
    must(output["temporary_payload_scratch_clean"] and not list(root.glob("compare-*.bin")),"Temporary payload retained")
    proof=root/"path-repro-proof.json"
    proof.write_text(json.dumps(output,indent=2,sort_keys=True)+"\n")
    print(json.dumps(output,sort_keys=True))
    must(output["same_exact_inputs"] and output["same_toolchain"] and output["same_actual_recipe_key"],"Source identity changed")
    must(load_equal and not alloc_changed and raw_equal,"Loadable application differs; HOLD")
    must(same_path_equal,"Same-path full ELF differs; HOLD")
    must(a["root_rebuild_forced"] and b["root_rebuild_forced"] and not c["root_rebuild_forced"]
         and b["offline_requested"] and c["offline_requested"],"Cache reuse condition mismatch")

if __name__=="__main__":main()
