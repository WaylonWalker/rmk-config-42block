#!/usr/bin/env python3
"""Verify exact drafted glyph at earlier physical W position; no ambiguous A search."""
import json,subprocess,sys,time
window,origin,png=sys.argv[1:]
x,y=json.load(open(origin));subprocess.run(["import","-window",window,png],check=True)
assert 500<x<700 and 285<y<500
pixels=subprocess.check_output(["convert",png,"-crop",f"40x32+{x-20}+{y-16}","+repage","-resize","500%","-colorspace","Gray","-negate","png:-"])
glyph=subprocess.check_output(["tesseract","stdin","stdout","--psm","10"],input=pixels,stderr=subprocess.DEVNULL).decode().strip()
assert glyph=="A",f"Expected drafted A at verified former W position, got {glyph!r}"
subprocess.run(["xdotool","mousemove","--window",window,str(x),str(y)],check=True);time.sleep(.2);subprocess.run(["xdotool","mousedown","1"],check=True);time.sleep(.15);subprocess.run(["xdotool","mouseup","1"],check=True)
