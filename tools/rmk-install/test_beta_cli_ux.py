"""0.4 CLI terminal UX only; no owner, update, or physical device operations."""
import contextlib
import errno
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

    def test_new_ux_preserves_beta_specific_read_only_commands(self):
        parser,_=cli.parse(["help","firmware","verify-artifact"])
        tree=cli.completion_tree(parser)
        for path,token in (("","setup"),("","macro"),("","behaviors"),("behaviors","inspect"),("behaviors inspect","--usb-device"),("firmware","verify-artifact"),("config","inspect-binding"),("config","inspect-layer"),("find","--to-layer")):
            self.assertIn(token,tree[path])
        # Do not create stable-track mutation affordances for the optional beta.
        self.assertNotIn("rollback",tree[""])
        self.assertNotIn("restart",tree[""])
        self.assertNotIn("doctor",tree[""])
        self.assertIn("--check",tree["update"])
        self.assertNotIn("--yes",tree["update"])
        self.assertNotIn("--version",tree["update"])

if __name__=="__main__":unittest.main()
