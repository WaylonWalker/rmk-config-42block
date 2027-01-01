#!/usr/bin/env python3
"""Source-only typed consent route for an exact pre-existing managed owner.
Not installed or wired into the ordinary tmk CLI. No service/firmware actions,
raw command passthrough, raw socket argument, transport fallback or HID access.
"""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
import re
import socket
import stat
import struct
import subprocess
import sys
import types
from pathlib import Path

HERE=Path(__file__).resolve().parent
OWNER_SHA256="d8186bdb6237337c2ebb5e741df947a74fe363c9ecffb3595f5f6e8521c37bad"
REVIEWED_BASE="53efbad0cf296154629f3286af294ddd371b74a7"
UNITS={"tmk-rmk-owner.service":"980af6cb084247cdf81224c3308b6371c02c4a8d97e0a8dd9eb6e4c361a973d8",
       "tmk-rmk-owner@.service":"e7394a39129d052008fec7efcd4a063a444a247aef235331c70e57dd511e1f92"}
MARKER="profile-control-lab-manifest.json"
DIGEST=re.compile(r"[0-9a-f]{64}")
PROFILE=re.compile(r"(?:default|board-[0-9a-f]{12})")
TOKEN=re.compile(r"[0-9a-f]{32}")
SERIAL=re.compile(r"rynk:[!-~]{1,27}")
MAX_REPLY=16384

class Refusal(ValueError):pass
class UnknownOutcome(ValueError):pass

def valid_profile(v):return isinstance(v,str) and PROFILE.fullmatch(v) is not None
def number(v,limit):return type(v) is int and 0<=v<=limit
def serial(v):return isinstance(v,str) and SERIAL.fullmatch(v) and v[5:].lower()!="rmk"
def product(v):return isinstance(v,str) and 0<len(v.encode("utf-8"))<=128 and v.isprintable()
def parse_json(raw):
    def pairs(items):
        result={}
        for k,v in items:
            if k in result:raise Refusal("Malformed duplicate field")
            result[k]=v
        return result
    value=json.loads(raw,object_pairs_hook=pairs)
    if not isinstance(value,dict):raise Refusal("Malformed owner reply")
    return value

def exact_owned_read(path,limit,private=False):
    with os.fdopen(os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_CLOEXEC|os.O_NONBLOCK),"rb") as f:
        st=os.fstat(f.fileno())
        if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_nlink!=1 or st.st_size>limit or (stat.S_IMODE(st.st_mode)!=0o600 if private else bool(st.st_mode&0o022)):
            raise Refusal("Unreviewed local component file")
        raw=f.read(limit+1)
        if len(raw)>limit:raise Refusal("Component file exceeds reviewed bound")
        return raw

def verify_feature_peer(stream,expected_digest):
    # managed_socket() has already proved exact effective unit/MainPID/UID.
    # The dedicated component marker additionally pins the actual connected
    # peer executable, not a path the caller supplied or an inactive binary.
    pid,uid,_=struct.unpack("3i",stream.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,struct.calcsize("3i")))
    if pid<=0 or uid!=os.getuid():raise Refusal("Unexpected profile owner peer")
    path=f"/proc/{pid}/exe"   # deliberate Linux procfs link for that verified peer only
    with open(path,"rb") as src:
        st=os.fstat(src.fileno())
        if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_mode&0o022 or not 0<st.st_size<=64*1024*1024:raise Refusal("Unreviewed active owner executable")
        digest=hashlib.sha256();total=0
        while chunk:=src.read(1024*1024):
            total+=len(chunk)
            if total>64*1024*1024:raise Refusal("Owner executable exceeds bound")
            digest.update(chunk)
        if digest.hexdigest()!=expected_digest:raise Refusal("Active owner is not the exact opted lab component")
    # Verify it is still the same live executable after reading, before send.
    current=os.stat(path)
    if (current.st_dev,current.st_ino,current.st_size)!=(st.st_dev,st.st_ino,st.st_size):raise Refusal("Owner executable changed")

