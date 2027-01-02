"""Stable CLI terminal UX only; no owner, update, or physical device operations."""
import contextlib
import errno
import pty
import select
import signal
import time
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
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
            self.assertIn("\x1b[",cli.styled("OK","success",Terminal()))
            self.assertEqual(cli.styled("OK","success",io.StringIO()),"OK")
            with patch.dict(os.environ,{"NO_COLOR":""}):
                self.assertEqual(cli.styled("OK","success",Terminal()),"OK")
            with patch.dict(os.environ,{"TERM":"dumb"}):
                self.assertEqual(cli.styled("OK","success",Terminal()),"OK")
    def test_semantic_roles_use_terminal_palette_and_never_force_contrast(self):
        self.assertEqual(set(cli.TERMINAL_ROLES),{"canvas","surface","raised","ink","muted","accent","accent_ink","accent_fill","border","error","warning","success","heading"})
        terminal=Terminal()
        with patch.dict(os.environ,{"TERM":"xterm-256color"},clear=True):
            for role,code in (("success","1;32"),("warning","1;33"),("error","1;31"),("accent","1;36"),("heading","1")):
                self.assertEqual(cli.styled(role,role,terminal),f"\x1b[{code}m{role}\x1b[0m")
            for role in ("canvas","surface","raised","ink","muted","accent_ink","accent_fill","border","38;2;0;0;0","bad"):
                self.assertEqual(cli.styled("plain",role,terminal),"plain")
            self.assertEqual(cli.styled("success","success",terminal,machine=True),"success")
            with patch.dict(os.environ,{"NO_COLOR":"","CLICOLOR_FORCE":"1"}):
                self.assertEqual(cli.styled("success","success",terminal),"success")
            with patch.dict(os.environ,{"CLICOLOR":"0"}):
                self.assertEqual(cli.styled("success","success",terminal),"success")

    def test_tui_semantics_keep_labels_and_terminal_preferences_untouched(self):
        f={k:None for k in cli.FIELDS}
        f.update(device="Fixture",profile_id="default",connected=True,transport="usb")
        with patch.dict(os.environ,{"TERM":"xterm-256color"},clear=True),patch("sys.stdout",Terminal()),patch.object(Path,"read_text",side_effect=AssertionError("terminal renderer must not read a theme file")):
            colored=cli.render(f)
            self.assertIn("\x1b[1;32m● LIVE\x1b[0m",colored)
            self.assertNotIn("\x1b[38;",colored)
            self.assertNotIn("\x1b[48;",colored)
            f["connected"]=False
            self.assertIn("\x1b[1;33m○ OFFLINE\x1b[0m",cli.render(f))
            with patch.dict(os.environ,{"NO_COLOR":""}):
                plain=cli.render(f)
            self.assertNotIn("\x1b",plain);self.assertIn("○ OFFLINE",plain)
            self.assertIn("Status only",plain)

    def test_machine_output_and_diagnostics_never_use_color_even_on_tty(self):
        with patch.dict(os.environ,{"TERM":"xterm-256color"},clear=True):
            for argv in (["devices","--json"],["devices"]):
                with patch("sys.stdout",Terminal()) as out,patch("sys.stderr",Terminal()) as err,patch.object(cli,"devices",side_effect=ValueError("fixture unavailable")):
                    self.assertEqual(cli.main(argv),1);self.assertEqual(out.getvalue(),"")
                    self.assertEqual("\x1b" in err.getvalue(),argv==["devices"])
                    self.assertIn("fixture unavailable",err.getvalue())
            with patch("sys.stdout",Terminal()) as out,patch.object(cli,"devices",return_value=[]):
                self.assertEqual(cli.main(["devices","--json"]),0)
                self.assertEqual(json.loads(out.getvalue()),{"schema":1,"profiles":[]})
                self.assertNotIn("\x1b",out.getvalue())
            with patch("sys.stderr",Terminal()) as err:
                with self.assertRaises(SystemExit) as result:cli.main(["devices","--json","--unknown"])
                self.assertEqual(result.exception.code,2);self.assertNotIn("\x1b",err.getvalue())

    def test_help_and_completions(self):
        for args in (["--help"],["help","firmware","verify"],["update","--help"]):
            with self.subTest(args=args):
                p=subprocess.run([sys.executable,str(path),*args],capture_output=True,text=True)
                self.assertEqual(p.returncode,0);self.assertNotIn("\x1b[",p.stdout);self.assertIn("usage:",p.stdout)
        p=subprocess.run([sys.executable,str(path),"updat"],capture_output=True,text=True)
        self.assertEqual(p.returncode,2);self.assertIn("Did you mean 'tmk update'",p.stderr)
        for shell in ("fish","bash","zsh"):
            p=subprocess.run([sys.executable,str(path),"completions",shell],capture_output=True,text=True)
            self.assertEqual(p.returncode,0);self.assertIn("update",p.stdout);self.assertIn("verify-artifact",p.stdout);self.assertNotIn("\x1b[",p.stdout)
    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux PTY fixture")
    def _check_tui_terminal_cleanup(self,signum):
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
            proc.send_signal(signum)
            self.assertEqual(proc.wait(timeout=5),128+signum)
            collect(time.monotonic()+2)
            self.assertIn(b"\x1b[?25h\x1b[?1049l",output)
            self.assertNotIn(b"\x1b[1;32m",output)
        finally:
            if proc is not None and proc.poll() is None:
                proc.kill();proc.wait(timeout=5)
            os.close(master)
            if slave is not None:os.close(slave)

    def test_tui_actual_terminal_cleanup_on_sigint(self):
        self._check_tui_terminal_cleanup(signal.SIGINT)

    def test_tui_actual_terminal_cleanup_on_sigterm(self):
        self._check_tui_terminal_cleanup(signal.SIGTERM)

    def test_stable_doctor_and_update_semantic_status(self):
        result={"ok":False,"checks":[{"name":"fixture-ok","detail":"present","ok":True},
                                      {"name":"fixture-check","detail":"review","ok":False}]}
        with patch.dict(os.environ,{"TERM":"xterm-256color"},clear=True):
            with patch.object(cli,"doctor",return_value=result),patch("sys.stdout",Terminal()) as out:
                self.assertEqual(cli.main(["doctor"]),1)
                self.assertIn("\x1b[1;32mOK\x1b[0m",out.getvalue())
                self.assertIn("\x1b[1;33mCHECK\x1b[0m",out.getvalue())
            with patch.object(cli,"doctor",return_value=result),patch("sys.stdout",Terminal()) as out:
                self.assertEqual(cli.main(["doctor","--json"]),1)
                self.assertEqual(json.loads(out.getvalue()),result)
                self.assertNotIn("\x1b",out.getvalue())
            state={"installed":"v0.3.3","latest_stable":"v0.3.4","update_available":True}
            with patch.object(cli,"update_check",return_value=state),patch("sys.stdout",Terminal()) as out:
                self.assertEqual(cli.main(["update","--check"]),0)
                self.assertIn("\x1b[1;33mUpdate available",out.getvalue())
            with patch.object(cli,"update_check",return_value=state),patch("sys.stdout",Terminal()) as out:
                self.assertEqual(cli.main(["update","--check","--json"]),0)
                self.assertEqual(json.loads(out.getvalue()),state)
                self.assertNotIn("\x1b",out.getvalue())

if __name__=="__main__":unittest.main()
