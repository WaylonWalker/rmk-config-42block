#!/usr/bin/env python3
"""Exact build-only nRF52840 alternate artifact verification; never transfers."""
import hashlib
import json
import re
import struct
import subprocess
import sys
import tomllib
from pathlib import Path

from uf2 import encode

START, END, FAMILY, CHUNK = 0x1000, 0xA0000, 0xADA52840, 256
PIN = "c803cdf737f6f0b3395a7a0021434176a7009082"
VARIANTS = {"wyatt-macro15": 15, "ironhorse": 42}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def verify_elf(elf, raw):
    require(len(elf) >= 52 and elf[:7] == b"\x7fELF\x01\x01\x01",
            "Expected ELF32 little endian")
    (etype, machine, version, entry, phoff, _, _, ehsize, phsize,
     phnum, _, _, _) = struct.unpack_from("<HHIIIIIHHHHHH", elf, 16)
    require(etype == 2 and machine == 40 and version == 1 and ehsize == 52
            and phsize == 32 and 0 < phnum <= 64
            and phoff + phsize * phnum <= len(elf), "Unexpected ARM ELF header")
    require(8 <= len(raw) <= END - START, "Application extent")
    sp, reset = struct.unpack_from("<II", raw)
    require(0x20000008 <= sp <= 0x20040000 and sp % 8 == 0 and reset & 1
            and START <= (reset & ~1) < START + len(raw)
            and (entry & ~1) == (reset & ~1), "ARM vector/entry check")
    spans = []
    for i in range(phnum):
        typ, offset, va, pa, fs, ms, flags, align = struct.unpack_from(
            "<8I", elf, phoff+i*phsize)
        if typ != 1:
            continue
        require(fs <= ms and offset+fs <= len(elf), "Invalid LOAD file extent")
        if ms:
            require((START <= va and va+ms <= END)
                    or (0x20000008 <= va and va+ms <= 0x20040000),
                    "LOAD virtual extent outside application/RAM")
        if fs:
            require(START <= pa and pa+fs <= END, "LOAD touches protected flash")
            require(pa+fs <= START+len(raw), "LOAD beyond objcopy binary")
            require(elf[offset:offset+fs] == raw[pa-START:pa-START+fs],
                    "LOAD bytes differ from objcopy binary")
            spans.append((pa, pa+fs))
    require(spans and min(a for a,b in spans) == START and
            max(b for a,b in spans) == START+len(raw), "LOAD extent mismatch")
    return {"load_flash_spans": [[hex(a),hex(b)] for a,b in spans],
            "stack_pointer": hex(sp), "reset_vector": hex(reset)}


def verify_uf2(uf2, raw):
    require(8 <= len(raw) <= END-START, "Application extent")
    blocks = (len(raw)+CHUNK-1)//CHUNK
    require(len(uf2) == 512*blocks, "Unexpected UF2 length")
    payload = bytearray()
    for i in range(blocks):
        b = uf2[512*i:512*(i+1)]
        require(struct.unpack_from("<8I",b) ==
                (0x0A324655,0x9E5D5157,0x2000,START+i*CHUNK,CHUNK,i,blocks,FAMILY),
                f"Unexpected UF2 block {i}")
        require(START+i*CHUNK+CHUNK <= END
                and b[32+CHUNK:508] == bytes(476-CHUNK)
                and b[508:] == struct.pack("<I",0x0AB16F30), "UF2 padding/magic/range")
        payload.extend(b[32:32+CHUNK])
    require(bytes(payload) == raw.ljust(blocks*CHUNK,b"\0"), "UF2 readback mismatch")
    return {"uf2_blocks": blocks, "uf2_bytes": len(uf2),
            "uf2_address_start": hex(START),
            "uf2_address_end_exclusive": hex(START+blocks*CHUNK),
            "allowed_flash_start": hex(START), "allowed_flash_end_exclusive": hex(END),
            "family_id": hex(FAMILY), "uf2_sha256": sha(uf2)}


