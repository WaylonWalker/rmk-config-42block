#!/usr/bin/env python3
"""Source-only local admission for one exact 51-file optional Rynk 0.4 package.

This is deliberately not the ordinary beta installer, public downloader,
stable updater, firmware writer, or owner manager.
"""
import argparse
import ctypes
import errno
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import stat
import sys
import tarfile
import tempfile

SOURCE = "4c65d2a687dfdc6b1677b2185b6e00b073840775"
TREE = "4133a1b9da4835c0e7c34a7e1385fb9c7495f042"
TAG = "tmk-workbench-beta-" + SOURCE[:12]
ARCHIVE = TAG + "-optional-components.tar.gz"
ARCHIVE_SIZE = 9411020
ARCHIVE_SHA = "38eb29cd76925ed870230b6752caefee63db2ba30afcc9587a4ed719e7e268a8"
MANIFEST_SIZE = 10350
MANIFEST_SHA = "2c3c89135717227715d92d38ba068c59d9ca65671bc8c4ea76c7ed8bcf49a8c2"
SCHEMA = "tmk.workbench-beta.optional-package.v2"
THEME_CATALOG_SHA = "8be58140927108b06ebdf901a14f049adebffd4dc6678573f4bf797e56078177"
THEME_CAPABILITY_MARKER = "TMK_THEME_FEATURE_V1:" + THEME_CATALOG_SHA
BASE = frozenset("""README.md SOURCE-COMMIT VERSION rmk-desktop rmk-status
start-workbench.sh tmk-rmk-owner owner-inspect-source tmk-rmk-owner.service
tmk-rmk-owner@.service KEY-COURSE.md MATRIX-CHECK-SAM.md
SAM-GUARDED-USB-EDIT-BETA.md SAM-GUARDED-EXISTING-LAYERS.md
GUARDED-COMBO-REFERENCE-DETAILS.md SELECTED-USB-STALE-LEASE-RECOVERY.md
WAYLAND-RESPONSIVENESS.md ASSEMBLY-GUIDE.md SAM-ADVANCED-PRESERVE-COMBO.md
SAM-MOMENTARY-UNDO.md TAKE-CONTROL.md DIRECT-EDIT-TEARDOWN.md AUTO-DISCOVERY.md SHA256SUMS
BETA-CLI.md BEHAVIOR-CLI.md tmk tmk-beta-owner-read tmk-agent-source keymap_inventory.py
KEYMAP-INVENTORY.md BETA-CLI-MANIFEST.json""".split())
FACTORY = frozenset("""FACTORY-COMPONENT.json factory/SKILL.md
factory/template/.cargo/config.toml factory/template/Cargo.lock
factory/template/Cargo.toml factory/template/build.rs factory/template/memory.x
factory/template/rust-toolchain.toml factory/template/src/main.rs
factory/tmk_factory.py factory/tmk_factory_build.py factory/tmk_factory_cli.py""".split())
REVIEW = frozenset("""FIRMWARE-REVIEW-COMPONENT.json firmware-review/NOTICE-INVENTORY.json
firmware-review/README.md firmware-review/THIRD-PARTY-NOTICES.txt
firmware-review/rynk04-review-source.json firmware-review/tmk-firmware-review""".split())
THEME = frozenset({"THEME-PREFERENCE-MANIFEST.json"})
FILES = BASE | FACTORY | REVIEW | THEME
DIRS = frozenset({"factory","factory/template","factory/template/.cargo",
                  "factory/template/src","firmware-review"})
EXECUTABLES = frozenset("""rmk-desktop rmk-status start-workbench.sh tmk-rmk-owner
owner-inspect-source tmk tmk-beta-owner-read firmware-review/tmk-firmware-review""".split())
KEYS = frozenset("""archive archive_bytes archive_root archive_sha256 component_markers
directories factory_python_minimum features files physical_qualification qualification
regular_files release_status schema source_commit source_tree stable_mutation tag
transfer_admitted writer_feature_compiled theme_catalog_sha256 theme_preference_scope
 theme_device_changes theme_owner_changes theme_capability_marker""".split())
MAX_MEMBER = 32 * 1024 * 1024
MAX_TOTAL = 64 * 1024 * 1024


