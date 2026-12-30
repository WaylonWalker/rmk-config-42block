"""Synthetic owner CLI fixtures; no service/USB/BLE actions."""
import json, os, pathlib, shutil, subprocess, sys, tempfile, unittest
ROOT=pathlib.Path(__file__).parent

class SetupInspect(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.root=pathlib.Path(self.temp.name)
        shutil.copyfile(ROOT/"tmk",self.root/"tmk")
        self.log=self.root/"calls.jsonl"
        self.log.write_text("")
        self.base={"profile_id":"default","configured":False,"service_available":True,
                   "active":False,"enabled":False,"error":None,"owner_identity":"rynk:PRIVATE",
                   "socket":"/private/socket","alias":"PRIVATE_ALIAS","device":"PRIVATE_DEVICE"}
        helper=self.root/"tmk-rmk-owner"
        helper.write_text("""#!/usr/bin/env python3
import json,os,sys
from pathlib import Path
args=sys.argv[1:]
with open(os.environ['LOG'],'a')as f:f.write(json.dumps(args)+'\\n')
data=json.loads(os.environ['DATA'])
if args==['status','--profile',data['profile_id']]:print(json.dumps(data))
elif args==['inspect-stale']:print(json.dumps(json.loads(os.environ['STALE'])))
else:sys.exit(19)
""")
        helper.chmod(0o700)
    def tearDown(self):self.temp.cleanup()
    def run_cli(self,args,raw=None,stale=None):
        return subprocess.run([sys.executable,str(self.root/"tmk"),*args],
            capture_output=True,text=True,timeout=5,env={**os.environ,
            "DATA":json.dumps(self.base if raw is None else raw),
            "STALE":json.dumps(self.base if stale is None else stale),"LOG":str(self.log)})
    def inspect(self,*extra,raw=None,stale=None,pid="default"):
        r=self.run_cli(["setup","inspect","--profile",pid,"--json",*extra],raw,stale)
        self.assertNotIn("PRIVATE",r.stdout+r.stderr);self.assertNotIn("/private/socket",r.stdout+r.stderr)
        return r.returncode,json.loads(r.stdout)
    def calls(self):return [json.loads(x)for x in self.log.read_text().splitlines()]
    def test_first_setup_no_probe(self):
        code,d=self.inspect()
        self.assertEqual(code,0);self.assertEqual(d["next_step"],"open_guided_setup")
        self.assertEqual(d["socket_state"],"not_checked")
        for flag in ("device_connection_verified","device_writes","service_changes","enrollment_changes","recovery_authorized"):self.assertFalse(d[flag])
        self.assertEqual(self.calls(),[["status","--profile","default"]])
    def test_available_registered_and_unavailable(self):
        for raw,next_step in [
          ({**self.base,"service_available":False},"check_user_service"),
          ({**self.base,"configured":True},"review_owner_start_with_user"),
          ({**self.base,"configured":True,"active":True,"enabled":True},"read_live_status"),
          ({**self.base,"enabled":True},"review_existing_owner"),
          ({**self.base,"error":"PRIVATE_ERROR"},"review_local_owner")]:
            code,d=self.inspect(raw=raw);self.assertEqual(code,0);self.assertEqual(d["next_step"],next_step)
        self.assertTrue(all(x==["status","--profile","default"] for x in self.calls()))
    def test_explicit_stale_probe_redacted(self):
        for state,next_step in [("absent","open_guided_setup"),("live","review_existing_owner"),("stale","review_stale_socket_in_gui")]:
            self.log.write_text("")
            raw={**self.base,"socket_recovery":{"state":state,"token":"PRIVATE_TOKEN","socket":"/private/socket","reason":"PRIVATE_REASON"}}
            code,d=self.inspect("--check-stale",stale=raw)
            self.assertEqual(code,0);self.assertEqual(d["socket_state"],state);self.assertEqual(d["next_step"],next_step)
            self.assertFalse(d["recovery_authorized"])
            self.assertEqual(self.calls(),[["status","--profile","default"],["inspect-stale"]])
    def test_refusals_no_mutation(self):
        for raw,pid in [({**self.base,"active":True},"default"),({**self.base,"configured":True},"default"),
                         ({**self.base,"service_available":False},"default"),
                         ({**self.base,"enabled":True},"default"),
                         ({**self.base,"profile_id":"board-0123456789ab"},"board-0123456789ab"),
                         ({**self.base,"service_available":"yes"},"default")]:
            self.log.write_text("")
            code,d=self.inspect("--check-stale",raw=raw,pid=pid)
            self.assertEqual(code,1);self.assertEqual(d["status"],"refused");self.assertFalse(d["device_connection_verified"])
            self.assertEqual(self.calls(),[["status","--profile",pid]])
        for stale in ({**self.base,"configured":True,"socket_recovery":{"state":"stale"}},
                      {**self.base,"enabled":True,"socket_recovery":{"state":"stale"}},
                      {**self.base,"socket_recovery":{"state":"bogus"}}):
            code,d=self.inspect("--check-stale",stale=stale);self.assertEqual(code,1);self.assertFalse(d["recovery_authorized"]);self.assertFalse(d["device_connection_verified"])
    def test_help_schema_and_skill(self):
        r=self.run_cli(["schema","--json"]);self.assertEqual(r.returncode,0)
        op=[x for x in json.loads(r.stdout)["operations"]if x["id"]=="setup.inspect"]
        self.assertEqual(len(op),1);self.assertEqual(op[0]["optional_flags"],["--check-stale"])
        self.assertIn("setup inspect",self.run_cli(["--skill"]).stdout)
        self.assertIn("setup inspect",self.run_cli(["skill","show"]).stdout)
        self.assertEqual(self.run_cli(["skill","show"]).stdout,(ROOT.parent.parent/"skills/tmk-agent/SKILL.md").read_text())
        self.assertIn("inspect",self.run_cli(["setup","--help"]).stdout)
        self.assertIn("--check-stale",self.run_cli(["setup","inspect","--help"]).stdout)
        self.assertEqual(self.calls(),[])
if __name__=="__main__":unittest.main()
