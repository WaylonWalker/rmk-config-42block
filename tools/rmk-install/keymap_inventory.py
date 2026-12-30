"""Pure inventory projection for a verified pinned RMK serde keymap.

No I/O, no protocol calls, no display string parsing. Caller must verify
enrolled owner identity, dimensions and actual default physical positions.
Pinned RMK 357ec559547a709292ce95663c8834aefffebd3c action/{mod,key_action}.rs.
"""
from collections import Counter

LAYER_FIELDS = frozenset((
    "LayerOn", "LayerOnWithModifier", "LayerOff", "LayerToggle",
    "DefaultLayer", "LayerToggleOnly", "OneShotLayer", "PersistentDefaultLayer",
))
LIMITATIONS = [
    "Counts are exact only for explicit KeyAction::No and Transparent on the reported physical positions; No does not mean a layer is free.",
    "References are direct syntactic bindings, not proof of activation or execution. Built-in tri-layer, Morse, combos, forks, encoder and touch mappings can add references outside this projection.",
    "Firmware-declared macro capacity is not occupancy, remaining bytes, or a writable-slot guarantee. No macro contents were requested.",
]


def uint(value, maximum):
    return type(value) is int and 0 <= value <= maximum


def variant(value):
    if isinstance(value, dict) and len(value) == 1:
        return next(iter(value.items()))
    return None, None


def classify(value):
    """Return (kind, direct Action children, unresolved indirect behavior)."""
    if value == "No":
        return "no", (), False
    if value == "Transparent":
        return "transparent", (), False
    name, payload = variant(value)
    if name in ("Single", "Tap"):
        return "assigned", ((name, payload),), False
    if name == "TapHold" and isinstance(payload, list) and len(payload) == 3 and uint(payload[2], 255):
        return "assigned", (("TapHold.tap",payload[0]), ("TapHold.hold",payload[1])), False
    if name == "Sticky" and isinstance(payload, list) and len(payload) == 2 and uint(payload[1], 255):
        return "assigned", (("Sticky",payload[0]),), False
    if name == "Morse" and uint(payload,255):
        return "assigned", (), True
    return "unknown", (), True


def references(action, layers, max_macros):
    """Yield only bounded explicit layer and macro references, with no payload."""
    if action in ("TriLayerLower", "TriLayerUpper"):
        return (), "builtin_tri_layer"
    name, payload = variant(action)
    if name == "LayerOnWithModifier":
        if not isinstance(payload, list) or len(payload) != 2:
            return (), "invalid_reference"
        payload = payload[0]
    if name in LAYER_FIELDS:
        if uint(payload, layers-1):
            return (("layer",name,payload),), None
        return (), "invalid_reference"
    if name == "TriggerMacro":
        if uint(payload, max_macros-1):
            return (("macro",name,payload),), None
        return (), "invalid_reference"
    return (), None


def project_inventory(actions, keys, rows, cols, layers, max_macros, macro_space_size):
    if not all(uint(n,255) and n>0 for n in (rows,cols,layers)) or rows*cols*layers>16384:
        raise ValueError("Unsupported dimensions")
    if not uint(max_macros,255) or not uint(macro_space_size,65535):
        raise ValueError("Invalid declared macro capacity")
    if not isinstance(actions,list) or len(actions)!=rows*cols*layers:
        raise ValueError("Incomplete keymap")
    if not isinstance(keys,list) or not 0<len(keys)<=rows*cols:
        raise ValueError("Missing physical key positions")
    positions=set()
    for key in keys:
        if not isinstance(key,dict) or not uint(key.get("row"),rows-1) or not uint(key.get("col"),cols-1):
            raise ValueError("Invalid physical position")
        pos=(key["row"],key["col"])
        if pos in positions:
            raise ValueError("Duplicate physical position")
        positions.add(pos)
    output_layers=[]
    all_refs={"layer":Counter(),"macro":Counter()}
    for layer in range(layers):
        counts={"no":0,"transparent":0,"assigned":0,"unknown":0}
        flags={"unresolved_indirect_bindings":0,"builtin_tri_layer_actions":0,"invalid_references":0}
        refs=Counter()
        for row,col in sorted(positions):
            kind,children,unresolved=classify(actions[(layer*rows+row)*cols+col])
            counts[kind]+=1
            flags["unresolved_indirect_bindings"]+=int(unresolved)
            for role,action in children:
                found,flag=references(action,layers,max_macros)
                if flag=="builtin_tri_layer":
                    flags["builtin_tri_layer_actions"]+=1
                elif flag=="invalid_reference":
                    flags["invalid_references"]+=1
                for target_kind,name,index in found:
                    refs[(target_kind,name,index,role)]+=1
                    all_refs[target_kind][index]+=1
        output_layers.append({"layer":layer,"physical_key_count":len(positions),"counts":counts,
            **flags,"direct_references":[{"target":target,"action":name,"index":index,"role":role,"occurrences":count}
                for (target,name,index,role),count in sorted(refs.items())]})
    return {"schema":1,"scope":"physical_keymap_only","compiled_layer_count":layers,
        "physical_key_count_per_layer":len(positions),"layers":output_layers,
        "macro_capacity":{"declared_slots":max_macros,"declared_space_bytes":macro_space_size,
            "occupancy":None,"remaining_bytes":None,"contents_read":False,
            "directly_referenced_slots":sorted(all_refs["macro"])},
        "directly_referenced_layers":sorted(all_refs["layer"]),
        "free_layers":None,"limitations":LIMITATIONS.copy()}


def project_macro_references(actions, keys, rows, cols, layers, max_macros, macro_space_size, slot, limit=100):
    # Reuse the current inventory's physical geometry/dimension/type gates.
    if not uint(max_macros,255) or not uint(slot,max_macros-1) or not uint(limit,500) or limit==0:
        raise ValueError("Invalid explicit macro slot or result limit")
    project_inventory(actions,keys,rows,cols,layers,max_macros,macro_space_size)
    positions=sorted((k["row"],k["col"]) for k in keys)
    out=[];total=0
    for layer in range(layers):
        for row,col in positions:
            _,children,_=classify(actions[(layer*rows+row)*cols+col])
            for role,action in children:
                found,_=references(action,layers,max_macros)
                if ("macro","TriggerMacro",slot) in found:
                    total+=1
                    if len(out)<limit:
                        out.append({"layer":layer,"row":row,"col":col,"role":role})
    return {"schema":1,"scope":"physical_direct_macro_references","slot":slot,
            "declared_slots":max_macros,"compiled_layer_count":layers,"rows":rows,"columns":cols,
            "physical_key_count_per_layer":len(positions),"total":total,"truncated":total>len(out),
            "matches":out,"contents_read":False,"occupancy":None,"physically_verified":False,
            "device_writes":False,"limitations":LIMITATIONS.copy()}
