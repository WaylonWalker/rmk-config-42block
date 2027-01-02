#!/usr/bin/env python3
"""Verify the actual highlighted proposed replacement cap after real keypress."""
import sys,subprocess,io,os
from PIL import Image,ImageOps
from collections import deque
path,expected=sys.argv[1:];im=Image.open(path).convert("RGB");w,h=im.size;pix=im.load()
points={(x,y) for y in range(70,h-60) for x in range(w//5,w-10) if pix[x,y]==(53,59,36)}
matches=[]
while points:
 p=points.pop();q=deque([p]);x0=x1=p[0];y0=y1=p[1]
 while q:
  x,y=q.popleft();x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y)
  for p in [(x+1,y),(x-1,y),(x,y+1),(x,y-1)]:
   if p in points:points.remove(p);q.append(p)
 if not(73<=x1-x0+1<=84 and 48<=y1-y0+1<=60):continue
 cx=(x0+x1)//2;cy=(y0+y1)//2
 crop=ImageOps.invert(im.crop((cx-20,cy-20,cx+20,cy+20)).resize((240,240)).convert("L"))
 buf=io.BytesIO();crop.save(buf,format="PNG")
 t=subprocess.check_output(["tesseract","stdin","stdout","--psm","10"],input=buf.getvalue(),stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode().strip()
 if t==expected:matches.append((x0,y0,x1,y1))
assert len(matches)==1, f"Expected unique proposed {expected}, found {matches}"
print("Verified actual captured replacement",expected,matches[0])
