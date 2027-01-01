#!/usr/bin/env python3
"""Isolated synthetic immutable public hardware passport ELF lab.

Not a production firmware generator. No device, UF2, flash, NVM, credentials,
generic user recipe inputs, or query authority. The original 360-byte mutable
identity journal format is deliberately not reused.
"""
import argparse, binascii, hashlib, json, os, pathlib, re, struct, subprocess, tempfile, time, unicodedata, uuid
import tmk_factory as factory
import tmk_factory_build as compiler

SIZE=224
MAGIC=b"TMKH"
VERSION=1
SECTION=b".tmk_hw_passport"
FLASH_START=0x1000
FLASH_END=0xA0000
KINDS={"usb-c":1,"micro-usb":2,"mini-usb":3,"usb-a":4}
PUB_FIELDS={"model_uuid","revision","part_number","model_name","catalog_manifest_sha256","geometry_sha256","bom_manifest_sha256","usb_anchor"}
ANCHOR_FIELDS={"kind","frame","x_um","y_um","z_um","yaw_mdeg"}
FRAME="board-local-mechanical-mm-v1"
LINK_SCRIPT="""SECTIONS
{
  .tmk_hw_passport : ALIGN(4)
  {
    KEEP(*(.tmk_hw_passport))
  } > FLASH
}
INSERT AFTER .rodata;
"""
RUST_APPEND="""
// Experimental immutable metadata only; never read or write RMK storage.
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".tmk_hw_passport")]
pub static TMK_HW_PASSPORT: HardwarePassportBytes = HardwarePassportBytes(*include_bytes!("../passport.bin"));
#[repr(C, align(4))]
pub struct HardwarePassportBytes([u8; 224]);
"""
BUILD_INSERT="""
    println!("cargo:rerun-if-changed=passport.bin");
    println!("cargo:rerun-if-changed=passport.x");
    File::create(out.join("passport.x"))
        .unwrap()
        .write_all(include_bytes!("passport.x"))
        .unwrap();
    println!("cargo:rustc-link-arg=-Tpassport.x");
"""
def need(ok,msg):
    if not ok: raise ValueError(msg)
def hash_bytes(raw):return hashlib.sha256(raw).hexdigest()
def crc(raw):return binascii.crc32(raw)&0xffffffff

def digest_bytes(v):
    if v is None:return bytes(32)
    need(isinstance(v,str) and re.fullmatch(r"[0-9a-f]{64}",v) and int(v,16)!=0,"Digest must be explicit nonzero lowercase SHA-256")
    return bytes.fromhex(v)
def name_bytes(v,limit):
    need(isinstance(v,str) and v and v.strip()==v and not any(unicodedata.category(c).startswith("C") for c in v),"Invalid public model name")
    out=v.encode("utf-8");need(len(out)<=limit,"Public model name exceeds its UTF-8 field");return out
def integer(v,lo,hi):return type(v) is int and lo<=v<=hi

