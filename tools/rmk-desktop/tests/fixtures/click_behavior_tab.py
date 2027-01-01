#!/usr/bin/env python3
"""Strict rendered Behavior tab locator for measured 1280x900 fixture."""
import io,subprocess,sys
from PIL import Image,ImageOps
name=sys.argv[1]
boxes={"Macros":(89,95,136,111),"Morse":(154,95,194,111),"Sticky":(212,95,259,111),"Forks":(277,95,317,111)}
assert name in boxes
raw=subprocess.check_output(["import","-window","root","png:-"])
im=Image.open(io.BytesIO(raw));assert im.size==(1280,900),im.size
im.save(sys.argv[2]);box=boxes[name]
for scale in (5,6,8):
    p=im.crop(box).convert("L");p=ImageOps.invert(p.resize((p.width*scale,p.height*scale)))
    b=io.BytesIO();p.save(b,format="PNG")
    text=subprocess.check_output(["tesseract","stdin","stdout","--psm","7"],input=b.getvalue(),stderr=subprocess.DEVNULL).decode().strip()
    if text==name:
        x=(box[0]+box[2])//2;y=(box[1]+box[3])//2
        subprocess.run(["xdotool","mousemove",str(x),str(y),"click","1"],check=True)
        print("Clicked exact rendered tab",name,x,y);sys.exit(0)
raise SystemExit("Could not verify exact rendered tab "+name)
