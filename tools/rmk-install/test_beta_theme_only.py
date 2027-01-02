#!/usr/bin/env python3
"""Narrow theme-only beta package admission, no device or actual user settings."""
import contextlib,io,json,os,runpy,shutil,subprocess,sys,tempfile,unittest
from pathlib import Path
from unittest.mock import patch

SOURCE=Path(__file__).resolve().parent
POLICY=runpy.run_path(str(SOURCE/"beta_cli.py"))
G=POLICY["theme_exec"].__globals__
HASH=POLICY["THEME_CATALOG_SHA"];MARKER=POLICY["THEME_FEATURE_MARKER"]
KEYS=POLICY["THEME_OPERATIONS"];COMMON=POLICY["theme_common"]()
EXTRAS={"tmk","tmk-beta-owner-read","tmk-agent-source","keymap_inventory.py","KEYMAP-INVENTORY.md","BETA-CLI-MANIFEST.json","SHA256SUMS"}

def sha(path):return POLICY["digest"](path.read_bytes())

class NarrowTheme(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmk-theme-only-");self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name);self.home=self.root/"home";self.home.mkdir(mode=0o700)
        self.data=self.root/"data";self.data.mkdir(mode=0o700);self.config=self.root/"config";self.config.mkdir(mode=0o700)
        self.runtime=self.root/"runtime";self.runtime.mkdir(mode=0o700)
        base=self.data/"ticklemykeys/rmk";self.stable=base/"releases/v0.3.3";self.stable.mkdir(parents=True)
        (self.stable/"keep").write_text("unchanged");self.current=base/"current";self.current.symlink_to("releases/v0.3.3")
        self.source="b"*40;self.install=base/"beta/releases"/("tmk-workbench-beta-"+self.source[:12]);self.install.mkdir(parents=True)
        for name in POLICY["THEME_BASE_FILES"]-EXTRAS:
            p=self.install/name
            if name=="owner-inspect-source":shutil.copy2(SOURCE/"tmk-rmk-owner",p)
            elif name in ("tmk-rmk-owner.service","tmk-rmk-owner@.service"):shutil.copy2(SOURCE/name,p)
            elif name=="SOURCE-COMMIT":p.write_text(self.source+"\n")
            elif name=="VERSION":p.write_text("0.3.2\n")
            elif name=="rmk-desktop":
                # Deliberately no incidental --theme-pref argument literal.
                p.write_bytes(b"\x7fELF test-only tmk.theme.preference.v1 "+MARKER.encode())
            else:p.write_text("synthetic package member\n")
            p.chmod(0o755 if name in POLICY["THEME_PACKAGE_EXECUTABLES"] else 0o644)
        self.env={**os.environ,"HOME":str(self.home),"XDG_CONFIG_HOME":str(self.config),
                  "XDG_DATA_HOME":str(self.data),"XDG_RUNTIME_DIR":str(self.runtime),
                  "PATH":str(Path(sys.executable).parent)+":/usr/bin:/bin","PYTHONDONTWRITEBYTECODE":"1"}
    def tearDown(self):
        self.assertEqual(os.readlink(self.current),"releases/v0.3.3")
        self.assertEqual((self.stable/"keep").read_text(),"unchanged")
        self.assertEqual(list(self.runtime.iterdir()),[]);self.assertEqual(list(self.config.iterdir()),[])
    def stage(self,*args,ok=True):
        p=subprocess.run([sys.executable,"-B",str(SOURCE/"stage_beta_cli.py"),"--directory",str(self.install),*args],env=self.env,capture_output=True,text=True,timeout=15)
        self.assertEqual(p.returncode==0,ok,p.stdout+p.stderr)
        if ok:return json.loads(p.stdout)
    def flags(self):
        return ["--theme-desktop-sha256",sha(self.install/"rmk-desktop"),"--theme-catalog-sha256",HASH]
    def call(self,*args,ok=True):
        r=subprocess.run([str(self.install/"tmk"),*args],env=self.env,capture_output=True,text=True,timeout=15)
        self.assertEqual(r.returncode==0,ok,r.stdout+r.stderr);return r
    def assert_theme(self,admitted):
        schema=json.loads(self.call("schema","--json").stdout);ids={x["id"] for x in schema["operations"]}
        self.assertEqual(ids&KEYS,KEYS if admitted else set())
        self.assertEqual(set(schema["unavailable"])&KEYS,set() if admitted else KEYS)
        self.assertEqual(schema["theme_component"],{"admitted":admitted,"scope":"workbench-local","device_changes":False,
                         "owner_changes":False,"terminal_palette_changes":False})
        self.assertFalse({"factory.template","firmware.review","firmware.flash"}&ids)
        self.assertTrue({"behaviors.inspect","devices","status"}<=ids)
        self.assertTrue(all(row["argv"][0]==str(self.install/"tmk") for row in schema["operations"]))
        for shell in ("bash","fish","zsh"):self.assertEqual("theme" in self.call("completions",shell).stdout,admitted)
        self.assertEqual("Local appearance:" in self.call("--help").stdout,admitted)
        self.assertEqual("Verified optional local Workbench theme" in self.call("skill","show").stdout,admitted)
        if admitted:
            skill=json.loads(self.call("skill","show","--json").stdout)
            self.assertEqual(skill["operations"],schema["operations"])
            self.assertEqual(skill["registry_argv"],[str(self.install/"tmk"),"schema","--json"])
            self.assertEqual(set(skill["optional_guides"]),{"theme"})
        else:self.call("skill","show","--json",ok=False)
        return schema
    def test_ordinary_exact32_retains_read_only_cli_and_no_theme(self):
        d=self.stage();self.assertFalse(d["theme_preference_component"])
        self.assertEqual({p.name for p in self.install.iterdir()},POLICY["THEME_BASE_FILES"])
        self.assert_theme(False);self.call("theme","list","--json",ok=False);self.call("theme","set","graphite","--json",ok=False)
        self.call("factory","new","unused",ok=False);self.call("firmware","review",ok=False)
    def test_theme_only_exact33_and_tamper(self):
        d=self.stage(*self.flags());self.assertTrue(d["theme_preference_component"])
        self.assertEqual({p.name for p in self.install.iterdir()},POLICY["THEME_PACKAGE_FILES"])
        self.assertTrue(all(p.is_file() for p in self.install.iterdir()))
        self.assert_theme(True);self.assertIn("--json",self.call("help","theme","set").stdout)
        marker=self.install/POLICY["THEME_MARKER"];raw=marker.read_bytes()
        self.assertEqual(json.loads(raw),{"schema":"tmk.theme.component.v1","component":"theme-cli-lab","source_commit":self.source,
             "tag":self.install.name,"desktop_sha256":sha(self.install/"rmk-desktop"),"catalog_sha256":HASH,"capability_marker":MARKER})
        # Synthetic invalid ELF cannot execute and never falls back.
        result=json.loads(self.call("theme","list","--json",ok=False).stdout);self.assertEqual(result["status"],"refused")
        for args in (("set","../bad"),("set","graphite","--yes"),("run","get"),("set","--json")):
            self.call("theme",*args,ok=False)
        marker.write_bytes(raw+b"changed");self.assert_theme(False);marker.write_bytes(raw);self.assert_theme(True)
        extra=self.install/"extra";extra.mkdir();self.assert_theme(False);extra.rmdir();self.assert_theme(True)
        # Same strict root-mode guard for every flat member.
        readme=self.install/"README.md";readme.chmod(0o600);self.assert_theme(False);readme.chmod(0o644)
        self.assert_theme(True)
    def test_stage_refusals_before_any_copy(self):
        self.stage("--theme-desktop-sha256",sha(self.install/"rmk-desktop"),ok=False)
        self.stage("--theme-desktop-sha256",sha(self.install/"rmk-desktop"),"--theme-catalog-sha256","0"*64,ok=False)
        self.stage("--factory-desktop-sha256",sha(self.install/"rmk-desktop"),ok=False)
        p=self.install/"extra";p.write_text("unexpected");self.stage(*self.flags(),ok=False);p.unlink()
        (self.install/"rmk-desktop").write_bytes(b"\x7fELF incidental --theme-pref tmk.theme.preference.v1 "+HASH.encode())
        self.stage(*self.flags(),ok=False)
        self.assertFalse((self.install/"tmk").exists());self.assertFalse((self.install/POLICY["THEME_MARKER"]).exists())
    def test_exact_descriptor_and_sanitized_environment(self):
        self.stage(*self.flags());meta=json.loads((self.install/POLICY["THEME_MARKER"]).read_text())
        pref={"key":"system","label":"Follow system","state":"default"};raw=json.dumps({**COMMON,"preference":pref}).encode()
        def launch(argv,**kwargs):
            fd=kwargs["pass_fds"][0];self.assertEqual(argv,[f"/proc/self/fd/{fd}","--theme-pref","get"])
            self.assertEqual(os.readlink(argv[0]),str(self.install/"rmk-desktop"))
            self.assertEqual(kwargs["env"]["PATH"],"/usr/bin:/bin")
            self.assertNotIn("LD_PRELOAD",kwargs["env"]);self.assertNotIn("PYTHONPATH",kwargs["env"])
            return subprocess.CompletedProcess(argv,0,stdout=raw)
        with patch.dict(G,{"HERE":self.install}),patch.dict(os.environ,{"HOME":str(self.home),"XDG_CONFIG_HOME":str(self.config),"LD_PRELOAD":"untrusted","PYTHONPATH":"untrusted"}),patch.object(subprocess,"run",side_effect=launch) as call:
            code,result=POLICY["theme_exec"](meta,["get"]);self.assertEqual(code,0);self.assertEqual(result["preference"],pref)
            self.assertEqual(call.call_count,1)
            (self.install/"rmk-desktop").write_bytes(b"changed")
            with self.assertRaises(ValueError):POLICY["theme_exec"](meta,["get"])
            self.assertEqual(call.call_count,1)

class ThemeReceipts(unittest.TestCase):
    def test_strict_native_schema_list_and_error(self):
        validate=POLICY["theme_response"];raw=lambda d:json.dumps(d).encode()
        p={"key":"2bit-demichrome","label":"2bit Demichrome","state":"saved"}
        d={**COMMON,"themes":[{"key":"2bit-demichrome","label":"2bit Demichrome"}],"preference":p}
        self.assertEqual(validate(raw(d),"list",0),d)
        for bad in [{**d,"device_changes":1},{**d,"device_changes":False,"owner_changes":True},
                    {**d,"catalog_sha256":"0"*64},{**d,"themes":d["themes"]*2},{**d,"preference":{**p,"key":"missing"}},
                    {**d,"unreviewed":True}]:
            with self.assertRaises(ValueError):validate(raw(bad),"list",0)
        refusal={**COMMON,"status":"unverified","reason":"Local save uncertain","changed":None}
        self.assertEqual(validate(raw(refusal),"set",1),refusal)
        with self.assertRaises(ValueError):validate(raw({**refusal,"changed":True}),"set",1)
        self.assertEqual(POLICY["theme_args"](["set","2bit-demichrome","--json"]),(["set","2bit-demichrome"],True))
        schema={**COMMON,"operations":["list","get","set"],"aliases":{"markata-dark":"default-dark","markata-light":"default-light"},"capability_marker":MARKER}
        self.assertEqual(validate(raw(schema),"schema",0),schema)
        with self.assertRaises(ValueError):validate(raw({**schema,"capability_marker":"incidental"}),"schema",0)
    def test_set_alias_verified_and_uncertain_never_retried(self):
        schema={**COMMON,"operations":["list","get","set"],"aliases":{"markata-dark":"default-dark","markata-light":"default-light"},"capability_marker":MARKER}
        saved={**COMMON,"status":"saved","preference":{"key":"default-dark","label":"Default Dark","state":"saved"}}
        calls=[]
        def execute(meta,args):
            calls.append(args)
            return (0,schema if args==["schema"] else saved)
        with patch.dict(G,{"theme_exec":execute}),contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(POLICY["run_theme"]({},["set","markata-dark","--json"]),0)
            self.assertEqual(json.loads(out.getvalue()),saved)
        self.assertEqual(calls,[["schema"],["set","markata-dark"]])
        calls.clear()
        def fail(meta,args):
            calls.append(args)
            if args==["schema"]:return 0,schema
            raise subprocess.TimeoutExpired("fixture",1)
        with patch.dict(G,{"theme_exec":fail}),contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(POLICY["run_theme"]({},["set","markata-dark","--json"]),1)
            d=json.loads(out.getvalue());self.assertEqual(d["status"],"unverified");self.assertIsNone(d["changed"])
            self.assertIn("inspect theme get",d["reason"])
        self.assertEqual(calls,[["schema"],["set","markata-dark"]])

if __name__=="__main__":unittest.main(verbosity=2)