def encode(meta):
    need(isinstance(meta,dict) and set(meta)==PUB_FIELDS,"Exact public fields only; no unit/controller identity or private settings")
    need(isinstance(meta["model_uuid"],str),"Invalid model UUID")
    m=uuid.UUID(meta["model_uuid"]);need(str(m)==meta["model_uuid"] and m.int!=0,"Invalid model UUID")
    rev=meta["revision"];need(integer(rev,1,0xffffffff),"Invalid hardware revision")
    part=meta["part_number"];need(isinstance(part,str) and re.fullmatch(r"[A-Za-z0-9_.-]{1,24}",part),"Invalid public part number")
    part=part.encode("ascii");name=name_bytes(meta["model_name"],32)
    catalog,geometry,bom=map(digest_bytes,[meta["catalog_manifest_sha256"],meta["geometry_sha256"],meta["bom_manifest_sha256"]])
    need(bool(any(catalog))==bool(any(geometry)),"A published geometry reference requires the exact manifest and geometry hash together")
    out=bytearray(SIZE);out[:4]=MAGIC;struct.pack_into("<HH",out,4,VERSION,SIZE)
    flags=(1 if any(catalog) else 0)|(2 if any(geometry) else 0)|(4 if any(bom) else 0)
    out[12:28]=m.bytes;struct.pack_into("<I",out,28,rev)
    out[32:34]=bytes((len(part),len(name)));out[36:36+len(part)]=part;out[60:60+len(name)]=name
    out[92:124]=catalog;out[124:156]=geometry;out[156:188]=bom
    a=meta["usb_anchor"]
    if a is not None:
        need(isinstance(a,dict) and set(a)==ANCHOR_FIELDS and a["frame"]==FRAME and a["kind"] in KINDS,"Invalid explicit mechanical USB reference")
        need(any(catalog) and any(geometry),"A public animation anchor must have an exact geometry/manifest lookup pair")
        x,y,z,yaw=(a[k] for k in ("x_um","y_um","z_um","yaw_mdeg"))
        need(integer(x,-1000000,1000000) and integer(y,-1000000,1000000) and (z is None or integer(z,-1000000,1000000)) and integer(yaw,0,359999),"Invalid anchor bounds")
        flags|=8
        if z is not None:flags|=16
        out[9:11]=bytes((1,KINDS[a["kind"]]))
        struct.pack_into("<iiiI",out,188,x,y,0 if z is None else z,yaw)
    out[8]=flags
    struct.pack_into("<I",out,220,crc(out[:220]))
    return bytes(out)

def decode(raw):
    need(type(raw) is bytes and len(raw)==SIZE and raw[:4]==MAGIC,"Invalid hardware passport frame")
    need(struct.unpack_from("<HH",raw,4)==(VERSION,SIZE),"Unknown passport version/length")
    need(struct.unpack_from("<I",raw,220)[0]==crc(raw[:220]),"Passport CRC mismatch")
    flags=raw[8];need(flags&~31==0 and raw[11]==0 and raw[34:36]==bytes(2) and raw[204:220]==bytes(16),"Reserved passport bits are nonzero")
    def d(flag,offset):
        section=raw[offset:offset+32]
        need(bool(flags&flag)==bool(any(section)),"Optional digest presence mismatch")
        return section.hex() if flags&flag else None
    n,m=raw[32:34];need(1<=n<=24 and 1<=m<=32,"Invalid passport name lengths")
    need(raw[36+n:60]==bytes(24-n) and raw[60+m:92]==bytes(32-m),"Invalid string padding")
    anchor=None
    if flags&8:
        kinds={v:k for k,v in KINDS.items()};need(raw[9]==1 and raw[10] in kinds,"Unknown anchor frame/kind")
        x,y,z,yaw=struct.unpack_from("<iiiI",raw,188);need(flags&16 or z==0,"Absent z must be zero padding")
        anchor={"kind":kinds[raw[10]],"frame":FRAME,"x_um":x,"y_um":y,"z_um":z if flags&16 else None,"yaw_mdeg":yaw}
    else:need(not flags&16 and raw[9:11]==bytes(2) and raw[188:204]==bytes(16),"Absent anchor must have no coordinate data")
    result={"model_uuid":str(uuid.UUID(bytes=raw[12:28])),"revision":struct.unpack_from("<I",raw,28)[0],
            "part_number":raw[36:36+n].decode("ascii"),"model_name":raw[60:60+m].decode("utf-8"),
            "catalog_manifest_sha256":d(1,92),"geometry_sha256":d(2,124),"bom_manifest_sha256":d(4,156),"usb_anchor":anchor}
    need(encode(result)==raw,"Passport values are not canonical")
    return result

