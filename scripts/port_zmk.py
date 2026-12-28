#!/usr/bin/env python3
"""Deterministic, deliberately narrow converter for the checked-in 42block snapshot.
Edit keyboard.toml directly after the initial migration; this is not a general DTS parser.
"""
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
src = ROOT / "source"
s = (src / "42block.keymap").read_text()
overlay = (src / "42block.overlay").read_text()
physical = json.loads((src / "portajohn.json").read_text())["layouts"]["default_layout"]["layout"]
q = json.dumps
ALIASES = {
    "TAB":"Tab","ESC":"Escape","ESCAPE":"Escape","BACKSPACE":"Backspace","DELETE":"Delete","DEL":"Delete",
    "RET":"Enter","ENTER":"Enter","SPACE":"Space","SQT":"Quote","GRAVE":"Grave","MINUS":"Minus",
    "EQUAL":"Equal","COMMA":"Comma","DOT":"Dot","PERIOD":"Dot","FSLH":"Slash","SLASH":"Slash",
    "BSLH":"Backslash","BACKSLASH":"Backslash","LBKT":"LeftBracket","LBRC":"LeftBracket","LEFT_BRACKET":"LeftBracket",
    "RBKT":"RightBracket","RBRC":"RightBracket","RIGHT_BRACKET":"RightBracket",
    "LCTRL":"LCtrl","LEFT_CONTROL":"LCtrl","RCTRL":"RCtrl","RIGHT_CONTROL":"RCtrl",
    "LSHFT":"LShift","LEFT_SHIFT":"LShift","RSHFT":"RShift","RIGHT_SHIFT":"RShift",
    "LALT":"LAlt","RIGHT_ALT":"RAlt","LGUI":"LGui","SEMICOLON":"Semicolon","CAPSLOCK":"CapsLock",
    "LEFT":"Left","RIGHT":"Right","UP":"Up","DOWN":"Down","HOME":"Home","END":"End","PG_UP":"PageUp","PG_DN":"PageDown",
    "K_PLAY_PAUSE":"MediaPlayPause","C_NEXT":"MediaNextTrack","C_PREVIOUS":"MediaPrevTrack",
    "C_RW":"MediaRewind","C_FAST_FORWARD":"MediaFastForward","C_VOLUME_UP":"AudioVolUp","C_VOLUME_DOWN":"AudioVolDown",
    "C_AL_CALCULATOR":"Calculator","C_AL_CONTROL_PANEL":"ControlPanel","C_AL_FILE_BROWSER":"MyComputer",
}
SHIFTED = {
    "EXCL":"Kc1","EXCLAMATION":"Kc1","AT_SIGN":"Kc2","AT":"Kc2","HASH":"Kc3","POUND":"Kc3",
    "DOLLAR":"Kc4","DLLR":"Kc4","PERCENT":"Kc5","PRCNT":"Kc5","CARET":"Kc6","AMPERSAND":"Kc7",
    "AMPS":"Kc7","ASTERISK":"Kc8","STAR":"Kc8","LPAR":"Kc9","LEFT_PARENTHESIS":"Kc9",
    "RPAR":"Kc0","RIGHT_PARENTHESIS":"Kc0","UNDERSCORE":"Minus","UNDER":"Minus","PIPE":"Backslash",
    "TILDE":"Grave","DOUBLE_QUOTES":"Quote","LEFT_BRACE":"LeftBracket","RIGHT_BRACE":"RightBracket","PLUS":"Equal",
}
UNSUPPORTED = {"K_WWW","C_AL_AUDIO","C_AL_DATABASE","C_AL_TEXT_EDITOR","C_AL_GRAPHICS_EDITOR",
               "C_AL_NETWORK_CHAT","C_AL_AV_CAPTURE_PLAYBACK"}
