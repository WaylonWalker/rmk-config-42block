#!/usr/bin/env python3
"""Optional theme marker/registry/descriptor boundary; no real user settings."""
import contextlib, io, json, os, runpy, stat, subprocess, sys, unittest
from pathlib import Path
from unittest.mock import patch
import test_beta_review_component as fixtures

POLICY=fixtures.POLICY
G=POLICY["theme_exec"].__globals__
KEYS=POLICY["THEME_OPERATIONS"]
HASH=POLICY["THEME_CATALOG_SHA"]
MARKER=POLICY["THEME_FEATURE_MARKER"]
COMMON=POLICY["theme_common"]()

class ThemeComponent(unittest.TestCase):
    def setUp(self):
        fixtures.ReviewComponent.setUp(self)
        self.env["PATH"]=str(Path(sys.executable).parent)+":/usr/bin:/bin"
        p=self.install/"rmk-desktop"
        p.write_bytes(b"\x7fELF synthetic Firmware review tmk.theme.preference.v1 "+MARKER.encode())
        p.chmod(0o755)
    tearDown=fixtures.ReviewComponent.tearDown
    stage=fixtures.ReviewComponent.stage
    flags=fixtures.ReviewComponent.flags
    call=fixtures.ReviewComponent.call
    schema=fixtures.ReviewComponent.schema
    def theme_flags(self):
        return ["--theme-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),"--theme-catalog-sha256",HASH]
    def assert_theme(self,admitted):
        schema=self.schema();ids={row["id"] for row in schema["operations"]}
        self.assertEqual(ids&KEYS,KEYS if admitted else set())
        self.assertEqual(set(schema["unavailable"])&KEYS,set() if admitted else KEYS)
        self.assertEqual(schema["theme_component"],{"admitted":admitted,"scope":"workbench-local","device_changes":False,
                        "owner_changes":False,"terminal_palette_changes":False})
        skill=json.loads(self.call("skill","show","--json").stdout)
        self.assertEqual(skill["operations"],schema["operations"])
        self.assertEqual("theme" in skill["optional_guides"],admitted)
        for shell in ("bash","fish","zsh"):
            self.assertEqual("theme" in self.call("completions",shell).stdout,admitted)
        return schema
    def test_ordinary_unchanged_and_theme_refused(self):
        before={p.name for p in self.install.iterdir()}
        self.stage()
        self.assertEqual({p.name for p in self.install.iterdir()}-before,{"tmk","tmk-beta-owner-read","tmk-agent-source","keymap_inventory.py","KEYMAP-INVENTORY.md","BETA-CLI-MANIFEST.json","SHA256SUMS"})
        self.assert_theme(False)
        self.call("theme","set","default-dark","--json",ok=False)
        self.call("theme","list","--json",ok=False)
        self.call("help","theme",ok=False)
    def test_explicit_theme_marker_coexists_and_tamper_disables_only_theme(self):
        self.stage("--factory-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),*self.flags(),*self.theme_flags())
        factory=sys.version_info>=(3,11)
        schema=self.assert_theme(True)
        self.assertEqual(schema["factory_component"]["admitted"],factory)
        self.assertTrue(schema["firmware_review_component"]["admitted"])
        m=self.install/POLICY["THEME_MARKER"];raw=m.read_bytes()
        d=json.loads(raw)
        self.assertEqual(d,{"schema":"tmk.theme.component.v1","component":"theme-cli-lab","source_commit":self.source,
                          "tag":self.install.name,"desktop_sha256":fixtures.sha(self.install/"rmk-desktop"),"catalog_sha256":HASH,"capability_marker":MARKER})
        self.assertIn("--json",self.call("help","theme","set").stdout)
        # Synthetic marker bytes are not a qualified ELF; the wrapper must
        # refuse execution, never fall back to another native/helper binary.
        result=json.loads(self.call("theme","list","--json",ok=False).stdout)
        self.assertEqual(result["status"],"refused");self.assertFalse(result["device_changes"])
        for args in (("theme","set","../bad"),("theme","set","default-dark","--yes"),("theme","run","get"),("theme","set","--json")):
            self.call(*args,ok=False)
        m.write_bytes(raw+b"changed")
        schema=self.assert_theme(False)
        self.assertEqual(schema["factory_component"]["admitted"],factory)
        self.assertTrue(schema["firmware_review_component"]["admitted"])
        m.write_bytes(raw);self.assert_theme(True)
        (self.install/"rmk-desktop").write_bytes(b"tampered");self.assert_theme(False)
    def test_partial_or_wrong_theme_stage_flags_fail_before_write(self):
        self.stage("--theme-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),ok=False)
        self.assertFalse((self.install/"tmk").exists())
        self.stage("--theme-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),"--theme-catalog-sha256","0"*64,ok=False)
        self.assertFalse((self.install/"tmk").exists())
        self.assertFalse((self.install/POLICY["THEME_MARKER"]).exists())
        # Optimized helper parsing need not retain the incidental flag string.
        # Conversely, incidental strings cannot substitute for the dedicated
        # marker that the actual feature schema emits.
        desktop=self.install/"rmk-desktop"
        desktop.write_bytes(b"\x7fELF synthetic Firmware review --theme-pref tmk.theme.preference.v1 "+HASH.encode())
        self.stage(*self.theme_flags(),ok=False)
        self.assertFalse((self.install/"tmk").exists())
    def test_exact_descriptor_open_and_safe_environment(self):
        self.stage(*self.theme_flags())
        meta=json.loads((self.install/POLICY["THEME_MARKER"]).read_text())
        pref={"key":"system","label":"Follow system","state":"default"}
        raw=json.dumps({**COMMON,"preference":pref}).encode()
        def launch(argv,**kwargs):
            self.assertEqual(argv[1:],["--theme-pref","get"])
            fd=kwargs["pass_fds"][0]
            self.assertEqual(argv[0],f"/proc/self/fd/{fd}")
            self.assertEqual(os.readlink(argv[0]),str(self.install/"rmk-desktop"))
            self.assertEqual(kwargs["env"]["PATH"],"/usr/bin:/bin")
            self.assertNotIn("LD_PRELOAD",kwargs["env"]);self.assertNotIn("PYTHONPATH",kwargs["env"])
            self.assertTrue(kwargs["check"] is False)
            return subprocess.CompletedProcess(argv,0,stdout=raw)
        with patch.dict(G,{"HERE":self.install}),patch.dict(os.environ,{"HOME":str(self.home),"XDG_CONFIG_HOME":str(self.root/"config"),"LD_PRELOAD":"untrusted","PYTHONPATH":"untrusted"}),patch.object(subprocess,"run",side_effect=launch) as call:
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