def load_reviewed_owner():
    # A normal source checkout or ordinary install never contains this private
    # optional-component marker. The exact future lab package must provide it.
    if HERE.resolve(strict=True)!=HERE:raise Refusal("Unsafe owner helper directory")
    marker=parse_json(exact_owned_read(HERE/MARKER,4096,private=True))
    fields={"schema","component","wire_protocol","reviewed_base","qualification_commit","owner_sha256","helper_sha256","backend_sha256","unit_sha256"}
    if set(marker)!=fields or marker["schema"]!=1 or type(marker["schema"]) is not int or marker["component"]!="profile-control-lab" or marker["wire_protocol"]!="0.4" or marker["reviewed_base"]!=REVIEWED_BASE or marker["owner_sha256"]!=OWNER_SHA256 or marker["unit_sha256"]!=UNITS:
        raise Refusal("Optional profile control component marker does not match")
    if not isinstance(marker["qualification_commit"],str) or not re.fullmatch(r"[0-9a-f]{40}",marker["qualification_commit"]):raise Refusal("Invalid component source pin")
    for k in ("helper_sha256","backend_sha256"):
        if not isinstance(marker[k],str) or not DIGEST.fullmatch(marker[k]):raise Refusal("Invalid component file pin")
    if hashlib.sha256(exact_owned_read(Path(__file__).resolve(),65536)).hexdigest()!=marker["helper_sha256"]:raise Refusal("Unreviewed profile control helper")
    for name,digest in UNITS.items():
        if hashlib.sha256(exact_owned_read(HERE/name,8192)).hexdigest()!=digest:raise Refusal("Unreviewed managed unit template")
    path=HERE/"tmk-rmk-owner";raw=exact_owned_read(path,256*1024)
    if hashlib.sha256(raw).hexdigest()!=OWNER_SHA256:raise Refusal("Exact reviewed owner helper differs; no command sent")
    module=types.ModuleType("tmk_profile_owner_reviewed")
    module.__file__=str(path);module.__package__=""
    # __main__ is not invoked. Only existing read-only registry/PID-proof functions used.
    exec(compile(raw,str(path),"exec"),module.__dict__)
    module.profile_control_verify_peer=lambda stream:verify_feature_peer(stream,marker["backend_sha256"])
    return module

@contextlib.contextmanager
def registry_lease(owner):
    # Do not create, rewrite or exclusively take over any enrollment. Use the
    # existing private registry lock in shared mode; normal mutators take EX.
    p=Path(owner.CONFIG_DIR)
    if not p.is_absolute() or p.resolve(strict=True)!=p:raise Refusal("Unsafe registry path")
    st=p.lstat()
    if not stat.S_ISDIR(st.st_mode) or st.st_uid!=os.getuid() or stat.S_IMODE(st.st_mode)!=0o700:raise Refusal("Registry is not private")
    path=p/"registry.lock"
    fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_CLOEXEC|os.O_NONBLOCK)
    try:
        st=os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_nlink!=1 or stat.S_IMODE(st.st_mode)!=0o600:
            raise Refusal("Unsafe registry lease")
        fcntl.flock(fd,fcntl.LOCK_SH|fcntl.LOCK_NB)
        def current():
            v=path.lstat()
            return stat.S_ISREG(v.st_mode) and v.st_uid==os.getuid() and v.st_nlink==1 and stat.S_IMODE(v.st_mode)==0o600 and (v.st_dev,v.st_ino)==(st.st_dev,st.st_ino)
        if not current():raise Refusal("Registry lease changed")
        yield current
    finally:os.close(fd)

def expected_identity(owner,profile,config):
    if not valid_profile(profile) or not isinstance(config,dict) or not product(config.get("device")) or not serial(config.get("owner_identity")):
        raise Refusal("Select an exact enrolled board")
    if not owner.owned_service():raise Refusal("Exact reviewed managed owner service unavailable")
    # Existing peer_json verifies effective unit and MainPID+UID on that
    # same private socket. Status is one bounded read-only command.
    s=owner.peer_json("status")
    if not isinstance(s,dict) or s.get("connected") is not True or s.get("owner_identity")!=config["owner_identity"] or s.get("device")!=config["device"] or s.get("transport") not in ("usb","ble") or s.get("edit_session") is not None or s.get("guarded_single_hid_enabled") is True:
        raise Refusal("Exact connected read-only enrolled owner required")
    g=s.get("session_generation")
    if not number(g,2**64-1) or not g:raise Refusal("Missing exact owner session generation")
    return {"product":config["device"],"serial":config["owner_identity"],"generation":g}

