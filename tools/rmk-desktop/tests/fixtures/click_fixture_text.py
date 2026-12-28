#!/usr/bin/env python3
"""Locate a rendered egui button from an actual CI window screenshot."""
import csv
import io
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

window, image, phrase = sys.argv[1:]
subprocess.run(["import","-window",window,image],check=True)
# OCR is only a test locator. The original rendered PNG is retained unchanged.
wanted=phrase.lower().split()
seen=[]
for invert in [False,True]:
    pixels = subprocess.check_output(["convert",image,"-resize","200%","-colorspace","Gray",*(["-negate"] if invert else []),"png:-"])
    tsv = subprocess.check_output(["tesseract","stdin","stdout","--psm","11","tsv"],input=pixels,stderr=subprocess.DEVNULL).decode()
    lines = defaultdict(list)
    for row in csv.DictReader(io.StringIO(tsv),delimiter="\t"):
        if row["text"].strip():
            lines[tuple(row[k] for k in ("block_num","par_num","line_num"))].append(row)
    seen.extend(" ".join(x["text"] for x in line) for line in lines.values())
    for words in lines.values():
        for i in range(len(words)-len(wanted)+1):
            group=words[i:i+len(wanted)]
            if [x["text"].strip().lower() for x in group] != wanted:
                continue
            x0=min(int(x["left"]) for x in group);x1=max(int(x["left"])+int(x["width"]) for x in group)
            y0=min(int(x["top"]) for x in group);y1=max(int(x["top"])+int(x["height"]) for x in group)
            subprocess.run(["xdotool","mousemove","--window",window,str((x0+x1)//4),str((y0+y1)//4),"click","1"],check=True)
            print("Clicked rendered",phrase)
            sys.exit(0)
raise SystemExit("Could not locate "+phrase+"; OCR: "+str(seen))
