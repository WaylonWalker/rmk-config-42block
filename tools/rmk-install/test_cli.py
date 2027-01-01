"""Source-only tests: actual local subprocess fixture, no real Rynk device."""
import importlib.machinery,importlib.util,pathlib,tempfile,unittest,json,subprocess,sys,os,contextlib,io,hashlib
from unittest.mock import patch
P=pathlib.Path(__file__).resolve().parent
def load(name,path):
 l=importlib.machinery.SourceFileLoader(name,str(path));s=importlib.util.spec_from_loader(name,l);m=importlib.util.module_from_spec(s);l.exec_module(m);return m
cli=load("tmk",P/"tmk");owner=load("owner",P/"tmk-rmk-owner");inventory=load("inventory",P/"keymap_inventory.py")
def sample():
 return {"connected":True,"device":"shortblock","owner_identity":"rynk:private","session_generation":1,"transport":"usb","layer":0,"layer_name":"BASE",
 "battery_percent":100,"charge_state":"charging","profile":0,"connected_profiles":1,"bonded_profiles":3,"active_transport":"usb","preferred_transport":"ble","wpm":0,"sleeping":False,
 "leds":{"caps_lock":False,"num_lock":False,"scroll_lock":False},"error":None,"edit_session":{"secret":"NOT_EXPOSED"}}
