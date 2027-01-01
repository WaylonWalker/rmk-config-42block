#!/usr/bin/env python3
"""Experimental read-only Workbench beta status projection. Not installed.
No device, service, process or saved preference actions. Exact private identity
is compared only in memory; the returned row is redacted and non-enrolled.
"""
import hashlib
import json
import os
import re
import stat
import time
from pathlib import Path

MAX_FRAME=2048
MAX_SESSIONS=32
MAX_AGE_MS=6500
SESSION=re.compile(r"session-[1-9][0-9]{0,9}-[0-9a-f]{32}")
SERIAL=re.compile(r"rynk:[!-~]{1,27}")
FIELDS={"identity_serial","product","transport","generation","layer","layer_name","wpm","profile","battery_percent"}
def integer(value,limit):
    return value is None or type(value) is int and 0<=value<=limit
def text(value,n):
    return isinstance(value,str) and 0<len(value.encode("utf-8"))<=n and value.isprintable()
def identity(value):
    return isinstance(value,str) and SERIAL.fullmatch(value) and value[5:].lower()!="rmk"
def clock():
    return time.clock_gettime_ns(time.CLOCK_BOOTTIME)//1_000_000
def directory(fd):
    st=os.fstat(fd)
    if not stat.S_ISDIR(st.st_mode) or st.st_uid!=os.getuid() or stat.S_IMODE(st.st_mode)!=0o700:
        raise ValueError("Unsafe status directory")
def open_dir(path,parent=None):
    fd=os.open(path,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW|os.O_CLOEXEC,dir_fd=parent)
    try: directory(fd);return fd
    except BaseException: os.close(fd);raise
def parse(raw,now):
    def pairs(values):
        result={}
        for k,v in values:
            if k in result:raise ValueError("Duplicate frame field")
            result[k]=v
        return result
    obj=json.loads(raw,object_pairs_hook=pairs)
    if not isinstance(obj,dict) or set(obj)!={"schema","source","heartbeat_boottime_ms","status"} or type(obj["schema"]) is not int or obj["schema"]!=1 or obj["source"]!="workbench-direct-read-only":raise ValueError("Unsupported frame")
    hb=obj["heartbeat_boottime_ms"]
    if type(hb) is not int or not 0<=now-hb<=MAX_AGE_MS:raise ValueError("Expired or future frame")
    s=obj["status"]
    if not isinstance(s,dict) or set(s)!=FIELDS or not identity(s["identity_serial"]) or not text(s["product"],128) or s["transport"] not in ("usb","ble"):raise ValueError("Invalid identity")
    if type(s["generation"]) is not int or not 0<s["generation"]<=2**64-1:raise ValueError("Invalid generation")
    if any(not integer(s[k],limit) for k,limit in (("layer",255),("wpm",65535),("profile",255),("battery_percent",100))) or s["layer_name"] is not None and not text(s["layer_name"],64):raise ValueError("Invalid status fields")
    return s
def read_frame(parent,name,now):
    fd=open_dir(name,parent)
    try:
        f=os.open("status.json",os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK|os.O_CLOEXEC,dir_fd=fd)
        with os.fdopen(f,"rb") as stream:
            m=os.fstat(stream.fileno())
            if not stat.S_ISREG(m.st_mode) or m.st_uid!=os.getuid() or stat.S_IMODE(m.st_mode)!=0o600 or m.st_nlink!=1 or m.st_size>MAX_FRAME:raise ValueError("Unsafe frame")
            raw=stream.read(MAX_FRAME+1)
            if len(raw)>MAX_FRAME:raise ValueError("Oversized frame")
        return parse(raw,now)
    finally:os.close(fd)

def ephemeral_rows(runtime,stable_rows,registry_verified,now=None):
    """All status records are ephemeral and never selectable owner profiles.
    Stable registry is authoritative for conflicts, even if its board is offline.
    If registry unavailable, suppress ephemeral rows rather than risk duplicates.
    """
    result={"boards":[],"conflicts":0,"available":False}
    if registry_verified is not True or not isinstance(stable_rows,(list,tuple)) or len(stable_rows)>8:return result
    identities=[]
    for row in stable_rows:
        if not isinstance(row,dict):return result
        serial=row.get("_identity")
        if not identity(serial):return result
        identities.append(serial)
    if len(identities)>8 or len(identities)!=len(set(identities)):return result
    if not isinstance(runtime,Path) or not runtime.is_absolute():return result
    try:
        if runtime.resolve(strict=True)!=runtime:return result
        root=open_dir(runtime)
    except (OSError,ValueError,RuntimeError):return result
    try:
        try:r=open_dir("tmk-beta-status",root)
        except FileNotFoundError:result["available"]=True;return result
        try:
            try:v=open_dir("v1",r)
            except FileNotFoundError:result["available"]=True;return result
            try:
                with os.scandir(v) as entries:
                    names=[]
                    for entry in entries:
                        if len(names)>=MAX_SESSIONS:return result  # bounded work
                        names.append(entry.name)
                now=clock() if now is None else now
                by_serial={}
                for name in names:
                    if not SESSION.fullmatch(name):continue
                    try:s=read_frame(v,name,now)
                    except (OSError,ValueError,TypeError,UnicodeError,RecursionError):continue
                    by_serial.setdefault(s["identity_serial"],[]).append(s)
                result["available"]=True
                for serial,frames in sorted(by_serial.items()):
                    if serial in identities or len(frames)!=1:
                        result["conflicts"]+=1;continue
                    row=frames[0]
                    digest=hashlib.sha256(("tmk-ephemeral-v1:"+serial).encode()).hexdigest()
                    result["boards"].append({"id":"beta-"+digest,"name":row["product"],"source":"workbench-direct-read-only","connected":True,"enrolled":False,
                        "transport":row["transport"],"layer":row["layer"],"layer_name":row["layer_name"],"wpm":row["wpm"],"profile":row["profile"],"battery_percent":row["battery_percent"],
                        "controls":{"select_device":False,"set_layer":False,"switch_bt":False,"bt_name":False}})
            finally:os.close(v)
        finally:os.close(r)
    except (OSError,ValueError,TypeError):return {"boards":[],"conflicts":0,"available":False}
    finally:os.close(root)
    return result
