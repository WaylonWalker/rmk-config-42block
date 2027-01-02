#!/usr/bin/env python3
"""Exercise the actual user-facing local installer with exact private archive."""
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

import install_optional_beta_v2 as app

PACKAGE = Path(sys.argv.pop(1)).resolve()
PRIOR = Path(sys.argv.pop(1)).resolve()
ZIP_SHA = "612848805daeb2d494713b782c8f643abedc0aa1f0c3a2bdf02a31e7765bfca2"
ZIP_SIZE = 9402844


class ExactOptional(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw=PACKAGE.read_bytes()
        assert len(raw)==ZIP_SIZE and app.digest(raw)==ZIP_SHA
        with zipfile.ZipFile(io.BytesIO(raw)) as z:
            assert len(z.infolist())==3 and set(z.namelist())=={
                "OPTIONAL-PACKAGE-MANIFEST.json",app.ARCHIVE,app.ARCHIVE+".sha256"}
            assert all(not x.is_dir() for x in z.infolist())
            cls.manifest=z.read("OPTIONAL-PACKAGE-MANIFEST.json")
            cls.tar=z.read(app.ARCHIVE)
            cls.sidecar=z.read(app.ARCHIVE+".sha256")
        cls.meta=app.read_manifest(cls.manifest)
        cls.files=app.verify_tar(cls.tar,cls.meta)

    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="tmk-optional-installer-")
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.home=self.root/"home";self.home.mkdir()
        self.data=self.home/".local/share"
        self.stable=self.data/"ticklemykeys/rmk/releases/stable-existing"
        self.stable.mkdir(parents=True)
        (self.stable/"keep").write_bytes(b"stable untouched")
        self.current=self.stable.parent.parent/"current"
        self.current.symlink_to(self.stable)
        self.other=self.data/"ticklemykeys/rmk/beta/releases/older-beta"
        self.other.mkdir(parents=True)
        (self.other/"keep").write_bytes(b"older beta untouched")
        self.target=self.other.parent/app.TAG
        self.archive=self.root/app.ARCHIVE;self.archive.write_bytes(self.tar)
        self.manifest_path=self.root/"OPTIONAL-PACKAGE-MANIFEST.json"
        self.manifest_path.write_bytes(self.manifest)
        self.side=self.root/(app.ARCHIVE+".sha256");self.side.write_bytes(self.sidecar)
        self.env={**os.environ,"HOME":str(self.home),"XDG_DATA_HOME":str(self.data),
                  "XDG_CONFIG_HOME":str(self.home/".config"),"XDG_RUNTIME_DIR":str(self.home/"runtime"),
                  "TMK_NO_UPDATE_CHECK":"1","PYTHONDONTWRITEBYTECODE":"1",
                  "PATH":str(Path(sys.executable).parent)+":/usr/bin:/bin"}
        self.entry=Path(app.__file__).resolve()

    def tearDown(self):
        self.assertTrue(self.current.is_symlink())
        self.assertEqual(self.current.resolve(),self.stable.resolve())
        self.assertEqual((self.stable/"keep").read_bytes(),b"stable untouched")
        self.assertEqual((self.other/"keep").read_bytes(),b"older beta untouched")
        self.assertFalse((self.home/".config").exists())
        self.assertFalse((self.home/"runtime").exists())

    def call(self,*args,ok=True):
        r=subprocess.run([sys.executable,"-B",str(self.entry),"--archive",str(self.archive),
            "--manifest",str(self.manifest_path),"--sidecar",str(self.side),*args],
            env=self.env,capture_output=True,text=True,timeout=30)
        self.assertEqual(r.returncode==0,ok,r.stdout+r.stderr)
        if ok:
            doc=json.loads(r.stdout)
            self.assertFalse(doc["stable_mutation"]);self.assertFalse(doc["transfer_admitted"])
            self.assertFalse(doc["launched"]);self.assertEqual(doc["regular_files"],51)
            self.assertEqual(doc["schema"],"tmk.optional-install.v2")
            self.assertEqual(doc["theme_preference_scope"],"workbench-local")
            self.assertEqual(doc["theme_catalog_sha256"],app.THEME_CATALOG_SHA)
            self.assertEqual(doc["theme_capability_marker"],app.THEME_CAPABILITY_MARKER)
            self.assertFalse(doc["theme_device_changes"]);self.assertFalse(doc["theme_owner_changes"])
            return doc
        self.assertIn("Optional package refused:",r.stderr)

    def test_verify_only_and_exact_install(self):
        self.assertEqual(self.call()["status"],"verified-only")
        self.assertFalse(self.target.exists())
        self.assertEqual(self.call("--install")["installed_path"],str(self.target))
        actual={p.relative_to(self.target).as_posix() for p in self.target.rglob("*") if p.is_file()}
        self.assertEqual(actual,app.FILES)
        app.verify_installed(self.target,self.meta)
        inode=self.target.stat().st_ino
        self.assertEqual(self.call("--install")["status"],"verified-local-install")
        self.assertEqual(inode,self.target.stat().st_ino)
        # Real canonical wrapper in the isolated installed namespace, no owner/hardware requests.
        r=subprocess.run([str(self.target/"tmk"),"schema","--json"],env=self.env,
                         capture_output=True,text=True,timeout=25,check=True)
        schema=json.loads(r.stdout)
        operations={entry["id"] for entry in schema["operations"]}
        self.assertIn("firmware.catalog",operations)
        self.assertTrue(schema["firmware_review_component"]["admitted"])
        self.assertFalse(schema["firmware_review_component"]["transfer_admitted"])
        factory_available=sys.version_info>=(3,11)
        self.assertEqual("factory.template" in operations,factory_available)
        self.assertEqual("factory.template" in schema["unavailable"],not factory_available)
        self.assertEqual(schema["factory_component"]["admitted"],factory_available)
        self.assertEqual(schema["factory_runtime"]["available"],factory_available)
        self.assertTrue({"theme.list","theme.get","theme.set"} <= operations)
        self.assertTrue(schema["theme_component"]["admitted"])
        self.assertFalse(schema["theme_component"]["terminal_palette_changes"])

    def test_prior_actual_fifty_file_package_is_refused_unchanged(self):
        # Distinct immutable prior package: never reinterpret v1 as v2 or
        # overwrite any prior release when this reviewer is invoked.
        prior=PRIOR.read_bytes()
        self.assertEqual(len(prior),9361050)
        self.assertEqual(app.digest(prior),"d81979ea427e3fb4ed431e603e4eeae7fabdca98ca589a5777f4e502f9648e3f")
        with zipfile.ZipFile(io.BytesIO(prior)) as z:
            mraw=z.read("OPTIONAL-PACKAGE-MANIFEST.json");meta=json.loads(mraw)
            self.assertEqual(meta["schema"],"tmk.workbench-beta.optional-package.v1")
            self.assertEqual(meta["regular_files"],50)
            self.assertEqual(meta["source_commit"],"78e342115f3acde803d5cc65071c58c407e4c0bd")
            self.assertEqual(app.digest(mraw),"878e13032599a470a9af6ea4649800129b1de12f91ac6c39981b8560b910afcf")
            raw=z.read(meta["archive"]);self.assertEqual(app.digest(raw),"0f2f34612e5d7333eea40918dd09cfa65f86375493b1b50a6d65c497fdcfc3f2")
            side=z.read(meta["archive"]+".sha256")
        self.manifest_path.write_bytes(mraw);self.archive.write_bytes(raw);self.side.write_bytes(side)
        self.call("--install",ok=False);self.assertFalse(self.target.exists())
        self.assertEqual(self.manifest_path.read_bytes(),mraw);self.assertEqual(self.archive.read_bytes(),raw);self.assertEqual(self.side.read_bytes(),side)

    def test_manifest_tamper(self):
        self.manifest_path.write_bytes(self.manifest.replace(b'"HOLD"',b'"GO!!"'))
        self.call("--install",ok=False);self.assertFalse(self.target.exists())

    def test_archive_tamper_and_sidecar(self):
        altered=b'0' + self.sidecar[1:] if self.sidecar[0:1]!=b'0' else b'1' + self.sidecar[1:]
        self.assertNotEqual(altered,self.sidecar);self.side.write_bytes(altered)
        self.call("--install",ok=False);self.assertFalse(self.target.exists())
        self.side.write_bytes(self.sidecar)
        broken=bytearray(self.tar);broken[-20]^=1
        self.archive.write_bytes(broken)
        self.call("--install",ok=False);self.assertFalse(self.target.exists())

    def test_same_tag_ordinary_is_not_replaced(self):
        self.target.mkdir()
        for n in app.BASE:
            p=self.target/n;p.write_bytes(self.files[n]);p.chmod(int(self.meta["files"][n]["mode"],8))
        before={p.name:p.stat().st_ino for p in self.target.iterdir()}
        self.call("--install",ok=False)
        self.assertEqual(before,{p.name:p.stat().st_ino for p in self.target.iterdir()})
        self.assertFalse((self.target/"factory").exists())

    def test_same_tag_fifty_file_optional_is_not_replaced(self):
        self.target.mkdir()
        for n in app.FILES-app.THEME:
            p=self.target/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(self.files[n]);p.chmod(int(self.meta["files"][n]["mode"],8))
        before={p.relative_to(self.target).as_posix():(p.stat().st_ino,p.read_bytes()) for p in self.target.rglob("*") if p.is_file()}
        self.call("--install",ok=False)
        self.assertEqual(before,{p.relative_to(self.target).as_posix():(p.stat().st_ino,p.read_bytes()) for p in self.target.rglob("*") if p.is_file()})
        self.assertFalse((self.target/"THEME-PREFERENCE-MANIFEST.json").exists())

    def test_actual_theme_local_preference_only_and_marker_refusal(self):
        self.call("--install")
        env=dict(self.env);env.pop("DISPLAY",None);env.pop("WAYLAND_DISPLAY",None)
        cfg=Path(env["XDG_CONFIG_HOME"]);pref=cfg/"ticklemykeys/workbench-theme"
        def theme(*args):
            r=subprocess.run([str(self.target/"tmk"),"theme",*args,"--json"],env=env,capture_output=True,text=True,timeout=25,check=True)
            self.assertNotIn("\x1b",r.stdout+r.stderr)
            d=json.loads(r.stdout);self.assertEqual(d["schema"],"tmk.theme.preference.v1")
            self.assertEqual(d["catalog_sha256"],app.THEME_CATALOG_SHA)
            self.assertFalse(d["device_changes"]);self.assertFalse(d["owner_changes"])
            return d
        self.assertEqual(len(theme("list")["themes"]),99)
        self.assertEqual(theme("get")["preference"]["key"],"system")
        self.assertFalse(cfg.exists())
        self.assertEqual(theme("set","markata-dark")["preference"]["key"],"default-dark")
        self.assertEqual(pref.read_text(),"default-dark\n")
        self.assertEqual(pref.stat().st_mode&0o777,0o600)
        marker=self.target/"THEME-PREFERENCE-MANIFEST.json";raw=marker.read_bytes();inode=marker.stat().st_ino
        marker.write_bytes(raw+b"changed")
        self.call("--install",ok=False)
        self.assertEqual(marker.read_bytes(),raw+b"changed");self.assertEqual(marker.stat().st_ino,inode)
        self.assertEqual(pref.read_text(),"default-dark\n")
        # Only disposable test preference/lock, no system or actual user settings.
        lock=pref.parent/".workbench-theme.lock"
        self.assertEqual({p.name for p in pref.parent.iterdir()},{pref.name,lock.name})
        self.assertEqual(lock.stat().st_mode&0o777,0o600)
        pref.unlink();lock.unlink();pref.parent.rmdir();cfg.rmdir()

    def test_tampered_installed_file_and_symlink(self):
        self.call("--install")
        p=self.target/"firmware-review/tmk-firmware-review"
        before=p.stat().st_ino
        p.write_bytes(b"tampered")
        self.call("--install",ok=False)
        self.assertEqual(p.read_bytes(),b"tampered");self.assertEqual(p.stat().st_ino,before)
        p.unlink();p.symlink_to(self.stable/"keep")
        self.call("--install",ok=False);self.assertTrue(p.is_symlink())

    def test_input_symlink_and_unexpected_install_dir(self):
        old=self.archive.with_name("real.gz");self.archive.rename(old);self.archive.symlink_to(old)
        self.call("--install",ok=False);self.assertFalse(self.target.exists())
        self.archive.unlink();old.rename(self.archive)
        self.target.symlink_to(self.other,target_is_directory=True)
        self.call("--install",ok=False);self.assertTrue(self.target.is_symlink())

    def test_structure_refusals_independent_of_outer_pin(self):
        # These fixtures deliberately bypass only the immutable compressed-byte pin.
        # The input-facing entry point always requires that pin first.
        def edited(transform):
            buf=io.BytesIO()
            with tarfile.open(fileobj=io.BytesIO(self.tar),mode="r:gz") as src:
                with tarfile.open(fileobj=buf,mode="w:gz",format=tarfile.USTAR_FORMAT,compresslevel=1) as dest:
                    for i in src:
                        data=src.extractfile(i).read() if i.isfile() else None
                        transform(dest,i,data)
            return buf.getvalue()
        def add(dest,i,data):
            dest.addfile(i,io.BytesIO(data) if data is not None else None)
        selected=app.TAG+"/firmware-review/README.md"
        def missing(dest,i,data):
            if i.name!=selected:add(dest,i,data)
        def duplicate(dest,i,data):
            add(dest,i,data)
            if i.name==selected:add(dest,i,data)
        def traversal(dest,i,data):
            if i.name==selected:i.name=app.TAG+"/../escaped"
            add(dest,i,data)
        def link(dest,i,data):
            if i.name==selected:
                i.type=tarfile.SYMTYPE;i.size=0;i.linkname="/tmp/forbidden";data=None
            add(dest,i,data)
        def hardlink(dest,i,data):
            if i.name==selected:
                i.type=tarfile.LNKTYPE;i.size=0;i.linkname=app.TAG+"/VERSION";data=None
            add(dest,i,data)
        def mode(dest,i,data):
            if i.name==selected:i.mode=0o4755
            add(dest,i,data)
        def unknown(dest,i,data):
            add(dest,i,data)
            if i.name==selected:
                i.name=app.TAG+"/unknown";add(dest,i,data)
        for f in (missing,duplicate,traversal,link,hardlink,mode,unknown):
            with self.subTest(f=f.__name__):
                with self.assertRaises(ValueError):app.read_members(edited(f),self.meta)
        self.assertFalse((self.root/"escaped").exists())


if __name__=="__main__":unittest.main(verbosity=2)
