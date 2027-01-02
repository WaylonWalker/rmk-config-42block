#!/usr/bin/env python3
"""Click one exact rendered Graphite primary button, not body copy."""
import sys,subprocess,io,os,time
from PIL import Image
from collections import deque
win,filename,expected,*options=sys.argv[1:]
if options not in ([],["--observe-only"],["--observe-only","--all-width"]):raise SystemExit("Unexpected fixture option")
subprocess.run(["import","-window",win,filename],check=True)
im=Image.open(filename).convert("RGB");w,h=im.size;pix=im.load()
points={(x,y) for y in range(45,h) for x in range(0 if "--all-width" in options else w//5,w) if pix[x,y]==(213,242,90)}
matches=[]
while points:
    first=points.pop();q=deque([first]);x0=x1=first[0];y0=y1=first[1]
    while q:
        x,y=q.popleft();x0=min(x0,x);x1=max(x1,x);y0=min(y0,y);y1=max(y1,y)
        for p in [(x+1,y),(x-1,y),(x,y+1),(x,y-1)]:
            if p in points:points.remove(p);q.append(p)
    if not (45<=x1-x0+1<=210 and 18<=y1-y0+1<=60):continue
    crop=im.crop((x0+3,y0+2,x1-2,y1-1)).resize(((x1-x0-5)*5,(y1-y0-3)*5)).convert("L")
    buf=io.BytesIO();crop.save(buf,format="PNG")
    t=subprocess.check_output(["tesseract","stdin","stdout","--psm","7"],input=buf.getvalue(),stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode().strip()
    if t==expected:matches.append((x0,y0,x1,y1))
if len(matches)!=1:raise SystemExit(f"Expected one actual filled primary {expected}, found {matches}")
x0,y0,x1,y1=matches[0];x=(x0+x1)//2;y=(y0+y1)//2
print(f"Verified exact primary {expected} in actual bounds {matches[0]}")
if options:sys.exit(0)
print("Clicking once")
subprocess.run(["xdotool","mousemove","--window",win,str(x),str(y)],check=True);time.sleep(.15)
subprocess.run(["xdotool","mousedown","1"],check=True);time.sleep(.16);subprocess.run(["xdotool","mouseup","1"],check=True)
