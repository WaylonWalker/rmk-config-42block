#!/usr/bin/env python3
"""Locate a rendered egui button from an actual CI window screenshot."""
import csv
import io
import os
import json
import subprocess
import sys
from collections import defaultdict

window, image, phrase, *options = sys.argv[1:]
anchor=options[1].split() if len(options)==2 and options[0]=="--after-label" else []
popup=options[1] if len(options)==2 and options[0]=="--popup-from" else None
if options not in ([], ["--left-rail"], ["--exact-case"], ["--exact-line"]) and not (anchor or popup):
    raise SystemExit("Unsupported locator options")
subprocess.run(["import","-window",window,image],check=True)
# OCR is only a test locator. The original rendered PNG is retained unchanged.
exact=bool(anchor or popup) or options in (["--exact-case"],["--exact-line"])
exact_line=bool(popup) or options==["--exact-line"]
wanted=(phrase if exact else phrase.lower()).split()
seen=[]
crop=[]
origin=(0,0)
passes=[(2, 11, False), (2, 11, True), (2.5, 3, False), (2.5, 6, False)]
if options==["--left-rail"]:
    # Scope only the responsiveness fixture to the rendered management rail.
    # Keep the original screenshot and origin; still require the exact label.
    width, height = map(int, subprocess.check_output(["identify","-format","%w %h",image]).split())
    crop=["-crop",f"{width//5}x{height*2//5}+0+0","+repage"]
    passes=[(2, 11, True), (2, 11, False)]
if popup:
    # Scope to the opened combo menu, immediately below the previously OCR-located
    # control. A cropped popup prevents unrelated form labels matching the option.
    with open(popup+".click.json") as f:x,y=json.load(f)
    width,height=map(int,subprocess.check_output(["identify","-format","%w %h",image]).split())
    x0=max(0,x-12);y0=min(height-1,y+9)
    origin=(x0,y0)
    crop=["-crop",f"{min(95,width-x0)}x{min(530,height-y0)}+{x0}+{y0}","+repage"]
    passes=[(3,11,False),(3,11,True),(3,6,False),(3,6,True)]
for scale, mode, invert in passes:
    # A larger page layout pass recognizes dark text inside the lime action buttons.
    pixels = subprocess.check_output(["convert",image,*crop,"-resize",f"{scale * 100:g}%","-colorspace","Gray",*(["-negate"] if invert else []),"png:-"])
    tsv = subprocess.check_output(["tesseract","stdin","stdout","--psm",str(mode),"tsv"],input=pixels,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"} if options else None).decode()
    lines = defaultdict(list)
    for row in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
        if row["text"].strip():
            lines[tuple(row[k] for k in ("block_num","par_num","line_num"))].append(row)
    seen.extend(" ".join(x["text"] for x in line) for line in lines.values())
    for words in lines.values():
        if exact_line and len(words)!=len(wanted):continue
        for i in range(len(words)-len(wanted)+1):
            if anchor and (i<len(anchor) or [x["text"].strip().lower() for x in words[i-len(anchor):i]]!=[x.lower() for x in anchor]):continue
            group=words[i:i+len(wanted)]
            if [(x["text"].strip() if exact else x["text"].strip().lower()) for x in group] != wanted:
                continue
            x0=min(int(x["left"]) for x in group);x1=max(int(x["left"])+int(x["width"]) for x in group)
            y0=min(int(x["top"]) for x in group);y1=max(int(x["top"])+int(x["height"]) for x in group)
            x,y=round((x0+x1)/(2*scale))+origin[0],round((y0+y1)/(2*scale))+origin[1]
            with open(image+".click.json","w") as f:json.dump([x,y],f)
            subprocess.run(["xdotool","mousemove","--window",window,str(x),str(y),"click","1"],check=True)
            print("Clicked rendered",phrase)
            sys.exit(0)
raise SystemExit("Could not locate "+phrase+"; OCR: "+str(seen))
