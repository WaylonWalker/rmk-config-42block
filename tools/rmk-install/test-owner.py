#!/usr/bin/env python3
"""Isolated owner-helper tests. Disposable temporary sockets and fake systemctl only; no user devices or services."""
import contextlib
import copy
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
import socket
from pathlib import Path
import subprocess
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("owner", str(ROOT / "tmk-rmk-owner"))
spec = importlib.util.spec_from_loader(loader.name, loader)
owner = importlib.util.module_from_spec(spec)
loader.exec_module(owner)

SERIAL = "rynk:fixture123"
BLE = '{"id":"fixture-ble"}'
DEVICE = "shortblock"


class Fixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        owner.HERE = self.root
        owner.BACKEND = self.root / "rmk-status"
        owner.CONFIG_HOME = self.root / "config"
        owner.CONFIG_DIR = owner.CONFIG_HOME / "ticklemykeys" / "rmk"
        owner.RUNTIME = str(self.root / "runtime")
        owner.select_profile("default")
        owner.UNIT_PATH.parent.mkdir(parents=True)
        unit = "fixture managed unit\n"
        (owner.HERE / owner.UNIT).write_text(unit)
        (owner.HERE / owner.PROFILE_UNIT).write_text("fixture managed profile template\n")
        owner.UNIT_PATH.write_text(unit)
        self.devices = [{"transport": "usb", "name": DEVICE, "usb_serial": SERIAL},
                        {"transport": "ble", "name": DEVICE + "_1", "ble_id": BLE, "paired": True}]
        self.calls = []
        self.active_units = set()
        self.enabled_units = set()
        self.fragment = None
        self.dropins = ""
        self.main_pid = 4321
        self.addCleanup(patch.stopall)
        patch.object(owner, "command", side_effect=self.command).start()
        patch.object(owner.shutil, "which", return_value="/fake/systemctl").start()
        patch.object(owner, "socket_identity", return_value=True).start()
        # Keep the real kernel entries for fixture sockets, including relative
        # paths, while hiding sockets already present on the host. A live
        # desktop's status.sock must still block ambiguous names in production.
        kernel_table = "/proc/net/unix"
        with open(kernel_table, encoding="utf-8") as stream:
            existing = {self.socket_table_identity(line) for line in stream.readlines()[1:]}

        def fixture_open(path, *args, **kwargs):
            if path != kernel_table:
                return open(path, *args, **kwargs)
            with open(path, *args, **kwargs) as stream:
                header, *rows = stream.readlines()
            return io.StringIO(header + "".join(
                line for line in rows if self.socket_table_identity(line) not in existing
            ))

        patch.object(owner, "open", side_effect=fixture_open, create=True).start()

    @staticmethod
    def socket_table_identity(line):
        return tuple(line.split(maxsplit=7)[6:])

    @property
    def active(self):
        return owner.UNIT in self.active_units

    @active.setter
    def active(self, value):
        (self.active_units.add if value else self.active_units.discard)(owner.UNIT)

    @property
    def enabled(self):
        return owner.UNIT in self.enabled_units

    @enabled.setter
    def enabled(self, value):
        (self.enabled_units.add if value else self.enabled_units.discard)(owner.UNIT)

    def command(self, args, timeout=10):
        args = [str(a) for a in args]
        self.calls.append(args)
        if args[0] == str(owner.BACKEND):
            if args[1:] == ["--list"]:
                return subprocess.CompletedProcess(args, 0, json.dumps({"devices": self.devices, "errors": []}), "")
            if args[-1] == "--stop":
                return subprocess.CompletedProcess(args, 0, '{"stopped":true}', "")
            raise AssertionError("Unexpected backend command " + repr(args))
        self.assertEqual(args[:2], ["systemctl", "--user"])
        cmd = args[2]
        if cmd == "show":
            return subprocess.CompletedProcess(args, 0, f"FragmentPath={self.fragment or owner.UNIT_PATH}\nDropInPaths={self.dropins}\nMainPID={self.main_pid}\nLoadState=loaded\nActiveState={'active' if self.active else 'inactive'}\nUnitFileState={'enabled' if self.enabled else 'disabled'}\n", "")
        if cmd == "is-active":
            return subprocess.CompletedProcess(args, 0 if self.active else 3, "", "")
        if cmd == "is-enabled":
            return subprocess.CompletedProcess(args, 0 if self.enabled else 1, "", "")
        if cmd == "enable":
            self.assertEqual(args[3:], ["--now", owner.UNIT])
            self.active = self.enabled = True
        elif cmd == "restart":
            self.assertEqual(args[3:], [owner.UNIT])
            self.assertTrue(self.active)
            # systemctl restart preserves the prior enablement.
        elif cmd == "stop":
            self.assertEqual(args[3:], [owner.UNIT])
            self.active = False
        elif cmd == "disable":
            self.assertEqual(args[3:], ["--now", owner.UNIT])
            self.active = self.enabled = False
        else:
            self.assertIn(cmd, ["show-environment", "daemon-reload"])
        return subprocess.CompletedProcess(args, 0, "", "")

    def cli(self, *args):
        stdout = io.StringIO()
        with patch.object(sys, "argv", ["tmk-rmk-owner", *args]), contextlib.redirect_stdout(stdout):
            rc = owner.main()
        self.assertEqual(rc, 0)
        return json.loads(stdout.getvalue())

    def make_socket(self, listening=False, bound=False):
        runtime = Path(owner.RUNTIME)
        runtime.mkdir(mode=0o700, exist_ok=True)
        parent = runtime / "tmk-rmk"
        parent.mkdir(mode=0o700, exist_ok=True)
        stream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        stream.bind(owner.SOCKET)
        os.chmod(owner.SOCKET, 0o600)
        if listening:
            stream.listen(1)
        if listening or bound:
            self.addCleanup(stream.close)
            return stream
        stream.close()
        return None

    def make_serial_socket(self,serial=SERIAL,bound=False,relative=False):
        runtime=Path(owner.RUNTIME);runtime.mkdir(mode=0o700,exist_ok=True)
        parent=runtime/"tmk-rmk";parent.mkdir(mode=0o700,exist_ok=True)
        path=parent/owner.serial_lease_name(DEVICE,serial)
        stream=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
        if relative:
            cwd=os.getcwd()
            try:
                os.chdir(parent);stream.bind(path.name)
            finally:os.chdir(cwd)
        else:stream.bind(str(path))
        os.chmod(path,0o600)
        if bound:self.addCleanup(stream.close)
        else:stream.close()
        return path

    def test_selected_usb_serial_stale_archive_only_after_exact_review(self):
        path=self.make_serial_socket(); original=path.lstat()
        sibling=self.make_serial_socket("rynk:other")
        r=self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)
        self.assertEqual(r["state"],"stale")
        self.assertTrue(path.exists());self.assertTrue(sibling.exists())
        bad=self.cli("archive-serial-lease","--device",DEVICE,"--serial",SERIAL,"--expected-inode","1:2:3")
        self.assertEqual(bad["state"],"blocked");self.assertTrue(path.exists())
        good=self.cli("archive-serial-lease","--device",DEVICE,"--serial",SERIAL,"--expected-inode",r["token"])
        self.assertEqual(good["state"],"archived",good)
        self.assertFalse(path.exists());self.assertTrue(sibling.exists())
        self.assertEqual(Path(good["archive"]).lstat().st_ino,original.st_ino)
        self.assertTrue(all(str(owner.BACKEND)==cmd[0] and cmd[1:]==["--list"] for cmd in self.calls))

    def test_selected_serial_lease_live_relative_and_changed_identity_blocked(self):
        path=self.make_serial_socket(bound=True,relative=True)
        self.assertEqual(self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)["state"],"live")
        self.assertEqual(self.cli("archive-serial-lease","--device",DEVICE,"--serial",SERIAL,"--expected-inode",owner.inode_token(path.lstat()))["state"],"blocked")
        self.devices.append(dict(self.devices[0]))
        self.assertEqual(self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)["state"],"blocked")
        self.assertTrue(path.exists())

    def test_selected_serial_lease_enrolled_and_malformed_path_blocked(self):
        path=self.make_serial_socket()
        with patch.object(owner,"all_configs",return_value={"default":{"owner_identity":SERIAL}}):
            self.assertEqual(self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)["state"],"blocked")
        os.chmod(path,0o644)
        self.assertEqual(self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)["state"],"blocked")
        self.assertTrue(path.exists())

    def test_selected_serial_lease_race_after_move_restores_without_overwrite(self):
        path=self.make_serial_socket();original=path.lstat()
        review=self.cli("inspect-serial-lease","--device",DEVICE,"--serial",SERIAL)
        real_kernel_has=owner.kernel_has_socket
        def race(p):
            if not path.exists():return True
            return real_kernel_has(p)
        with patch.object(owner,"kernel_has_socket",side_effect=race):
            result=self.cli("archive-serial-lease","--device",DEVICE,"--serial",SERIAL,"--expected-inode",review["token"])
        self.assertEqual(result["state"],"blocked")
        self.assertEqual(path.lstat().st_ino,original.st_ino)

    def test_first_setup_stale_socket_inspect_then_explicit_archive(self):
        self.main_pid = 0
        self.make_socket()
        path = Path(owner.SOCKET)
        original = path.lstat()
        inspected = self.cli("inspect-stale")
        self.assertEqual(inspected["socket_recovery"]["state"], "stale", inspected)
        token = inspected["socket_recovery"]["token"]
        self.assertTrue(path.exists())
        self.assertFalse(owner.CONFIG.exists())
        self.assertEqual(path.lstat().st_ino, original.st_ino)
        recovered = self.cli("recover-stale", "--expected-inode", token)
        self.assertEqual(recovered["socket_recovery"]["state"], "archived", recovered)
        archived = Path(recovered["socket_recovery"]["archive"])
        self.assertFalse(path.exists())
        self.assertEqual(archived.lstat().st_ino, original.st_ino)
        self.assertFalse(owner.CONFIG.exists())
        self.assertFalse(any(any(x in call for x in ("start","stop","enable","disable","restart")) for call in self.calls))

    def test_recovery_rolls_back_if_kernel_binding_appears_during_rename(self):
        self.main_pid = 0
        self.make_socket()
        path = Path(owner.SOCKET)
        old = path.lstat().st_ino
        token = self.cli("inspect-stale")["socket_recovery"]["token"]
        original = owner.rename_noreplace
        moved = False
        def rename(fd, src, dst):
            nonlocal moved
            original(fd, src, dst)
            moved = src == "status.sock"
        with patch.object(owner, "rename_noreplace", side_effect=rename), patch.object(owner, "kernel_has_socket", side_effect=lambda _: moved):
            result = self.cli("recover-stale", "--expected-inode", token)
        self.assertEqual(result["socket_recovery"]["state"], "unsafe")
        self.assertEqual(path.lstat().st_ino, old)
        self.assertFalse(list(path.parent.glob("status.sock.stale-*")))

    def test_recovery_refuses_relative_bound_nonlistening_socket(self):
        self.main_pid = 0
        runtime = Path(owner.RUNTIME)
        runtime.mkdir(mode=0o700)
        parent = runtime / "tmk-rmk"
        parent.mkdir(mode=0o700)
        cwd = os.open(".", os.O_RDONLY | os.O_DIRECTORY)
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
            try:
                os.chdir(parent)
                stream.bind("status.sock")
                os.chmod("status.sock", 0o600)
            finally:
                os.fchdir(cwd)
                os.close(cwd)
            path = Path(owner.SOCKET)
            token = owner.inode_token(path.lstat())
            self.assertEqual(self.cli("inspect-stale")["socket_recovery"]["state"], "live")
            self.assertEqual(self.cli("recover-stale", "--expected-inode", token)["socket_recovery"]["state"], "unsafe")
            self.assertTrue(path.is_socket())

    def test_recovery_refuses_live_bound_and_foreign_paths(self):
        self.main_pid = 0
        stream = self.make_socket(bound=True)
        path = Path(owner.SOCKET)
        self.assertEqual(self.cli("inspect-stale")["socket_recovery"]["state"], "live")
        self.assertEqual(self.cli("recover-stale", "--expected-inode", owner.inode_token(path.lstat()))["socket_recovery"]["state"], "unsafe")
        self.assertTrue(path.exists())
        stream.close()
        path.unlink()
        target = path.parent / "foreign"
        target.write_text("foreign")
        path.symlink_to(target)
        self.assertEqual(self.cli("inspect-stale")["socket_recovery"]["state"], "unsafe")
        self.assertEqual(target.read_text(), "foreign")
        path.unlink()
        path.write_text("regular")
        self.assertEqual(self.cli("inspect-stale")["socket_recovery"]["state"], "unsafe")
        self.assertEqual(path.read_text(), "regular")

    def test_recovery_rechecks_inode_service_and_registry_before_archive(self):
        self.main_pid = 0
        self.make_socket()
        path = Path(owner.SOCKET)
        token = self.cli("inspect-stale")["socket_recovery"]["token"]
        path.unlink()
        self.make_socket()
        self.assertEqual(self.cli("recover-stale", "--expected-inode", token)["socket_recovery"]["state"], "unsafe")
        self.assertTrue(path.exists())
        token = self.cli("inspect-stale")["socket_recovery"]["token"]
        self.active = True
        self.assertEqual(self.cli("recover-stale", "--expected-inode", token)["socket_recovery"]["state"], "unsafe")
        self.active = False
        self.enabled = True
        self.assertEqual(self.cli("recover-stale", "--expected-inode", token)["socket_recovery"]["state"], "unsafe")
        self.enabled = False
        self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        self.assertTrue(owner.CONFIG.exists())
        self.assertEqual(self.cli("recover-stale", "--expected-inode", token)["socket_recovery"]["state"], "unsafe")
        self.assertTrue(path.exists())

    def test_explicit_enrollment_and_readonly_service(self):
        before = self.cli("status")
        self.assertFalse(before["configured"])
        self.assertTrue(before["service_available"])
        self.assertFalse(before["active"])
        self.assertFalse(any("enable" in c for c in self.calls))
        after = self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE, "--start")
        self.assertIsNone(after["error"])
        self.assertTrue(after["active"] and after["enabled"])
        self.assertEqual(after["owner_identity"], SERIAL)
        self.assertEqual(after["socket"], owner.SOCKET)
        self.assertEqual(owner.CONFIG.stat().st_mode & 0o777, 0o600)
        self.assertEqual(owner.CONFIG_DIR.stat().st_mode & 0o777, 0o700)
        self.assertEqual(json.loads(owner.CONFIG.read_text())["ble_id"], BLE)
        with patch.object(owner.os, "execv") as execv:
            owner.run()
            argv = execv.call_args.args[1]
            self.assertIn("--follow-serial", argv)
            self.assertIn(SERIAL, argv)
            self.assertNotIn("--allow-key-edits", argv)
            self.assertNotIn("--exact-device", argv)
        failed = self.cli("enroll", "--device", DEVICE, "--follow-serial", "rynk:different", "--ble-id", BLE, "--start")
        self.assertIn("--replace", failed["error"])
        self.assertEqual(failed["owner_identity"], SERIAL)
        stopped=self.cli("stop")
        self.assertTrue(stopped["configured"] and stopped["enabled"])
        self.assertFalse(stopped["active"])
        resumed=self.cli("start")
        self.assertTrue(resumed["active"] and resumed["enabled"])
        self.assertEqual(resumed["owner_identity"],SERIAL)
        self.assertTrue(self.cli("disable")["configured"])
        self.assertFalse(self.active or self.enabled)

    def test_duplicate_or_unpaired_not_enrolled(self):
        self.devices.append(dict(self.devices[0]))
        result = self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE, "--start")
        self.assertFalse(result["configured"])
        self.assertIn("exactly one", result["error"])
        self.devices.pop()
        self.devices[1]["paired"] = False
        result = self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE, "--start")
        self.assertFalse(result["configured"])
        self.assertFalse(any("enable" in c for c in self.calls))

    def test_private_enrollment_and_existing_path_refusal(self):
        result = self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        self.assertTrue(result["configured"])
        self.assertFalse(result["enabled"])
        Path(owner.SOCKET).parent.mkdir(parents=True)
        Path(owner.SOCKET).write_text("unrelated")
        result = self.cli("start")
        self.assertIn("already exists", result["error"])
        self.assertEqual(Path(owner.SOCKET).read_text(), "unrelated")
        owner.CONFIG.chmod(0o644)
        result = self.cli("status")
        self.assertFalse(result["configured"])
        self.assertIn("private", result["error"])

    def test_two_same_name_boards_independent_profiles_and_pinning(self):
        serial2 = "rynk:fixture456"
        ble2 = '{"id":"fixture-ble2"}'
        self.devices.extend([{"transport":"usb","name":DEVICE,"usb_serial":serial2},
            {"transport":"ble","name":DEVICE+"_1","ble_id":ble2,"paired":True}])
        first = self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE,"--start")
        self.assertEqual(first["profile_id"],"default")
        legacy = owner.CONFIG.read_bytes()
        second = self.cli("enroll","--new","--alias","Other shortblock","--device",DEVICE,"--follow-serial",serial2,"--ble-id",ble2,"--start")
        self.assertIsNone(second["error"])
        pid = second["profile_id"]
        self.assertRegex(pid,r"^board-[0-9a-f]{12}$")
        self.assertNotEqual(first["socket"],second["socket"])
        self.assertEqual(second["alias"],"Other shortblock")
        self.assertEqual(len(self.active_units),2)
        self.assertEqual(owner.CONFIG_DIR.joinpath("owner.json").read_bytes(),legacy)
        self.assertEqual(owner.CONFIG.stat().st_mode & 0o777,0o600)
        listed=self.cli("list")
        self.assertEqual(len(listed["profiles"]),2)
        self.assertEqual({r["owner_identity"]:r["enrolled_ble_id"] for r in listed["profiles"]},{SERIAL:BLE,serial2:ble2})
        self.assertEqual(owner.CONFIG_DIR.joinpath("owner.json").read_bytes(),legacy)
        self.assertEqual(listed["pinned_profile"],"default")
        self.assertEqual(self.cli("pin","--profile",pid)["pinned_profile"],pid)
        duplicate=self.cli("enroll","--new","--device",DEVICE,"--follow-serial",serial2,"--ble-id",BLE)
        self.assertIn("already belongs",duplicate["error"])
        self.assertEqual(len(self.cli("list")["profiles"]),2)
        # Alternate JSON spelling of the same BLE OS identity cannot bypass uniqueness.
        duplicate=self.cli("enroll","--new","--device",DEVICE,"--follow-serial","rynk:other","--ble-id",'{ "id" : "fixture-ble2" }')
        self.assertIn("already belongs",duplicate["error"])
        self.assertEqual(len(self.active_units),2)
        stopped=self.cli("stop","--profile",pid)
        self.assertFalse(stopped["active"])
        self.assertIn(owner.DEFAULT_UNIT,self.active_units)
        self.assertEqual(len(self.active_units),1)
        resumed=self.cli("start","--profile",pid)
        self.assertTrue(resumed["active"])
        self.assertEqual(len(self.active_units),2)
        with patch.object(owner.os,"execv") as execv:
            owner.run()
            argv=execv.call_args.args[1]
            self.assertIn(second["socket"],argv)
            self.assertIn(serial2,argv)
            self.assertNotIn("--allow-key-edits",argv)

    def test_manually_duplicated_registry_cannot_start_or_run(self):
        self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE)
        pid="board-0123456789ab"
        owner.select_profile(pid)
        owner.write_config({"device":DEVICE,"owner_identity":SERIAL,"ble_id":'{"id":"other"}',"alias":"Duplicate"})
        result=self.cli("start","--profile",pid)
        self.assertIn("already belongs",result["error"])
        self.assertFalse(any("enable" in c for c in self.calls))
        with patch.object(owner.os,"execv") as execv:
            with self.assertRaisesRegex(ValueError,"already belongs"):
                owner.run()
            execv.assert_not_called()
        result=self.cli("stop","--profile","board-ffffffffffff")
        self.assertIn("Unknown board profile",result["error"])

    def test_profile_template_is_never_overwritten(self):
        path=owner.UNIT_PATH.parent / owner.PROFILE_UNIT
        path.write_text("unrelated template")
        result=self.cli("enroll","--new","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE,"--start")
        self.assertIn("unmanaged",result["error"])
        self.assertEqual(path.read_text(),"unrelated template")
        self.assertEqual(len(self.cli("list")["profiles"]),0)
        self.assertFalse(self.active_units)

    def test_pinned_waybar_same_stream_identity_gate(self):
        self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE)
        class FakeStream:
            def __init__(self):
                self.sent=[]
            def sendall(self,value): self.sent.append(value)
            def settimeout(self,_): pass
            def recv(self,_):
                first={"status":{"device":DEVICE,"owner_identity":SERIAL},
                       "waybar":{"text":"valid","class":"connected"}}
                wrong={"status":{"device":DEVICE,"owner_identity":"rynk:wrong"},
                       "waybar":{"text":"wrong","class":"connected"}}
                return (json.dumps(first)+"\n"+json.dumps(wrong)+"\n").encode()
            def __enter__(self): return self
            def __exit__(self,*_): pass
        stream=FakeStream();output=io.StringIO()
        with patch.object(owner,"managed_socket",return_value=stream),contextlib.redirect_stdout(output):
            with self.assertRaisesRegex(ValueError,"identity mismatch"):
                owner.pinned_waybar("default")
        self.assertEqual(stream.sent,[b"watch-waybar-profile\n"])
        self.assertEqual(json.loads(output.getvalue())["text"],"valid")
        self.assertNotIn("owner_identity",output.getvalue())

    def test_malformed_waybar_envelopes_fail_closed(self):
        self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE)
        for payload in [[], {"status":[]}, {"status":{"device":DEVICE,"owner_identity":SERIAL},"waybar":[]},
                        {"status":{"device":DEVICE,"owner_identity":SERIAL},"waybar":{"text":[]}}]:
            class FakeStream:
                def sendall(self,_):pass
                def settimeout(self,_):pass
                def recv(self,_):return (json.dumps(payload)+"\n").encode()
                def __enter__(self):return self
                def __exit__(self,*_):pass
            with patch.object(owner,"managed_socket",return_value=FakeStream()):
                with self.assertRaises(ValueError):
                    owner.pinned_waybar("default")

    def test_explicit_pin_change_switches_only_waybar_subscriber(self):
        serial2="rynk:fixture789";ble2='{"id":"another-peer"}'
        self.devices.extend([{"transport":"usb","name":DEVICE,"usb_serial":serial2},
            {"transport":"ble","name":DEVICE+"_1","ble_id":ble2,"paired":True}])
        self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE)
        other=self.cli("enroll","--new","--alias","Desk <2>","--device",DEVICE,"--follow-serial",serial2,"--ble-id",ble2)
        pid=other["profile_id"]
        class FakeStream:
            def __init__(self,serial,callback=None):
                self.serial=serial;self.callback=callback;self.closed=False;self.count=0;self.sent=[]
            def sendall(self,value):self.sent.append(value)
            def settimeout(self,_):pass
            def recv(self,_):
                self.count+=1
                if self.count>1:return b""
                if self.callback:self.callback()
                return (json.dumps({"status":{"device":DEVICE,"owner_identity":self.serial},
                    "waybar":{"text":"active","class":"connected"}})+"\n").encode()
            def __enter__(self):return self
            def __exit__(self,*_):self.closed=True
        first=FakeStream(SERIAL,lambda:owner.set_pin(pid));second=FakeStream(serial2)
        output=io.StringIO()
        with patch.object(owner,"managed_socket",side_effect=[first,second]),contextlib.redirect_stdout(output):
            with self.assertRaisesRegex(ValueError,"stream ended"):
                owner.pinned_waybar(None)
        self.assertTrue(first.closed and second.closed)
        self.assertEqual(first.sent, [b"watch-waybar-profile\n"])
        self.assertEqual(second.sent,[b"watch-waybar-profile\n"])
        rows=[json.loads(line) for line in output.getvalue().splitlines()]
        # Pin changed while the first recv was blocked; never forward that
        # stale frame to a Waybar click now targeting the second profile.
        self.assertEqual(len(rows),1)
        self.assertEqual(rows[0]["text"],"Desk &lt;2&gt; · active")
        self.assertFalse(any("stop" in c for c in self.calls))

    def test_explicit_upgrade_restart_checks_exact_tuple_preserves_login_and_other_owner(self):
        serial2="rynk:fixture-upgrade2";ble2='{"id":"upgrade-other"}'
        self.devices.extend([{"transport":"usb","name":DEVICE,"usb_serial":serial2},
            {"transport":"ble","name":DEVICE+"_1","ble_id":ble2,"paired":True}])
        first=self.cli("enroll","--device",DEVICE,"--follow-serial",SERIAL,"--ble-id",BLE,"--start")
        second=self.cli("enroll","--new","--alias","Other board","--device",DEVICE,"--follow-serial",serial2,"--ble-id",ble2,"--start")
        pid=second["profile_id"]
        owner.select_profile("default");self.enabled=False  # already running, not enabled at login
        original=owner.CONFIG.read_bytes();self.calls.clear()
        command=["restart","--profile","default","--expected-device",DEVICE,"--expected-serial",SERIAL,"--expected-socket",first["socket"]]
        bad=command.copy();bad[bad.index(SERIAL)]="rynk:changed"
        self.assertIn("Selected enrollment changed",self.cli(*bad)["error"])
        self.assertFalse(any("restart" in c for c in self.calls))
        with patch.object(owner,"socket_identity",return_value=False):
            self.assertIn("no restart sent",self.cli(*command)["error"])
        self.assertFalse(any("restart" in c for c in self.calls))
        result=self.cli(*command)
        self.assertIsNone(result["error"]);self.assertTrue(result["active"]);self.assertFalse(result["enabled"])
        self.assertEqual(owner.CONFIG.read_bytes(),original)
        self.assertIn(f"tmk-rmk-owner@{pid}.service",self.active_units)
        self.assertEqual([c for c in self.calls if "restart" in c],[["systemctl","--user","restart",owner.DEFAULT_UNIT]])
        self.assertFalse(any("enable" in c or "disable" in c or "stop" in c for c in self.calls))

    def test_same_name_wrong_unit_is_never_started_or_stopped(self):
        self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        self.fragment = "/other/owner.service"
        result=self.cli("start")
        self.assertIsNotNone(result["error"])
        self.assertFalse(result["service_available"])
        result=self.cli("stop")
        self.assertIsNotNone(result["error"])
        self.assertFalse(any("enable" in c or "stop" in c for c in self.calls))

    def test_dropin_refuses_service_changes(self):
        self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        self.dropins = "/some/override.conf"
        self.assertIsNotNone(self.cli("start")["error"])
        self.assertIsNotNone(self.cli("disable")["error"])
        self.assertFalse(any("enable" in c or "disable" in c for c in self.calls))

    def test_service_stop_verifies_pid_and_sends_only_on_same_socket(self):
        self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        class FakeSocket:
            def __init__(self,pid):
                self.pid=pid
                self.sent=[]
                self.closed=False
            def settimeout(self,_): pass
            def connect(self,_): pass
            def getsockopt(self,*_): return struct.pack("3i",self.pid,os.getuid(),os.getgid())
            def sendall(self,command): self.sent.append(command)
            def makefile(self,_): return io.BytesIO(b'{"stopped":true}\n')
            def close(self): self.closed=True
            def __enter__(self):return self
            def __exit__(self,*_):self.close()
        wrong=FakeSocket(9999)
        with patch.object(owner,"check_socket_path"),patch.object(owner.socket,"socket",return_value=wrong):
            with patch.object(sys, "argv", ["tmk-rmk-owner", "service-stop"]):
                self.assertEqual(owner.main(), 1)
        self.assertEqual(wrong.sent,[]);self.assertTrue(wrong.closed)
        correct=FakeSocket(self.main_pid)
        with patch.object(owner,"check_socket_path"),patch.object(owner.socket,"socket",return_value=correct):
            with patch.object(sys, "argv", ["tmk-rmk-owner", "service-stop"]):
                self.assertEqual(owner.main(), 0)
        self.assertEqual(correct.sent,[b"stop\n"]);self.assertTrue(correct.closed)


