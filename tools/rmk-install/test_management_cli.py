"""CLI UX, update-check/cache and explicit operation boundaries (no network/hardware)."""
import contextlib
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
            with patch.object(cli,"HERE",root),patch.object(cli,"checked_local_installer"),patch.dict(os.environ,{"XDG_CACHE_HOME":d,"TMK_NO_UPDATE_CHECK":"0"}),patch.object(cli,"update_check",side_effect=OSError("offline")) as check:
                self.assertEqual(cli.cached_update_check()["check_status"],"unavailable")
                self.assertEqual(cli.cached_update_check()["check_status"],"unavailable")
                check.assert_called_once()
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
