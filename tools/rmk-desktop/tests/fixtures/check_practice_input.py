#!/usr/bin/env python3
"""Read exact focused practice input area from an actual rendered test window."""
import subprocess,sys
image,expected=sys.argv[1:]
w,h=map(int,subprocess.check_output(["identify","-format","%w %h",image]).split())
assert w>=1100 and h>=700
x0,y0=30,80
cw=min(1300,w-40);ch=340
raw=subprocess.check_output(["convert",image,"-crop",f"{cw}x{ch}+{x0}+{y0}","+repage","-depth","8","rgb:-"])
rows=[]
for y in range(ch):
    row=raw[y*cw*3:(y+1)*cw*3]
    count=sum(1 for i in range(0,len(row),3) if row[i]>130 and row[i+1]>160 and row[i+2]<120)
    if count>cw*0.75:rows.append(y+y0)
assert rows, "Actual focused input border not found"
top=rows[0];bottom=rows[-1]
assert 28<=bottom-top<=45,(top,bottom)
def ocr(crop):
    data=subprocess.check_output(["convert",image,"-crop",crop,"+repage","-resize","400%","-colorspace","Gray","-negate","png:-"])
    return subprocess.check_output(["tesseract","stdin","stdout","--psm","7"],input=data,stderr=subprocess.DEVNULL).decode().strip()
text=ocr(f"300x{bottom-top-2}+36+{top+1}")
accuracy=ocr(f"175x35+190+{top-82}")
assert text==expected,(text,expected)
assert "100% accuracy" in accuracy,accuracy
print("Actual focused practice input:",repr(text),";",accuracy)
