#!/usr/bin/env python3
"""Exact fixture button row OCR; never click explanatory prose."""
import csv, io, pathlib, subprocess, sys
from PIL import Image, ImageOps
image=Image.open(sys.argv[1])
assert image.size==(1280,900),image.size
# Exact integrated archive screenshot: both adjacent controls are visible.
# Require their full rendered labels in measured interior crops before clicking.
def exact_crop(coords, expected):
    crop=image.crop(coords).convert("L")
    for scale in (4,5,6):
        for negate in (False,True):
            im=crop.resize((crop.width*scale,crop.height*scale))
            if negate:im=ImageOps.invert(im)
            buf=io.BytesIO();im.save(buf,format="PNG")
            output=subprocess.run(["tesseract","stdin","stdout","--psm","7"],input=buf.getvalue(),capture_output=True,check=True).stdout.decode().strip()
            if output.casefold()==expected.casefold():return True
    return False
if exact_crop((40,230,102,253),"Refresh") and exact_crop((117,229,205,252),"Open editor"):
    x,y=71,241
    pathlib.Path(sys.argv[2]).write_text(f"{x} {y}\n")
    print(f"Exact Refresh control at {x},{y}; adjacent Open editor independently verified")
    subprocess.run(["xdotool","mousemove",str(x),str(y),"click","1"],check=True)
    sys.exit(0)
crop=image.crop((10,150,310,430)).convert("L")
for scale in (3,4):
    for negate in (False,True):
        im=crop.resize((crop.width*scale,crop.height*scale))
        if negate: im=ImageOps.invert(im)
        buf=io.BytesIO();im.save(buf,format="PNG")
        tsv=subprocess.run(["tesseract","stdin","stdout","--psm","11","tsv"],input=buf.getvalue(),capture_output=True,check=True).stdout.decode()
        rows=list(csv.DictReader(io.StringIO(tsv),delimiter="\t"))
        def word(name):
            out=[]
            for r in rows:
                if r["text"].strip().casefold()==name:
                    x,y,w,h=map(int,(r["left"],r["top"],r["width"],r["height"]))
                    if w>0 and h>0:out.append((10+(x+w/2)/scale,150+(y+h/2)/scale))
            return out
        candidates=[]
        for refresh in word("refresh"):
            for op in word("open"):
                for editor in word("editor"):
                    if refresh[0]<op[0]<editor[0] and abs(refresh[1]-op[1])<18 and abs(op[1]-editor[1])<12:
                        candidates.append(refresh)
        candidates=list(set(candidates))
        if len(candidates)==1:
            x,y=map(round,candidates[0]); assert 25<=x<=145 and 174<=y<=405,(x,y)
            pathlib.Path(sys.argv[2]).write_text(f"{x} {y}\n")
            print(f"Exact Refresh control at {x},{y}; row also contains Open editor")
            subprocess.run(["xdotool","mousemove",str(x),str(y),"click","1"],check=True)
            sys.exit(0)
raise SystemExit("Could not uniquely locate rendered Refresh/Open editor control row")
