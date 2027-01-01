import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import time
import selectors

HERE = Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("panel", str(HERE/"tmk-panel"))
spec = importlib.util.spec_from_loader(loader.name, loader)
panel = importlib.util.module_from_spec(spec)
loader.exec_module(panel)
OTHER = "board-0123456789ab"
ROWS = {
    "default": {"id":"default","name":"42<&","device":"same-product","active":True},
    OTHER: {"id":OTHER,"name":"Sam","device":"same-product","active":True},
}

def raw(pid="default", **kw):
    return {"schema":1,"profile_id":pid,"device":"same-product","connected":True,
            "session_generation":1,"wpm":0,"layer":2,"layer_name":"NAV","profile":0,
            "battery_percent":80,"transport":"usb","active_transport":"usb",**kw}

class PanelTests(unittest.TestCase):
    def test_selection_uses_id_not_name(self):
        prefs = dict(panel.DEFAULT)
        self.assertEqual(panel.selected(ROWS,"default",prefs,{}),"default")
        self.assertEqual(panel.cycle(ROWS,"default",1),OTHER)
        self.assertEqual(panel.cycle(ROWS,OTHER,-1),"default")
        prefs["selected"] = OTHER
        self.assertEqual(panel.selected(ROWS,"default",prefs,{}),OTHER)
        self.assertEqual(panel.selected({"default":ROWS["default"]},"default",prefs,{}),"default")

    def test_safe_telemetry(self):
        with self.assertRaises(ValueError): panel.frame(raw(OTHER),ROWS["default"])
        with self.assertRaises(ValueError): panel.frame(raw(wpm=True),ROWS["default"])
        with self.assertRaises(ValueError): panel.frame(raw(session_generation=None),ROWS["default"])
        self.assertEqual(panel.frame(raw(connected=False),ROWS["default"]),{"connected":False})
        self.assertEqual(panel.frame(raw(),ROWS["default"])["wpm"],0)

    def test_activity_estimate(self):
        old = panel.frame(raw(wpm=10),ROWS["default"])
        self.assertTrue(panel.activity(old,panel.frame(raw(wpm=20),ROWS["default"])))
        self.assertFalse(panel.activity(old,panel.frame(raw(wpm=9),ROWS["default"])))
        self.assertFalse(panel.activity(old,panel.frame(raw(wpm=20,session_generation=2),ROWS["default"])))
        self.assertFalse(panel.activity({},old))

    def test_display_and_escape(self):
        live={"default":panel.frame(raw(),ROWS["default"])}
        prefs=dict(panel.DEFAULT)
        for size in panel.DENSITIES:
            prefs["density"]=size
            value=panel.waybar(panel.snapshot(ROWS,"default",prefs,live,None,True))
            self.assertIn("BT0",value["text"])
            self.assertIn("0W" if size=="small" else "0 WPM",value["text"])
            self.assertIn("42&lt;&amp;",value["tooltip"])
            self.assertIn("Sam — offline",value["tooltip"])
            self.assertEqual(value["class"],["connected",size])
        self.assertFalse(panel.snapshot(ROWS,"default",prefs,live,None,True)["controls"]["switch_bt"])

    def test_preferences_transaction(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)/"panel"/"settings.json"
            panel.change_preferences(path,lambda p:p.update(selected=OTHER))
            self.assertEqual(panel.read_preferences(path)["selected"],OTHER)
            self.assertEqual(path.stat().st_mode & 0o777,0o600)
            path.write_text("broken")
            with self.assertRaises(ValueError): panel.change_preferences(path,lambda p:p.update(follow=True))
            self.assertEqual(path.read_text(),"broken")
            path.unlink(); path.symlink_to("/etc/passwd")
            with self.assertRaises(OSError): panel.read_preferences(path)

    def test_old_preferences_migrate_without_write(self):
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"panel"/"settings.json"
            old={k:v for k,v in panel.DEFAULT.items() if k!="bt_names"}
            path.parent.mkdir(mode=0o700)
            path.write_text(json.dumps(old))
            path.chmod(0o600)
            before=path.read_bytes()
            self.assertEqual(panel.read_preferences(path)["bt_names"],{})
            self.assertEqual(path.read_bytes(),before)
            panel.change_preferences(path,lambda p:p.update(bt_names={"default":{"0":"Deck<&"}}))
            self.assertEqual(panel.read_preferences(path)["bt_names"]["default"]["0"],"Deck<&")
            live={"default":panel.frame(raw(),ROWS["default"])}
            state=panel.snapshot(ROWS,"default",panel.read_preferences(path),live,None,True)
            self.assertIn("BT0 Deck&lt;&amp;",panel.waybar(state)["text"])
            self.assertNotIn("bt_name",state["boards"][0 if state["boards"][0]["id"]==OTHER else 1])
            self.assertFalse(panel.names_valid({"default":{"00":"wrong"}}))
            self.assertFalse(panel.names_valid({"default":{"0":"x\n"}}))

    def test_install_is_opt_in_and_refuses_collision(self):
        with tempfile.TemporaryDirectory() as d:
            home=Path(d)/"home";home.mkdir()
            env={**os.environ,"HOME":str(home),"XDG_DATA_HOME":str(home/"data")}
            config=home/".config/waybar/config.jsonc";config.parent.mkdir(parents=True);config.write_text("keep me")
            install=[str(HERE/"install-panel")]
            subprocess.run(install+["--dry-run"],env=env,check=True,capture_output=True)
            dest=home/".local/bin/tmk-panel"
            self.assertFalse(dest.exists())
            subprocess.run(install,env=env,check=True,capture_output=True)
            self.assertTrue(dest.exists())
            subprocess.run(install,env=env,check=True,capture_output=True)
            dest.write_text("unmanaged")
            r=subprocess.run(install,env=env,capture_output=True)
            self.assertNotEqual(r.returncode,0)
            self.assertEqual(dest.read_text(),"unmanaged")
            self.assertEqual(config.read_text(),"keep me")

    def test_discovery_does_not_merge_same_names_or_expose_identity(self):
        devices={"devices":[{"name":"same","transport":"usb","usb_serial":"rynk:a"},
                            {"name":"same","transport":"usb","usb_serial":"rynk:b"},
                            {"name":"same","transport":"ble","ble_id":"private"}]}
        enrolled={"profiles":[{"profile_id":"default","owner_identity":"rynk:a"}]}
        result=panel.discovery_report(devices,enrolled)
        self.assertEqual([d["classification"] for d in result["endpoints"]],
                         ["enrolled-usb","not-enrolled-usb","identity-unverified"])
        self.assertNotIn("rynk:",json.dumps(result))
        self.assertNotIn("private",json.dumps(result))

    def test_registry_rejects_duplicate(self):
        row={"profile_id":"default","device":"same-product","configured":True,"active":True}
        with self.assertRaises(ValueError): panel.registry({"profiles":[row,row]})

    def test_live_two_streams_mouse_follow_and_loss(self):
        with tempfile.TemporaryDirectory() as d:
            d=Path(d); owner=d/"owner"
            owner.write_text("""#!/usr/bin/env python3
import sys,json,time,os
from pathlib import Path
pid = 'board-0123456789ab'
if sys.argv[1]=='list':
 print(json.dumps({'profiles':[{'profile_id':p,'alias':a,'device':'same-product','configured':True,'active':True} for p,a in [('default','42block'),(pid,'Sam')]],'pinned_profile':'default'}))
elif sys.argv[1]=='telemetry':
 p=sys.argv[3]
 def send(w):
  print(json.dumps({'schema':1,'profile_id':p,'device':'same-product','connected':True,'session_generation':1,'layer':2,'layer_name':'NAV','profile':0,'wpm':w,'battery_percent':80,'transport':'usb','active_transport':'usb'}),flush=True)
 send(0)
 while True:
  if (Path(os.environ['XDG_CONFIG_HOME'])/'lose').exists() and p==pid: sys.exit(1)
  if (Path(os.environ['XDG_CONFIG_HOME'])/'type').exists() and p==pid: send(42)
  time.sleep(.1)
else: sys.exit(2)
""")
            owner.chmod(0o755)
            env={**os.environ,"TMK_PANEL_OWNER":str(owner),"XDG_CONFIG_HOME":str(d)}
            argv=[str(HERE/"tmk-panel")]
            child=subprocess.Popen(argv+["watch","--format","json"],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            sel=selectors.DefaultSelector();sel.register(child.stdout,selectors.EVENT_READ);buf=b""
            def wait(pred):
                nonlocal buf
                end=time.monotonic()+8
                while time.monotonic()<end:
                    while b"\n" in buf:
                        line,buf=buf.split(b"\n",1); s=json.loads(line)
                        if pred(s): return s
                    if sel.select(.2):
                        chunk=os.read(child.stdout.fileno(),65536)
                        if not chunk: self.fail("stream ended")
                        buf+=chunk
                self.fail("expected snapshot not observed")
            def act(*args):
                subprocess.run(argv+list(args),env=env,check=True,capture_output=True)
            try:
                wait(lambda s:len(s["boards"])==2 and all(x["connected"] for x in s["boards"]))
                act("bt-name","--profile",OTHER,"0","--name","Deck")
                wait(lambda s:any(x["id"]==OTHER and x.get("bt_name")=="Deck" for x in s["boards"]))
                act("bt-name","--profile","default","0","--name","Desktop")
                names=wait(lambda s:any(x["id"]=="default" and x.get("bt_name")=="Desktop" for x in s["boards"]))
                self.assertEqual({x["id"]:x.get("bt_name") for x in names["boards"]},{"default":"Desktop",OTHER:"Deck"})
                reject=subprocess.run(argv+["bt-name","--profile","board-999999999999","0","--name","Other"],env=env,capture_output=True)
                self.assertNotEqual(reject.returncode,0)
                act("bt-name","--profile",OTHER,"0","--clear")
                wait(lambda s:any(x["id"]==OTHER and x.get("bt_name") is None for x in s["boards"]))
                act("next")
                wait(lambda s:s["selected"]==OTHER)
                act("previous"); wait(lambda s:s["selected"]=="default")
                act("density","cycle");wait(lambda s:s["density"]=="medium")
                act("follow","on");wait(lambda s:s["follow"])
                (d/"type").touch();wait(lambda s:s["selected"]==OTHER)
                (d/"lose").touch();wait(lambda s:any(x["id"]==OTHER and not x["connected"] for x in s["boards"]))
                act("select","default");wait(lambda s:s["selected"]=="default" and not s["follow"])
            finally:
                child.terminate();child.wait(timeout=5);sel.close();child.stdout.close();child.stderr.close()

if __name__ == "__main__":
    unittest.main()
