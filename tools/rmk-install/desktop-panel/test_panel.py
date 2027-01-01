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
    "default": {"id":"default","name":"42<&","device":"same-product","active":True,"_identity":"rynk:fixture"},
    OTHER: {"id":OTHER,"name":"Sam","device":"same-product","active":True,"_identity":"rynk:fixture2"},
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
            self.assertIn("0 wpm" if size=="small" else "0 WPM",value["text"])
            self.assertIn("42&lt;&amp;",value["tooltip"])
            self.assertIn("Sam — offline",value["tooltip"])
            self.assertEqual(value["class"],["connected",size])
        snapshot=panel.snapshot(ROWS,"default",prefs,live,None,True)
        self.assertFalse(snapshot["controls"]["switch_bt"])
        self.assertNotIn("rynk:",json.dumps(snapshot))
        self.assertNotIn("_identity",json.dumps(snapshot))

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
            binding=panel.binding_fingerprint(ROWS["default"])
            panel.change_preferences(path,lambda p:p.update(bt_names={"default":{"binding":binding,"slots":{"0":"Deck<&"}}}))
            self.assertEqual(panel.read_preferences(path)["bt_names"]["default"]["slots"]["0"],"Deck<&")
            live={"default":panel.frame(raw(),ROWS["default"])}
            state=panel.snapshot(ROWS,"default",panel.read_preferences(path),live,None,True)
            self.assertIn("Deck&lt;&amp;",panel.waybar(state)["text"])
            self.assertNotIn("BT0 Deck",panel.waybar(state)["text"])
            self.assertNotIn("bt_name",state["boards"][0 if state["boards"][0]["id"]==OTHER else 1])
            self.assertNotIn(binding,json.dumps(state))
            rebound={**ROWS,"default":{**ROWS["default"],"_identity":"rynk:new"}}
            self.assertNotIn("Deck",json.dumps(panel.snapshot(rebound,"default",panel.read_preferences(path),live,None,True)))
            self.assertFalse(panel.names_valid({"default":{"binding":binding,"slots":{"00":"wrong"}}}))
            self.assertFalse(panel.names_valid({"default":{"binding":binding,"slots":{"0":"x\n"}}}))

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
        row={"profile_id":"default","device":"same-product","owner_identity":"rynk:fixture","configured":True,"active":True}
        with self.assertRaises(ValueError): panel.registry({"profiles":[row,row]})
        with self.assertRaises(ValueError): panel.registry({"profiles":[row,{**row,"profile_id":OTHER}]})
        first,_=panel.registry({"profiles":[row]})
        second,_=panel.registry({"profiles":[{**row,"owner_identity":"rynk:other"}]})
        self.assertNotEqual(first,second)
        self.assertEqual(panel.public_row(first["default"]),panel.public_row(second["default"]))

    def test_legacy_display_frame_is_opaque_and_safe(self):
        live=panel.legacy_frame({"class":["connected","layer-2"],"text":"⌨ 42&lt;&amp; · BT0 · 84 WPM"})
        self.assertEqual(live,{"connected":True,"legacy_text":"⌨ 42<& · BT0 · 84 WPM"})
        self.assertNotIn("wpm", live)
        self.assertEqual(panel.legacy_frame({"class":"disconnected","text":"offline"}),{"connected":False})
        for val in ({"class":["connected","disconnected"],"text":"bad"},
                    {"class":["layer-2"],"text":"ambiguous"},
                    {"class":["connected"],"text":"\n"}):
            with self.assertRaises(ValueError): panel.legacy_frame(val)
        state=panel.snapshot(ROWS,"default",{**panel.DEFAULT,"follow":True,"density":"medium"},{"default":live},None,True,"legacy-display")
        self.assertFalse(state["follow"])
        self.assertFalse(state["controls"]["follow_activity"])
        self.assertFalse(state["controls"]["structured_fields"])
        self.assertEqual(panel.waybar(state)["text"],"⌨ 42&lt;&amp; · BT0 · 84 WPM")
        state["density"]="small"
        self.assertEqual(panel.waybar(state)["text"],"⌨ 1")
        self.assertIn("84 WPM",panel.waybar(state)["tooltip"])

    def test_legacy_two_boards_and_capability_detection(self):
        with tempfile.TemporaryDirectory() as d:
            d=Path(d); owner=d/"owner"
            owner.write_text("""#!/usr/bin/env python3
import sys,json,time,os
from pathlib import Path
pid='board-0123456789ab'
if sys.argv[1]=='--help':
 print('usage: owner {list,waybar,open-pinned}')
elif sys.argv[1:] == ['waybar','--help']:
 sys.exit(0)
elif sys.argv[1]=='list':
 print(json.dumps({'profiles':[{'profile_id':p,'alias':a,'device':'same-product','owner_identity':'rynk:'+p,'configured':True,'active':True} for p,a in [('default','42block'),(pid,'Sam')]],'pinned_profile':'default'}))
elif sys.argv[1]=='waybar' and len(sys.argv)==4 and sys.argv[2]=='--profile':
 p=sys.argv[3]
 print(json.dumps({'class':['connected','layer-0'],'text':f'⌨ {p} · BT0 · 42 WPM'}),flush=True)
 while True:
  if p==pid and (Path(os.environ['XDG_CONFIG_HOME'])/'lose').exists():sys.exit(1)
  time.sleep(.1)
else:sys.exit(2)
""")
            owner.chmod(0o755)
            env={**os.environ,"TMK_PANEL_OWNER":str(owner),"XDG_CONFIG_HOME":str(d)}
            argv=[str(HERE/"tmk-panel")]
            self.assertEqual(panel.probe_mode(owner),"legacy-display")
            doctor=subprocess.run(argv+["doctor"],env=env,check=True,capture_output=True)
            self.assertEqual(json.loads(doctor.stdout)["mode"],"legacy-display")
            for args in (["follow","on"],["fields","wpm"]):
                self.assertNotEqual(subprocess.run(argv+args,env=env,capture_output=True).returncode,0)
            child=subprocess.Popen(argv+["watch","--format","json"],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            sel=selectors.DefaultSelector();sel.register(child.stdout,selectors.EVENT_READ);buf=b""
            def wait(pred):
                nonlocal buf
                end=time.monotonic()+8
                while time.monotonic()<end:
                    while b"\n" in buf:
                        line,buf=buf.split(b"\n",1); state=json.loads(line)
                        if pred(state): return state
                    if sel.select(.2):
                        data=os.read(child.stdout.fileno(),65536)
                        if not data:self.fail("legacy stream ended")
                        buf+=data
                self.fail("expected legacy snapshot not observed")
            try:
                state=wait(lambda s:len(s["boards"])==2 and all(b["connected"] for b in s["boards"]))
                self.assertEqual(state["mode"],"legacy-display")
                self.assertTrue(all("42 WPM" in b["legacy_text"] and "wpm" not in b for b in state["boards"]))
                subprocess.run(argv+["next"],env=env,check=True)
                wait(lambda s:s["selected"]==OTHER)
                (d/"lose").touch()
                state=wait(lambda s:s["selected"]==OTHER and any(b["id"]==OTHER and not b["connected"] for b in s["boards"]))
                self.assertFalse(any("legacy_text" in b for b in state["boards"] if b["id"]==OTHER))
            finally:
                child.terminate();child.wait(timeout=5);sel.close();child.stdout.close();child.stderr.close()

    def test_structured_command_failure_does_not_downgrade(self):
        with tempfile.TemporaryDirectory() as d:
            owner=Path(d)/"owner"
            owner.write_text("#!/bin/sh\nif [ \"$1\" = --help ]; then echo 'usage: owner {list,telemetry,waybar}'; exit 0; fi\nif [ \"$1\" = waybar ]; then exit 0; fi\nexit 1\n")
            owner.chmod(0o755)
            self.assertEqual(panel.probe_mode(owner),"unavailable")

    def test_live_two_streams_mouse_follow_and_loss(self):
        with tempfile.TemporaryDirectory() as d:
            d=Path(d); owner=d/"owner"
            owner.write_text("""#!/usr/bin/env python3
import sys,json,time,os
from pathlib import Path
pid = 'board-0123456789ab'
if sys.argv[1]=='--help':
 print('usage: owner {list,telemetry,waybar,open-pinned}')
elif sys.argv[2:]==['--help']:
 sys.exit(0)
elif sys.argv[1]=='list':
 print(json.dumps({'profiles':[{'profile_id':p,'alias':a,'device':'same-product','owner_identity':'rynk:'+p,'configured':True,'active':True} for p,a in [('default','42block'),(pid,'Sam')]],'pinned_profile':'default'}))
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


class SetupTests(unittest.TestCase):
    def test_popup_launch_and_show(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            shell=root/"quickshell"/"shell.qml";shell.parent.mkdir();shell.write_text("")
            proc=subprocess.CompletedProcess
            responses=[proc([],1,b"",b"no instance"),proc([],0,b"--no-duplicate --daemonize",b""),proc([],0,b"",b""),proc([],0,b"",b"")]
            with patch.object(panel,"installed_panel_dir",return_value=root),patch.object(panel.shutil,"which",return_value="/usr/bin/qs"),patch.object(panel.subprocess,"run",side_effect=responses) as run:
                self.assertTrue(panel.popup("toggle"))
                args=[c.args[0] for c in run.call_args_list]
                self.assertEqual(args[0],["/usr/bin/qs","-p",str(shell),"ipc","call","tmk","toggle"])
                self.assertEqual(args[2],["/usr/bin/qs","-n","-d","-p",str(shell)])
                self.assertEqual(run.call_args_list[2].kwargs["env"]["TMK_PANEL_SHOW"],"1")
                self.assertEqual(args[3][-1],"show")
            with patch.object(panel.shutil,"which",return_value=None):
                self.assertFalse(panel.popup("show"))
            with patch.object(panel,"installed_panel_dir",return_value=root),patch.object(panel.shutil,"which",return_value="/usr/bin/qs"),patch.object(panel.subprocess,"run",side_effect=subprocess.TimeoutExpired("qs",3)) as run:
                with self.assertRaises(ValueError):panel.popup("toggle")
                self.assertEqual(run.call_count,1)
            with patch.object(panel,"installed_panel_dir",return_value=root),patch.object(panel.shutil,"which",return_value="/usr/bin/qs"),patch.object(panel.subprocess,"run",return_value=proc([],1,b"",b"")) as run:
                with self.assertRaises(ValueError):panel.popup("close")
                self.assertEqual(run.call_count,1)

    def test_waybar_explicit_patch_preserves_comments_and_backup(self):
        contents='''{
  // existing notes and URL https://foo/bar
  "modules-right": ["clock", /* legacy */ "custom/rmk",],
  "custom/rmk": {"exec":"original command"},
  "unrelated": {"url":"https://example.org/x,]"},
}'''
        with tempfile.TemporaryDirectory() as d:
            cfg=Path(d)/"config.jsonc";cfg.write_text(contents)
            p=panel.waybar_plan(cfg,"right",None)
            self.assertFalse(p["writes"])
            self.assertEqual(p["before"],["clock","custom/rmk"])
            self.assertEqual(p["after"],["clock","custom/tmk"])
            self.assertEqual(cfg.read_text(),contents)
            with self.assertRaises(ValueError):panel.waybar_apply(cfg,"right",None,"0"*64)
            self.assertEqual(cfg.read_text(),contents)
            result=panel.waybar_apply(cfg,"right",None,p["sha256"])
            self.assertTrue(result["changed"]);self.assertEqual(Path(result["backup"]).read_text(),contents)
            actual=cfg.read_text()
            self.assertIn("// existing notes and URL https://foo/bar",actual)
            self.assertIn('/* legacy */ "custom/tmk"',actual)
            self.assertIn('"custom/rmk": {"exec":"original command"}',actual)
            self.assertIn('"url":"https://example.org/x,]"',actual)
            p2=panel.waybar_plan(cfg,"right",None)
            self.assertFalse(panel.waybar_apply(cfg,"right",None,p2["sha256"])["changed"])
            self.assertEqual(panel.parse_jsonc((HERE/"waybar.jsonc").read_text())["custom/tmk"],panel.waybar_module())

    def test_config_selection_and_refusals(self):
        with tempfile.TemporaryDirectory() as d:
            cfg=Path(d)/"config"
            for src in ('{"include":["x"],"modules-right":[]}', '{"modules-left":["custom/rmk"]}', '{"custom/tmk":{"exec":"other"}}', '[{"modules-right":[]}]'):
                cfg.write_text(src); p=panel.waybar_plan(cfg,"right",None)
                self.assertTrue(p["manual"])
                with self.assertRaises(ValueError):panel.waybar_apply(cfg,"right",None,p["sha256"])
                self.assertEqual(cfg.read_text(),src)
            cfg.write_text('{"modules-right":[],"modules-right":[]}')
            with self.assertRaises(ValueError):panel.waybar_plan(cfg,"right",None)
            for src in ('{}','{"modules-right":[]}', '{"modules-right":["clock",] /* tail */}', '{"modules-right":["clock"]}'):
                cfg.write_text(src);p=panel.waybar_plan(cfg,"right",None)
                patched=panel.waybar_patch(src,p)
                self.assertEqual(panel.parse_jsonc(patched)["modules-right"],p["after"])
            cfg.write_text('{}');link=Path(d)/"link";link.symlink_to(cfg)
            p=panel.waybar_plan(link,"right",None)
            with self.assertRaises(ValueError):panel.waybar_apply(link,"right",None,p["sha256"])

if __name__ == "__main__":
    unittest.main()
