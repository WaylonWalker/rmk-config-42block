#!/usr/bin/env python3
"""Explicit CI-only route CLI fixture. No devices, owner socket, or writes."""
import json
import os
from pathlib import Path
import sys

args = sys.argv[1:]
log_path=os.environ.get("TMK_TRAINING_FIXTURE_LOG")
if log_path:
    with open(log_path,"a",encoding="utf-8") as log:
        log.write(json.dumps(args)+"\n")
if args == ["schema", "--json"]:
    print(json.dumps({"schema":"tmk.agent.command-registry.v1","operations":[
        {"id":"find","argv":["tmk","find","--profile","ID","--query","TEXT","--json"],
         "optional_flags":["--paths","--gesture tap|hold"],"access":"sensitive-read","scope":"enrolled-profile"}],
        "unavailable":[],"unimplemented":[]}))
    raise SystemExit(0)

required = ["find", "--profile", "board-0123456789ab", "--layer"]
if args[:4] != required or "--paths" not in args or "--json" not in args:
    raise SystemExit("training fixture accepts only one exact read-only route request")
layer = int(args[4])
row = int(args[6])
col = int(args[8])
if layer != 1:
    print(json.dumps({"matches":[],"path_model":{"status":"candidate_model"}}))
    raise SystemExit(0)

keys = json.loads(Path(__file__).with_name("42-source-layout.json").read_text())["variants"][0]["keys"]
names = ["Base", "Symbols", "Numpad"]
def describe(index, source, label):
    key = keys[index]
    return {"row":key["row"],"col":key["col"],"layer":source,"layer_name":names[source],"label":label,
            "rect":key["rect"],"r":key.get("r",0),"rect2":key.get("rect2")}

target = {"row":row,"col":col,"layer":1,"layer_name":"Symbols","label":"Single(Key(Hid(Enter)))",
          "rect":{"x":0,"y":0,"w":1,"h":1},"r":0,"rect2":None}
def route(index):
    setup = describe(index, 0, "Single(LayerOn(1))")
    steps = [
        {"gesture":"hold","activates_layer":1,"builtin_tri":False,"key":setup},
        {"gesture":"press_release","key":target,"complete_target_before_setup_release":True},
        {"gesture":"release","key":setup,"layer_was_cleared":False},
    ]
    return {"status":"candidate","physically_verified":False,"start_layer":0,"active_layers_at_binding":[0,1],
            "persistent_layers_after_target":[],"assumptions":["Start with only the reported default layer active."],"steps":steps}

paths = [route(0), route(1)]
print(json.dumps({"schema":1,"total":1,"matches":[{"layer":1,"layer_name":"Symbols","row":row,"col":col,
    "label":"Single(Key(Hid(Enter)))","access_path":paths[0],"access_paths":paths}],
    "path_model":{"schema":1,"status":"candidate_model","default_layer":0,"physically_verified":False,
                   "max_alternatives":3,"bounded":False,"searched_states":5,"resolutions":210}}))
