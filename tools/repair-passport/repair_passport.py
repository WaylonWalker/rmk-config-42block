"""Offline, source-pinned TMK repair recipe. Never accesses hardware or executes builds."""
import argparse
import hashlib
import json
import pathlib
import re
import stat
import struct
import os
import sys
import tempfile
import tomllib
import uuid

HERE = pathlib.Path(__file__).resolve().parent
BASE = "23eeff118548c3e87f0a4e46ca0ddf937cee05e6"
PINS = {
    "variants/tmk-sam.toml": "71f27ae3d4fd6c4fdc8454d9442608d2f4e8cbce",
    "Cargo.lock": "8280a4740beb97eab640bcb799485d4390f8affb",
    "Cargo.toml": "95fc22a473511ede21c481b5b6b3a8384c893d49",
}
SCHEMA = "tmk.repair-passport.v1"
REFERENCE = "nrf52840-supermini-nicenano-compatible"
ROWS = ["P0_10", "P0_09", "P1_04", "P1_06"]
COLS = ["P1_11", "P1_13", "P1_15", "P0_02", "P0_29", "P0_31"]
POSITIONS = [[r,c] for r in range(3) for c in range(6)] + [[3,c] for c in (3,4,5)]
PIN_ALLOWLIST = frozenset("P0_02 P0_06 P0_08 P0_09 P0_10 P0_11 P0_17 P0_20 P0_22 P0_24 P0_29 P0_31 P1_00 P1_04 P1_06 P1_11 P1_13 P1_15".split())
MAX = 64 * 1024

class Invalid(ValueError):
    pass

def require(ok, code):
    if not ok:
        raise Invalid(code)

