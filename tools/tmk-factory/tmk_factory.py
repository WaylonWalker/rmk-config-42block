#!/usr/bin/env python3
"""Portable TMK factory project. Source generation only, never flash or claim."""
import argparse
import hashlib
import json
import os
import pathlib
import re
import sys
import tomllib
import uuid

SCHEMA = "tmk.factory-project.v1"
SOURCE = "b7bfc341536534b39cb3c6bdeaca7bc186243cdc"
RMK = "c803cdf737f6f0b3395a7a0021434176a7009082"
FRAME = "board-local-mechanical-mm-v1"
INPUTS = {
    "Cargo.toml": "95fc22a473511ede21c481b5b6b3a8384c893d49",
    "Cargo.lock": "8280a4740beb97eab640bcb799485d4390f8affb",
    "src/main.rs": "15f9fdfd97e8b7eecced38ec63ca9ebbfd0fb020",
    "build.rs": "0b00ecfbe51fef9450d80084362c2562c9121254",
    "rust-toolchain.toml": "21f72516d6e887fe315687fc3a5e93372457263f",
    ".cargo/config.toml": "7a5a445554d6781392c13ecdbd4b2137000bd4d7",
    "memory.x": "c503f9ea6420e0ff156ed881320407ba4a326e75",
}
# Subset of pins already used in the repository's nRF52840 designs.
# User must verify their particular controller exposes these pins physically.
PINS = set("P0_10 P0_09 P1_04 P1_06 P1_11 P1_13 P1_15 P0_02 P0_29 P0_31 P0_17 P0_20 P0_22 P0_24 P1_00 P0_11".split())
KEYS = set("Escape Backspace Enter Space Tab LShift RShift LCtrl RCtrl LAlt RAlt Up Down Left Right Grave".split())
KEYS.update("ABCDEFGHIJKLMNOPQRSTUVWXYZ")
KEYS.update("Kc"+str(i) for i in range(10))
KEYS.update("F"+str(i) for i in range(1,13))

def need(value, msg):
    if not value:
        raise ValueError(msg)

def canonical(value):
    return json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("ascii")

def digest(value):
    return hashlib.sha256(canonical(value)).hexdigest()

def unique(pairs):
    d = {}
    for k,v in pairs:
        need(k not in d, "duplicate JSON field")
        d[k] = v
    return d

def read(path):
    raw = pathlib.Path(path).read_bytes()
    need(len(raw) <= 32768, "project too large")
    return json.loads(raw, object_pairs_hook=unique, parse_constant=lambda x: (_ for _ in ()).throw(ValueError("nonfinite JSON")))

def fields(obj, names, label):
    need(isinstance(obj,dict) and set(obj)==set(names.split()), f"invalid {label} fields")

def string(v, n):
    return isinstance(v,str) and 0<len(v.encode("utf-8"))<=n and all(c.isprintable() and c.isascii() for c in v)

def sha(v):
    return isinstance(v,str) and re.fullmatch("[0-9a-f]{64}",v) is not None and v != "0"*64

def number(v,lo,hi):
    return type(v) is int and lo<=v<=hi

def draft():
    return dict(schema=SCHEMA, base_source=SOURCE, rmk_commit=RMK, model=None, controller=None,
        identity=None, matrix=None, layout=None, features=None, keymap=None, hardware_geometry=None)

