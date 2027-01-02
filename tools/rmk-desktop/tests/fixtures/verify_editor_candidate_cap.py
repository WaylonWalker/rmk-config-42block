#!/usr/bin/env python3
"""Verify actual enclosed current/proposed replacement cap, not page text."""
import sys,subprocess,io,os
from PIL import Image,ImageOps
from collections import deque
path,expected,*flags=sys.argv[1:]
assert flags in ([],["--current"])
current=bool(flags)
im=Image.open(path).convert("RGB");w,h=im.size;pix=im.load()
fill=(28,30,33) if current else (53,59,36)
points={(x,y) for y in range(70,h-60) for x in range(w//6,w-10) if pix[x,y]==fill}
matches=[];seen=[]
def exact(box,psm,wanted):
    crop=im.crop(box)
    attempts=[]
    for factor,invert in [(6,True),(5,True),(6,False),(5,False)]:
        g=crop.resize((crop.width*factor,crop.height*factor)).convert("L")
        if invert:g=ImageOps.invert(g)
        buf=io.BytesIO();g.save(buf,format="PNG")
        t=subprocess.check_output(["tesseract","stdin","stdout","--psm",str(psm)],input=buf.getvalue(),stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode().strip()
        attempts.append(t)
        if t==wanted:return True,attempts
    return False,attempts
while points:
 p=points.pop();q=deque([p]);x0=x1=p[0];y0=y1=p[1]
 while q:
  x,y=q.popleft();x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y)
  for p in [(x+1,y),(x-1,y),(x,y+1),(x,y-1)]:
   if p in points:points.remove(p);q.append(p)
 if not(73<=x1-x0+1<=84 and 48<=y1-y0+1<=60):continue
 cx=(x0+x1)//2;cy=(y0+y1)//2
 face,text=exact((cx-20,cy-20,cx+20,cy+20),10,expected)
 if not face:seen.append((x0,y0,x1,y1,text));continue
 if current:
    label,labeltext=exact((x0-5,y0-27,x0+125,y0-5),7,"CURRENT ACTION")
    if not label:
       label,labeltext2=exact((x0-8,y0-30,x0+112,y0-5),7,"CURRENT ACTION")
       labeltext+=labeltext2
    if not label:seen.append((x0,y0,x1,y1,text,labeltext));continue
 matches.append((x0,y0,x1,y1))
assert len(matches)==1, f"Expected unique {'current' if current else 'proposed'} {expected}, found {matches}; observed {seen}"
print("Verified actual", "current action" if current else "captured replacement",expected,matches[0])