def canonical(x):
    return json.dumps(x, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")

def digest(x):
    return hashlib.sha256(canonical(x)).hexdigest()

def git_blob(raw):
    return hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()

def strict_object(pairs):
    out = {}
    for k,v in pairs:
        require(k not in out, "duplicate_json_key")
        out[k] = v
    return out

def parse(raw):
    require(len(raw) <= MAX, "json_too_large")
    return json.loads(raw, object_pairs_hook=strict_object,
                      parse_constant=lambda _: (_ for _ in ()).throw(Invalid("nonfinite_json")))

def read_regular(path, limit):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as f:
        a = os.fstat(f.fileno())
        require(stat.S_ISREG(a.st_mode) and 0 <= a.st_size <= limit, "file_shape")
        raw = f.read(limit + 1)
        b = os.fstat(f.fileno())
        require(len(raw) == a.st_size and (a.st_dev,a.st_ino,a.st_size,a.st_mtime_ns,a.st_ctime_ns)
                == (b.st_dev,b.st_ino,b.st_size,b.st_mtime_ns,b.st_ctime_ns), "file_changed")
        return raw

def fields(x, names):
    require(type(x) is dict and set(x) == set(names.split()), "unexpected_fields")

def label(x, allow_none=False):
    require((allow_none and x is None) or (type(x) is str and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,79}", x)), "label")

def sha256(x):
    require(type(x) is str and re.fullmatch(r"[0-9a-f]{64}",x), "sha256")

def pin_list(x):
    require(type(x) is list and all(type(p) is str and p in PIN_ALLOWLIST for p in x), "unsafe_pin")
    require(len(set(x)) == len(x), "duplicate_pin")

def reference():
    raw = read_regular(HERE / "controller-pin-reference-v1.json", MAX)
    r = parse(raw)
    require(set(r["pins"]) == PIN_ALLOWLIST and len(r["pins"]) == len(PIN_ALLOWLIST) and r["controller"] == REFERENCE,
            "reference_drift")
    return hashlib.sha256(raw).hexdigest()

def verified_base(root):
    raw = {}
    for path, expected in PINS.items():
        raw[path] = read_regular(root / path, 2*1024*1024)
        require(git_blob(raw[path]) == expected, "base_source_mismatch")
    source = tomllib.loads(raw["variants/tmk-sam.toml"].decode())
    require(source["matrix"] == {"row_pins":ROWS,"col_pins":COLS,"row2col":False}, "base_matrix_drift")
    require(source["layout"]["rows"] == 4 and source["layout"]["cols"] == 6, "base_layout_drift")
    return raw["variants/tmk-sam.toml"], {p:hashlib.sha256(b).hexdigest() for p,b in raw.items()}

def validate(body, root):
    fields(body, "schema base assembly controller repair rollback")
    require(body["schema"] == SCHEMA, "schema")
    fields(body["base"], "commit files variant")
    require(body["base"] == {"commit":BASE,"files":PINS,"variant":"tmk-sam"}, "base_version")
    source, inputs = verified_base(root)
    a = body["assembly"]
    fields(a, "uuid model part_number revision bom_id")
    require(type(a["uuid"]) is str, "assembly_uuid")
    require(str(uuid.UUID(a["uuid"])) == a["uuid"] and uuid.UUID(a["uuid"]).version == 4, "assembly_uuid")
    require(a["model"] == "tmk-sam", "model")
    for k in ("part_number","revision","bom_id"):
        label(a[k],True)
    c = body["controller"]
    fields(c, "reference reference_sha256 physical_verification verified_data_pins")
    require(c["reference"] == REFERENCE and c["reference_sha256"] == reference(), "controller_reference")
    require(c["physical_verification"] == "owner-confirmed-clone-and-free-data-pins", "physical_verification_required")
    pin_list(c["verified_data_pins"])
    require(set(ROWS+COLS) <= set(c["verified_data_pins"]), "current_pins_not_verified")
    r = body["repair"]
    fields(r, "row_pins col_pins row2col active_positions evidence")
    pin_list(r["row_pins"]); pin_list(r["col_pins"])
    require(len(r["row_pins"]) == 4 and len(r["col_pins"]) == 6, "matrix_dimensions")
    require(not set(r["row_pins"]) & set(r["col_pins"]), "pin_role_conflict")
    require(set(r["row_pins"]+r["col_pins"]) <= set(c["verified_data_pins"]), "unverified_pin")
    require(r["row2col"] is False, "diode_direction_change_not_supported")
    require(type(r["active_positions"]) is list and all(type(p) is list and len(p)==2 and all(type(v) is int for v in p) for p in r["active_positions"])
            and r["active_positions"] == POSITIONS, "position_transform_change_not_supported")
    diff = []
    for role, old in (("row_pins",ROWS),("col_pins",COLS)):
        for index, (a,b) in enumerate(zip(old,r[role])):
            if a != b:
                diff.append({"role":role,"index":index,"from":a,"to":b})
    require(len(diff) == 1, "one_confirmed_pin_correction_required")
    e = r["evidence"]
    fields(e, "method correction")
    require(e["method"] in ("owner-confirmed-unpowered-continuity","owner-confirmed-known-working-source"), "correction_evidence_required")
    require(type(e["correction"]) is dict and type(e["correction"].get("index")) is int and e["correction"] == diff[0], "evidence_diff_mismatch")
    b = body["rollback"]
    fields(b, "firmware_sha256 settings_backup")
    sha256(b["firmware_sha256"])
    require(b["settings_backup"] in ("owner-retained","not-available-acknowledged"), "rollback_settings")
    return source, inputs, diff

def seal(body, root):
    validate(body, root)
    return {"body":body,"sha256":digest(body)}

def verify(packet, root):
    fields(packet, "body sha256")
    sha256(packet["sha256"])
    require(digest(packet["body"]) == packet["sha256"], "passport_digest_mismatch")
    return validate(packet["body"],root)

def stage(packet, root, rollback_uf2):
    source, inputs, diff = verify(packet,root)
    body = packet["body"]
    raw = read_regular(rollback_uf2, 16*1024*1024)
    require(hashlib.sha256(raw).hexdigest() == body["rollback"]["firmware_sha256"], "rollback_firmware_digest_mismatch")
    # Only basic UF2 structure and family, not a claim of exact bootloader safety.
    require(len(raw) > 0 and len(raw) % 512 == 0, "rollback_uf2_format")
    block_count = len(raw) // 512
    seen = set()
    for i in range(block_count):
        block = raw[i*512:(i+1)*512]
        magic0,magic1,flags,address,size,number,total,family = struct.unpack_from("<8I",block)
        require((magic0,magic1,struct.unpack_from("<I",block,508)[0]) == (0x0A324655,0x9E5D5157,0x0AB16F30)
                and flags == 0x2000 and family == 0xADA52840 and 0 < size <= 476
                and total == block_count and number < total and number not in seen
                and address % 4 == 0, "rollback_uf2_format")
        seen.add(number)
    require(len(seen)==block_count, "rollback_uf2_format")
    # Replace exact one matrix line inside pinned [matrix] section. No generic TOML generator.
    text = source.decode()
    d = diff[0]
    old_line = d["role"] + " = " + json.dumps(ROWS if d["role"]=="row_pins" else COLS)
    new_line = d["role"] + " = " + json.dumps(body["repair"][d["role"]])
    require(text.count(old_line) == 1, "matrix_line_drift")
    output = text.replace(old_line,new_line)
    actual = tomllib.loads(output)
    expect = tomllib.loads(text)
    expect["matrix"][d["role"]] = body["repair"][d["role"]]
    require(actual == expect, "unintended_config_change")
    outdir = pathlib.Path(tempfile.mkdtemp(prefix="tmk-repair-preview-"))
    config = outdir / "keyboard.toml"
    config.write_text(output,encoding="utf-8")
    (outdir / "passport.json").write_bytes(canonical(packet)+b"\n")
    # No command is run. Source checkout must be exact and clean; generated TOML is
    # outside repo, target dir isolated. Existing build.sh deliberately not bypassed.
    command = ["cargo","build","--offline","--locked","--release","--target","thumbv7em-none-eabihf","--target-dir",str(outdir/"target")]
    receipt = {"schema":"tmk.repair-stage.v1","passport_sha256":packet["sha256"],
               "source_commit":BASE,"source_file_sha256":inputs,
               "config_sha256":hashlib.sha256(output.encode()).hexdigest(),
               "rollback_uf2_sha256":hashlib.sha256(raw).hexdigest(),
               "rollback_settings":body["rollback"]["settings_backup"],"correction":d,
               "build_plan":{"required_clean_checkout_commit":BASE,"cwd":str(root.resolve()),
                             "environment":{"KEYBOARD_TOML_PATH":str(config),"CARGO_NET_OFFLINE":"true"},"argv":command,
                             "admission":"HOLD-original-overlay-validator-rejects-repair",
                             "execution":"not-authorized-not-executed"},
               "qualification":"HOLD","build_executed":False,"flash_authorized":False,
               "physical_verification":"owner-asserted-not-measured-by-tool",
               "device_passport_embedded":False}
    (outdir/"receipt.json").write_bytes(canonical(receipt)+b"\n")
    return {"stage_dir":str(outdir),"receipt":receipt}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--source-root",type=pathlib.Path,required=True)
    q=p.add_subparsers(dest="action",required=True)
    for name in ("seal","validate","stage"):
        a=q.add_parser(name); a.add_argument("recipe",type=pathlib.Path)
        if name=="stage":
            a.add_argument("--rollback-uf2",type=pathlib.Path,required=True)
    args=p.parse_args()
    try:
        payload=parse(read_regular(args.recipe,MAX))
        if args.action=="seal":
            result=seal(payload,args.source_root)
        elif args.action=="validate":
            _,inputs,diff=verify(payload,args.source_root)
            result={"valid":True,"passport_sha256":payload["sha256"],"correction":diff,"source_file_sha256":inputs,"qualification":"HOLD","flash_authorized":False}
        else:
            result=stage(payload,args.source_root,args.rollback_uf2)
        print(canonical(result).decode())
    except (Invalid,ValueError,TypeError,KeyError,OSError) as e:
        # Avoid returning arbitrary paths, metadata or payload fragments.
        code=str(e) if isinstance(e,Invalid) else "invalid_recipe_or_source"
        print(canonical({"valid":False,"error":code,"flash_authorized":False}).decode())
        return 2
    return 0

if __name__=="__main__":
    sys.exit(main())