def validate(body, complete=False):
    fields(body,"schema base_source rmk_commit model controller identity matrix layout features keymap hardware_geometry","project")
    need(body["schema"]==SCHEMA and body["base_source"]==SOURCE and body["rmk_commit"]==RMK,"unsupported pinned project")
    m,c,i,w,l,f,k,g=(body.get(n) for n in ("model","controller","identity","matrix","layout","features","keymap","hardware_geometry"))
    if complete:
        need(all(v is not None for v in (m,c,i,w,l,f,k)), "incomplete draft; finish setup before source generation")
    if m is not None:
        fields(m,"model_uuid revision part_number name","model")
        need(isinstance(m["model_uuid"],str) and str(uuid.UUID(m["model_uuid"]))==m["model_uuid"] and uuid.UUID(m["model_uuid"]).int!=0,"invalid model UUID")
        need(number(m["revision"],0,2**32-1) and string(m["part_number"],24) and string(m["name"],32),"invalid model metadata")
    if c is not None:
        fields(c,"chip bootloader wiring_confirmed","controller")
        need(c["chip"]=="nrf52840" and c["bootloader"]=="adafruit-compatible-uf2" and type(c["wiring_confirmed"]) is bool,"unsupported controller")
        if complete: need(c["wiring_confirmed"],"user wiring confirmation required")
    if i is not None:
        fields(i,"product_name","identity")
        need(isinstance(i["product_name"],str) and re.fullmatch("[A-Za-z0-9_-]{1,13}",i["product_name"]),"invalid product name (13 ASCII bytes)")
    if w is not None:
        fields(w,"row_pins col_pins row2col","matrix")
        rows,cols=w["row_pins"],w["col_pins"]
        need(isinstance(rows,list) and isinstance(cols,list) and 1<=len(rows)<=8 and 1<=len(cols)<=12,"invalid matrix size")
        need(all(isinstance(p,str) and p in PINS for p in rows+cols) and len(set(rows+cols))==len(rows+cols),"unsupported or duplicate GPIO")
        need(type(w["row2col"]) is bool,"select diode direction")
    if l is not None:
        fields(l,"positions unlock_keys","layout")
        pos,un=l["positions"],l["unlock_keys"]
        need(isinstance(pos,list) and 2<=len(pos)<=96 and isinstance(un,list) and len(un)==2,"invalid physical positions")
        for p in pos+un:
            need(isinstance(p,list) and len(p)==2 and number(p[0],0,7) and number(p[1],0,11),"invalid physical coordinate")
        need(len({tuple(p) for p in pos})==len(pos) and pos==sorted(pos),"positions must be unique and in row/column order")
        need(un[0]!=un[1] and all(p in pos for p in un),"two distinct populated unlock keys required")
        if w is not None: need(all(p[0]<len(rows) and p[1]<len(cols) for p in pos),"layout outside matrix")
    if f is not None:
        need(isinstance(f,dict) and set(f) in ({"ble_profiles"},{"ble_profiles","layer_capacity"}),"invalid features fields")
        need(number(f["ble_profiles"],1,5),"supported profile capacity 1–5")
        if "layer_capacity" in f:
            need(number(f["layer_capacity"],1,8),"supported compiled layer capacity 1–8")
            if k is not None: need(isinstance(k,list) and f["layer_capacity"]>=len(k),"allocated layer capacity cannot be less than defined layers")
    if k is not None:
        need(isinstance(k,list) and 1<=len(k)<=4,"supported layers 1–4")
        for layer in k:
            need(isinstance(layer,list) and 2<=len(layer)<=96 and all(isinstance(v,str) and v in KEYS for v in layer),"unsupported key action")
            if l is not None: need(len(layer)==len(pos),"keymap must cover every populated key")
    if g is not None:
        fields(g,"frame catalog_manifest_sha256 geometry_sha256 usb_anchor","hardware geometry")
        need(g["frame"]==FRAME,"invalid mechanical coordinate frame")
        # Missing digests are local metadata, never registration or physical identity.
        catalog,geometry=g["catalog_manifest_sha256"],g["geometry_sha256"]
        need((catalog is None or sha(catalog)) and (geometry is None or sha(geometry)),"invalid geometry lookup")
        need(catalog is None or geometry is not None,"catalog lookup requires exact geometry digest")
        need(catalog is not None or geometry is not None or g["usb_anchor"] is not None,"empty hardware geometry")
        a=g["usb_anchor"]
        if a is not None:
            fields(a,"x_um y_um z_um yaw_mdeg kind","USB connector anchor")
            need(number(a["x_um"],-1000000,1000000) and number(a["y_um"],-1000000,1000000) and (a["z_um"] is None or number(a["z_um"],-1000000,1000000)) and number(a["yaw_mdeg"],0,359999),"invalid connector coordinate")
            need(a["kind"] in ("usb-c","micro-usb","mini-usb","usb-a"),"unknown connector")
    return body

def seal(body):
    validate(body)
    return {"body":body,"sha256":digest(body)}