CFG={"device":"shortblock","owner_identity":"rynk:private","alias":"My board"}
class Unit(unittest.TestCase):
 def test_embedded_skill_matches_repository_source(self):
  source=P.parent.parent/"skills"/"tmk-agent"/"SKILL.md"
  self.assertEqual(cli.AGENT_SKILL.rstrip()+"\n",source.read_text())
 def test_browser_metadata_matches_candidate_without_registering_a_device_command(self):
  runtime=json.loads(subprocess.check_output([str(P/"tmk"),"schema","--json"],text=True))
  source=json.loads((P.parent.parent/"skills"/"tmk-agent"/"manifest.json").read_text())
  self.assertEqual(runtime["browser"],source["browser"])
  self.assertFalse(runtime["browser"]["device_writes"])
  self.assertFalse(runtime["browser"]["native_owner_bridge"])
  self.assertFalse(any(op["id"].startswith("browser.") for op in runtime["operations"]))
 def test_layer_plan_owner_and_cli_exact_redacted_receipts(self):
  position={"layer":1,"row":2,"col":3}
  old={"Single":{"Key":{"Hid":"A"}}};new={"Single":{"LayerOn":2}}
  raw={"ok":True,"stage":"plan","plan_kind":"existing-layer-action","eligible":True,"position":position,
       "old_action":old,"new_action":new,"compiled_layer_count":4,"write_attempted":False,"apply_authorized":False,
       "layer_apply_supported":False,"route_verified":False,"indirect_references_verified":False,
       "warnings":["ROUTE_REACHABILITY_NOT_ANALYZED","INDIRECT_REFERENCES_NOT_VERIFIED"],
       "device":"shortblock","owner_identity":"rynk:private","session_generation":7,"transport":"usb"}
  with patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",return_value={"default":CFG}),patch.object(owner,"peer_json",return_value=raw) as read:
   receipt=owner.enrolled_layer_plan("default",1,2,3,"Hid:A","LayerOn:2")
   read.assert_called_once_with("plan-layer-key 1 2 3 Hid:A LayerOn:2",timeout=50)
  self.assertNotIn("rynk:private",json.dumps(receipt))
  self.assertTrue(receipt["eligible"]);self.assertFalse(receipt["layer_apply_supported"])
  _,args=cli.parse(["config","layer-plan","--profile","default","--layer","1","--row","2","--col","3","--expect","Hid:A","--set","LayerOn:2","--json"])
  with patch.object(cli,"check_owner_capability_package"),patch.object(cli,"small_json",return_value=receipt) as helper:
   result=cli.layer_plan_result(args)
   helper.assert_called_once_with([cli.OWNER,"layer-plan","--profile","default","--layer",1,"--row",2,"--col",3,"--expect","Hid:A","--set","LayerOn:2"],timeout=60)
  self.assertTrue(result["eligible"]);self.assertEqual(result["replacement_action"],new);self.assertFalse(result["route_verified"])
  for bad in (
    {**raw,"owner_identity":"rynk:other"},{**raw,"transport":"ble"},
    {**raw,"position":{**position,"layer":True}},{**raw,"old_action":{"Single":{"Key":{"Hid":"B"}}}},
    {**raw,"new_action":{"Single":{"LayerOn":True}}},{**raw,"compiled_layer_count":2},
    {**raw,"warnings":[]},{**raw,"layer_apply_supported":True},{**raw,"token":"PRIVATE"},
  ):
   with self.assertRaises(ValueError):owner.layer_plan_snapshot(bad,CFG,position,"Hid:A","LayerOn:2")
  for bad in (
    {**receipt,"profile_id":"board-aaaaaaaaaaaa"},{**receipt,"position":{**position,"layer":True}},
    {**receipt,"replacement_action":{"Single":{"LayerOn":True}}},
    {**receipt,"warnings":["PRIVATE"]},{**receipt,"route_verified":True},{**receipt,"apply_authorized":True},
    {**receipt,"owner_identity":"rynk:private"},
  ):
   with patch.object(cli,"check_owner_capability_package"),patch.object(cli,"small_json",return_value=bad):
    result=cli.layer_plan_result(args)
    self.assertFalse(result["eligible"]);self.assertFalse(result["identity_verified"])
    self.assertNotIn("PRIVATE",json.dumps(result))
  no={k:raw[k] for k in ("ok","stage","eligible","write_attempted","apply_authorized","device","owner_identity","session_generation","transport")}
  no.update(ok=False,eligible=False,error_code="FORK_REFERENCE")
  receipt=owner.layer_plan_snapshot(no,CFG,position,"Hid:A","LayerOn:2")
  with patch.object(cli,"check_owner_capability_package"),patch.object(cli,"small_json",return_value=receipt):
   result=cli.layer_plan_result(args)
   self.assertEqual(result["error_code"],"FORK_REFERENCE");self.assertFalse(result["eligible"])
  for token in ("LayerOn:256","LayerOn:01","LayerOn:-1","Hid:LCtrl","LayerToggle:2","No extra"):
   with self.assertRaises(ValueError):owner.layer_plan_spec(token,True)
  with self.assertRaises(ValueError):owner.layer_plan_spec("Hid:A")
  self.assertEqual(owner.layer_plan_spec("No"),"No")
  self.assertEqual(cli.layer_plan_spec("Transparent"),"Transparent")

 def test_verify_device_receipt_and_router_fail_closed(self):
  receipt={"schema":1,"operation":"verify-firmware","profile_id":"default","model_id":"shortblock","product":"shortblock","transport":"usb",
           "session_generation":9,"source_revision":"9ca386e2621d68d08f4c95d253207379e59290c4","workflow_run_id":52408585852,
           "expected_uf2_sha256":"a"*64,"layout_postcard_sha256":"b"*64,"dimensions":{"rows":4,"columns":12,"layers":12,"positions":42},
           "identity_verified":True,"compiled_layout_matches":True,"exact_binary_verified":False,"stored_keymap_verified":False,
           "bootloader_runtime_identity_verified":False,"physical_compatibility":"unverified","write_attempted":False,"flash_authorized":False}
  _,args=cli.parse(["firmware","verify-device","shortblock","--profile","default","--expected-generation","9","--json"])
  output=io.StringIO()
  with patch.object(cli,"check_owner_capability_package"),patch.object(cli,"small_json",return_value=receipt) as helper,contextlib.redirect_stdout(output):
   self.assertEqual(cli.run_verify_device(args),0)
   helper.assert_called_once_with([cli.OWNER,"verify-firmware","--profile","default","--model","shortblock","--expected-generation",9],timeout=60)
  d=json.loads(output.getvalue());self.assertEqual(d["operation"],"verify-device");self.assertFalse(d["flash_authorized"])
  for bad in (
    {**receipt,"serial":"PRIVATE"},
    {**receipt,"session_generation":10},
    {**receipt,"transport":"ble"},
    {**receipt,"physical_compatibility":"verified"},
    {**receipt,"exact_binary_verified":True},
    {**receipt,"flash_authorized":True},
    {**receipt,"profile_id":"board-aaaaaaaaaaaa"},
  ):
   with self.assertRaises(ValueError):cli.verify_device_receipt(bad,"default","shortblock",9)
  with self.assertRaises(SystemExit):cli.parse(["firmware","verify-device","shortblock","--profile","default","--expected-generation",str(2**64)])

 def test_inventory_owner_uses_one_layout_read_and_redacts(self):
  raw=self.layout_sample()
  keys=raw["layout"]["variants"][0]["keys"];raw["capabilities"].update(max_macros=4,macro_space_size=512)
  raw["keymap"]["actions"]=["No"]*96
  i=keys[0]["row"]*12+keys[0]["col"]
  raw["keymap"]["actions"][i]={"Single":{"TriggerMacro":1}}
  hidden=next(i for i in range(48) if i not in {k["row"]*12+k["col"] for k in keys})
  raw["keymap"]["actions"][hidden]={"Single":{"TriggerMacro":3}}
  output=io.StringIO()
  with patch.object(owner,"inventory_projector",return_value=inventory.project_inventory),patch.object(owner,"find_selected",return_value=CFG),patch.object(owner,"all_configs",return_value={"default":CFG}),patch.object(owner,"peer_json",return_value=raw) as read,contextlib.redirect_stdout(output):
   owner.enrolled_inventory("default")
   read.assert_called_once_with("layout",timeout=50)
  d=json.loads(output.getvalue())
  self.assertEqual(cli.validate_inventory(d,"default"),d)
  self.assertEqual(d["macro_capacity"]["directly_referenced_slots"],[1])
  self.assertEqual(d["layers"][0]["counts"],{"no":41,"transparent":0,"assigned":1,"unknown":0})
  for secret in ("rynk:private","NOT_EXPOSED","UNUSED_PRIVATE_FIXTURE","owner_identity","key_positions","binding_labels","actions"):
   self.assertNotIn('"'+secret+'"',output.getvalue())
  self.assertNotIn("rynk:private",output.getvalue())
  with self.assertRaises(ValueError):owner.inventory_snapshot({**raw,"owner_identity":"rynk:other"},CFG,inventory.project_inventory)
  with self.assertRaises(ValueError):owner.inventory_snapshot({**raw,"keymap":{**raw["keymap"],"actions":[]}},CFG,inventory.project_inventory)

 def test_inventory_validation_rejects_raw_and_wrong_identity(self):
  base=inventory.project_inventory(["No",{"Single":{"TriggerMacro":1}},{"Single":{"LayerOn":0}},"Transparent"],[{"row":0,"col":0},{"row":0,"col":1}],1,2,2,3,256)
  d={**base,"profile_id":"default","device":"shortblock","transport":"usb","session_generation":9,"identity_verified":True,"access":"read-only"}
  self.assertEqual(cli.validate_inventory(d,"default"),d)
  for mutate in (
   lambda x:x.update(raw_actions=["PRIVATE"]),
   lambda x:x.update(profile_id="board-aaaaaaaaaaaa"),
   lambda x:x["macro_capacity"].update(occupancy=0),
   lambda x:x["macro_capacity"].update(contents_read=True),
   lambda x:x["layers"][0]["direct_references"][0].update(action="PRIVATE"),
   lambda x:x["layers"][0]["direct_references"][0].update(index=3),
   lambda x:x["layers"][0]["counts"].update(no=20),
   lambda x:x.update(free_layers=[1]),
  ):
   copy=json.loads(json.dumps(d));mutate(copy)
   with self.assertRaises(ValueError):cli.validate_inventory(copy,"default")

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
   r=run("--help");self.assertEqual(r.returncode,0);self.assertIn("{version,completions,gui,devices,setup,schema,skill,behaviors,inventory,macro,inspect,layout,find,firmware,config,status,tui,events,update,upgrade,uninstall,help}",r.stdout)
   for command in ("version","completions","gui","devices","setup","schema","skill","behaviors","inventory","macro","inspect","layout","find","firmware","config","status","tui","events","update","upgrade","uninstall"):
    r=run(command,"--help");self.assertEqual(r.returncode,0,(command,r.stderr));self.assertIn("Examples:",r.stdout)
   r=run("help","status");self.assertEqual(r.returncode,0);self.assertIn("--profile PROFILE",r.stdout);self.assertIn("owner status snapshot",r.stdout)
   r=run("help","not-a-command");self.assertEqual(r.returncode,2);self.assertIn("Unknown help topic",r.stderr)
   r=run("--skill");self.assertEqual(r.returncode,0,r.stderr);self.assertIn("# TMK agent skill",r.stdout)
   for command in ("version","completions","gui","devices","setup","schema","skill","behaviors","inventory","macro","inspect","layout","find","firmware","config","status","tui","events","update","upgrade","uninstall"):
    self.assertIn(f"tmk {command} --help",r.stdout)
   self.assertIn("best-effort",r.stdout);self.assertIn("does not push per-key events",r.stdout);self.assertIn("tmk schema --json",r.stdout)
   r=run("help","firmware","verify");self.assertEqual(r.returncode,0);self.assertIn("Verify explicit local UF2",r.stdout)
   r=run("status","--profile","default","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(json.loads(r.stdout)["wpm"],0)
   r=run("devices","--json");self.assertEqual(r.returncode,0);self.assertNotIn("rynk:private",r.stdout)
   r=run("events","--profile","default");self.assertEqual(r.returncode,1);self.assertEqual([json.loads(x)["event"]for x in r.stdout.splitlines()],["snapshot","change","session","stream_end"])
   r=run("gui","--profile","default");self.assertEqual(json.loads(r.stdout),["--profile","default"])
   r=run("gui","--profile","default","--x11");self.assertEqual(json.loads(r.stdout),["--x11","--profile","default"])
   r=run("--version");self.assertEqual(json.loads(r.stdout),["--version"])
   r=run("version","--json");self.assertEqual(json.loads(r.stdout),["--version-json"])
   r=run("completions","fish");self.assertEqual(r.returncode,0);self.assertIn("verify-artifact",r.stdout);self.assertIn("inspect-binding",r.stdout)
   r=run("events");self.assertEqual(r.returncode,2)
   r=run("upgrade","--version","v0.4.0","--yes");self.assertEqual(r.returncode,1);self.assertIn("tmk:",r.stderr)
   r=run("uninstall","--yes");self.assertEqual(r.returncode,1);self.assertIn("tmk:",r.stderr)

 def layout_sample(self):
  geometry=json.loads((P.parent/"rmk-desktop/tests/fixtures/42-source-layout.json").read_text())
  keys=geometry["variants"][0]["keys"];rows,cols,layers=4,12,2
  labels=["UNUSED_PRIVATE_FIXTURE"]*(rows*cols*layers)
  for layer in range(layers):
   for key in keys:
    labels[(layer*rows+key["row"])*cols+key["col"]]="Single(Key(Hid(Enter)))" if key is keys[0] else "Single(Key(Hid(A)))"
  caps={k:0 for k in ("num_encoders","max_combos","max_combo_keys","max_macros","macro_space_size","max_morses","max_patterns_per_key","max_forks","num_split_peripherals","num_ble_profiles","max_connections","max_payload_size","max_bulk_keys","max_bulk_items")}
  caps.update(num_rows=rows,num_cols=cols,num_layers=layers,macros_writable=False,storage_enabled=True,lighting_enabled=False,is_split=False,ble_enabled=True,bulk_transfer_supported=True,dongle_profile=None)
  return {**sample(),"layout":geometry,"keymap":{"rows":rows,"cols":cols,"layers":layers,"layer_names":["Base","Symbols"],"labels":labels,"actions":["SECRET_ACTION_NOT_EXPOSED"]*len(labels)},"device_info":{"product_name":"shortblock","serial_number":"rynk:private"},"capabilities":caps,"lock":{"locked":True,"unlocking":False,"key_positions":[[0,2],[0,10]]}}
 def test_layout_redacted_source_geometry_and_literal_find(self):
  raw=self.layout_sample();d=owner.layout_snapshot(raw,CFG)
  blob=json.dumps(d)
  for secret in ("rynk:private","NOT_EXPOSED","SECRET_ACTION_NOT_EXPOSED","UNUSED_PRIVATE_FIXTURE","key_positions","owner_identity","edit_session"):
   self.assertNotIn(secret,blob)
  self.assertEqual(len(d["layout"]["keys"]),42);self.assertEqual(len(d["keymap"]["binding_labels"][0]),42)
  self.assertEqual(cli.inspect_layout(d)["physical_key_count"],42)
  found=cli.find_bindings(d,"enter",None,None,None,100);self.assertEqual(found["total"],2)
  first=cli.find_bindings(d,"enter","symbols",0,0,1);self.assertEqual(first["matches"][0]["layer"],1)
  truncated=cli.find_bindings(d,"hid(a)",None,None,None,1);self.assertEqual(truncated["total"],82);self.assertTrue(truncated["truncated"])
  with self.assertRaises(ValueError):cli.find_bindings(d,"enter","bogus",None,None,10)
  with self.assertRaises(ValueError):cli.find_bindings(d,None,None,None,None,10)
 def test_layout_refuses_wrong_or_malformed_data(self):
  import copy
  raw=self.layout_sample()
  for bad in (
   {**raw,"owner_identity":"rynk:other"},
   {**raw,"device_info":{**raw["device_info"],"serial_number":"rynk:other"}},
   {**raw,"session_generation":None},
   {**raw,"connected":False},
   {**raw,"keymap":{**raw["keymap"],"labels":[]}},
   {**raw,"layout":{"variants":[],"default_variant":0}},
   {**raw,"capabilities":{**raw["capabilities"],"num_rows":True}},
  ):
   with self.assertRaises(ValueError):owner.layout_snapshot(bad,CFG)
  bad=copy.deepcopy(raw);bad["layout"]["variants"][0]["keys"].append(bad["layout"]["variants"][0]["keys"][0])
  with self.assertRaises(ValueError):owner.layout_snapshot(bad,CFG)
  bad=copy.deepcopy(raw);bad["layout"]["variants"][0]["keys"][0]["rect"]["x"]=float("nan")
  with self.assertRaises(ValueError):owner.layout_snapshot(bad,CFG)
 def test_enrolled_layout_exact_single_command_and_rechecked_registry(self):
  old=(owner.find_selected,owner.peer_json,owner.all_configs)
  try:
   owner.find_selected=lambda p:CFG
   owner.all_configs=lambda:{"default":CFG}
   requests=[]
   def reply(command,timeout):
    requests.append((command,timeout))
    return self.layout_sample()
   owner.peer_json=reply;out=io.StringIO()
   with contextlib.redirect_stdout(out):owner.enrolled_layout("default")
   self.assertEqual(requests,[("layout",50)])
   self.assertEqual(json.loads(out.getvalue())["profile_id"],"default")
   checks=iter([{"default":CFG},{"default":{**CFG,"owner_identity":"changed"}}]);owner.all_configs=lambda:next(checks)
   with self.assertRaises(ValueError):owner.enrolled_layout("default")
  finally:owner.find_selected,owner.peer_json,owner.all_configs=old
 def test_agent_cli_real_subprocess_read_only_fixture(self):
  with tempfile.TemporaryDirectory() as td:
   td=pathlib.Path(td);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   helper=td/"tmk-rmk-owner";capture=owner.layout_snapshot(self.layout_sample(),CFG);calls=td/"calls"
   helper.write_text("#!/usr/bin/env python3\nimport sys,json,pathlib\nwith pathlib.Path("+repr(str(calls))+").open('a') as f:f.write(repr(sys.argv[1:])+'\\n')\nif sys.argv[1:]==['layout','--profile','default']:print(json.dumps("+repr(capture)+"))\nelse:sys.exit(9)\n")
   helper.chmod(0o700)
   def run(*a):return subprocess.run([sys.executable,str(td/"tmk"),*a],capture_output=True,text=True)
   r=run("schema","--json");self.assertEqual(r.returncode,0,r.stderr);schema=json.loads(r.stdout)
   self.assertIn("flash",schema["unimplemented"]);self.assertIn("layout.get",[o["id"] for o in schema["operations"]])
   self.assertEqual(len(schema["operations"]),len(set(o["id"] for o in schema["operations"])))
   self.assertTrue({"skill.install.plan","skill.install.confirm","inventory","firmware.verify-device","config.layer-plan"}<=set(schema["unavailable"]))
   r=run("config","layer-plan","--profile","default","--layer","1","--row","2","--col","3","--expect","Hid:A","--set","LayerOn:2","--json");self.assertNotEqual(r.returncode,0);self.assertEqual(json.loads(r.stdout)["error_code"],"LAYER_PLAN_UNAVAILABLE_OR_MALFORMED")
   r=run("inventory","--profile","default","--json");self.assertNotEqual(r.returncode,0);self.assertEqual(json.loads(r.stdout)["error_code"],"INVENTORY_UNAVAILABLE_OR_MALFORMED")
   r=run("skill","install","--dest",str(td/"tmk-agent"),"--plan")
   self.assertNotEqual(r.returncode,0);self.assertEqual(json.loads(r.stdout)["error_code"],"SKILL_PACKAGE_UNAVAILABLE")
   self.assertFalse((td/"tmk-agent").exists())
   self.assertNotEqual(run("skill","install","--dest",str(td/"tmk-agent")).returncode,0)
   r=run("skill","show");self.assertEqual(r.returncode,0,r.stderr);self.assertTrue(r.stdout.startswith("---\nname: tmk-agent\n"))
   r=run("inspect","--profile","default","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(json.loads(r.stdout)["physical_key_count"],42)
   r=run("layout","get","--profile","default","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertNotIn("rynk:private",r.stdout)
   r=run("find","--profile","default","--query","Enter","--layer","0","--json");self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(json.loads(r.stdout)["total"],1)
   r=run("find","--profile","default");self.assertNotEqual(r.returncode,0)
   r=run("find","--profile","board-aaaaaaaaaaaa","--row","0");self.assertNotEqual(r.returncode,0)
   for line in calls.read_text().splitlines():self.assertIn(line,("['layout', '--profile', 'default']","['layout', '--profile', 'board-aaaaaaaaaaaa']"))


 def route_fixture(self,grid,default):
  layers=len(grid);cols=len(grid[0])
  keys=[{"row":0,"col":c,"rect":{"x":c,"y":0,"w":1,"h":1},"r":0,"rect2":None} for c in range(cols)]
  model={"schema":1,"default_layer":default,"kinds":[[owner.route_key_kind(a,layers) for a in row] for row in grid]}
  labels=[[json.dumps(a,separators=(",",":")) for a in row] for row in grid]
  return {"profile_id":"default","device":"shortblock","session_generation":4,"layout":{"keys":keys},
          "keymap":{"rows":1,"cols":cols,"layers":layers,"layer_names":[f"L{i}" for i in range(layers)],"binding_labels":labels},"route_model":model}
 def path_to(self,d,layer,col,query=None):
  result=cli.find_bindings(d,query,str(layer),0,col,10)
  self.assertEqual(result["total"],1)
  cli.add_access_paths(d,result,query)
  return result["matches"][0]["access_path"],result["path_model"]
 def test_typed_layer_path_taphold_nested_and_actual_default(self):
  grid=[
   [{"TapHold":[{"Key":{"Hid":"T"}},{"LayerOn":1},0]},"No","No"],
   ["No",{"Single":{"LayerOn":2}},"No"],
   ["No","No",{"Single":{"Key":{"Hid":"Enter"}}}]
  ]
  d=self.route_fixture(grid,0)
  route,meta=self.path_to(d,2,2,"Enter")
  self.assertEqual(route["status"],"candidate")
  self.assertEqual([s["gesture"] for s in route["steps"]],["hold_wait_for_layer","hold","press_release","release","release"])
  self.assertEqual([s["key"]["col"] for s in route["steps"]],[0,1,2,1,0])
  self.assertFalse(route["physically_verified"]);self.assertEqual(meta["default_layer"],0)
  route,meta=self.path_to(self.route_fixture(grid,1),2,2,"Enter")
  self.assertEqual([s["key"]["col"] for s in route["steps"]],[1,2,1]);self.assertEqual(meta["default_layer"],1)
  direct,_=self.path_to(d,0,0,"T")
  self.assertEqual(direct["steps"][0]["gesture"],"tap")
  ambiguous,_=self.path_to(d,0,0)
  self.assertEqual(ambiguous["status"],"unknown_target_gesture");self.assertEqual(ambiguous["steps"][0]["gesture"],"tap_or_hold_unknown")
  macro=self.route_fixture([[{"Single":{"TriggerMacro":0}}]],0)
  direct_macro,_=self.path_to(macro,0,0)
  self.assertEqual(direct_macro["status"],"candidate");self.assertEqual(direct_macro["steps"][0]["target_action"],"macro_trigger")
  self.assertFalse(direct_macro["steps"][0]["macro_body_expanded"])
  hold_grid=[[{"TapHold":[{"Key":{"Hid":"T"}},{"Key":{"Hid":"Escape"}},0]}]]
  hold_map=self.route_fixture(hold_grid,0);hold_result=cli.find_bindings(hold_map,None,"0",0,0,10)
  cli.add_access_paths(hold_map,hold_result,None,"hold")
  self.assertEqual(hold_result["matches"][0]["access_path"]["steps"][0]["gesture"],"hold_wait_for_resolution")
 def test_toggle_oneshot_and_route_alternatives(self):
  for action,gesture in [({"Single":{"LayerToggle":1}},"tap_to_toggle"),
                         ({"Single":{"LayerToggleOnly":1}},"tap_to_toggle_only"),
                         ({"Single":{"OneShotLayer":1}},"tap_to_arm_layer")]:
   grid=[[action,"No","No"],["No","No",{"Single":{"Key":{"Hid":"Enter"}}}]]
   route,meta=self.path_to(self.route_fixture(grid,0),1,2,"Enter")
   self.assertEqual(route["status"],"candidate")
   self.assertEqual([step["gesture"] for step in route["steps"]],[gesture,"press_release"])
   self.assertEqual(route["steps"][0]["activates_layer"],1)
   if gesture=="tap_to_arm_layer":self.assertTrue(any("target action before" in item for item in route["assumptions"]))
   self.assertFalse(route["physically_verified"]);self.assertFalse(meta["physically_verified"])
  grid=[[{"Single":{"LayerOn":1}},{"Single":{"LayerOn":1}},"No"],
        ["No","No",{"Single":{"Key":{"Hid":"Enter"}}}]]
  d=self.route_fixture(grid,0);result=cli.find_bindings(d,"Enter","1",0,2,10);cli.add_access_paths(d,result,"Enter")
  self.assertEqual(len(result["matches"][0]["access_paths"]),2)
  self.assertEqual(result["matches"][0]["access_path"],result["matches"][0]["access_paths"][0])
  self.assertEqual([route["steps"][0]["key"]["col"] for route in result["matches"][0]["access_paths"]],[0,1])
 def test_toggle_one_shot_do_not_infer_unmodeled_macro_layer_changes(self):
  for action in ({"Single":{"LayerToggle":1}},{"Single":{"LayerToggleOnly":1}},{"Single":{"OneShotLayer":1}}):
   d=self.route_fixture([[action,"No"],["No",{"Single":{"Key":{"Hid":"Enter"}}}]],0)
   route,_=self.path_to(d,1,1,"Enter");self.assertEqual(route["status"],"candidate")
  macro=self.route_fixture([[{"Single":{"TriggerMacro":0}},"No"],["No",{"Single":{"Key":{"Hid":"Enter"}}}]],0)
  route,_=self.path_to(macro,1,1,"Enter")
  self.assertEqual(route["status"],"not_found_within_model")
 def test_nested_one_shot_hold_and_higher_layer_blocker(self):
  grid=[
   [{"Single":{"OneShotLayer":1}},"No","No","No"],
   ["No",{"Single":{"LayerOn":2}},"No","No"],
   ["No","No",{"Single":{"Key":{"Hid":"Enter"}}},"No"]
  ]
  route,_=self.path_to(self.route_fixture(grid,0),2,2,"Enter")
  self.assertEqual([step["gesture"] for step in route["steps"]],
      ["tap_to_arm_layer","hold","press_release","release"])
  self.assertEqual(route["steps"][1]["key"]["layer"],1)
  self.assertEqual(route["active_layers_at_binding"],[0,1,2])
  self.assertTrue(any("target action before" in item for item in route["assumptions"]))
  transparent=[
   [{"Single":{"OneShotLayer":1}},"No","No"],
   ["No",{"Single":{"LayerOn":2}},{"Single":{"Key":{"Hid":"Enter"}}}],
   ["No","No","Transparent"]
  ]
  d=self.route_fixture(transparent,0);result=cli.find_bindings(d,"Enter","1",0,2,10);cli.add_access_paths(d,result,"Enter")
  paths=result["matches"][0]["access_paths"]
  self.assertEqual(paths[0]["status"],"candidate")
  self.assertIn([0,1,2],[path["active_layers_at_binding"] for path in paths])
  mixed=[
   [{"Single":{"OneShotLayer":1}},"No"],
   ["No",{"Single":{"LayerToggle":2}}],
   ["No",{"Single":{"Key":{"Hid":"Enter"}}}]
  ]
  route,_=self.path_to(self.route_fixture(mixed,0),2,1,"Enter")
  self.assertEqual(route["status"],"not_found_within_model")
  priority=[
   [{"Single":{"LayerOn":1}},"No",{"Single":{"Key":{"Hid":"A"}}}],
   ["No","No",{"Single":{"Key":{"Hid":"B"}}}]
  ]
  d=self.route_fixture(priority,0);result=cli.find_bindings(d,"A","0",0,2,10);cli.add_access_paths(d,result,"A")
  paths=result["matches"][0]["access_paths"]
  self.assertEqual(len(paths),1);self.assertEqual(paths[0]["active_layers_at_binding"],[0])
  priority[1][2]="Transparent"
  d=self.route_fixture(priority,0);result=cli.find_bindings(d,"A","0",0,2,10);cli.add_access_paths(d,result,"A")
  self.assertEqual(len(result["matches"][0]["access_paths"]),2)
  self.assertIn([0,1],[path["active_layers_at_binding"] for path in result["matches"][0]["access_paths"]])
 def test_builtin_tri_layer_and_transparent_fallthrough(self):
  grid=[
   [{"Single":"TriLayerLower"},{"Single":"TriLayerUpper"},"No"],
   ["No","Transparent","No"],
   ["No","No","No"],
   ["No","No",{"Single":{"Key":{"Hid":"F11"}}}]
  ]
  route,meta=self.path_to(self.route_fixture(grid,0),3,2,"F11")
  self.assertEqual(route["status"],"candidate")
  self.assertEqual([s["key"]["col"] for s in route["steps"]],[0,1,2,1,0])
  self.assertEqual(route["active_layers_at_binding"],[0,1,2,3])
  grid[1][1]="No"
  route,_=self.path_to(self.route_fixture(grid,0),3,2,"F11")
  self.assertEqual(route["status"],"not_found_within_model")
  grid[0][0]={"Single":{"LayerOn":1}};grid[0][1]={"Single":{"LayerOn":2}}
  grid[1][1]="Transparent"
  route,_=self.path_to(self.route_fixture(grid,0),3,2,"F11")
  self.assertEqual(route["status"],"not_found_within_model") # no invented configured triangle
 def test_route_unknown_default_and_bounded_unreachable(self):
  grid=[["No"]*6 for _ in range(6)]
  for l in range(5):grid[l][l]={"Single":{"LayerOn":l+1}}
  grid[5][5]={"Single":{"Key":{"Hid":"E"}}}
  d=self.route_fixture(grid,0);path,meta=self.path_to(d,5,5)
  self.assertEqual(path["status"],"not_found_within_model");self.assertTrue(meta["bounded"])
  d["route_model"]=None;path,meta=self.path_to(d,5,5)
  self.assertEqual(path["status"],"unknown");self.assertEqual(meta["status"],"unavailable")
  self.assertEqual(owner.route_key_kind({"Single":{"LayerOn":999}},3)["kind"],"unsupported")
  self.assertEqual(owner.route_key_kind({"Single":"TriLayerLower"},3)["activation"],{"layer":1,"builtin_tri":False})
  self.assertEqual(owner.route_key_kind({"Single":"TriLayerUpper"},2)["kind"],"unsupported")
  self.assertEqual(owner.route_key_kind({"Morse":0},6)["kind"],"unsupported")
 def test_route_projection_from_enrolled_snapshot_and_subprocess(self):
  raw=self.layout_sample();raw["default_layer"]=0
  keys=raw["layout"]["variants"][0]["keys"];km=raw["keymap"];cols=km["cols"]
  km["actions"]=["No"]*len(km["actions"])
  k0,k1=keys[0],keys[1]
  km["actions"][k0["row"]*cols+k0["col"]]={"TapHold":[{"Key":{"Hid":"T"}},{"LayerOn":1},0]}
  km["actions"][(km["rows"]+k1["row"])*cols+k1["col"]]={"Single":{"Key":{"Hid":"Enter"}}}
  km["labels"][k0["row"]*cols+k0["col"]]="TapHold fixture"
  km["labels"][(km["rows"]+k1["row"])*cols+k1["col"]]="Single Enter"
  safe=owner.layout_snapshot(raw,CFG)
  self.assertEqual(safe["route_model"]["default_layer"],0)
  self.assertEqual(safe["route_model"]["kinds"][0][0]["activation"]["layer"],1)
  self.assertNotIn("rynk:private",json.dumps(safe));self.assertNotIn('"actions"',json.dumps(safe))
  with tempfile.TemporaryDirectory() as td:
   td=pathlib.Path(td);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   helper=td/"tmk-rmk-owner"
   helper.write_text("#!/usr/bin/env python3\nimport sys,json\nif sys.argv[1:]==['layout','--profile','default']:print(json.dumps("+repr(safe)+"))\nelse:sys.exit(9)\n");helper.chmod(0o700)
   args=[sys.executable,str(td/"tmk"),"find","--profile","default","--layer","1","--row",str(k1["row"]),"--col",str(k1["col"]),"--query","Enter","--paths","--json"]
   r=subprocess.run(args,capture_output=True,text=True)
   self.assertEqual(r.returncode,0,r.stderr);result=json.loads(r.stdout)
   self.assertEqual(result["matches"][0]["access_path"]["status"],"candidate")
   self.assertEqual(len(result["matches"][0]["access_paths"]),1)
   self.assertEqual(result["matches"][0]["access_path"]["steps"][0]["gesture"],"hold_wait_for_layer")
   self.assertNotIn("rynk:private",r.stdout);self.assertNotIn('"actions"',r.stdout)
   raw.pop("default_layer");self.assertIsNone(owner.layout_snapshot(raw,CFG)["route_model"])


 def plan_reply(self):
  return {"ok":True,"stage":"plan","eligible":True,"write_attempted":False,"apply_authorized":False,
          "position":{"layer":1,"row":2,"col":3},"old_action":{"Single":{"Key":{"Hid":"A"}}},"new_action":{"Single":{"Key":{"Hid":"F11"}}},
          "physical_confirmation_required":True,"requires_manual_bound_owner":True,"owner_identity":"rynk:private",
          "device":"shortblock","transport":"usb","session_generation":7}
 def test_config_plan_sanitized_exact_diff_and_refusals(self):
  p={"layer":1,"row":2,"col":3};raw=self.plan_reply()
  v=owner.plan_snapshot(raw,CFG,p,"A","F11")
  self.assertTrue(v["eligible"]);self.assertFalse(v["apply_authorized"]);self.assertFalse(v["write_attempted"])
  for forbidden in ("rynk:private","owner_identity","old_action","new_action","token","challenge"):
   self.assertNotIn(forbidden,json.dumps(v))
  denied={"ok":False,"stage":"plan","eligible":False,"write_attempted":False,"apply_authorized":False,
          "error_code":"COMBO_REFERENCE","owner_identity":"rynk:private","device":"shortblock","transport":"usb","session_generation":7}
  self.assertEqual(owner.plan_snapshot(denied,CFG,p,"A","F11")["error_code"],"COMBO_REFERENCE")
  for bad in ({**raw,"owner_identity":"rynk:other"},{**raw,"transport":"ble"},{**raw,"position":{"layer":1,"row":2,"col":4}},
              {**raw,"old_action":{"Single":{"Key":{"Hid":"B"}}}},{**raw,"token":"never-expose"},
              {**raw,"apply_authorized":True},{**raw,"write_attempted":True},{**denied,"error_code":"unexpected private detail"}):
   with self.assertRaises(ValueError):owner.plan_snapshot(bad,CFG,p,"A","F11")
  for name in ("LCtrl","KbPower","No","A B","F13"):
   with self.assertRaises(ValueError):owner.ordinary_name(name)
 def test_enrolled_plan_single_request_and_registry_change(self):
  old=(owner.find_selected,owner.peer_json,owner.all_configs)
  try:
   owner.find_selected=lambda p:CFG;owner.all_configs=lambda:{"default":CFG}
   calls=[]
   def peer(command,timeout):
    calls.append((command,timeout));return self.plan_reply()
   owner.peer_json=peer
   v=owner.enrolled_plan("default",1,2,3,"A","F11");self.assertTrue(v["eligible"])
   self.assertEqual(calls,[("plan-key 1 2 3 A F11",50)])
   checks=iter([{"default":CFG},{"default":{**CFG,"owner_identity":"changed"}}]);owner.all_configs=lambda:next(checks)
   with self.assertRaises(ValueError):owner.enrolled_plan("default",1,2,3,"A","F11")
   with self.assertRaises(ValueError):owner.enrolled_plan("default",1,2,3,"A","KbPower")
  finally:owner.find_selected,owner.peer_json,owner.all_configs=old
 def test_config_plan_real_cli_subprocess_no_apply_surface(self):
  with tempfile.TemporaryDirectory() as td:
   td=pathlib.Path(td);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   helper=td/"tmk-rmk-owner";capture=owner.plan_snapshot(self.plan_reply(),CFG,{"layer":1,"row":2,"col":3},"A","F11")
   expected=["config-plan","--profile","default","--layer","1","--row","2","--col","3","--expect","A","--set","F11"]
   helper.write_text("#!/usr/bin/env python3\nimport sys,json\nif sys.argv[1:]=="+repr(expected)+":print(json.dumps("+repr(capture)+"))\nelse:sys.exit(9)\n")
   helper.chmod(0o700)
   def run(*a):return subprocess.run([sys.executable,str(td/"tmk"),*a],capture_output=True,text=True)
   args=["config","plan","--profile","default","--layer","1","--row","2","--col","3","--expect","A","--set","F11","--json"]
   r=run(*args);self.assertEqual(r.returncode,0,r.stderr);v=json.loads(r.stdout);self.assertTrue(v["eligible"]);self.assertFalse(v["apply_authorized"])
   self.assertNotIn("token",r.stdout);self.assertNotIn("rynk:private",r.stdout)
   self.assertNotEqual(run("config","apply").returncode,0)
   self.assertNotEqual(run("config","plan","--profile","default","--layer","1","--row","2","--col","3","--expect","A","--set","KbPower").returncode,0)
   helper.write_text("#!/usr/bin/env python3\nimport json\nprint(json.dumps("+repr({**capture,"token":"secret-token"})+"))\n")
   r=run(*args);self.assertEqual(r.returncode,1,r.stderr);v=json.loads(r.stdout)
   self.assertFalse(v["eligible"]);self.assertFalse(v["identity_verified"]);self.assertEqual(v["error_code"],"PLAN_UNAVAILABLE_OR_MALFORMED")
   self.assertNotIn("secret-token",r.stdout)
   self.assertIn("config.plan",[p["id"] for p in json.loads(run("schema","--json").stdout)["operations"]])
   self.assertIn("config.write",json.loads(run("schema","--json").stdout)["unimplemented"])

 def make_firmware_fixture(self,td):
  catalog=P.parent/"firmware-catalog"
  sources={
   "tmk-firmware":catalog/"preflight.py",
   "firmware_evidence.py":catalog/"firmware_evidence.py",
   "catalog-source.json":catalog/"catalog-source.json",
   "firmware-release-request.json":catalog/"release-requests/tmk-firmware-2026.12.28.1.json",
   "FIRMWARE-PREFLIGHT.md":catalog/"PREFLIGHT.md",
   "BOOTLOADER-DISCOVERY.md":P/"BOOTLOADER-DISCOVERY.md",
   "tmk-first-flash-plan":catalog/"first_flash_plan.py",
   "FIRST-FLASH-PLAN.md":catalog/"FIRST-FLASH-PLAN.md",
  }
  for name,src in sources.items():(td/name).write_bytes(src.read_bytes())
  # Bootloader process is a fake native helper. No CI test scans actual media.
  candidate={"candidate_id":"mount-11-usb-1-7","mount_id":11,"mount_major":8,"mount_minor":1,
             "usb_bus":1,"usb_device":7,"usb_vid":"239a","usb_pid":"00b3","mount_writable":True,
             "board_id":"nRF52840-nicenano","bootloader_version":"0.9.2","boot_controller_model":"nice!nano",
             "softdevice_version":"S140 6.1.1","untrusted_metadata_redacted":True,
             "mount_identity_verified":True,"usb_identity_verified":True,
             "physical_keyboard_model":None,"physical_compatibility":"unverified","flash_authorized":False}
  reply={"schema":1,"operation":"bootloaders","read_only":True,"device_writes":False,
         "network_used":False,"warnings":[],"candidates":[candidate]}
  (td/"tmk-bootloaders").write_text("import json,sys\nassert sys.argv[1:]==['--json']\nprint(json.dumps("+repr(reply)+"))\n")
  names=list(sources)+["tmk-bootloaders"]
  (td/"SHA256SUMS").write_text("".join(hashlib.sha256((td/name).read_bytes()).hexdigest()+"  "+name+"\n" for name in names))

 def test_firmware_router_real_subprocess_fixture_and_capabilities(self):
  with tempfile.TemporaryDirectory() as temp:
   td=pathlib.Path(temp);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   def run(*a):return subprocess.run([sys.executable,str(td/"tmk"),*a],capture_output=True,text=True)
   def schema():return json.loads(run("schema","--json").stdout)
   absent=schema()
   self.assertNotIn("firmware.catalog",[o["id"] for o in absent["operations"]])
   self.assertIn("firmware.bootloaders",absent["unavailable"])
   self.assertIn("firmware.first-flash-plan",absent["unavailable"])
   self.assertEqual(json.loads(run("firmware","catalog").stdout)["error_code"],"FIRMWARE_HELPER_UNAVAILABLE_OR_INVALID")
   self.make_firmware_fixture(td)
   available=schema()
   ids={o["id"] for o in available["operations"]}
   self.assertTrue({"firmware.catalog","firmware.model","firmware.verify","firmware.verify-artifact","firmware.verify-release","firmware.boot-info","firmware.bootloaders","firmware.first-flash-plan"}<=ids)
   self.assertIn("flash",available["unimplemented"])
   r=run("firmware","catalog","--json");self.assertEqual(r.returncode,0,r.stderr)
   self.assertEqual(len(json.loads(r.stdout)["result"]["entries"]),6)
   r=run("firmware","model","tmk-sam","--json");self.assertEqual(r.returncode,0,r.stderr)
   self.assertEqual(json.loads(r.stdout)["result"]["layout"]["intended_positions"],21)
   r=run("firmware","model","wyatt-macro18");self.assertEqual(r.returncode,1)
   self.assertEqual(json.loads(r.stdout)["status"],"refused")
   bad=td/"bad file.uf2";bad.write_bytes(b"wrong")
   r=run("firmware","verify","tmk-sam",str(bad),"--json");self.assertEqual(r.returncode,1)
   for artifact in (td/"missing.zip",bad):
    r=run("firmware","verify-artifact","tmk-sam",str(artifact),"--json")
    self.assertEqual(r.returncode,1);row=json.loads(r.stdout)
    self.assertFalse(row["flash_authorized"]);self.assertFalse(row["extraction_performed"]);self.assertNotIn(str(artifact),r.stdout+r.stderr)
   source=json.loads((td/"catalog-source.json").read_text())
   base="https://github.com/"+source["source_repository"]+"/releases/download/"+source["proposed_release_tag"]
   manifest=dict(source,publication_status="published-experimental",release_asset_base=base)
   manifest["entries"]=[dict(e,download_url=base+"/"+e["uf2"]["asset"]) for e in source["entries"]]
   raw=(json.dumps(manifest,indent=2)+"\n").encode()
   release=td/"manifest.json";release.write_bytes(raw)
   hashes={e["uf2"]["asset"]:e["uf2"]["sha256"] for e in source["entries"]};hashes["manifest.json"]=hashlib.sha256(raw).hexdigest()
   sums=td/"release-sums";sums.write_text("".join(f"{h}  {n}\n" for n,h in sorted(hashes.items())))
   r=run("firmware","verify-release",str(release),str(sums),"--json");self.assertEqual(r.returncode,0,r.stderr)
   self.assertTrue(json.loads(r.stdout)["result"]["exact_local_release_metadata_verified"])
   sums.write_text("wrong")
   self.assertEqual(run("firmware","verify-release",str(release),str(sums)).returncode,1)
   info=td/"INFO_UF2.TXT";info.write_text("UF2 Bootloader 0.9.2 test\nBoard-ID: nRF52840-nicenano\n")
   r=run("firmware","boot-info",str(info));self.assertEqual(r.returncode,0,r.stderr)
   self.assertFalse(json.loads(r.stdout)["result"]["flash_authorized"])
   r=run("firmware","bootloaders","--json");self.assertEqual(r.returncode,0,r.stderr)
   candidate=json.loads(r.stdout)["candidates"][0]
   self.assertEqual(candidate["candidate_id"],"mount-11-usb-1-7")
   self.assertIsNone(candidate["physical_keyboard_model"]);self.assertFalse(candidate["flash_authorized"])
   self.assertNotEqual(run("firmware","flash","tmk-sam").returncode,0)
   # Actual packaged plan helper refuses missing snapshot before live scan.
   r=run("firmware","first-flash-plan","tmk-sam",str(bad),"--candidate","mount-11-usb-1-7","--observed-snapshot",str(td/"missing snapshot.json"),"--json")
   self.assertEqual(r.returncode,1,r.stderr)
   self.assertEqual(json.loads(r.stdout)["error_code"],"FIRMWARE_CHECK_REFUSED")
   self.assertFalse(json.loads(r.stdout)["flash_authorized"])
   self.assertNotEqual(run("firmware","bootloaders",str(info)).returncode,0)
   # Tampering with one helper disables that group, not unrelated verified
   # operations. No execution of the tampered component occurs.
   helper=td/"tmk-firmware";helper.write_text("raise RuntimeError('must-not-run')\n")
   ids={o["id"] for o in schema()["operations"]}
   self.assertNotIn("firmware.catalog",ids);self.assertIn("firmware.bootloaders",ids)
   self.assertNotIn("firmware.first-flash-plan",ids)
   r=run("firmware","catalog");self.assertEqual(r.returncode,1)
   self.assertNotIn("must-not-run",r.stdout+r.stderr)
   self.assertEqual(json.loads(r.stdout)["error_code"],"FIRMWARE_HELPER_UNAVAILABLE_OR_INVALID")
   self.assertFalse((td/"__pycache__").exists())

 def test_firmware_helper_timeout_and_malformed_fail_closed(self):
  with tempfile.TemporaryDirectory() as temp:
   td=pathlib.Path(temp);self.make_firmware_fixture(td)
   args=cli.parse(["firmware","bootloaders"])[1]
   with patch.object(cli,"HERE",td), patch.object(cli.subprocess,"run",side_effect=subprocess.TimeoutExpired("private",15)):
    out=io.StringIO()
    with contextlib.redirect_stdout(out):self.assertEqual(cli.run_firmware(args),1)
    self.assertEqual(json.loads(out.getvalue())["error_code"],"FIRMWARE_HELPER_TIMEOUT")
    self.assertNotIn("private",out.getvalue())
   bad_candidate={"flash_authorized":True,"physical_keyboard_model":"guessed","physical_compatibility":"verified",
                  "mount_identity_verified":True,"usb_identity_verified":True}
   for reply in (
     {"schema":1,"operation":"bootloaders","device_writes":True,"network_used":False},
     {"schema":1,"operation":"bootloaders","device_writes":False,"network_used":False,
      "read_only":True,"warnings":[],"candidates":[bad_candidate]},
   ):
    fake=subprocess.CompletedProcess([],0,json.dumps(reply).encode())
    with patch.object(cli,"HERE",td), patch.object(cli.subprocess,"run",return_value=fake):
     out=io.StringIO()
     with contextlib.redirect_stdout(out):self.assertEqual(cli.run_firmware(args),1)
     self.assertFalse(json.loads(out.getvalue())["device_writes"])
     self.assertEqual(json.loads(out.getvalue())["error_code"],"FIRMWARE_HELPER_UNAVAILABLE_OR_INVALID")
     self.assertNotIn("guessed",out.getvalue())

 def test_first_flash_router_public_receipt_and_helper_union(self):
  with tempfile.TemporaryDirectory() as temp:
   td=pathlib.Path(temp);(td/"tmk").write_bytes((P/"tmk").read_bytes())
   self.make_firmware_fixture(td)
   model="tmk-sam";cid="mount-11-usb-1-7"
   file=td/"input with spaces.uf2";snapshot=td/"reviewed snapshot.json"
   expected=[model,str(file),"--candidate",cid,"--observed-snapshot",str(snapshot)]
   args=["firmware","first-flash-plan",*expected,"--json"]
   receipt={"schema":1,"operation":"first-flash-plan","status":"reviewed-read-only",
            "read_only":True,"device_writes":False,"network_used":False,
            "model_selection":"explicit-user-required","model_id":model,"expected_product":model,
            "release_tag":"tmk-firmware-2026.12.28.1","source_revision":"9ca386e2621d68d08f4c95d253207379e59290c4",
            "uf2_sha256":"a"*64,"uf2_bytes":777728,"exact_local_asset_verified":True,"structure_verified":True,
            "candidate_id":cid,"mount_writable":True,"reviewed_bootloader_profile":"239a:00b3 / nRF52840-nicenano / FAT USB MSC",
            "selected_public_snapshot_equal":True,"physical_keyboard_model":None,"physical_compatibility":"unverified",
            "continuous_physical_identity_proven":False,"bootloader_to_runtime_identity_verified":False,
            "runtime_wiring_verified":False,"recovery_verified":False,"flash_authorized":False,
            "transfer_attempted":False,"reusable_authorization":False,
            "recovery_route":"/private/path","note":"private-serial"}
   def run(*a):return subprocess.run([sys.executable,str(td/"tmk"),*a],capture_output=True,text=True)
   def schema():return json.loads(run("schema","--json").stdout)
   def fake_helper(reply):
    helper=td/"tmk-first-flash-plan"
    helper.write_text("import json,sys\nassert sys.argv[1:]=="+repr(expected)+"\nprint(json.dumps("+repr(reply)+"))\n")
    sums=td/"SHA256SUMS";lines=sums.read_text().splitlines()
    sums.write_text("\n".join((hashlib.sha256(helper.read_bytes()).hexdigest()+"  "+helper.name) if line.endswith("  "+helper.name) else line for line in lines)+"\n")
   fake_helper(receipt)
   r=run(*args);self.assertEqual(r.returncode,0,r.stderr);v=json.loads(r.stdout)
   self.assertTrue(v["selected_public_snapshot_equal"]);self.assertFalse(v["flash_authorized"])
   self.assertNotIn("/private",r.stdout);self.assertNotIn("private-serial",r.stdout)
   for key,value in (("transfer_token","secret-token"),("flash_authorized",True),
                     ("continuous_physical_identity_proven",True),("physical_keyboard_model","guessed"),
                     ("model_id","shortblock"),("candidate_id","mount-12-usb-1-7"),
                     ("uf2_bytes",True),("selected_public_snapshot_equal",False),
                     ("reusable_authorization",True),("transfer_attempted",True)):
    fake_helper({**receipt,key:value})
    r=run(*args);self.assertEqual(r.returncode,1,r.stderr);v=json.loads(r.stdout)
    self.assertFalse(v["flash_authorized"]);self.assertFalse(v["transfer_attempted"])
    self.assertEqual(v["error_code"],"FIRMWARE_HELPER_UNAVAILABLE_OR_INVALID")
    self.assertNotIn("secret-token",r.stdout);self.assertNotIn("guessed",r.stdout)
   self.assertNotEqual(run("firmware","first-flash-plan",model,str(file),"--candidate","unknown","--observed-snapshot",str(snapshot)).returncode,0)
   self.assertNotEqual(run("firmware","first-flash-plan",model,str(file),"--candidate",cid).returncode,0)
   fake_helper(receipt)
   (td/"tmk-first-flash-plan").write_text("raise RuntimeError('must-not-run')\n")
   self.assertIn("firmware.first-flash-plan",schema()["unavailable"])
   r=run(*args);self.assertEqual(r.returncode,1);self.assertNotIn("must-not-run",r.stdout+r.stderr)
   fake_helper(receipt)
   (td/"tmk-bootloaders").write_text("raise RuntimeError('must-not-run')\n")
   d=schema();ids={o["id"] for o in d["operations"]}
   self.assertIn("firmware.catalog",ids);self.assertIn("firmware.first-flash-plan",d["unavailable"])
   r=run(*args);self.assertEqual(r.returncode,1);self.assertNotIn("must-not-run",r.stdout+r.stderr)
   self.assertFalse((td/"__pycache__").exists())

 def test_artifact_router_redacted_exact_receipt(self):
  from types import SimpleNamespace
  raw=(P.parent/"firmware-catalog"/"catalog-source.json").read_bytes()
  catalog=json.loads(raw);entry=next(e for e in catalog["entries"] if e["id"]=="tmk-sam")
  receipt={"schema":1,"release_tag":catalog["proposed_release_tag"],"source_revision":catalog["source_sha"],"workflow_run_id":catalog["workflow_run_id"],"operation":"verify-artifact","device_writes":False,"network_used":False,"result":{"model_id":"tmk-sam","expected_product":entry["product"],"zip_sha256":entry["artifact"]["zip_sha256"],"zip_bytes":entry["artifact"]["zip_size_bytes"],"uf2_sha256":entry["uf2"]["sha256"],"uf2_bytes":entry["uf2"]["size_bytes"],"exact_archive_verified":True,"exact_asset_verified":True,"structure_verified":True,"cargo_lock_verified":True,"checksum_sidecar_verified":True,"physical_compatibility":"unverified","physical_model_selection":"manual-required","sam_flash_hold":True,"release_publication_verified":False,"flash_authorized":False,"extraction_performed":False}}
  def run(d):
   with patch.object(cli,"checked_firmware_helpers"),patch.object(cli,"checked_local_file",return_value=raw) as read,patch.object(cli.subprocess,"run",return_value=SimpleNamespace(returncode=0,stdout=json.dumps(d).encode())) as call,contextlib.redirect_stdout(io.StringIO()) as out:
    code=cli.main(["firmware","verify-artifact","tmk-sam","/private/local.zip","--json"])
    read.assert_called_once_with(cli.HERE/"catalog-source.json",65536)
    self.assertEqual(call.call_args.args[0][-3:],["verify-artifact","tmk-sam","/private/local.zip"])
    return code,json.loads(out.getvalue())
  self.assertEqual(run(receipt),(0,receipt))
  for k,v in (("flash_authorized",True),("extraction_performed",True),("sam_flash_hold",False),("model_id","portajohn"),("expected_product","portajohn"),("zip_bytes",True),("zip_sha256","a"*64),("uf2_sha256","b"*64),("zip_bytes",entry["artifact"]["zip_size_bytes"]+1),("uf2_bytes",entry["uf2"]["size_bytes"]+512),("private_path","/private/evil")):
   code,row=run({**receipt,"result":{**receipt["result"],k:v}});self.assertEqual(code,1);self.assertFalse(row["flash_authorized"]);self.assertNotIn("/private",json.dumps(row))
  for k,v in (("source_revision","0"*40),("workflow_run_id",52408585853),("release_tag","tmk-firmware-2099.01.01.1")):
   self.assertEqual(run({**receipt,k:v})[0],1)
  for bad in (raw+b" ",b"{}"):
   with patch.object(cli,"checked_firmware_helpers"),patch.object(cli,"checked_local_file",return_value=bad),patch.object(cli.subprocess,"run") as call,contextlib.redirect_stdout(io.StringIO()) as out:
    self.assertEqual(cli.main(["firmware","verify-artifact","tmk-sam","/private/local.zip","--json"]),1)
    call.assert_not_called();self.assertFalse(json.loads(out.getvalue())["flash_authorized"])
  with patch.object(cli,"firmware_available",return_value=True),patch.object(cli,"skill_available",return_value=False),patch.object(cli,"owner_capability_available",return_value=False):
   self.assertIn("firmware.verify-artifact",[x["id"] for x in cli.native_schema()["operations"]])
  with patch.object(cli,"firmware_available",return_value=False),patch.object(cli,"skill_available",return_value=False),patch.object(cli,"owner_capability_available",return_value=False):
   self.assertIn("firmware.verify-artifact",cli.native_schema()["unavailable"])
  self.assertIn("firmware verify-artifact",cli.AGENT_SKILL)


 def test_first_flash_zip_router_exact_pin_and_sam_hold(self):
  from types import SimpleNamespace
  raw=(P.parent/"firmware-catalog"/"catalog-source.json").read_bytes()
  catalog=json.loads(raw);entry=next(e for e in catalog["entries"] if e["id"]=="tmk-sam")
  model="tmk-sam";cid="mount-11-usb-1-7"
  args=["firmware","first-flash-plan",model,"/private/local.zip","--candidate",cid,"--observed-snapshot","/private/snapshot.json","--artifact-zip","--json"]
  receipt={"schema":1,"operation":"first-flash-plan","status":"reviewed-read-only",
           "read_only":True,"device_writes":False,"network_used":False,
           "model_selection":"explicit-user-required","model_id":model,"expected_product":entry["product"],
           "release_tag":catalog["proposed_release_tag"],"source_revision":catalog["source_sha"],
           "uf2_sha256":entry["uf2"]["sha256"],"uf2_bytes":entry["uf2"]["size_bytes"],
           "exact_local_asset_verified":True,"structure_verified":True,
           "candidate_id":cid,"mount_writable":True,"reviewed_bootloader_profile":"239a:00b3 / nRF52840-nicenano / FAT USB MSC",
           "selected_public_snapshot_equal":True,"physical_keyboard_model":None,"physical_compatibility":"unverified",
           "continuous_physical_identity_proven":False,"bootloader_to_runtime_identity_verified":False,
           "runtime_wiring_verified":False,"recovery_verified":False,"flash_authorized":False,
           "transfer_attempted":False,"reusable_authorization":False,"recovery_route":"/private/path","note":"private-serial",
           "artifact_format":"ci-zip","zip_sha256":entry["artifact"]["zip_sha256"],"zip_bytes":entry["artifact"]["zip_size_bytes"],
           "exact_archive_verified":True,"cargo_lock_verified":True,"checksum_sidecar_verified":True,
           "extraction_performed":False,"release_publication_verified":False,"sam_flash_hold":True}
  def run(d):
   with patch.object(cli,"checked_firmware_helpers"),patch.object(cli,"checked_local_file",return_value=raw) as read,patch.object(cli.subprocess,"run",return_value=SimpleNamespace(returncode=0,stdout=json.dumps(d).encode())) as call,contextlib.redirect_stdout(io.StringIO()) as out:
    code=cli.main(args)
    read.assert_called_once_with(cli.HERE/"catalog-source.json",65536)
    self.assertEqual(call.call_args.args[0][-1],"--artifact-zip")
    self.assertNotIn("/private",out.getvalue())
    return code,json.loads(out.getvalue())
  code,result=run(receipt);self.assertEqual(code,0);self.assertTrue(result["sam_flash_hold"]);self.assertFalse(result["flash_authorized"])
  with patch.object(cli,"firmware_available",return_value=True),patch.object(cli,"skill_available",return_value=False),patch.object(cli,"owner_capability_available",return_value=False):
   plan=next(x for x in cli.native_schema()["operations"] if x["id"]=="firmware.first-flash-plan")
   self.assertIn("--artifact-zip",plan["optional_flags"])
  for k,v in (("zip_sha256","a"*64),("uf2_sha256","b"*64),("zip_bytes",entry["artifact"]["zip_size_bytes"]+1),
              ("sam_flash_hold",False),("extraction_performed",True),("release_publication_verified",True),
              ("artifact_format","uf2"),("flash_authorized",True),("extra","/private/path")):
   code,result=run({**receipt,k:v});self.assertEqual(code,1);self.assertFalse(result["flash_authorized"])

if __name__=="__main__":unittest.main()