def negative_checks(raw, uf2, elf):
    for offset in (0,8,12,20,24,28,32,508):
        tamper=bytearray(uf2); tamper[offset]^=1
        try:
            verify_uf2(bytes(tamper),raw)
        except ValueError:
            pass
        else:
            raise ValueError(f"Corrupt UF2 accepted at {offset}")
    for bad in (uf2[:-1], uf2+uf2[:512], uf2[512:]+uf2[:512]):
        try:
            verify_uf2(bad,raw)
        except ValueError:
            pass
        else:
            raise ValueError("Corrupt UF2 accepted")
    tamper=bytearray(elf); tamper[18]^=1
    try:
        verify_elf(bytes(tamper),raw)
    except ValueError:
        pass
    else:
        raise ValueError("Non ARM ELF accepted")


def main():
    name, config, elf_path, raw_path, output = sys.argv[1:]
    require(name in VARIANTS, "Unsupported variant")
    config, elf_path, raw_path, output = map(Path,(config,elf_path,raw_path,output))
    cfg, elf, raw = tomllib.loads(config.read_text()), elf_path.read_bytes(), raw_path.read_bytes()
    require(cfg["keyboard"]["product_name"] == name, "Product mismatch")
    require(cfg["keyboard"]["chip"] == "nrf52840", "Controller mismatch")
    source = subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()
    tree = subprocess.check_output(["git","rev-parse","HEAD^{tree}"],text=True).strip()
    require(re.fullmatch("[0-9a-f]{40}",source) and re.fullmatch("[0-9a-f]{40}",tree),
            "Source identity unavailable")
    require(PIN in Path("Cargo.toml").read_text() and PIN in Path("Cargo.lock").read_text(),
            "Dependency pin changed")
    compiled = json.loads(subprocess.check_output(
        [sys.executable, "-B", "scripts/verify_rynk04_alternate_compile.py",
         name,str(config),str(raw_path)],text=True))
    positions = [list(map(int,m)) for m in re.findall(
        r"\((\d+),(\d+)(?:,|\))", cfg["layout"]["map"])]
    require(compiled["binary_sha256"]==sha(raw)
            and compiled["physical_positions"]==len(positions)==VARIANTS[name],
            "Compiled layout mismatch")
    for other in VARIANTS:
        if other != name:
            require(other.encode() not in raw, "Other variant product in binary")
    elf_evidence = verify_elf(elf,raw)
    uf2 = b"".join(encode(raw))
    evidence = verify_uf2(uf2,raw)
    negative_checks(raw,uf2,elf)
    output.mkdir(parents=True,exist_ok=False)
    filename=name+"-rynk04.uf2"
    receipt = dict(compiled,**elf_evidence,**evidence, schema="tmk.alternate-uf2-hold.v1",
        artifact_file=filename, source_commit=source, source_tree=tree,
        config_sha256=sha(config.read_bytes()), lock_sha256=sha(Path("Cargo.lock").read_bytes()),
        elf_sha256=sha(elf), rmK_pin=PIN, protocol="Rynk 0.4",
        rows=cfg["layout"]["rows"], cols=cfg["layout"]["cols"],
        populated_positions=positions, unlock_positions=cfg["host"]["unlock_keys"],
        row_pins=cfg["matrix"]["row_pins"], col_pins=cfg["matrix"]["col_pins"],
        row2col=cfg["matrix"]["row2col"], bootloader_assumption="Adafruit-compatible nRF52840 UF2",
        physical_qualification="HOLD", transfer_admitted=False,
        publication="none", ironhorse_scope="standalone central 42 only; no 9-key View peripheral" if name=="ironhorse" else None,
        migration_warning="RMK version/schema change may erase saved bindings and Bluetooth bonds; save exact original recovery firmware and configuration first.")
    (output/filename).write_bytes(uf2)
    (output/"receipt.json").write_text(json.dumps(receipt,indent=2,sort_keys=True)+"\n")
    (output/"README.md").write_text("# HARDWARE HOLD\n\n"
        "Verified compile and UF2 byte readback only. Not authorized for transfer. "
        "Confirm the exact physical model, controller, wiring, original recovery firmware and "
        "the exact selected USB serial/bootloader volume in person. Existing stored bindings "
        "and Bluetooth bonds may reset. Ironhorse candidate is standalone 42-key central only; "
        "do not use with the nine-key View peripheral. No physical verification or publication.\n")
    (output/"SHA256SUMS").write_text("".join(f"{sha((output/f).read_bytes())}  {f}\n"
        for f in (filename,"receipt.json","README.md")))
    print(json.dumps(receipt,sort_keys=True))


if __name__ == "__main__":
    main()