def open_project(value):
    fields(value,"body sha256","sealed project")
    need(value["sha256"]==digest(value["body"]),"project checksum mismatch")
    return validate(value["body"])

def quoted(v):
    return json.dumps(v,ensure_ascii=True)

def layer_allocation(body):
    validate(body,True)
    defined=len(body["keymap"])
    allocated=body["features"].get("layer_capacity",defined)
    return {"defined_layers":defined,"allocated_layers":allocated,"reserved_transparent_layers":allocated-defined,
            "runtime_reallocation":False,"warning":"Source rebuild only. Extra reserved layers consume flash/RAM; existing layout and Bluetooth bonds may reset on migration. No automatic flashing."}

def render(body):
    validate(body,True)
    i,w,l,f,k=(body[n] for n in ("identity","matrix","layout","features","keymap"))
    name=quoted(i["product_name"])
    rows,cols=len(w["row_pins"]),len(w["col_pins"])
    coordinate_rows=[[p for p in l["positions"] if p[0]==r] for r in range(rows)]
    need(all(coordinate_rows),"each matrix row must have at least one populated position")
    need({p[1] for p in l["positions"]}==set(range(cols)),"every column must be populated")
    # Electrical row order only. CAD frame/outline is external; this does not assert physical geometry.
    layout="\n".join(" ".join(f"({r},{c})" for r,c in group) for group in coordinate_rows)
    unlock=json.dumps(l["unlock_keys"])
    config=f'''# Generated TMK factory source. Experimental identity; physical verification required.
[keyboard]
name = {name}
product_name = {name}
manufacturer = "TickleMyKeys"
vendor_id = 0x4c4b
product_id = 0x4643
chip = "nrf52840"
usb_enable = true

[matrix]
row_pins = {json.dumps(w["row_pins"])}
col_pins = {json.dumps(w["col_pins"])}
row2col = {str(w["row2col"]).lower()}

[layout]
rows = {rows}
cols = {cols}
map = """
{layout}
"""

[host]
vial_enabled = false
rynk_enabled = true
unlock_keys = {unlock}
write_requires_unlock = true

[ble]
enabled = true
default_tx_power = 4
max_connections = {f["ble_profiles"]}
profile_name_suffix = true

[storage]
enabled = true
start_addr = 0xA0000
num_sectors = 32
clear_storage = false

[rmk]
num_ble_profiles = {f["ble_profiles"]}
max_combos = 16
max_combo_keys = 4
max_morses = 8
max_morse_profiles = 8
max_patterns_per_key = 8
max_macros = 16
macro_space_size = 512
rynk_buffer_size = 732
debounce_time = 20
split_central_sleep_timeout_seconds = 3600

[keymap]
layers = {layer_allocation(body)["allocated_layers"]}
'''
    for j,actions in enumerate(k):
        bypos=dict(zip(map(tuple,l["positions"]),actions))
        lines="\n".join(" ".join(bypos[tuple(p)] for p in group) for group in coordinate_rows)
        config+=f'\n[[keymap.layer]]\nname = "{"default_layer" if j==0 else "layer_"+str(j)}"\nkeys = """\n{lines}\n"""\n'
    tomllib.loads(config)
    return config.encode("ascii")

def blob(raw):
    return hashlib.sha1(b"blob "+str(len(raw)).encode()+b"\0"+raw).hexdigest()

def verified_template(source):
    """Read only seven exact audited blobs, never arbitrary template files."""
    source=pathlib.Path(source).resolve(strict=True)
    need(source.is_dir(),"pinned source template is missing")
    verified={}
    for name,expected in INPUTS.items():
        p=source/name
        need(p.is_file() and not p.is_symlink() and p.resolve()==p and p.stat().st_size<=131072,"missing or unsafe pinned build input")
        raw=p.read_bytes()
        need(blob(raw)==expected,f"pinned input mismatch: {name}")
        verified[name]=raw
    return verified