MODS = {"LS":"LShift","LC":"LCtrl","LA":"LAlt","LG":"LGui","RS":"RShift","RC":"RCtrl","RA":"RAlt","RG":"RGui"}
def kp(k):
    stack = []
    while (m := re.fullmatch(r'(L[SCAG]|R[SCAG])\((.*)\)', k)):
        stack.append(MODS[m[1]])
        k = m[2]
    if k in SHIFTED:
        stack.append("LShift")
        base = SHIFTED[k]
    elif k in ALIASES:
        base = ALIASES[k]
    elif k in UNSUPPORTED:
        assert not stack
        return "No"
    elif re.fullmatch(r'N[0-9]',k):
        base = "Kc"+k[1:]
    elif re.fullmatch(r'[A-Z]|F(?:[1-9]|1[0-9]|2[0-4])',k):
        base = k
    else:
        raise ValueError("Unknown ZMK keycode "+k)
    if stack and base in MODS.values():
        return "MOD("+"|".join(dict.fromkeys([base,*stack]))+")"
    if stack:
        return "WM("+base+","+"|".join(dict.fromkeys(stack))+")"
    return base

def binding(b):
    a,*p=b.split()
    if a=="kp": return kp(p[0])
    if a=="trans": return "_"
    if a=="none": return "No"
    if a=="hm": return f"MT({kp(p[1])},{kp(p[0])},HRM)"
    if a=="hl": return f"LT({p[0]},{kp(p[1])},HRM)"
    if a=="mt": return f"MT({kp(p[1])},{kp(p[0])},Direct)"
    if a=="lt": return f"LT({p[0]},{kp(p[1])},TapPreferred)"
    if a in ("mo","to"): return f"{a.upper()}({p[0]})"
    if a=="gaming_active": return "TD(0)"
    if a=="gaming_deactive": return "TD(1)"
    if a in ("vim___0","vim___w","select_all_delete"):
        return f"Macro({['vim___0','vim___w','select_all_delete'].index(a)})"
    if a=="bootloader": return "Bootloader"
    if a=="bt":
        if p[0]=="BT_SEL": return f"User{p[1]}"
        if p[0]=="BT_CLR": return "User12"
        if p[0]=="BT_CLR_ALL": return "No"
    if a=="out": return "User13" if p[0]=="OUT_USB" else "No"
    raise ValueError("Unknown ZMK binding "+b)

def bindings(t):
    return [x.strip() for x in re.findall(r'&([^&]+)',t)]

def pinlist(which):
    raw=re.search(rf'{which}-gpios\s*=(.*?);',overlay,re.S)[1]
    return [f"P{bank}_{int(pin):02}" for bank,pin in re.findall(r'&gpio(\d)\s+(\d+)',raw)]
rows=pinlist("row")
cols=pinlist("col")
positions=[tuple(map(int,x)) for x in re.findall(r'RC\((\d+),(\d+)\)',overlay)]
assert len(positions)==len(set(positions))==42
assert [(k["row"], k["col"]) for k in physical]==positions
# The CAD-derived PortaJohn ZMK JSON uses 1u key tops and center pivots. RMK's render
# walker starts each row at x=0 and advances 1u per key, then applies a shape
# offset followed by rotation about the same pivot. Preserve the geometry
# exactly, in the same key order; the electrical matrix and actions stay put.
# The legacy 42block.json is retained only for provenance, not rendered.
rendered_rows=[]
shapes=[]
for row in range(4):
    tokens=[]
    prev_rot=None
    for i,key in enumerate(k for k in physical if k["row"]==row):
        c=key["col"]
        name=f"p{row}_{c}"
        hand="L" if c<6 else "R"
        rot=(key["r"],key["rx"],key["ry"])
        if rot!=prev_rot:
            tokens.append(f"[r={rot[0]}@({rot[1]},{rot[2]})]" if rot[0] else "[r=0]")
            prev_rot=rot
        tokens.append(f"({row},{c},{hand},@{name})")
        # Decimal rounding avoids binary subtraction residue; original JSON
        # dimensions are stated to <= 3 decimals.
        x=round(key["x"]-i,6)
        y=round(key["y"]-row,6)
        shapes.append(f"{name} = {{ x = {x:.6f}, y = {y:.6f} }}")
    rendered_rows.append("  ".join(tokens))