def section_receipt(raw,expected):
    need(len(raw)>=52 and raw[:6]==b"\x7fELF\x01\x01" and struct.unpack_from("<HH",raw,16)==(2,40),"Expected executable little-endian ARM ELF32")
    phoff,shoff=struct.unpack_from("<II",raw,28)
    ehsize,phsize,phnum,shsize,shnum,shstr=struct.unpack_from("<6H",raw,40)
    need(ehsize==52 and phsize==32 and shsize==40 and 0<phnum<=256 and 0<shnum<=4096 and shstr<shnum,"Unsupported ELF table format")
    need(phoff>=52 and shoff>=52 and phoff+phsize*phnum<=len(raw) and shoff+shsize*shnum<=len(raw),"ELF headers exceed file")
    sections=[struct.unpack_from("<10I",raw,shoff+i*shsize) for i in range(shnum)]
    strings=sections[shstr];start,length=strings[4:6]
    need(strings[1]==3 and start+length<=len(raw) and length>0,"Invalid ELF section names")
    names=raw[start:start+length]
    def section_name(s):
        pos=s[0];need(pos<len(names),"Invalid section name index")
        end=names.find(b"\0",pos);need(end>=pos,"Unterminated section name")
        return names[pos:end]
    matches=[s for s in sections if section_name(s)==SECTION]
    need(len(matches)==1,"Hardware passport must occur as one linked section")
    s=matches[0];_,typ,flags,addr,off,size,_,_,align,_=s
    need(typ==1 and flags&2 and not flags&1 and align>=4 and addr%4==0 and size==SIZE and off+size<=len(raw),"Passport section must be read-only allocated PROGBITS")
    need(FLASH_START<=addr<addr+size<=FLASH_END,"Passport lies outside app flash")
    data=raw[off:off+size];need(data==expected,"Retained section differs from exact source record")
    meta=decode(data)
    loads=[]
    for i in range(phnum):
        t,p_off,v,p,filesz,memsz,flg,_=struct.unpack_from("<8I",raw,phoff+i*phsize)
        if t==1 and p_off<=off and off+size<=p_off+filesz:
            need(filesz<=memsz and p_off+filesz<=len(raw) and flg&4 and not flg&2,"Passport segment must be readable and non-writable")
            need(v+off-p_off==addr and p+off-p_off==addr,"Passport section VMA/LMA mismatch")
            need(FLASH_START<=p and p+filesz<=FLASH_END,"Passport segment reaches outside app flash")
            loads.append({"paddr":p,"vaddr":v,"filesz":filesz,"flags":flg})
    need(len(loads)==1,"Passport must be retained in exactly one load segment")
    return {"schema":"tmk.immutable-hardware-passport-elf.v1","record_bytes":SIZE,"record_sha256":hash_bytes(data),"elf_sha256":hash_bytes(raw),
            "section_address":addr,"section_end":addr+size,"section_flags":flags,"load":loads[0],
            "metadata":meta,"crc32_note":"corruption detection only; not authentication","flash_authority":False,"runtime_read_verified":False}

def synthetic_pair():
    common={"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"TMK-LAB-NOT-HARDWARE","model_name":"Synthetic passport laboratory",
            "catalog_manifest_sha256":None,"geometry_sha256":None,"bom_manifest_sha256":None,"usb_anchor":None}
    known=dict(common,catalog_manifest_sha256=hash_bytes(b"synthetic immutable catalog"),geometry_sha256=hash_bytes(b"synthetic geometry, no physical claim"),
         bom_manifest_sha256=hash_bytes(b"synthetic BOM"),
         usb_anchor={"kind":"usb-c","frame":FRAME,"x_um":12000,"y_um":-1000,"z_um":None,"yaw_mdeg":90000})
    return common,known

