#!/usr/bin/env python3
"""Actual subprocess CLI and private UNIX socket fixtures; no Rynk hardware."""
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest

SOURCE=Path(__file__).resolve().parent
PRODUCT="tmk-sam"
SERIAL="rynk:private-fixture"
PRIVATE="secret-action-never-expose"
def fixture_payload(generation=1):
    return {"schema":"tmk.behaviors.v1","connected":True,
      "identity":{"product":PRODUCT,"serial":SERIAL,"transport":"usb","generation":generation,"instance":None},
      "combos":{"state":"available","slots":1,"rows":[{"slot":0,"configured":True,"triggers":[PRIVATE],"output":PRIVATE,"layer":None}]},
      "macros":{"state":"available","slots":1,"rows":[{"slot":0,"configured":True,"encoded_bytes":4,"operations":2,"text_steps":1}]},
      "morse":{"state":"unsupported","slots":0,"rows":[],"reason":"none"},
      "sticky":{"state":"available","slots":1,"rows":[{"slot":255,"release_key":PRIVATE,"release_on_layer_change":True,"wait_timeout_ms":10,"hold_timeout_ms":20,"ignore":[]}]},
      "forks":{"state":"unavailable","slots":2,"rows":[],"reason":PRIVATE},
      "timings":{"combo_timeout_ms":50,"tap_interval_ms":200,"tap_capslock_interval_ms":20,"morse_prior_idle_time_ms":100,"morse_default":{}},
      "macro_space_bytes":128,"macro_writable":True}

def fake_backend():
    args=sys.argv[1:];root=Path(os.environ["XDG_RUNTIME_DIR"])/"tmk-rmk"
    logfile=Path(os.environ["FIXTURE_LOG"])
    outcome=os.environ.get("FIXTURE_OUTCOME","clean")
    def log(v):
        with logfile.open("a") as f:f.write(v+"\n")
    if args in (["--list"],["--list","--transport","usb"]):
        print(json.dumps({"devices":[{"transport":"usb","name":PRODUCT,"usb_serial":SERIAL}],"errors":[]}));return 0
    enrolled=args[:1]==["--fixture-enrolled"]
    generation=7 if enrolled else 1
    if enrolled:path=Path(args[1])
    else:
        if len(args)!=10 or args[:2]!=["--serve","--socket"] or args[3:]!=["--exact-device","--transport","usb","--device",PRODUCT,"--temporary-read-serial",SERIAL]:
            log("unexpected");return 9
        path=Path(args[2])
    root.mkdir(mode=0o700,exist_ok=True)
    lease=root/("enrolled-"+SERIAL.encode().hex()+".sock")
    if path.exists() or lease.exists():log("double-claim");return 8
    s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM);g=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
    s.bind(str(path));s.listen();os.chmod(path,0o600);g.bind(str(lease));os.chmod(lease,0o600);log("opened")
    try:
        while True:
            ready,_,_=select.select([sys.stdin,s],[],[],10)
            if sys.stdin in ready:
                if not sys.stdin.read(1):break
            if s in ready:
                conn,_=s.accept()
                with conn:
                    with conn.makefile("rb") as f:cmd=f.readline(1024)
                    log(cmd.decode().strip())
                    if cmd==b"status\n":
                        value={"connected":True,"device":PRODUCT,"owner_identity":SERIAL,"transport":"usb","session_generation":generation,"guarded_single_hid_enabled":False,"edit_session":None}
                        if outcome=="edit":value["edit_session"]={"secret":PRIVATE}
                    elif cmd==b"behaviors\n":
                        value=fixture_payload(generation)
                        if outcome=="wrong-identity":value["identity"]["serial"]="rynk:other"
                        if outcome=="raw-macro":value["macros"]["rows"][0]["text"]=PRIVATE
                        if outcome=="busy":value={"schema":"tmk.behaviors.v1","connected":False,"error":PRIVATE}
                    else:log("unexpected");return 9
                    conn.sendall((json.dumps(value)+"\n").encode())
    finally:
        s.close();g.close();path.unlink();lease.unlink();log("closed")
    return 7 if outcome=="uncertain" else 0

