#!/usr/bin/env python3
"""Read-only exact screenshot diagnostic. No app or device launched."""
from PIL import Image, ImageOps, ImageChops
from collections import deque
from pathlib import Path
import io,json,subprocess
OUT=Path("diagnostic");OUT.mkdir(exist_ok=True)
REF=Path("reference/batch-native-proof/physical/challenge-820x700.png")
FAILED=Path("failure/batch-native-proof/physical/challenge-820x700.png")
expected=(820,700)
box=(10,200,450,370)
colors={"ordinary":(41,43,46),"highlight":(53,59,36)}
def components(im,color):
    px=im.load();x0,y0,x1,y1=box
    remaining={(x,y) for y in range(y0,y1) for x in range(x0,x1) if px[x,y]==color}
    result=[]
    while remaining:
        first=remaining.pop();q=deque([first]);minx=maxx=first[0];miny=maxy=first[1];n=0
        while q:
            x,y=q.popleft();n+=1
            minx=min(minx,x);maxx=max(maxx,x);miny=min(miny,y);maxy=max(maxy,y)
            for k in ((x+1,y),(x-1,y),(x,y+1),(x,y-1)):
                if k in remaining:remaining.remove(k);q.append(k)
        w=maxx-minx+1;h=maxy-miny+1
        if 30<=w<=85 and 30<=h<=85 and n>=0.55*w*h:
            result.append({"bounds":[minx,miny,maxx,maxy],"pixels":n,"width":w,"height":h})
    return sorted(result,key=lambda c:c["bounds"][0])
def ocr(im,region):
    texts=[]
    crop=im.crop(region).convert("L")
    for scale in (3,4,5,6):
        for negate in (False,True):
            for psm in (7,6,11):
                x=crop.resize((crop.width*scale,crop.height*scale))
                if negate:x=ImageOps.invert(x)
                stream=io.BytesIO();x.save(stream,format="PNG")
                r=subprocess.run(["tesseract","stdin","stdout","--psm",str(psm)],input=stream.getvalue(),capture_output=True,check=True)
                texts.append({"scale":scale,"invert":negate,"psm":psm,"text":r.stdout.decode().strip()})
    return texts
report={}
for label,path in (("reference",REF),("failed",FAILED)):
    im=Image.open(path).convert("RGB")
    assert im.size==expected,(label,im.size)
    im.crop(box).save(OUT/f"{label}-challenge-crop.png")
    groups={k:components(im,v) for k,v in colors.items()}
    positions=sorted([c for v in groups.values() for c in v],key=lambda c:c["bounds"][0])
    top=max((c["bounds"][3] for c in positions),default=310)
    cap=(10,min(top+4,330),550,min(top+60,390))
    im.crop(cap).save(OUT/f"{label}-caption-crop.png")
    results=ocr(im,cap)
    (OUT/f"{label}-caption-ocr.json").write_text(json.dumps(results,indent=2))
    line=[x for x in results if "required keys highlighted" in " ".join(x["text"].lower().split())]
    report[label]={"size":list(im.size),"crop":box,"groups":groups,"caption_crop":cap,"caption_matches":line}
    print(label,json.dumps(report[label],indent=2))
a,b=report["reference"],report["failed"]
def matches(a,b):
    return len(a)==len(b) and all(all(abs(x-y)<=3 for x,y in zip(xa["bounds"],xb["bounds"])) and abs(xa["pixels"]-xb["pixels"])<=0.15*max(xa["pixels"],1) for xa,xb in zip(a,b))
same_geometry=(len(a["groups"]["ordinary"])==5 and len(a["groups"]["highlight"])==1 and all(matches(a["groups"][k],b["groups"][k]) for k in colors))
ref=Image.open(REF).convert("RGB").crop(box);fail=Image.open(FAILED).convert("RGB").crop(box)
diff=ImageChops.difference(ref,fail);diff.save(OUT/"pixel-difference.png")
report["comparison"]={"same_six_full_rectangular_fills":same_geometry,"exact_crop_pixel_match":diff.getbbox() is None,"difference_bbox":diff.getbbox(),"caption_exact_phrase":bool(b["caption_matches"]),"note":"This is deterministic pixel/semantic evidence only, no physical device or product execution. Inconclusive is HOLD, not pass."}
print("COMPARISON",json.dumps(report["comparison"]))
(OUT/"receipt.json").write_text(json.dumps(report,indent=2)+"\n")