def need(ok, message):
    if not ok:
        raise ValueError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read_local(path, limit, *, private=False):
    # The descriptor, not a second path lookup, supplies the verified bytes.
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC), "rb") as f:
        s = os.fstat(f.fileno())
        need(stat.S_ISREG(s.st_mode) and 0 <= s.st_size <= limit, "Unsafe or oversized file")
        if private:
            need(s.st_uid == os.geteuid() and s.st_nlink == 1 and not s.st_mode & 0o7022,
                 "Unsafe installed payload file")
        data = f.read(limit + 1)
        need(len(data) == s.st_size and len(data) <= limit, "File changed or oversized")
        return data, s


def unique(pairs):
    result = {}
    for key, value in pairs:
        need(key not in result, "Duplicate JSON key")
        result[key] = value
    return result


def read_manifest(raw):
    need(len(raw) == MANIFEST_SIZE and digest(raw) == MANIFEST_SHA,
         "Optional manifest is not this exact reviewed private package")
    m = json.loads(raw, object_pairs_hook=unique)
    need(type(m) is dict and set(m) == KEYS, "Manifest schema mismatch")
    expected = {
        "schema": SCHEMA, "source_commit": SOURCE, "source_tree": TREE, "tag": TAG,
        "archive_root": TAG, "archive": ARCHIVE, "archive_bytes": ARCHIVE_SIZE,
        "archive_sha256": ARCHIVE_SHA, "regular_files": 51,
        "features": ["factory-source-beta","first-flash-review-beta","theme-cli-lab"],
        "theme_catalog_sha256": THEME_CATALOG_SHA, "theme_capability_marker": THEME_CAPABILITY_MARKER, "theme_preference_scope": "workbench-local",
        "factory_python_minimum": "3.11", "physical_qualification": "HOLD",
        "release_status": "private-build-only-not-installer",
        "qualification": "exact extracted local CLI, synthetic native tests and actual local theme watcher; no physical qualification",
    }
    need(all(m[k] == v for k,v in expected.items()) and all(m[k] is False for k in
         ("writer_feature_compiled","transfer_admitted","stable_mutation","theme_device_changes","theme_owner_changes")), "Manifest identity mismatch")
    need(type(m["directories"]) is list and len(m["directories"]) == 6 and
         set(m["directories"]) == {TAG} | {TAG+"/"+d for d in DIRS}, "Unexpected optional directories")
    need(type(m["files"]) is dict and set(m["files"]) == FILES and
         len(BASE) == 32 and len(FACTORY) == 12 and len(REVIEW) == 6 and len(THEME) == 1 and len(FILES) == 51, "Unexpected optional file inventory")
    for name, row in m["files"].items():
        need(type(row) is dict and set(row) == {"bytes","mode","sha256"} and
             type(row["bytes"]) is int and 0 <= row["bytes"] <= MAX_MEMBER and
             row["mode"] == ("0755" if name in EXECUTABLES else "0644") and
             isinstance(row["sha256"], str) and re.fullmatch(r"[0-9a-f]{64}",row["sha256"]),
             "Unexpected optional file metadata")
    need(sum(r["bytes"] for r in m["files"].values()) <= MAX_TOTAL, "Oversized optional payload")
    need(m["component_markers"] == {
        "factory": m["files"]["FACTORY-COMPONENT.json"]["sha256"],
        "firmware_review": m["files"]["FIRMWARE-REVIEW-COMPONENT.json"]["sha256"],
        "theme": m["files"]["THEME-PREFERENCE-MANIFEST.json"]["sha256"]},
        "Component marker mismatch")
    return m


def payload_matches(data, row):
    need(len(data) == row["bytes"] and digest(data) == row["sha256"], "Optional member digest/size mismatch")


