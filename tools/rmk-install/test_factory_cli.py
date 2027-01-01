"""Source-only canonical factory command contract, no real board or installation."""
import hashlib,json,pathlib,shutil,stat,subprocess,sys,tempfile,unittest
HERE=pathlib.Path(__file__).resolve().parent
class Factory(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.root=pathlib.Path(self.tmp.name);self.cli=self.root/"tools/rmk-install/tmk"
        self.cli.parent.mkdir(parents=True);shutil.copyfile(HERE/"tmk",self.cli)
        self.bundle=self.root/"tools/tmk-factory";shutil.copytree(HERE.parent/"tmk-factory",self.bundle)
    def run_cli(self,*args,code=0):
        r=subprocess.run([sys.executable,"-B",str(self.cli),*map(str,args)],capture_output=True,text=True)
        self.assertEqual(r.returncode,code,r.stderr)
        return r.stdout
    def test_draft_schema_and_fail_closed(self):
        schema=json.loads(self.run_cli("schema","--json"))
        self.assertIn("factory.prepare",[x["id"] for x in schema["operations"]])
        self.assertTrue(schema["factory_source_template"]["packaged_verified"])
        prepare=next(x for x in schema["operations"] if x["id"]=="factory.prepare")
        self.assertNotIn("--source",prepare["argv"])
        public=json.loads(self.run_cli("factory","template"));self.assertEqual(public["dependency_lock"]["package_count"],275)
        self.assertNotIn("keymap",json.dumps(public))
        path=self.root/"private.json"
        receipt=json.loads(self.run_cli("factory","new",path))
        self.assertFalse(receipt["flash_authority"])
        self.assertEqual(stat.S_IMODE(path.stat().st_mode),0o600)
        self.assertEqual(json.loads(self.run_cli("factory","validate",path))["status"],"validated")
        self.run_cli("factory","inspect",path,code=2)
        self.run_cli("factory","flash",code=2)
        (self.bundle/"tmk_factory.py").write_text("# tampered")
        schema=json.loads(self.run_cli("schema","--json"))
        self.assertIn("factory.prepare",schema["unavailable"])
        self.assertNotIn("factory.prepare",[x["id"] for x in schema["operations"]])
        self.run_cli("factory","new",self.root/"blocked.json",code=2)
        self.assertFalse((self.root/"blocked.json").exists())
    def test_exact_complete_local_recovery(self):
        path=self.root/"body.json";sealed=self.root/"sealed.json";progress=self.root/"progress.ndjson"
        body={"schema":"tmk.factory-project.v1","base_source":"b7bfc341536534b39cb3c6bdeaca7bc186243cdc","rmk_commit":"c803cdf737f6f0b3395a7a0021434176a7009082","model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"TEST","name":"Synthetic"},"controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},"identity":{"product_name":"factory-test"},"matrix":{"row_pins":["P1_06"],"col_pins":["P1_11","P1_13","P1_15"],"row2col":False},"layout":{"positions":[[0,0],[0,1],[0,2]],"unlock_keys":[[0,0],[0,2]]},"features":{"ble_profiles":3},"keymap":[["A","B","C"]],"hardware_geometry":{"frame":"board-local-mechanical-mm-v1","catalog_manifest_sha256":None,"geometry_sha256":None,"usb_anchor":{"kind":"usb-c","x_um":12000,"y_um":-1000,"z_um":None,"yaw_mdeg":90000}}}
        path.write_text(json.dumps(body))
        self.run_cli("factory","seal",path,sealed)
        receipt=json.loads(self.run_cli("factory","--progress-file",progress,"inspect",sealed))
        self.assertEqual(receipt["body"],body);self.assertFalse(receipt["flash_authority"])
        self.assertEqual(receipt["project_sha256"],hashlib.sha256(json.dumps(body,sort_keys=True,separators=(",",":")).encode()).hexdigest())
        events=[json.loads(l) for l in progress.read_text().splitlines()]
        self.assertEqual([x["sequence"] for x in events],[1,2])
        self.assertEqual(events[-1]["stage"],"ready_project_only")
        stage=json.loads(self.run_cli("factory","stage",sealed,"--output",self.root/"source"))
        self.assertEqual(stage["dependency_lock"]["counts"],{"registry":246,"git":28,"local":1})
        self.assertTrue((self.root/"source"/"Cargo.lock").is_file())
        (self.bundle/"template"/"Cargo.lock").write_text("# tampered template")
        downgraded=json.loads(self.run_cli("schema","--json"))
        self.assertFalse(downgraded["factory_source_template"]["packaged_verified"])
        self.assertIn("--source",next(x for x in downgraded["operations"] if x["id"]=="factory.prepare")["argv"])
        self.run_cli("factory","prepare",sealed,"--output",self.root/"blocked-source","--cache",self.root/"cache",code=2)
        self.assertFalse((self.root/"blocked-source").exists())
        data=json.loads(sealed.read_text());data["body"]["hardware_geometry"]["usb_anchor"]["yaw_mdeg"]=0;sealed.write_text(json.dumps(data))
        self.run_cli("factory","inspect",sealed,code=2)
    def test_direct_pin_recipe_stages_exact_wiring_without_claim(self):
        body={"schema":"tmk.factory-project.v1","base_source":"b7bfc341536534b39cb3c6bdeaca7bc186243cdc","rmk_commit":"c803cdf737f6f0b3395a7a0021434176a7009082",
              "model":{"model_uuid":"bf892d96-f23b-4399-bd60-1ad137ee5899","revision":1,"part_number":"SYNTHETIC-DIRECT","name":"Synthetic direct fixture"},
              "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":True},"identity":{"product_name":"direct-test"},
              "matrix":{"matrix_type":"direct_pin","direct_pin_low_active":True,"direct_pins":[["P1_06",None],["P1_11","P1_13"]]},
              "layout":{"positions":[[0,0],[1,0],[1,1]],"unlock_keys":[[0,0],[1,1]]},"features":{"ble_profiles":3},
              "keymap":[["A","B","C"]],"hardware_geometry":None}
        p=self.root/"direct.json";sealed=self.root/"direct-sealed.json";p.write_text(json.dumps(body))
        self.run_cli("factory","seal",p,sealed)
        got=json.loads(self.run_cli("factory","stage",sealed,"--output",self.root/"direct-source"))
        self.assertEqual(got["wiring_summary"]["holes"],1);self.assertEqual(got["wiring_summary"]["populated_switches"],3)
        self.assertFalse(got["wiring_summary"]["physical_wiring_verified"]);self.assertFalse(got["flash_authority"])
        self.assertIn('matrix_type = "direct_pin"',(self.root/"direct-source"/"keyboard.toml").read_text())
        body["matrix"]["direct_pins"][0][1]="P1_06";p.write_text(json.dumps(body))
        self.run_cli("factory","seal",p,self.root/"bad.json",code=2);self.assertFalse((self.root/"bad.json").exists())
if __name__=="__main__":unittest.main()
