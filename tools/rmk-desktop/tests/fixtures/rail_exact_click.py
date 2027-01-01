#!/usr/bin/env python3
"""Actual left rail OCR locator for synthetic native QA; never guesses clicks."""
import csv,io,subprocess,sys,os,time
from collections import defaultdict
window,image,phrase=sys.argv[1:]; wanted=phrase.casefold().split()
for attempt in range(3):
    subprocess.run(["import","-window",window,image],check=True)
    width,height=map(int,subprocess.check_output(["identify","-format","%w %h",image]).split())
    assert width>=204 and height>=520
    # Short tiles avoid losing selected green cards within the differently
    # colored full height rail; exact visible text only.
    for y in [45]+list(range(85,height-100,60)):
        h=min(240,height-y)
        if h<60:continue
        for invert in [False,True]:
            data=subprocess.check_output(["convert",image,"-crop",f"204x{h}+0+{y}","+repage","-resize","500%","-colorspace","Gray",*(["-negate"] if invert else []),"-contrast-stretch","3%x3%","png:-"])
            out=subprocess.check_output(["tesseract","stdin","stdout","--psm","11","tsv"],input=data,stderr=subprocess.DEVNULL,env={**os.environ,"OMP_THREAD_LIMIT":"1"}).decode()
            lines=defaultdict(list)
            for r in csv.DictReader(io.StringIO(out),delimiter="\t"):
                if r.get("level")=="5" and r.get("text","").strip():lines[tuple(r[k] for k in ("block_num","par_num","line_num"))].append(r)
            hits=[]
            for line in lines.values():
                for i in range(len(line)-len(wanted)+1):
                    words=line[i:i+len(wanted)]
                    if [r["text"].strip().casefold() for r in words]!=wanted: continue
                    x0=min(int(r["left"]) for r in words);x1=max(int(r["left"])+int(r["width"]) for r in words)
                    y0=min(int(r["top"]) for r in words);y1=max(int(r["top"])+int(r["height"]) for r in words)
                    hits.append((round((x0+x1)/10),y+round((y0+y1)/10)))
            if len(hits)==1:
                x,cy=hits[0]
                print("Click exact rendered rail",phrase,x,cy)
                subprocess.run(["xdotool","mousemove","--window",window,str(x),str(cy),"click","1"],check=True)
                sys.exit(0)
    time.sleep(.3)
raise SystemExit("No exact rendered rail control: "+phrase)