physical_map="\n".join(rendered_rows)
physical_shapes="\n".join(shapes)
layers=[]
for name,body in re.findall(r'(\w+)\s*\{\s*(?:label\s*=\s*"[^"]+";\s*)?bindings\s*=\s*<([^>]+)>;\s*\}',s.split('    keymap {',1)[1],re.S):
    orig=bindings(body)
    assert len(orig)==42,(name,len(orig))
    layers.append((name,orig,[binding(x) for x in orig]))
assert len(layers)==12
def render(values):
    return "\n".join("  ".join(values[r*12:r*12+12]) for r in range(3))+"\n      "+"  ".join(values[36:])
# RMK uses a global combo idle/timeout. Restrict all-layer position combos to layers where
# each intended position resolves to a unique non-transparent action. Do not turn
# ambiguous position-only combinations into broader, potentially accidental chords.
combos=[]
audit=[]
seen=set()
for name,block in re.findall(r'([\w,-]+)\s*\{([^{}]*)\}',s.split("    combos {",1)[1].split("    keymap {",1)[0]):
    keys=re.search(r'key-positions\s*=\s*<([^>]+)>',block)
    if not keys: continue
    ps=list(map(int,keys[1].split()))
    original=bindings(re.search(r'bindings\s*=\s*<([^>]+)>',block)[1])[0]
    idle=re.search(r'require-prior-idle-ms\s*=\s*<(\d+)>',block)
    timeout=re.search(r'timeout-ms\s*=\s*<(\d+)>',block)
    only=re.search(r'layers\s*=\s*<([^>]+)>',block)
    candidates=list(map(int,only[1].split())) if only else list(range(len(layers)))
    rec={"name":name,"positions":ps,"original":original,"source_prior_idle_ms":int(idle[1]) if idle else None,
         "source_timeout_ms":int(timeout[1]) if timeout else None,"enabled_layers":[],"skipped":{}}
    audit.append(rec)
    if name=="bootloader":
        rec["reason"]="Omitted: per-combo 1000ms safety delay cannot be preserved. Use fkeys bootloader or hardware reset."
        continue
    # 500ms chords remain present with global 125ms guard; no destructive bootloader chord.
    out=binding(original)
    for li in candidates:
        # Model active layer falling straight through to base. If intermediate layers are also active,
        # action-based combos cannot promise positional equivalence.
        eff=[v if v!="_" else layers[0][2][j] for j,v in enumerate(layers[li][2])]
        a=[eff[j] for j in ps]
        if any(v in ("No","_","Bootloader") or v.startswith("User") for v in a):
            rec["skipped"][str(li)]="No/transparent, bootloader, or host-profile key"; continue
        if len(set(a))!=len(a) or any(eff.count(v)!=1 for v in a):
            rec["skipped"][str(li)]="Ambiguous repeated action"; continue
        sig=(li,tuple(sorted(a)))
        if sig in seen:
            rec["skipped"][str(li)]="Duplicate trigger"; continue
        seen.add(sig)
        combos.append((name,li,a,out))
        rec["enabled_layers"].append(li)
# Capacity headroom remains for live editing.
assert len(combos)<=255
max_combos=max(48,min(255,len(combos)+12))
lines=['''# Experimental 42block migration. Edit this file for new keymaps.
# Generated from source/42block.* by scripts/port_zmk.py.
[keyboard]
name = "42block-RMK"
product_name = "42block-RMK"
manufacturer = "TickleMyKeys"
# Experimental, non-production USB identity copied from the upstream RMK example.
vendor_id = 0x4c4b
product_id = 0x4643
chip = "nrf52840"
usb_enable = true

[matrix]
row_pins = '''+q(rows)+'''
col_pins = '''+q(cols)+'''
row2col = false

[layout]
rows = 4
cols = 12
map = """
'''+physical_map+'''
"""

[layout.shapes]
'''+physical_shapes+'''

[host]
vial_enabled = false
rynk_enabled = true
unlock_keys = [[0, 2], [0, 10]]
write_requires_unlock = true

[ble]
enabled = true
default_tx_power = 4
max_connections = 10
profile_name_suffix = true

[storage]
enabled = true
start_addr = 0xA0000
num_sectors = 32
clear_storage = false

[rmk]
num_ble_profiles = 10
max_combos = '''+str(max_combos)+'''
max_combo_keys = 4
max_morses = 8
max_morse_profiles = 8
max_patterns_per_key = 8
max_macros = 16
macro_space_size = 512
# Three 244-byte BLE notifications; Rynk must fit a full 512-byte macro plus framing.
rynk_buffer_size = 732
debounce_time = 20
split_central_sleep_timeout_seconds = 3600

[keymap]
layers = 12
''']
for name,orig,converted in layers:
    lines+=['[[keymap.layer]]\nname = '+q(name)+'\nkeys = """\n'+render(converted)+'\n"""\n']
