"""Source-only tests: actual local subprocess fixture, no real Rynk device."""
import importlib.machinery,importlib.util,pathlib,tempfile,unittest,json,subprocess,sys,os,contextlib,io
P=pathlib.Path(__file__).resolve().parent
def load(name,path):
 l=importlib.machinery.SourceFileLoader(name,str(path));s=importlib.util.spec_from_loader(name,l);m=importlib.util.module_from_spec(s);l.exec_module(m);return m
cli=load("tmk",P/"tmk");owner=load("owner",P/"tmk-rmk-owner")
def sample():
 return {"connected":True,"device":"shortblock","owner_identity":"rynk:private","session_generation":1,"transport":"usb","layer":0,"layer_name":"BASE",
 "battery_percent":100,"charge_state":"charging","profile":0,"connected_profiles":1,"bonded_profiles":3,"active_transport":"usb","preferred_transport":"ble","wpm":0,"sleeping":False,
 "leds":{"caps_lock":False,"num_lock":False,"scroll_lock":False},"error":None,"edit_session":{"secret":"NOT_EXPOSED"}}
CFG={"device":"shortblock","owner_identity":"rynk:private","alias":"My board"}
class Unit(unittest.TestCase):
 def test_telemetry_private_and_fail_closed(self):
  f=owner.telemetry_snapshot(sample(),CFG);self.assertEqual(f["wpm"],0);self.assertEqual(f["profile"],0)
  self.assertNotIn("owner_identity",f);self.assertNotIn("edit_session",f)
  with self.assertRaises(ValueError):owner.telemetry_snapshot({**sample(),"owner_identity":"rynk:wrong"},CFG)
  for field,bad in [("layer",True),("battery_percent",101),("layer_name","\x1b[2J"),("session_generation",None)]:
   with self.assertRaises(ValueError):owner.telemetry_snapshot({**sample(),field:bad},CFG)
  off=owner.telemetry_snapshot({**sample(),"connected":False},CFG);self.assertIsNone(off["layer"]);self.assertIsNone(off["wpm"])
 def test_session_changes_no_fake_key_events(self):
  f=owner.telemetry_snapshot(sample(),CFG);same=f.copy();changed={**f,"wpm":64,"layer":1,"layer_name":"SYM"}
  next_session={**changed,"session_generation":2,"transport":"ble"}
  records=list(cli.event_records([f,same,changed,next_session]))
  self.assertEqual([r["event"]for r in records],["snapshot","change","session"])
  self.assertEqual(records[1]["changes"]["wpm"],{"from":0,"to":64})
  self.assertNotIn("changes",records[2]);self.assertNotIn("owner_identity",json.dumps(records))
  with self.assertRaises(ValueError):list(cli.event_records([f,{**f,"device":"wrong"}]))
  with self.assertRaises(ValueError):list(cli.event_records([next_session,f]))
  self.assertIn("BT0",cli.render(f));self.assertIn("no keypress capture",cli.render(f))
 def test_choose_update_not_firmware_or_draft(self):
  def release(tag,assets=True,**kw):
   v=tag.removeprefix("tmk-tools-");name=f"rmk-tools-{v}-linux-x86_64.tar.gz"
   return {"tag_name":tag,"draft":False,"prerelease":False,"assets":[{"name":name},{"name":name+".sha256"}]if assets else [],**kw}
  rs=[release("tmk-tools-v0.4.0",draft=True),release("tmk-firmware-2026.12.29.1"),release("tmk-tools-v0.3.3",False),release("tmk-tools-v0.3.2"),release("tmk-tools-v0.3.1")]
  self.assertEqual(cli.choose_update("v0.3.1",rs)["latest_stable"],"v0.3.2")
  self.assertFalse(cli.choose_update("v0.3.2",rs)["update_available"])
  with self.assertRaises(ValueError):cli.choose_update("v0.3.1",rs[:3])
 def test_selected_owner_stream_identity_and_changed_enrollment(self):
  class Peer:
   def __init__(self,data):self.data=data;self.sent=[]
   def __enter__(self):return self
   def __exit__(self,*a):pass
   def sendall(self,b):self.sent.append(b)
   def settimeout(self,v):pass
   def recv(self,n):return self.data.pop(0)if self.data else b""
  old=(owner.find_selected,owner.managed_socket,owner.all_configs)
  try:
   peer=Peer([json.dumps(sample()).encode()+b"\n"]);owner.find_selected=lambda p:CFG;owner.managed_socket=lambda:peer;owner.all_configs=lambda: {"default":CFG}
   output=io.StringIO()
   with contextlib.redirect_stdout(output):owner.telemetry("default",False)
   self.assertEqual(peer.sent,[b"status\n"]);self.assertEqual(json.loads(output.getvalue())["wpm"],0)
   peer=Peer([json.dumps({**sample(),"owner_identity":"rynk:foreign"}).encode()+b"\n"])
   with self.assertRaises(ValueError):owner.telemetry("default",True)
   self.assertEqual(peer.sent,[b"watch\n"])
   owner.all_configs=lambda: {"default":{**CFG,"owner_identity":"rynk:new"}}
   with self.assertRaises(ValueError):owner.telemetry("default",True)
  finally:owner.find_selected,owner.managed_socket,owner.all_configs=old
 def test_all_panel_formats_offline_and_status(self):
  panel=load("panel",P/"panel-examples/tmk-panel.py")
  v=owner.telemetry_snapshot(sample(),CFG)
  for fmt in ("waybar","yasb","swiftbar","argos","kargos","text"):
   result=panel.format_status(v,fmt,"/usr/local/bin/tmk","default")
   self.assertIn("BASE",result);self.assertIn("0 WPM",result)
   self.assertIn("offline",panel.format_status({},fmt,"/usr/local/bin/tmk","default"))
  self.assertEqual(json.loads(panel.format_status(v,"waybar","/usr/local/bin/tmk","board-aaaaaaaaaaaa"))["class"],"disconnected")
 def test_actual_fixture_subprocess_cli(self):
  with tempfile.TemporaryDirectory()as td:
   td=pathlib.Path(td);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   f=owner.telemetry_snapshot(sample(),CFG)
   helper=td/"tmk-rmk-owner"
   helper.write_text("#!/usr/bin/env python3\nimport json,sys\nf="+repr(f)+"\n"
    +"if sys.argv[1:]==['list']:\n print(json.dumps({'profiles':[{'profile_id':'default','device':'shortblock','alias':'My Board','configured':True,'active':True,'enabled':False,'owner_identity':'rynk:private'}],'pinned_profile':'default'}))\nelif sys.argv[1:]==['telemetry','--profile','default']:\n print(json.dumps(f))\nelif sys.argv[1:]==['telemetry','--profile','default','--watch']:\n print(json.dumps(f));print(json.dumps({**f,'wpm':9}));print(json.dumps({**f,'session_generation':2,'transport':'ble'}))\nelse: sys.exit(9)\n")
   helper.chmod(0o700)
   launch=td/"tmk-rmk";launch.write_text("#!/usr/bin/env python3\nimport sys,json\nprint(json.dumps(sys.argv[1:]))\n");launch.chmod(0o700)
   def run(*a):return subprocess.run([sys.executable,str(td/"tmk"),*a],capture_output=True,text=True)
   r=run();self.assertEqual(r.returncode,0);self.assertIn("tmk --help",r.stdout);self.assertIn("tmk --skill",r.stdout)
   r=run("--help");self.assertEqual(r.returncode,0);self.assertIn("{gui,devices,status,tui,events,update,upgrade,uninstall,help}",r.stdout)
   for command in ("gui","devices","status","tui","events","update","upgrade","uninstall"):
    r=run(command,"--help");self.assertEqual(r.returncode,0,(command,r.stderr));self.assertIn("EXAMPLES",r.stdout)
   r=run("help","status");self.assertEqual(r.returncode,0);self.assertIn("--profile PROFILE",r.stdout);self.assertIn("one snapshot",r.stdout)
   r=run("help","not-a-command");self.assertEqual(r.returncode,2);self.assertIn("Unknown help topic",r.stderr)
   r=run("--skill");self.assertEqual(r.returncode,0,r.stderr);self.assertIn("# TMK CLI skill",r.stdout)
   for command in ("gui","devices","status","tui","events","update","upgrade","uninstall"):
    self.assertIn(f"tmk {command} --help",r.stdout)
   self.assertIn("best-effort",r.stdout);self.assertIn("does not push per-key events",r.stdout)
   r=run("status","--profile","default","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(json.loads(r.stdout)["wpm"],0)
   r=run("devices","--json");self.assertEqual(r.returncode,0);self.assertNotIn("rynk:private",r.stdout)
   r=run("events","--profile","default");self.assertEqual(r.returncode,1);self.assertEqual([json.loads(x)["event"]for x in r.stdout.splitlines()],["snapshot","change","session","stream_end"])
   r=run("gui","--profile","default");self.assertEqual(json.loads(r.stdout),["--profile","default"])
   r=run("gui","--profile","default","--x11");self.assertEqual(json.loads(r.stdout),["--x11","--profile","default"])
   r=run("--version");self.assertEqual(json.loads(r.stdout),["--version"])
   r=run("events");self.assertEqual(r.returncode,2)
   r=run("upgrade","--version","v0.4.0","--yes");self.assertEqual(r.returncode,1);self.assertIn("tmk:",r.stderr)
   r=run("uninstall","--yes");self.assertEqual(r.returncode,1);self.assertIn("tmk:",r.stderr)
if __name__=="__main__":unittest.main()