def sanitized_response(v,expected,op,slot):
    # Deliberately whitelist output; no serial, raw owner replies, arbitrary
    # command fields, exception text or untrusted messages are forwarded.
    status=v.get("status")
    permitted={"inspect":{"inspect","refused"},"preview":{"preview","already_selected","refused"},"confirm":{"verified","rejected","refused","hold"}}
    if type(v.get("schema")) is not int or v["schema"]!=1 or status not in permitted[op] or v.get("automatic_retry") is not False:raise Refusal("Unexpected typed owner response")
    out={"schema":1,"status":status,"automatic_retry":False}
    if status=="refused":
        if v.get("switch_attempted") is not False or v.get("verified") is not False or v.get("accepted") is not False:raise Refusal("Uncertain refusal")
        out.update(switch_attempted=False,verified=False,reason="Selected owner refused this request; inspect the exact keyboard before another attempt.")
        return out
    if status=="hold" and "device" not in v:
        if v.get("switch_attempted") is not None or v.get("accepted") is not None or v.get("verified") is not False:raise Refusal("Malformed interrupted receipt")
        return hold()
    if v.get("device")!=expected["product"] or not number(v.get("generation"),2**64-1) or v.get("generation")!=expected["generation"]:
        raise Refusal("Owner receipt identity or generation changed")
    out.update(device=expected["product"],generation=expected["generation"])
    if status=="inspect":
        count=v.get("host_profile_count");slots=v.get("bonded_host_profiles")
        if not number(count,255) or not count or not number(v.get("current"),count-1) or not isinstance(slots,list) or len(slots)>count or any(not number(n,count-1) for n in slots) or len(set(slots))!=len(slots) or v.get("transport") not in ("usb","ble") or v.get("switch_attempted") is not False or v.get("verified") is not True:raise Refusal("Malformed profile capability receipt")
        out.update(current=v["current"],host_profile_count=count,bonded_host_profiles=slots,transport=v["transport"],switch_attempted=False,verified=True)
    elif status=="preview":
        token=v.get("token")
        if not isinstance(token,str) or not TOKEN.fullmatch(token) or (not number(v.get("requested"),255) or v.get("requested")!=slot) or not number(v.get("from"),255) or v.get("from")==slot or v.get("transport") not in ("usb","ble") or v.get("expires_in_seconds")!=15 or v.get("switch_attempted") is not False or v.get("verified") is not False:raise Refusal("Malformed profile preview")
        out.update(token=token,requested=slot,current=v["from"],transport=v["transport"],expires_in_seconds=15,switch_attempted=False,verified=False,
                   warning="Switching the bonded Bluetooth host may move keyboard input and disconnect this computer. Confirm only this exact choice.")
    elif status=="already_selected":
        if not number(v.get("current"),255) or v.get("current")!=slot or v.get("switch_attempted") is not False or v.get("verified") is not True:raise Refusal("Malformed no-change receipt")
        out.update(current=slot,switch_attempted=False,verified=True)
    else:
        if op!="confirm" or (not number(v.get("requested"),255) or v.get("requested")!=slot) or not number(v.get("from"),255) or v.get("transport") not in ("usb","ble") or type(v.get("verified")) is not bool:
            raise Refusal("Malformed confirmation receipt")
        for k in ("switch_attempted","accepted"):
            if v.get(k) is not None and type(v[k]) is not bool:raise Refusal("Malformed confirmation outcome")
        if v.get("observed") is not None and not number(v["observed"],255):raise Refusal("Malformed observed slot")
        if status=="verified" and (v["transport"]!="usb" or v["verified"] is not True or v.get("observed")!=slot or v.get("accepted") is False or v.get("switch_attempted") is False):raise Refusal("Unverified success claim")
        if status=="hold" and v["verified"] is not False:raise Refusal("Unexpected verified HOLD")
        if status=="rejected" and (v["verified"] is not False or v.get("accepted") is not False):raise Refusal("Unexpected rejection claim")
        out.update(requested=slot,previous=v["from"],observed=v.get("observed"),transport=v["transport"],switch_attempted=v.get("switch_attempted"),accepted=v.get("accepted"),verified=v["verified"])
        if status=="hold":out["reason"]="The requested change could not be verified. Inspect the same keyboard before any further request."
    return out

