#!/usr/bin/env python3
"""Verify full six-cap challenge miniature and its exact visible caption."""
from PIL import Image, ImageOps
from collections import deque
from pathlib import Path
import io,json,subprocess,sys
im=Image.open(sys.argv[1]).convert("RGB")
want=tuple(map(int,sys.argv[2].split("x")))
assert im.size==want,(im.size,want)
px=im.load();region=(10,145,min(450,im.width),min(530,im.height-40))
def components(color):
    x0,y0,x1,y1=region
    remaining={(x,y) for y in range(y0,y1) for x in range(x0,x1) if px[x,y]==color}
    out=[]
    while remaining:
        seed=remaining.pop();q=deque([seed]);x0=x1=seed[0];y0=y1=seed[1];n=0
        while q:
            x,y=q.popleft();n+=1;x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y)
            for p in ((x+1,y),(x-1,y),(x,y+1),(x,y-1)):
                if p in remaining:remaining.remove(p);q.append(p)
        w=x1-x0+1;h=y1-y0+1
        if 30<=w<=85 and 30<=h<=85 and abs(w-h)<=2 and n>=0.85*w*h:out.append((x0,y0,x1,y1,n))
    return sorted(out)
normal=components((41,43,46));highlight=components((53,59,36))
matches=[]
for marked in highlight:
    x0,y0,x1,y1,_=marked
    w=x1-x0+1;h=y1-y0+1
    row=[r for r in normal if r[2]<x0 and abs(r[1]-y0)<=2 and abs(r[3]-y1)<=2 and abs(r[2]-r[0]+1-w)<=2 and r[4]>=0.97*w*h]
    if len(row)!=5:continue
    centers=[r[0] for r in row+[marked]]
    pitches=[b-a for a,b in zip(centers,centers[1:])]
    if min(pitches)>w and max(pitches)-min(pitches)<=2 and y0>region[1] and y1<region[3]-1:matches.append((row,marked))
assert len(matches)==1,("exact full challenge row not uniquely located",normal,highlight)
row,marked=matches[0]
caption=(10,marked[3]+4,min(550,im.width),min(marked[3]+60,im.height))
def read(region,exact):
    crop=im.crop(region).convert("L");seen=[]
    for scale in (3,4,5,6):
        for invert in (False,True):
            x=crop.resize((crop.width*scale,crop.height*scale))
            if invert:x=ImageOps.invert(x)
            buf=io.BytesIO();x.save(buf,format="PNG")
            t=subprocess.run(["tesseract","stdin","stdout","--psm","7"],input=buf.getvalue(),capture_output=True,check=True).stdout.decode().strip()
            seen.append(t)
            if exact(" ".join(t.casefold().split())):return t
    raise AssertionError((region,seen))
label=read(caption,lambda t:"required keys highlighted" in t and "device key positions" in t)
receipt={"dimensions":im.size,"ordinary_rectangles":row,"highlight_rectangle":marked,"caption_crop":caption,"caption":label}
Path(sys.argv[1]+".challenge.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("Verified full challenge row",json.dumps(receipt))
