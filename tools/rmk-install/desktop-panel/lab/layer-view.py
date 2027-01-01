"""Read-only layer presentation experiment; internal projected snapshots only.

No transport, owner, process, file, mutation, or CLI entry point. The caller
must have already obtained identity-checked status and layout on an explicit
user request; age is measured locally, never trusted from device fields.
"""
import re

MAX_AGE_MS=4000
PROFILE=re.compile(r"(?:default|board-[0-9a-f]{12})")

def integer(value,ceiling):
    return type(value) is int and 0<=value<=ceiling

def printable(value,limit=128):
    return isinstance(value,str) and 1<=len(value)<=limit and value.isprintable()

def present(status,layout,target,*,age_ms,trainer):
    out={"schema":1,"access":"read-only","active":None,"default":None,
         "requested":None,"physical_guide":[], "physically_verified":False,
         "can_change_default":False,"can_set_active_layer":False,"can_set_fork":False,
         "reason":"Fresh selected-owner layout unavailable"}
    if not isinstance(status,dict) or status.get("schema")!=1 or type(status.get("schema")) is not int:
        return out
    if (status.get("connected") is not True or status.get("error_present") is not False
        or status.get("transport") not in ("usb","ble") or not integer(status.get("session_generation"),2**64-1)
        or not printable(status.get("device")) or not isinstance(status.get("profile_id"),str)
        or not PROFILE.fullmatch(status["profile_id"]) or not integer(age_ms,MAX_AGE_MS)):
        out["reason"]="Selected board disconnected, stale or unavailable";return out
    active=status.get("layer")
    if integer(active,255):
        name=status.get("layer_name")
        out["active"]={"index":active,"name":name if printable(name) else f"Layer {active}"}
    if (not isinstance(layout,dict) or layout.get("schema")!=1 or type(layout.get("schema")) is not int
        or layout.get("access")!="read-only" or layout.get("connected") is not True
        or layout.get("binding_labels_are_display_only") is not True
        or any(layout.get(k)!=status[k] for k in ("device","profile_id","transport","session_generation"))
        or not integer(layout.get("session_generation"),2**64-1)):
        return out
    km=layout.get("keymap"); model=layout.get("route_model"); physical=layout.get("layout")
    if not all(isinstance(v,dict) for v in (km,model,physical)):return out
    caps=layout.get("capabilities")
    rows,cols,count=[km.get(k) for k in ("rows","cols","layers")]
    if not all(type(v) is int and 1<=v<=255 for v in (rows,cols,count)) or rows*cols*count>16384:return out
    if not isinstance(caps,dict) or any(type(caps.get(k)) is not int or caps[k]!=v
            for k,v in (("num_rows",rows),("num_cols",cols),("num_layers",count))):return out
    names,bindings,keys,kinds=km.get("layer_names"),km.get("binding_labels"),physical.get("keys"),model.get("kinds")
    if (model.get("schema")!=1 or type(model.get("schema")) is not int
        or not isinstance(names,list) or len(names)!=count or not all(printable(n) for n in names)
        or not isinstance(keys,list) or not 0<len(keys)<=min(rows*cols,256)
        or not isinstance(bindings,list) or len(bindings)!=count
        or not all(isinstance(row,list) and len(row)==len(keys) and all(printable(n,512) for n in row) for row in bindings)
        or not isinstance(kinds,list) or len(kinds)!=count
        or not all(isinstance(row,list) and len(row)==len(keys) and all(isinstance(a,dict) for a in row) for row in kinds)):return out
    positions=set()
    for key in keys:
        if not isinstance(key,dict) or not integer(key.get("row"),rows-1) or not integer(key.get("col"),cols-1):return out
        pos=(key["row"],key["col"])
        if pos in positions or not all(k in key for k in ("rect","r","rect2")):return out
        positions.add(pos)
    default=model.get("default_layer")
    if not integer(default,count-1):return out
    out["default"]={"index":default,"name":names[default],"source":"reported default; not flash durability proof"}
    if not integer(active,count-1):
        out["active"]=None
        out["reason"]="Current reported layer outside selected layout";return out
    out["active"]={"index":active,"name":names[active]}
    if target is None:
        out["reason"]="Active and reported default are separate read-only values";return out
    if not integer(target,count-1):
        out["reason"]="Target outside selected layout";return out
    out["requested"]={"index":target,"name":names[target]}
    if target==active:
        out["reason"]="Target is already the reported active layer";return out
    if active!=default:
        out["reason"]="Return to the reported default before asking for a physical key candidate";return out
    if target<default:
        out["reason"]="A hold below the default is not a verified change of current layer";return out
    # Reuse the actual existing typed route trainer, not a second firmware model.
    # Direct activations are searched first; a multi-hold route must have the
    # requested layer as the highest active at the binding and only temporary
    # hold setup actions. Toggle/one-shot paths are deliberately not offered here.
    try:
        direct=trainer.find_bindings(layout,None,str(default),None,None,256,to_layer=str(target))
        for m in direct["matches"]:
            d=m["direct_layer_access"]
            if d["gesture"] in ("hold","hold_wait_for_resolution"):
                out["physical_guide"]=[{"gesture":d["gesture"],"row":m["row"],"col":m["col"],"from_layer":m["layer"],"label":m["label"],"activates_layer":target}]
                break
        if not out["physical_guide"]:
            found=trainer.find_bindings(layout,None,str(target),None,None,256)
            trainer.add_access_paths(layout,found,None)
            candidates=[]
            for m in found["matches"]:
                for route in m.get("access_paths",[]):
                    if (route.get("status")!="candidate" or route.get("start_layer")!=default
                        or route.get("persistent_layers_after_target")!=[]
                        or not route.get("active_layers_at_binding") or max(route["active_layers_at_binding"])!=target):continue
                    setup=[]
                    for step in route.get("steps",[]):
                        if step.get("complete_target_before_setup_release") is True:break
                        if step.get("gesture") not in ("hold","hold_wait_for_layer"):setup=[];break
                        key=step["key"]
                        setup.append({"gesture":"hold_wait_for_resolution" if step["gesture"]=="hold_wait_for_layer" else "hold",
                            "row":key["row"],"col":key["col"],"from_layer":key["layer"],"label":key["label"],"activates_layer":step["activates_layer"]})
                    if setup:candidates.append(setup)
            if candidates:out["physical_guide"]=min(candidates,key=lambda x:(len(x),[(k["row"],k["col"]) for k in x]))
    except (ValueError,TypeError,KeyError,IndexError,AttributeError):
        out["physical_guide"]=[]
    if out["physical_guide"]:
        out["reason"]="Candidate only: begin with default alone, hold indicated physical keys in order, release in reverse when finished"
    else:
        out["reason"]="No hold-only candidate in the bounded trainer; open Workbench layer trainer for other gestures"
    return out
