#!/usr/bin/env python3
import importlib.machinery,importlib.util,json,os,pathlib,tempfile,unittest
HERE=pathlib.Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader("beta_panel_feed",str(HERE/"beta-panel-feed.py"))
spec=importlib.util.spec_from_loader(loader.name,loader);feed=importlib.util.module_from_spec(spec);loader.exec_module(feed)
class Feed(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.root=pathlib.Path(self.temp.name)
        self.dir=self.root/"tmk-beta-status"/"v1";self.dir.parent.mkdir(mode=0o700);self.dir.mkdir(mode=0o700)
        self.now=10000
    def tearDown(self):self.temp.cleanup()
    def frame(self,serial="rynk:fixture",i=1,hb=None,**fields):
        status={"identity_serial":serial,"product":"tmk-sam","transport":"usb","generation":2,"layer":1,"layer_name":"Base","wpm":42,"profile":0,"battery_percent":80}
        status.update(fields)
        data={"schema":1,"source":"workbench-direct-read-only","heartbeat_boottime_ms":self.now if hb is None else hb,"status":status}
        d=self.dir/f"session-{i}-{'a'*32}";d.mkdir(mode=0o700)
        p=d/"status.json";p.write_text(json.dumps(data));p.chmod(0o600);return p
    def rows(self,stable=(),verified=True):return feed.ephemeral_rows(self.root,stable,verified,self.now)
    def test_live_redacted_not_enrolled(self):
        self.frame()
        result=self.rows([{"_identity":"rynk:stable"}]);self.assertEqual(len(result["boards"]),1)
        row=result["boards"][0];self.assertEqual(row["name"],"tmk-sam");self.assertFalse(row["enrolled"])
        self.assertFalse(any(row["controls"].values()));self.assertEqual(row["wpm"],42)
        self.assertNotIn("rynk:",json.dumps(result));self.assertNotIn("identity_serial",json.dumps(result))
    def test_conflict_stable_even_offline_and_duplicate_ephemeral(self):
        self.frame();self.frame(i=2,serial="rynk:other");self.frame(i=3,serial="rynk:other")
        result=self.rows([{"_identity":"rynk:fixture","active":False}]);self.assertEqual(result["boards"],[]);self.assertEqual(result["conflicts"],2)
        self.assertFalse(self.rows(verified=False)["available"])
        self.assertFalse(self.rows(verified=1)["available"])
        self.assertFalse(self.rows([None])["available"])
        self.assertFalse(self.rows([{"_identity":""}])["available"])
        self.assertFalse(self.rows([{"_identity":"rynk:fixture"},{"_identity":"rynk:fixture"}])["available"])
    def test_expiry_future_invalid_fields_and_unverified(self):
        self.frame(i=1,hb=0);self.frame(i=2,hb=self.now+1);self.frame(i=3,battery_percent=101);self.frame(i=4,identity_serial="rynk:RMK");self.frame(i=5,wpm=True)
        self.assertEqual(self.rows()["boards"],[])
        p=self.frame(i=6);self.assertEqual(len(self.rows()["boards"]),1);p.unlink();self.assertEqual(self.rows()["boards"],[])
    def test_unsafe_modes_links_duplicate_fields(self):
        p=self.frame(i=1);p.chmod(0o644)
        p=self.frame(i=2);p.unlink();p.symlink_to("/dev/null")
        p=self.frame(i=3);data=p.read_text();p.write_text(data.replace('"schema": 1','"schema": 1, "schema": 1'))
        p=self.frame(i=4);os.link(p,p.with_name("extra.json"))
        p=self.frame(i=5);p.write_text("x"*2049)
        self.assertEqual(self.rows()["boards"],[])
    def test_bound_and_bad_directory(self):
        for i in range(1,34):self.frame(i=i,serial=f"rynk:x{i}")
        self.assertFalse(self.rows()["available"])
        self.dir.chmod(0o755);self.assertFalse(self.rows()["available"])
if __name__=="__main__":unittest.main()