class FirmwareVerifyFixture(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.fixture=json.loads((ROOT/"fixtures/compiled-layout-v1.json").read_text())
        cls.catalog=json.loads((ROOT.parent/"firmware-catalog/catalog-source.json").read_text())

    def sample(self, model):
        product,rows,cols,layers,positions,uf2_sha,digest=owner.FIRMWARE_LAYOUTS[model]
        cfg={"device":product,"owner_identity":SERIAL,"ble_id":BLE}
        slots=rows*cols*layers
        raw={"connected":True,"device":product,"owner_identity":SERIAL,
             "session_generation":17,"transport":"usb","error":None,
             "device_info":{"product_name":product,"serial_number":SERIAL},
             "capabilities":{"num_rows":rows,"num_cols":cols,"num_layers":layers,"num_encoders":0},
             "keymap":{"rows":rows,"cols":cols,"layers":layers,
                       "actions":["synthetic-private-action"]*slots,"labels":["synthetic-private-label"]*slots},
             "layout":copy.deepcopy(self.fixture["entries"][model]["layout"])}
        return raw,cfg

    def test_all_six_actual_linked_layouts_and_catalog_pins(self):
        self.assertEqual(self.fixture["source_revision"],self.catalog["source_sha"])
        self.assertEqual(self.fixture["source_revision"],owner.FIRMWARE_LAYOUT_SOURCE)
        self.assertEqual(self.fixture["workflow_run_id"],owner.FIRMWARE_LAYOUT_RUN)
        self.assertEqual(self.fixture["workflow_run_id"],self.catalog["workflow_run_id"])
        catalog={entry["id"]:entry for entry in self.catalog["entries"]}
        self.assertEqual(set(self.fixture["entries"]),set(owner.FIRMWARE_LAYOUTS))
        self.assertEqual(set(catalog),set(owner.FIRMWARE_LAYOUTS))
        for model,entry in self.fixture["entries"].items():
            product,rows,cols,layers,positions,uf2_sha,digest=owner.FIRMWARE_LAYOUTS[model]
            e=catalog[model]
            self.assertEqual((product,rows,cols,layers,positions,uf2_sha),
                             (e["product"],e["layout"]["rows"],e["layout"]["columns"],e["layout"]["layers"],
                              e["layout"]["intended_positions"],e["uf2"]["sha256"]))
            self.assertEqual(entry["asset_sha256"],uf2_sha)
            self.assertEqual(entry["layout_postcard_sha256"],digest)
            self.assertEqual(hashlib.sha256(owner.canonical_firmware_layout(entry["layout"],model)).hexdigest(),digest)
            raw,cfg=self.sample(model)
            receipt=owner.firmware_model_snapshot(raw,cfg,model,"default",17)
            self.assertTrue(receipt["identity_verified"])
            self.assertTrue(receipt["compiled_layout_matches"])
            self.assertEqual(receipt["layout_postcard_sha256"],digest)
            self.assertEqual(receipt["session_generation"],17)
            for flag in ("exact_binary_verified","stored_keymap_verified","bootloader_runtime_identity_verified",
                         "write_attempted","flash_authorized"):
                self.assertFalse(receipt[flag])
            self.assertEqual(receipt["physical_compatibility"],"unverified")
            text=json.dumps(receipt)
            for forbidden in (SERIAL,"synthetic-private-action","synthetic-private-label","owner_identity",'"layout"'):
                self.assertNotIn(forbidden,text)
            for wrong in owner.FIRMWARE_LAYOUTS:
                if wrong!=model:
                    with self.assertRaises(ValueError):
                        owner.firmware_model_snapshot(raw,cfg,wrong,"default",17)

    def test_raw_geometry_and_exact_session_refuse(self):
        raw,cfg=self.sample("shortblock")
        for change in (
            {"owner_identity":"rynk:other"},
            {"device":"portajohn"},
            {"transport":"ble"},
            {"connected":False},
            {"error":"private-error"},
            {"session_generation":18},
            {"session_generation":True},
            {"device_info":{"product_name":cfg["device"],"serial_number":"rynk:other"}},
            {"capabilities":{**raw["capabilities"],"num_layers":1}},
            {"capabilities":{**raw["capabilities"],"num_encoders":1}},
            {"keymap":{**raw["keymap"],"actions":[]}},
        ):
            with self.assertRaises(ValueError):
                owner.firmware_model_snapshot({**raw,**change},cfg,"shortblock","default",17)
        incomplete=copy.deepcopy(raw);incomplete.pop("error")
        with self.assertRaises(ValueError):
            owner.firmware_model_snapshot(incomplete,cfg,"shortblock","default",17)
        for mutate in (
            lambda l:l["variants"][0]["keys"].reverse(),
            lambda l:l["variants"][0]["keys"][0].pop("pivot"),
            lambda l:l["variants"][0]["keys"][0].__setitem__("unexpected",0),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x",123.0),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("w",0.0),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x","1.0"),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x",True),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x",float("nan")),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x",float("inf")),
            lambda l:l["variants"][0]["keys"][0]["rect"].__setitem__("x",1e100),
            lambda l:l["variants"][0]["keys"].__setitem__(1,copy.deepcopy(l["variants"][0]["keys"][0])),
            lambda l:l["variants"][0]["keys"][0].__setitem__("pivot",{"deg":1.0,"px":0.0,"py":0.0}),
            lambda l:l["variants"][0]["keys"][0].__setitem__("rect2",{"x":0.0,"y":0.0,"w":1.0,"h":1.0}),
            lambda l:l["variants"][0]["keys"].append(copy.deepcopy(l["variants"][0]["keys"][0])),
            lambda l:l["variants"][0].__setitem__("encoders",[1]),
            lambda l:l["variants"].append(copy.deepcopy(l["variants"][0])),
        ):
            changed=copy.deepcopy(raw);mutate(changed["layout"])
            with self.assertRaises(ValueError):
                owner.firmware_model_snapshot(changed,cfg,"shortblock","default",17)
        for generation in (None,True,-1,18,2**64):
            with self.assertRaises(ValueError):
                owner.firmware_model_snapshot(raw,cfg,"shortblock","default",generation)
        for serial in ("rynk:RMK","rynk:","not-rynk","rynk:bad\n"):
            bad=copy.deepcopy(raw);bad["owner_identity"]=serial;bad["device_info"]["serial_number"]=serial
            with self.assertRaises(ValueError):
                owner.firmware_model_snapshot(bad,{**cfg,"owner_identity":serial},"shortblock","default",17)

    def test_one_exact_owner_layout_request_no_selection_or_retry(self):
        raw,cfg=self.sample("tmk-sam")
        calls=[]
        def peer(command,timeout):
            calls.append((command,timeout))
            return raw
        with patch.object(owner,"find_selected",return_value=cfg) as find, patch.object(owner,"all_configs",return_value={"default":cfg}), patch.object(owner,"peer_json",side_effect=peer):
            result=owner.enrolled_firmware_verify("default","tmk-sam",17)
            self.assertTrue(result["compiled_layout_matches"])
            find.assert_called_once_with("default")
            self.assertEqual(calls,[("layout",50)])
        calls.clear()
        with patch.object(owner,"find_selected",return_value=cfg),patch.object(owner,"all_configs",return_value={"default":cfg}),patch.object(owner,"peer_json",side_effect=peer):
            with self.assertRaises(ValueError):
                owner.enrolled_firmware_verify("default","wyatt-macro15",17)
            self.assertEqual(calls,[])
        with patch.object(owner,"find_selected",return_value=cfg),patch.object(owner,"all_configs",side_effect=[{"default":cfg},{"default":{**cfg,"owner_identity":"rynk:changed"}}]),patch.object(owner,"peer_json",side_effect=peer):
            with self.assertRaises(ValueError):
                owner.enrolled_firmware_verify("default","tmk-sam",17)
            self.assertEqual(calls,[("layout",50)])
        refusal=owner.firmware_verify_refusal("default","tmk-sam")
        self.assertFalse(refusal["identity_verified"])
        self.assertFalse(refusal["compiled_layout_matches"])
        self.assertFalse(refusal["flash_authorized"])


if __name__ == "__main__":
    unittest.main()