def synthetic_body():
    return {"schema":factory.SCHEMA,"base_source":factory.SOURCE,"rmk_commit":factory.RMK,
        "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"TMK-LAB-NOT-HARDWARE","name":"Synthetic passport laboratory"},
        "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},
        "identity":{"product_name":"passport-lab"},"matrix":{"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},
        "layout":{"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},
        "features":{"ble_profiles":3},"keymap":[["A","B","C"]],"hardware_geometry":None}

def run_synthetic(out):
    out=pathlib.Path(out).resolve();need(not out.exists(),"Choose an absent output directory");out.mkdir(mode=0o700)
    template=pathlib.Path(__file__).resolve().parent/"template";base=out/"audited-base";source=out/"experimental-source"
    base_receipt=factory.stage(synthetic_body(),template,base)
    # Copy just the audited seven blobs and generated synthetic TOML, never
    # re-use the canonical source receipt or publish a modified source as exact.
    source.mkdir(mode=0o700)
    for name in base_receipt["files"]:
        dst=source/name;dst.parent.mkdir(parents=True,exist_ok=True);dst.write_bytes((base/name).read_bytes())
    m=source/"src/main.rs";b=source/"build.rs"
    m.write_text(m.read_text()+RUST_APPEND)
    build=b.read_text();marker='    println!("cargo:rustc-link-arg=-Tdefmt.x");'
    need(build.count(marker)==1,"Pinned build script differs");b.write_text(build.replace(marker,marker+BUILD_INSERT))
    (source/"passport.x").write_text(LINK_SCRIPT)
    cache=out/"isolated-cache";cache.mkdir(mode=0o700)
    target=cache/"target";env=compiler.private_environment(cache,"1.101.0",source)
    tools=compiler.actual_tools("1.101.0","x86_64-unknown-linux-gnu","0.1.12")
    receipts=[]
    with tempfile.TemporaryDirectory(prefix="tmk-passport-neutral-") as cwd:
        args=compiler.neutral_cargo_args(pathlib.Path(cwd),source)
        for idx,meta in enumerate(synthetic_pair()):
            rec=encode(meta);(source/"passport.bin").write_bytes(rec)
            command=["cargo","+1.101.0","build","--locked","--release","--target","thumbv7em-none-eabihf","--target-dir",str(target),*args]
            if idx: command.append("--offline")
            t=time.monotonic();subprocess.run(command,env=env,cwd=cwd,check=True);elapsed=time.monotonic()-t
            executable=target/"thumbv7em-none-eabihf/release/rmk-config-42block"
            raw=executable.read_bytes();r=section_receipt(raw,rec);r["elapsed_seconds"]=round(elapsed,3)
            extracted=out/f"synthetic-{idx}.section"
            subprocess.run(["arm-none-eabi-objcopy","--dump-section",f".tmk_hw_passport={extracted}",str(executable),str(out/f"synthetic-{idx}.copy.elf")],env=env,cwd=cwd,check=True)
            need(executable.read_bytes()==raw,"Independent extractor altered the compiler artifact")
            need(extracted.read_bytes()==rec,"Independent objcopy extraction mismatch")
            r["independent_objcopy_sha256"]=hash_bytes(extracted.read_bytes())
            r["memory_map"]=compiler.elf_memory_receipt(raw)
            r["offline"]=bool(idx);r["experimental_source_inputs"]={n:hash_bytes((source/n).read_bytes()) for n in [*base_receipt["files"],"passport.bin","passport.x"]}
            receipts.append(r)
    need(receipts[0]["record_sha256"]!=receipts[1]["record_sha256"] and receipts[0]["elf_sha256"]!=receipts[1]["elf_sha256"],"A changed passport did not produce changed exact bytes")
    result={"schema":"tmk.immutable-hardware-passport-lab.v1","source_commit":factory.SOURCE,"rmk_commit":factory.RMK,
            "base_dependency_lock":base_receipt["dependency_lock"],"toolchain":tools,"synthetic_only":True,
            "storage_writes":False,"device_access":False,"flash_authority":False,"uf2_created":False,"receipts":receipts}
    (out/"receipt.json").write_text(json.dumps(result,indent=2,sort_keys=True)+"\n")
    print(json.dumps(result,sort_keys=True))

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("--synthetic-output",required=True,type=pathlib.Path);a=p.parse_args()
    run_synthetic(a.synthetic_output)