def verify_inner(files):
    sums = {}
    for row in files["SHA256SUMS"].decode("ascii").splitlines():
        p = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9@._-]+)", row)
        need(p is not None and p[2] not in sums, "Malformed optional root checksum list")
        sums[p[2]] = p[1]
    root_files = {name for name in FILES if "/" not in name} - {"SHA256SUMS"}
    need(set(sums) == root_files and all(digest(files[n]) == h for n,h in sums.items()), "Root checksum mismatch")
    need(files["SOURCE-COMMIT"] == (SOURCE+"\n").encode() and files["VERSION"] == b"0.3.2\n",
         "Version/source mismatch")
    for marker, feature, component in [
        ("FACTORY-COMPONENT.json","factory-source-beta","factory"),
        ("FIRMWARE-REVIEW-COMPONENT.json","first-flash-review-beta","firmware-review"),
    ]:
        doc = json.loads(files[marker],object_pairs_hook=unique)
        need(doc["source_commit"] == SOURCE and doc["tag"] == TAG and doc["feature"] == feature
             and doc["desktop_sha256"] == digest(files["rmk-desktop"]), "Optional component identity mismatch")
        expected = {p.split("/",1)[1]:digest(files[p]) for p in FILES if p.startswith(component+"/")}
        need(doc["files"] == expected, "Optional component member mismatch")
    theme=json.loads(files["THEME-PREFERENCE-MANIFEST.json"],object_pairs_hook=unique)
    need(theme=={"schema":"tmk.theme.component.v1","component":"theme-cli-lab",
                 "source_commit":SOURCE,"tag":TAG,"desktop_sha256":digest(files["rmk-desktop"]),
                 "catalog_sha256":THEME_CATALOG_SHA,"capability_marker":THEME_CAPABILITY_MARKER},"Optional local theme component identity mismatch")
    native=files["rmk-desktop"]
    need(native.startswith(b"\x7fELF") and THEME_CAPABILITY_MARKER.encode() in native and b"tmk.theme.preference.v1" in native
         and THEME_CATALOG_SHA.encode() in native,"Optional theme feature executable mismatch")


def verify_tar(raw, manifest):
    need(len(raw) == ARCHIVE_SIZE and digest(raw) == ARCHIVE_SHA, "Optional archive digest/size mismatch")
    return read_members(raw, manifest)


def read_members(raw, manifest):
    # Internal structural boundary, exercised separately with malformed fixtures.
    # Only verify_tar may admit external data. No extractall, tar metadata replay or links.
    files = {}; dirs = set()
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tar:
        for member in tar:
            name = member.name
            need(not member.pax_headers and member.uid == 0 and member.gid == 0 and member.mtime == 0,
                 "Unexpected tar metadata")
            if member.isdir():
                need(name in manifest["directories"] and name not in dirs and member.size == 0 and member.mode == 0o755,
                     "Unexpected tar directory")
                dirs.add(name)
                continue
            need(member.type == tarfile.REGTYPE and name.startswith(TAG+"/"), "Unexpected tar member")
            name = name[len(TAG)+1:]
            need(name in FILES and name not in files, "Unknown or duplicate tar path")
            row = manifest["files"][name]
            need(member.size == row["bytes"] and member.mode == int(row["mode"],8),
                 "Tar member mode/size mismatch")
            with tar.extractfile(member) as f:
                data = f.read(row["bytes"]+1)
            payload_matches(data,row)
            files[name] = data
    need(set(files) == FILES and dirs == set(manifest["directories"]), "Incomplete optional archive")
    verify_inner(files)
    return files


def admit(archive_path, manifest_path, sidecar_path):
    m = read_manifest(read_local(manifest_path, MANIFEST_SIZE)[0])
    side = (ARCHIVE_SHA+"  "+ARCHIVE+"\n").encode("ascii")
    need(read_local(sidecar_path,len(side))[0] == side, "Optional archive sidecar mismatch")
    files = verify_tar(read_local(archive_path,ARCHIVE_SIZE)[0],m)
    return m, files


def safe_dir(path, create=False, owned=False):
    need(path.is_absolute() and path != Path(path.anchor) and ".." not in path.parts, "Invalid data path")
    current = Path(path.anchor)
    for part in path.parts[1:]:
        current = current / part
        try:
            s = current.lstat()
        except FileNotFoundError:
            if not create: raise
            try: current.mkdir(mode=0o700)
            except FileExistsError: pass
            s = current.lstat()
        need(stat.S_ISDIR(s.st_mode), "Symlink or non-directory in beta path")
    if owned:
        need(s.st_uid == os.geteuid() and not s.st_mode & 0o022, "Non-private beta directory")
    return path


def target_path():
    home = Path(os.environ.get("HOME",""))
    data = Path(os.environ.get("XDG_DATA_HOME") or str(home/".local/share"))
    need(home.is_absolute() and data.is_absolute() and data != Path(data.anchor) and
         ".." not in data.parts, "Invalid HOME or XDG_DATA_HOME")
    return data/"ticklemykeys/rmk/beta/releases"/TAG