def hold():
    return {"schema":1,"status":"hold","switch_attempted":None,"accepted":None,"verified":False,"automatic_retry":False,
            "reason":"The confirmation outcome is unknown. Inspect the same exact keyboard; never repeat automatically."}
def refusal():
    return {"schema":1,"status":"refused","switch_attempted":False,"verified":False,"automatic_retry":False,
            "reason":"Exact enrolled owner, current session, explicit consent or reviewed helper unavailable; no profile command sent."}

def run(owner,op,profile,slot=None,generation=None,token=None,confirmed=False):
    if not valid_profile(profile) or op not in ("inspect","preview","confirm") or op!="inspect" and not number(slot,255):return refusal()
    if op=="inspect" and (slot is not None or generation is not None or token is not None or confirmed):return refusal()
    if op=="preview" and (generation is not None or token is not None or confirmed):return refusal()
    if op=="confirm" and (confirmed is not True or not number(generation,2**64-1) or not generation or not isinstance(token,str) or not TOKEN.fullmatch(token)):return refusal()
    attempted=False
    try:
        with registry_lease(owner) as current:
            config=owner.find_selected(profile)
            expected=expected_identity(owner,profile,config)
            if op=="confirm" and generation!=expected["generation"]:return refusal()
            command={"op":op,"expected":expected}
            if op!="inspect":command["target"]=slot
            if op=="confirm":command["token"]=token
            raw=("profile-control "+json.dumps({"schema":1,"command":command},separators=(",",":"),ensure_ascii=True)+"\n").encode("ascii")
            if len(raw)>496:raise Refusal("Request exceeds reviewed bound")
            # Re-prove exact registry and managed same-UID/MainPID socket
            # immediately before the one typed send. Never use user socket/path.
            if not current() or owner.all_configs().get(profile)!=config or not owner.owned_service():raise Refusal("Enrollment changed")
            with owner.managed_socket() as stream:
                owner.profile_control_verify_peer(stream)
                if not current() or owner.all_configs().get(profile)!=config or not owner.owned_service():raise Refusal("Enrollment changed before request")
                stream.settimeout(47 if op=="confirm" else 15)
                attempted=op=="confirm"
                stream.sendall(raw)
                with stream.makefile("rb") as reply:
                    line=reply.readline(MAX_REPLY+1)
                    if not line.endswith(b"\n") or len(line)>MAX_REPLY:raise UnknownOutcome("Incomplete typed receipt")
                    value=parse_json(line)
            if not current() or owner.all_configs().get(profile)!=config:raise UnknownOutcome("Enrollment changed before receipt")
            # If the typed owner refuses, its exact response proves no switch
            # attempted. Otherwise ambiguity after send must remain HOLD.
            result=sanitized_response(value,expected,op,slot)
            result["profile_id"]=profile
            return result
    except (Refusal,UnknownOutcome,ValueError,OSError,TypeError,KeyError,UnicodeError,RecursionError,subprocess.SubprocessError):
        result=hold() if attempted else refusal();result["profile_id"]=profile;return result

def main(argv=None,owner=None):
    p=argparse.ArgumentParser(description=__doc__)
    subs=p.add_subparsers(dest="op",required=True)
    i=subs.add_parser("inspect");i.add_argument("--profile",required=True)
    v=subs.add_parser("preview");v.add_argument("--profile",required=True);v.add_argument("--slot",required=True,type=int,help="Firmware zero-based bonded host slot")
    c=subs.add_parser("confirm");c.add_argument("--profile",required=True);c.add_argument("--slot",required=True,type=int);c.add_argument("--generation",required=True,type=int);c.add_argument("--token",required=True);c.add_argument("--confirm",action="store_true",help="Explicitly confirm this exact preview")
    a=p.parse_args(argv)
    try:
        # Missing consent refuses before even loading the reviewed helper.
        if a.op=="confirm" and not a.confirm:result=refusal()
        else:result=run(owner if owner is not None else load_reviewed_owner(),a.op,a.profile,getattr(a,"slot",None),getattr(a,"generation",None),getattr(a,"token",None),getattr(a,"confirm",False))
    except (OSError,ValueError,RuntimeError):result=refusal()
    print(json.dumps(result,ensure_ascii=True,separators=(",",":")))
    return 0 if result["status"] in ("inspect","preview","already_selected","verified") else 2
if __name__=="__main__":sys.exit(main())
