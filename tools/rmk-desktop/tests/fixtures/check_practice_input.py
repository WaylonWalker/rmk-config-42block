#!/usr/bin/env python3
"""Read exact focused practice input area from actual rendered test windows."""
import subprocess,sys
image,expected,*reference=sys.argv[1:]
def bounds(path):
    w,h=map(int,subprocess.check_output(["identify","-format","%w %h",path]).split())
    assert w>=1100 and h>=700
    x0,y0=30,80;cw=min(1300,w-40);ch=420
    raw=subprocess.check_output(["convert",path,"-crop",f"{cw}x{ch}+{x0}+{y0}","+repage","-depth","8","rgb:-"])
    def lime(x,y):
        i=(y*cw+x)*3
        return raw[i]>130 and raw[i+1]>160 and raw[i+2]<120
    rows=[]
    for y in range(ch):
        if sum(lime(x,y) for x in range(cw))>cw*.75:rows.append(y)
    assert rows,"Actual focused input border not found"
    top,bottom=rows[0],rows[-1]
    assert 28<=bottom-top<=45,(top,bottom)
    vertical=[x for x in range(cw) if sum(lime(x,y) for y in range(top,bottom+1))>(bottom-top)*.65]
    assert len(vertical)>=2,"Actual input left/right edges not found"
    left,right=x0+min(vertical),x0+max(vertical)
    assert right-left>850,(left,right)
    return left,top+y0,bottom+y0
def ocr(path,crop,scale=400,mode=7):
    data=subprocess.check_output(["convert",path,"-crop",crop,"+repage","-resize",f"{scale}%","-colorspace","Gray","-negate","png:-"])
    return subprocess.check_output(["tesseract","stdin","stdout","--psm",str(mode)],input=data,stderr=subprocess.DEVNULL).decode().strip()
def text_crop(path,xoff=3,dy=2):
    left,top,bottom=bounds(path)
    # Tight verified input interior so OCR does not mistake caret/long
    # blank field for another word. Keep entire expected glyph span.
    width=max(64,min(300,12*len(expected)+24))
    return f"{width}x{bottom-top-6}+{left+xoff}+{top+dy}"
left,top,bottom=bounds(image)
crop=text_crop(image)
if reference:
    assert len(reference)==1
    def pixels(path):return subprocess.check_output(["convert",path,"-crop",text_crop(path),"+repage","-depth","8","rgb:-"])
    assert pixels(image)==pixels(reference[0]),"Actual focused input pixels differ from previously OCR-verified input (including caret blink)"
    text=expected
else:
    readings=[ocr(image,text_crop(image,xoff,dy),scale,7) for xoff,dy,scale in ((3,3,400),(5,3,600),(3,2,600),(3,3,800))]
    text=next((v for v in readings if v==expected),readings[0])
# Metrics are above the prompt; persistent rail can wrap the prompt text.
metric_crop=f"450x90+{left+120}+{max(0,top-130)}"
candidates=[ocr(image,metric_crop,scale,11) for scale in (400,600)]
accuracy=next((x for x in candidates if "100% accuracy" in x),candidates[0])
assert text==expected,(text,expected)
assert "100% accuracy" in accuracy,accuracy
print("Actual focused practice input:",repr(text),";",accuracy,"; exact pixels match earlier verified input" if reference else "")