def dependency_lock_receipt(raw):
    need(blob(raw)==INPUTS["Cargo.lock"],"dependency lock differs from pinned source")
    lock=tomllib.loads(raw.decode("utf-8"))
    need(lock["version"]==4 and isinstance(lock["package"],list),"unsupported lock schema")
    entries=[]; counts={"registry":0,"git":0,"local":0}; git_sources=set()
    for p in lock["package"]:
        source=p.get("source");checksum=p.get("checksum")
        if source is None:
            need(p["name"]=="rmk-config-42block" and checksum is None,"unexpected local package");kind="local"
        elif source=="registry+https://github.com/rust-lang/crates.io-index":
            need(sha(checksum),"registry dependency missing exact checksum");kind="registry"
        else:
            need(isinstance(source,str) and re.fullmatch(r"git\+https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\?rev=([0-9a-f]{40})#\1",source) is not None and checksum is None,"git dependency not exact public revision")
            kind="git";git_sources.add(source)
        counts[kind]+=1
        entries.append({"name":p["name"],"version":p["version"],"source":source,"checksum":checksum,"dependencies":sorted(p.get("dependencies",[]))})
    entries.sort(key=lambda e:(e["name"],e["version"],e["source"] or ""))
    need(counts["local"]==1,"unexpected root package count")
    return {"schema":"tmk.factory-dependency-lock.v1","cargo_lock_sha256":hashlib.sha256(raw).hexdigest(),
            "package_inventory_sha256":digest(entries),"package_count":len(entries),"counts":counts,
            "exact_public_git_sources":sorted(git_sources),"inventory_scope":"all lock entries; not an assertion each is compiled for this target"}

def template_receipt(source):
    files=verified_template(source)
    return {"schema":"tmk.factory-template.v1","source_commit":SOURCE,"rmk_commit":RMK,
            "files":{name:{"git_blob_sha1":INPUTS[name],"sha256":hashlib.sha256(raw).hexdigest(),"bytes":len(raw)} for name,raw in files.items()},
            "dependency_lock":dependency_lock_receipt(files["Cargo.lock"]),"flash_authority":False}

def stage(body, source, output):
    config=render(body)
    output=pathlib.Path(output)
    need(not output.exists() and not output.is_symlink(),"output must not exist")
    verified=verified_template(source)
    dep_lock=dependency_lock_receipt(verified["Cargo.lock"])
    # No subprocess, network, firmware image, hardware enrollment or flash authority.
    output.mkdir(mode=0o700)
    for name,raw in {**verified,"keyboard.toml":config}.items():
        p=output/name
        p.parent.mkdir(parents=True,exist_ok=True)
        p.write_bytes(raw)
    receipt={"schema":"tmk.factory-source-receipt.v1","project_sha256":digest(body),"source_commit":SOURCE,
        "rmk_commit":RMK,"files":{n:hashlib.sha256(d).hexdigest() for n,d in {**verified,"keyboard.toml":config}.items()},
        "build_status":"not-built","device_identity":"unverified","flash_authority":False,
        "dependency_lock":dep_lock,"layer_allocation":layer_allocation(body),
        "storage_warning":"First boot may erase existing keymaps and bonds even with clear_storage=false. Never flash this generated source to an existing board."}
    (output/"project.json").write_bytes(canonical(seal(body))+b"\n")
    (output/"source-receipt.json").write_bytes(canonical(receipt)+b"\n")
    return receipt

def write_new(path,value):
    with open(path,"xb", opener=lambda name,flags: os.open(name,flags,0o600)) as f:
        f.write(canonical(value)+b"\n")

def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="command",required=True)
    s=sub.add_parser("new");s.add_argument("output")
    s=sub.add_parser("seal");s.add_argument("input");s.add_argument("output")
    s=sub.add_parser("validate");s.add_argument("project");s.add_argument("--complete",action="store_true")
    s=sub.add_parser("stage");s.add_argument("project");s.add_argument("--source",required=True);s.add_argument("--output",required=True)
    a=p.parse_args()
    try:
        if a.command=="new": write_new(a.output,seal(draft()))
        elif a.command=="seal": write_new(a.output,seal(read(a.input)))
        elif a.command=="validate": validate(open_project(read(a.project)),a.complete)
        else: print(canonical(stage(open_project(read(a.project)),a.source,a.output)).decode())
    except (OSError,ValueError,TypeError,KeyError,OverflowError) as e:
        print(f"HOLD: {e}",file=sys.stderr)
        return 2
    return 0

if __name__=="__main__":
    raise SystemExit(main())