class ActualCLI(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmkcli-")
        self.root=Path(self.temp.name);self.home=self.root/"home";self.home.mkdir(mode=0o700)
        self.runtime=self.root/"run";self.runtime.mkdir(mode=0o700)
        self.config=self.root/"config";self.config.mkdir(mode=0o700)
        self.data=self.root/"data";self.data.mkdir(mode=0o700)
        base=self.data/"ticklemykeys/rmk";self.install=base/"releases/v0.3.2";self.install.mkdir(parents=True)
        (base/"current").symlink_to("releases/v0.3.2")
        for name in ("tmk","tmk-rmk-owner","tmk-rmk-owner.service"):
            shutil.copy2(SOURCE/name,self.install/name)
        shutil.copy2(__file__,self.install/"rmk-status");(self.install/"rmk-status").chmod(0o755)
        digest="a"*64;source="b"*40
        for name,contents in {"VERSION":"v0.3.2\n","archive.sha256":digest+"\n","SOURCE_REVISION":source+"\n","manifest.json":json.dumps({"version":"v0.3.2","archive_sha256":digest,"source_revision":source})}.items():
            (self.install/name).write_text(contents)
        (self.install/"SHA256SUMS").write_text("".join(hashlib.sha256((self.install/name).read_bytes()).hexdigest()+"  "+name+"\n" for name in ("tmk","tmk-rmk-owner","rmk-status")))
        self.log=self.root/"events"
        self.env=dict(os.environ,HOME=str(self.home),XDG_RUNTIME_DIR=str(self.runtime),XDG_CONFIG_HOME=str(self.config),XDG_DATA_HOME=str(self.data),FIXTURE_LOG=str(self.log))
    def tearDown(self):self.temp.cleanup()
    def call(self,*args,outcome="clean"):
        p=subprocess.run([str(self.install/"tmk"),*args],env=dict(self.env,FIXTURE_OUTCOME=outcome),capture_output=True,text=True,timeout=120)
        self.assertNotIn(PRIVATE,p.stdout+p.stderr)
        return p.returncode,json.loads(p.stdout)
    def events(self):return self.log.read_text().splitlines() if self.log.exists() else []
    def direct(self,outcome="clean"):
        return self.call("behaviors","inspect","--usb-device",PRODUCT,"--serial",SERIAL,"--json",outcome=outcome)
    def test_actual_discovery_and_clean_temporary_lifecycle(self):
        rc,d=self.call("behaviors","usb-devices","--json");self.assertEqual(rc,0)
        self.assertEqual(d["devices"],[{"device":PRODUCT,"serial":SERIAL,"enrolled_profile":None}]);self.assertEqual(self.events(),[])
        rc,s=self.direct();self.assertEqual(rc,0);self.assertNotIn(SERIAL,json.dumps(s))
        self.assertTrue(s["temporary_reader_closed"]);self.assertEqual(s["sections"]["macros"]["text_step_count"],1)
        self.assertEqual(s["sections"]["morse"]["state"],"unsupported");self.assertIsNone(s["sections"]["forks"]["configured_count"])
        self.assertEqual(s["sections"]["sticky"]["named_profiles_read"],0);self.assertIsNone(s["sections"]["sticky"]["configured_count"])
        self.assertEqual(self.events(),["opened","status","behaviors","status","closed"])
        self.assertEqual(list((self.runtime/"tmk-rmk").iterdir()),[])
    def test_reject_unsafe_identity_macro_and_teardown(self):
        for outcome in ("wrong-identity","raw-macro","uncertain","busy","edit"):
            self.log.unlink(missing_ok=True)
            rc,v=self.direct(outcome);self.assertEqual(rc,1);self.assertEqual(v["status"],"refused");self.assertFalse(v["device_writes"])
            self.assertIn("closed",self.events());self.assertNotIn("unexpected",self.events())
            if outcome=="edit":self.assertNotIn("behaviors",self.events())
    def test_existing_lease_not_moved_or_claimed(self):
        parent=self.runtime/"tmk-rmk";parent.mkdir(mode=0o700)
        path=parent/("enrolled-"+SERIAL.encode().hex()+".sock")
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as held:
            held.bind(str(path));os.chmod(path,0o600)
            inode=path.lstat().st_ino
            rc,v=self.direct();self.assertEqual(rc,1);self.assertEqual(v["status"],"refused")
            self.assertEqual(path.lstat().st_ino,inode);self.assertEqual(self.events(),[])
    def test_explicit_enrolled_owner_reused_same_peer(self):
        config=self.config/"ticklemykeys/rmk";config.mkdir(parents=True,mode=0o700)
        (config/"owner.json").write_text(json.dumps({"device":PRODUCT,"owner_identity":SERIAL,"ble_id":json.dumps("fixture")}));(config/"owner.json").chmod(0o600)
        unit=self.config/"systemd/user/tmk-rmk-owner.service";unit.parent.mkdir(parents=True);shutil.copy2(self.install/unit.name,unit)
        path=self.runtime/"tmk-rmk/status.sock"
        process=subprocess.Popen([str(self.install/"rmk-status"),"--fixture-enrolled",str(path)],env=self.env,stdin=subprocess.PIPE,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            for _ in range(100):
                if path.exists():break
                time.sleep(.05)
            fakebin=self.root/"bin";fakebin.mkdir()
            fake=fakebin/"systemctl"
            fake.write_text("#!/bin/sh\nprintf '%s\\n' 'FragmentPath="+str(self.config/"systemd/user/tmk-rmk-owner.service")+"' 'DropInPaths=' 'MainPID="+str(process.pid)+"'\n")
            fake.chmod(0o755);self.env["PATH"]=str(fakebin)+":"+self.env["PATH"]
            rc,v=self.call("behaviors","inspect","--profile","default","--json");self.assertEqual(rc,0)
            self.assertEqual(v["profile_id"],"default");self.assertEqual(v["session_generation"],7);self.assertNotIn("temporary_reader_closed",v)
            self.assertEqual(self.events(),["opened","status","behaviors","status"])
            before=self.events();rc,v=self.direct();self.assertEqual(rc,1);self.assertEqual(before,self.events())
            self.assertIsNone(process.poll())
        finally:
            process.stdin.close();self.assertEqual(process.wait(timeout=10),0)
    def test_registry_and_skill_real_package(self):
        rc,v=self.call("schema","--json");self.assertEqual(rc,0)
        self.assertTrue({"behaviors.inspect","behaviors.inspect-usb","behaviors.usb-devices"}<={x["id"] for x in v["operations"]})
        p=subprocess.run([str(self.install/"tmk"),"skill","show"],env=self.env,capture_output=True,text=True)
        self.assertEqual(p.returncode,0);self.assertIn("temporary read-only lease",p.stdout)
        # A modified binary is not advertised and no claim occurs.
        with (self.install/"rmk-status").open("a") as f:f.write("# modified\n")
        rc,v=self.call("schema","--json");self.assertEqual(rc,0);self.assertIn("behaviors.inspect",v["unavailable"])
        rc,v=self.direct();self.assertEqual(rc,1);self.assertEqual(self.events(),[])

if __name__=="__main__":
    if Path(sys.argv[0]).name=="rmk-status":sys.exit(fake_backend())
    unittest.main()
