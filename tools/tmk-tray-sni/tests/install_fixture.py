#!/usr/bin/env python3
"""Exercise packaged installer using isolated home and runtime; nothing global."""
import fcntl, hashlib, json, os, subprocess, sys, tempfile
from pathlib import Path
package=Path(sys.argv[1]).resolve()
installer=package/"install-tray"
candidate=hashlib.sha256((package/"tmk-tray-sni").read_bytes()).hexdigest()
def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory(prefix="tmk-sni-install-test-") as d:
    home=Path(d)/"home";home.mkdir(mode=0o700)
    bindir=home/".local/bin";bindir.mkdir(parents=True)
    runtime=Path(d)/"runtime";runtime.mkdir(mode=0o700)
    helper=bindir/"tmk-panel";helper.write_text("#!/bin/sh\nexit 0\n");helper.chmod(0o700)
    dest=bindir/"tmk-tray-sni"
    env=os.environ|{"HOME":str(home),"XDG_RUNTIME_DIR":str(runtime)}
    def run(*args,ok=True):
        r=subprocess.run([str(installer),*args],env=env,text=True,capture_output=True)
        if (r.returncode==0)!=ok:raise AssertionError((args,r.returncode,r.stdout,r.stderr))
        return r.stdout+r.stderr
    before=list(home.rglob("*"))
    run("--dry-run")
    assert list(home.rglob("*"))==before and not list(runtime.iterdir())
    run("--apply");assert digest(dest)==candidate
    assert subprocess.run([str(dest),"--version"],env=env,check=True,capture_output=True,text=True).stdout.startswith("tmk-tray-sni")
    run("--apply",ok=False)
    run("--uninstall-reviewed","f"*64,ok=False)
    # Active tray lease is acquired with the same Linux flock protocol.
    lock=runtime/"tmk-tray-sni.lock"
    with lock.open("r+") as f:
        fcntl.flock(f,fcntl.LOCK_EX|fcntl.LOCK_NB)
        assert "Quit the running" in run("--uninstall-reviewed",candidate,ok=False)
    run("--uninstall-reviewed",candidate,"--dry-run");assert digest(dest)==candidate
    run("--uninstall-reviewed",candidate);assert not dest.exists()
    # Prior version is a labeled synthetic binary, not a competitor/user app.
    dest.write_text("#!/bin/sh\necho synthetic-old-tray\n");dest.chmod(0o755)
    old=digest(dest)
    run("--upgrade-reviewed","f"*64,ok=False);assert digest(dest)==old
    run("--upgrade-reviewed",old,"--dry-run");assert digest(dest)==old
    run("--upgrade-reviewed",old);assert digest(dest)==candidate
    backup=home/".local/share/ticklemykeys/tray-sni/backups"/old/"tmk-tray-sni"
    assert digest(backup)==old
    run("--rollback-reviewed",old,"--dry-run");assert digest(dest)==candidate
    run("--rollback-reviewed",old);assert digest(dest)==old
    run("--upgrade-reviewed",old);assert digest(dest)==candidate
    run("--uninstall-reviewed",candidate);assert not dest.exists()
    unrelated=home/"unrelated";unrelated.write_text("do not alter")
    dest.symlink_to(unrelated)
    run("--dry-run",ok=False);assert unrelated.read_text()=="do not alter" and dest.is_symlink()
    dest.unlink()
    assert helper.read_text()=="#!/bin/sh\nexit 0\n"
    print(json.dumps({"schema":"tmk.sni-install-fixture.v1","fresh":True,"dry_run_no_writes":True,"active_lease_refused":True,
      "changed_sha_refused":True,"upgrade":True,"rollback":True,"uninstall":True,"symlink_refused":True,
      "preserved_panel_helper":True,"candidate_sha256":candidate,"synthetic_previous_sha256":old},sort_keys=True))
