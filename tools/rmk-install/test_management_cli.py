"""CLI UX, update-check/cache and explicit operation boundaries (no network/hardware)."""
import contextlib
import errno
import hashlib
import pty
import select
import signal
import time
import importlib.machinery
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

path=Path(__file__).resolve().parent/"tmk"
loader=importlib.machinery.SourceFileLoader("management_cli",str(path))
spec=importlib.util.spec_from_loader(loader.name,loader)
cli=importlib.util.module_from_spec(spec);loader.exec_module(cli)


class Terminal(io.StringIO):
    def isatty(self):return True


class Tests(unittest.TestCase):
    def test_color_only_on_capable_terminals(self):
        with patch.dict(os.environ,{"TERM":"xterm-256color"},clear=True):
            self.assertIn("\x1b[",cli.styled("OK","32",Terminal()))
            self.assertEqual(cli.styled("OK","32",io.StringIO()),"OK")
            with patch.dict(os.environ,{"NO_COLOR":""}):
                self.assertEqual(cli.styled("OK","32",Terminal()),"OK")
            with patch.dict(os.environ,{"TERM":"dumb"}):
                self.assertEqual(cli.styled("OK","32",Terminal()),"OK")
    def test_help_and_completions(self):
        for args in (["--help"],["help","firmware","verify"],["update","--help"]):
            with self.subTest(args=args):
                p=subprocess.run([sys.executable,str(path),*args],capture_output=True,text=True)
                self.assertEqual(p.returncode,0);self.assertNotIn("\x1b[",p.stdout);self.assertIn("usage:",p.stdout)
        p=subprocess.run([sys.executable,str(path),"updat"],capture_output=True,text=True)
        self.assertEqual(p.returncode,2);self.assertIn("Did you mean 'tmk update'",p.stderr)
        for shell in ("fish","bash","zsh"):
            p=subprocess.run([sys.executable,str(path),"completions",shell],capture_output=True,text=True)
            self.assertEqual(p.returncode,0);self.assertIn("update",p.stdout);self.assertIn("doctor",p.stdout);self.assertNotIn("\x1b[",p.stdout)
    def test_update_requires_operation_consent_and_does_not_download_if_current(self):
        a=cli.parse(["update","--yes"])[1]
        with patch.object(cli,"checked_local_installer",return_value=("v0.3.2",b"script")),patch.object(cli,"update_check",return_value={"installed":"v0.3.2","latest_stable":"v0.3.2","update_available":False}),patch.object(cli.subprocess,"run") as run,contextlib.redirect_stdout(io.StringIO()),contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(cli.run_management(a),0);run.assert_not_called()
        a=cli.parse(["update","--version","v0.3.3","--yes"])[1]
        with patch.object(cli,"checked_local_installer",return_value=("v0.3.2",b"script")),patch.object(cli.subprocess,"run",return_value=subprocess.CompletedProcess([],0)) as run,contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(cli.run_management(a),0)
            self.assertEqual(run.call_args.args[0],["/bin/bash","-s","--","--expected-current","v0.3.2","--version","v0.3.3","--non-interactive"])
            self.assertEqual(run.call_args.kwargs["input"],b"script")
        a=cli.parse(["update","--version","v0.3.3"])[1]
        with patch.object(cli,"checked_local_installer",return_value=("v0.3.2",b"script")),patch.object(cli.subprocess,"run") as run,contextlib.redirect_stderr(io.StringIO()),patch.object(sys,"stdin",io.StringIO()):
            with self.assertRaises(ValueError):cli.run_management(a)
            run.assert_not_called()
    def test_daily_cache_and_opt_out(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/"VERSION").write_text("v0.3.2\n")
            state={"schema":1,"installed":"v0.3.2","latest_stable":"v0.3.3","update_available":True}
            with patch.object(cli,"HERE",root),patch.object(cli,"checked_local_installer"),patch.dict(os.environ,{"XDG_CACHE_HOME":d,"TMK_NO_UPDATE_CHECK":"0"}),patch.object(cli,"update_check",return_value=state) as check:
                self.assertEqual(cli.cached_update_check()["check_status"],"fresh")
                self.assertTrue(cli.cached_update_check()["update_available"])
                check.assert_called_once()
                with patch.dict(os.environ,{"TMK_NO_UPDATE_CHECK":"1"}):
                    self.assertEqual(cli.cached_update_check()["check_status"],"disabled")
                check.assert_called_once()
    def test_failed_auto_check_backoff(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/"VERSION").write_text("v0.3.2\n")
            state={"schema":1,"installed":"v0.3.2","latest_stable":"v0.3.3","update_available":True}
            with patch.object(cli,"HERE",root),patch.object(cli,"checked_local_installer"),patch.dict(os.environ,{"XDG_CACHE_HOME":d,"TMK_NO_UPDATE_CHECK":"0"}),patch.object(cli,"update_check",side_effect=[OSError("offline"),state,state]) as check,patch.object(cli.time,"time",return_value=1000) as clock:
                self.assertEqual(cli.cached_update_check()["check_status"],"unavailable")
                self.assertEqual(cli.cached_update_check()["check_status"],"unavailable")
                clock.return_value=1299
                self.assertEqual(cli.cached_update_check()["check_status"],"unavailable")
                check.assert_called_once()
                clock.return_value=1300
                recovered=cli.cached_update_check()
                self.assertEqual(recovered["check_status"],"fresh")
                self.assertTrue(recovered["update_available"])
                self.assertEqual(check.call_count,2)
                clock.return_value=1300+86400-1
                self.assertEqual(cli.cached_update_check()["check_status"],"cached")
                self.assertEqual(check.call_count,2)
                clock.return_value=1300+86400
                self.assertEqual(cli.cached_update_check()["check_status"],"fresh")
                self.assertEqual(check.call_count,3)
    def test_update_cache_clock_and_version_refusal(self):
        success={"checked_unix":1000,"installed":"v0.3.2","latest_stable":"v0.3.3"}
        for now,current in ((999,"v0.3.2"),(1000,"v0.3.3")):
            with self.assertRaises(ValueError):
                cli.cached_update_result(success,current,now)
        for bad in ({**success,"checked_unix":True},{**success,"latest_stable":"unknown"}):
            with self.assertRaises(ValueError):
                cli.cached_update_result(bad,"v0.3.2",1000)
    def test_doctor_checks_executable_bytes_and_refuses_tamper(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            entries={}
            for name in ("tmk","tmk-rmk","rmk-desktop","rmk-status","tmk-rmk-owner","install.sh"):
                raw=(name+"\n").encode()
                p=root/name;p.write_bytes(raw);p.chmod(0o700)
                entries[name]=hashlib.sha256(raw).hexdigest()
            registry={"profiles":[],"service_available":True}
            with patch.object(cli,"HERE",root),patch.object(cli,"checked_local_release",return_value=("v0.3.2",entries)),patch.object(cli.shutil,"which",return_value=str(root/"tmk")),patch.object(cli,"small_json",return_value=registry) as helper:
                before=cli.doctor()
                self.assertTrue(before["ok"],before)
                (root/"rmk-status").write_text("tampered\n")
                tampered=cli.doctor()
                self.assertFalse(tampered["ok"])
                checks={x["name"]:x for x in tampered["checks"]}
                self.assertFalse(checks["rmk-status"]["ok"])
                self.assertTrue(checks["rmk-desktop"]["ok"])
                self.assertIn("checksum",checks["installation"]["detail"])
                self.assertEqual((root/"rmk-status").read_text(),"tampered\n")
                (root/"rmk-status").unlink()
                (root/"rmk-status").symlink_to(root/"rmk-desktop")
                self.assertFalse({x["name"]:x for x in cli.doctor()["checks"]}["rmk-status"]["ok"])
                helper.reset_mock()
                (root/"tmk-rmk-owner").write_text("tampered owner\n")
                refused=cli.doctor()
                checks={x["name"]:x for x in refused["checks"]}
                self.assertFalse(checks["tmk-rmk-owner"]["ok"])
                self.assertFalse(checks["registry"]["ok"])
                self.assertIn("Skipped",checks["registry"]["detail"])
                helper.assert_not_called()
                (root/"tmk-rmk-owner").unlink()
                (root/"tmk-rmk-owner").symlink_to(root/"rmk-desktop")
                self.assertFalse(cli.doctor()["ok"])
                helper.assert_not_called()

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux PTY fixture")
    def test_tui_actual_terminal_cleanup_on_sigint(self):
        # Use the real parser, render and main TUI loop on a real PTY; the
        # synthetic frame generator is the only injected boundary. No owner
        # service, hardware, firmware, or filesystem mutation is involved.
        code = """import importlib.machinery,importlib.util,sys,time
loader=importlib.machinery.SourceFileLoader('tmk_fixture',sys.argv[1])
spec=importlib.util.spec_from_loader(loader.name,loader)
cli=importlib.util.module_from_spec(spec);loader.exec_module(cli)
def frames(pid,watch):
    assert pid == 'default' and watch
    frame={k:None for k in cli.FIELDS}
    frame.update(device='PTY fixture',profile_id=pid,connected=True,session_generation=1,error_present=False,transport='usb',wpm=84)
    yield frame
    time.sleep(30)
cli.frames=frames
sys.exit(cli.main(['tui','--profile','default']))
"""
        master,slave=pty.openpty()
        proc=None
        output=bytearray()
        try:
            env={**os.environ,"TERM":"xterm-256color","NO_COLOR":"1","PYTHONDONTWRITEBYTECODE":"1"}
            proc=subprocess.Popen([sys.executable,"-c",code,str(path)],stdin=subprocess.DEVNULL,stdout=slave,stderr=slave,env=env)
            os.close(slave);slave=None
            def collect(until):
                while time.monotonic()<until:
                    ready,_,_=select.select([master],[],[],0.1)
                    if not ready:continue
                    try:chunk=os.read(master,65536)
                    except OSError as exc:
                        if exc.errno==errno.EIO:break
                        raise
                    if not chunk:break
                    output.extend(chunk)
                    self.assertLess(len(output),65536)
                    if b"Status only" in output and proc.poll() is None:return
            collect(time.monotonic()+5)
            self.assertIn(b"PTY fixture",output)
            self.assertIn(b"\x1b[?1049h\x1b[?25l",output)
            proc.send_signal(signal.SIGINT)
            self.assertEqual(proc.wait(timeout=5),130)
            collect(time.monotonic()+2)
            self.assertIn(b"\x1b[?25h\x1b[?1049l",output)
            self.assertNotIn(b"\x1b[1;32m",output)
        finally:
            if proc is not None and proc.poll() is None:
                proc.kill();proc.wait(timeout=5)
            os.close(master)
            if slave is not None:os.close(slave)

    def test_restart_exact_enrollment_and_login_state(self):
        a=cli.parse(["restart","--profile","board-123456789abc","--yes"])[1]
        row={"profile_id":a.profile,"active":True,"configured":True,"service_available":True,"enabled":False,"device":"TMK","owner_identity":"rynk:secret","socket":"/run/user/1000/tmk-rmk/board.sock"}
        with patch.object(cli,"small_json",side_effect=[row,row]) as helper,contextlib.redirect_stdout(io.StringIO()) as stdout,contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(cli.restart_selected(a),0);self.assertNotIn("secret",stdout.getvalue())
            self.assertEqual(helper.call_args.args[0],[cli.OWNER,"restart","--profile",a.profile,"--expected-device","TMK","--expected-serial","rynk:secret","--expected-socket",row["socket"]])
        with patch.object(cli,"small_json",return_value={**row,"active":False}) as helper:
            with self.assertRaises(ValueError):cli.restart_selected(a)
            helper.assert_called_once()
        with patch.object(cli,"small_json",side_effect=[row,{**row,"enabled":True}]),contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(ValueError):cli.restart_selected(a)


if __name__=="__main__":unittest.main()