lines+=[ '''[behavior.morse]
enable_flow_tap = false
prior_idle_time = "75ms"
normal_mode = true
hold_timeout = "200ms"
gap_timeout = "200ms"
morses = [
  { tap_actions = ["Q", "Q", "TO(3)"], hold_actions = ["Q", "Q", "TO(3)"], profile = "Dance" },
  { tap_actions = ["RShift", "TO(0)"], hold_actions = ["RShift", "TO(0)"], profile = "Dance" },
]

[behavior.morse.profiles]
HRM = { enable_flow_tap = true, normal_mode = true, hold_timeout = "200ms", quick_tap_timeout = "200ms" }
Direct = { hold_on_other_press = true, enable_flow_tap = false, hold_timeout = "200ms" }
TapPreferred = { normal_mode = true, enable_flow_tap = false, hold_timeout = "200ms", quick_tap_timeout = "0ms" }
Dance = { normal_mode = true, enable_flow_tap = false, gap_timeout = "200ms", hold_timeout = "200ms" }

[behavior.combo]
# ZMK has per-chord timing; RMK has one global window.
timeout = "50ms"
prior_idle_time = "125ms"
combos = [
''']
for name,li,a,out in combos:
    lines+=[f'  {{ actions = {q(a)}, output = {q(out)}, layer = {li} }}, # {name}\n']
lines += [']\n']
for macro in (["End","Enter"],["WM(Right,LCtrl)"],["WM(A,LCtrl)","Delete"]):
    lines += ["\n[[behavior.macro.macros]]\noperations = [\n"]
    lines += ['  { operation = "tap", keycode = '+q(a)+' },\n' for a in macro]
    lines += [']\n']
output="\n".join(lines)
# Standard-library parse plus exact layout and count checks.
d=tomllib.loads(output)
assert d["layout"]["rows"]==len(rows) and d["layout"]["cols"]==len(cols)
assert len(d["keymap"]["layer"])==12
assert len(d["behavior"]["combo"]["combos"])==len(combos)
def count(s):
    return len(re.findall(r'\S+',s))
for layer in d["keymap"]["layer"]:
    assert count(layer["keys"])==42
assert len(d["behavior"]["morse"]["morses"])==2
(ROOT/"keyboard.toml").write_text(output)
diff=[{"layer":name,"index":i,"position":positions[i],"source":b,"rmk":v}
      for name,original,converted in layers for i,(b,v) in enumerate(zip(original,converted))]
(ROOT/"migration.json").write_text(json.dumps({"source":"WaylonWalker/zmk-config-42block","matrix":{"rows":rows,"cols":cols,"positions":positions},
    "layers":diff,"combos":audit,"emitted_combo_count":len(combos),"unsupported_keys":sorted(UNSUPPORTED)},indent=2)+"\n")
print(f"{len(layers)} layers x 42 = {len(diff)} bindings; {len(audit)} source combos, {len(combos)} RMK layer-specific combos; {sum(bool(a['enabled_layers']) for a in audit)} source combos represented.")
print("No-op substitutions:", [(d['layer'],d['index'],d['source']) for d in diff if d['rmk']=="No"])