def verify_installed(path, manifest):
    safe_dir(path,owned=True)
    files={}; dirs=set()
    for base, subdirs, names in os.walk(path,followlinks=False):
        base=Path(base)
        safe_dir(base,owned=True)
        for d in subdirs:
            child=base/d
            safe_dir(child,owned=True)
            dirs.add(child.relative_to(path).as_posix())
        for n in names:
            child=base/n;name=child.relative_to(path).as_posix()
            need(name in FILES and name not in files,"Unknown installed optional path")
            row=manifest["files"][name]
            raw,s=read_local(child,row["bytes"],private=True)
            need(stat.S_IMODE(s.st_mode)==int(row["mode"],8),"Installed mode mismatch")
            payload_matches(raw,row);files[name]=raw
    need(set(files)==FILES and dirs==DIRS,"Incomplete optional installation")
    verify_inner(files)


def platform_check():
    need(os.geteuid()!=0 and platform.system()=="Linux" and platform.machine() in ("x86_64","amd64"),
         "Install only as a non-root user on Linux x86_64")
    libc=os.confstr("CS_GNU_LIBC_VERSION") or ""
    match=re.fullmatch(r"glibc (\d+)\.(\d+)(?:\.\d+)?",libc)
    need(match and tuple(map(int,match.groups())) >= (2,35),"Optional beta needs glibc 2.35+")


def atomic_noreplace(source,dest):
    fn=getattr(ctypes.CDLL(None,use_errno=True),"renameat2",None)
    need(fn is not None,"Atomic no-replace install unavailable")
    fn.argtypes=[ctypes.c_int,ctypes.c_char_p,ctypes.c_int,ctypes.c_char_p,ctypes.c_uint]
    fn.restype=ctypes.c_int
    if fn(-100,os.fsencode(source),-100,os.fsencode(dest),1):
        code=ctypes.get_errno()
        if code==errno.EEXIST:return False
        raise OSError(code,os.strerror(code))
    return True


def install_verified(manifest, files):
    platform_check()
    target=target_path()
    data=target.parents[4]
    safe_dir(data,create=True,owned=True)
    current=data
    for part in ("ticklemykeys","rmk","beta","releases"):
        current=safe_dir(current/part,create=True,owned=True)
    need(current/TAG==target,"Target path drift")
    if os.path.lexists(target):
        verify_installed(target,manifest)
        return target
    with tempfile.TemporaryDirectory(prefix=".optional-install-",dir=current) as temp:
        stage=Path(temp)/"payload";stage.mkdir(mode=0o700)
        for d in sorted(DIRS,key=lambda d:(d.count("/"),d)):
            (stage/d).mkdir(mode=0o700)
        for name, raw in files.items():
            path=stage/name
            with path.open("xb") as f:
                f.write(raw)
                os.fchmod(f.fileno(),int(manifest["files"][name]["mode"],8))
                f.flush();os.fsync(f.fileno())
        verify_installed(stage,manifest)
        # Never replace an ordinary or altered same-tag directory, even in a race.
        atomic_noreplace(stage,target)
        verify_installed(target,manifest)
    return target


def main(argv=None):
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--archive",required=True,type=Path)
    p.add_argument("--manifest",required=True,type=Path)
    p.add_argument("--sidecar",required=True,type=Path)
    p.add_argument("--install",action="store_true",help="Explicitly install this verified local package beside existing betas; no launch")
    a=p.parse_args(argv)
    os.umask(0o077)
    try:
        m,files=admit(a.archive,a.manifest,a.sidecar)
        target=install_verified(m,files) if a.install else None
        print(json.dumps({"schema":"tmk.optional-install.v2","source_commit":SOURCE,"tag":TAG,
                          "status":"verified-local-install" if a.install else "verified-only",
                          "regular_files":len(files),"installed_path":str(target) if target else None,
                          "transfer_admitted":False,"physical_qualification":"HOLD",
                          "stable_mutation":False,"launched":False,"theme_preference_scope":"workbench-local",
                          "theme_catalog_sha256":THEME_CATALOG_SHA,"theme_capability_marker":THEME_CAPABILITY_MARKER,"theme_device_changes":False,"theme_owner_changes":False},sort_keys=True))
        return 0
    except (OSError,ValueError,TypeError,KeyError,tarfile.TarError,KeyboardInterrupt) as e:
        print("Optional package refused: "+str(e),file=sys.stderr)
        return 1


if __name__=="__main__":
    sys.exit(main())
