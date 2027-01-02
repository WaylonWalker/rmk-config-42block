#!/usr/bin/env python3
"""Find a real synthetic 1u key face; never click an unchecked coordinate."""
import sys,subprocess,io,os
from PIL import Image
from collections import deque
win,filename,expected=sys.argv[1:]
subprocess.run(["import","-window",win,filename],check=True)
im=Image.open(filename).convert("RGB")
w,h=im.size
# Graphite keycap fills, normal or selected. The synthetic fixture's single
# 72px-pitch 1u cap is ~65px, unlike the 56px contextual inspector cap.
colors={(41,43,46),(53,59,36)}
pix=im.load()
points={(x,y) for y in range(95,h-25) for x in range(w//5,w-12) if pix[x,y] in colors}
matches=[]
while points:
    first=points.pop(); queue=deque([first]);x0=x1=first[0];y0=y1=first[1]
    while queue:
        x,y=queue.popleft();x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y)
        for p in ((x+1,y),(x-1,y),(x,y+1),(x,y-1)):
            if p in points:points.remove(p);queue.append(p)
    if not (57<=x1-x0+1<=72 and 57<=y1-y0+1<=72):continue
    cx=(x0+x1)//2;cy=(y0+y1)//2
    crop=im.crop((cx-20,cy-18,cx+20,cy+18)).resize((240,216)).convert("L")
    from PIL import ImageOps
    crop=ImageOps.invert(crop);b=io.BytesIO();crop.save(b,format="PNG")
    text=subprocess.check_output(["tesseract","stdin","stdout","--psm","10"],input=b.getvalue(),stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode().strip()
    if text==expected:matches.append((cx,cy,x0,y0,x1,y1))
if len(matches)!=1:raise SystemExit(f"Expected unique actual {expected} key face, found {matches}")
x,y,*box=matches[0];print(f"Click exact rendered key {expected} at {x},{y}, observed face {box}")
subprocess.run(["xdotool","mousemove","--window",win,str(x),str(y)],check=True)
import time
time.sleep(.15)
subprocess.run(["xdotool","mousedown","1"],check=True);time.sleep(.16);subprocess.run(["xdotool","mouseup","1"],check=True)
