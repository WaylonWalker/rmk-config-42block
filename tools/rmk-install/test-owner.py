#!/usr/bin/env python3
"""Isolated owner-helper tests. No real systemctl, socket, device or write."""
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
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
        owner.CONFIG = owner.CONFIG_DIR / "owner.json"
        owner.UNIT_PATH = owner.CONFIG_HOME / "systemd" / "user" / owner.UNIT
        owner.SOCKET = str(self.root / "runtime" / "tmk-rmk" / "status.sock")
        owner.UNIT_PATH.parent.mkdir(parents=True)
        unit = "fixture managed unit\n"
        (owner.HERE / owner.UNIT).write_text(unit)
        owner.UNIT_PATH.write_text(unit)
        self.devices = [{"transport": "usb", "name": DEVICE, "usb_serial": SERIAL},
                        {"transport": "ble", "name": DEVICE + "_1", "ble_id": BLE, "paired": True}]
        self.calls = []
        self.active = False
        self.enabled = False
        self.addCleanup(patch.stopall)
        patch.object(owner, "command", side_effect=self.command).start()
        patch.object(owner.shutil, "which", return_value="/fake/systemctl").start()
        patch.object(owner, "socket_identity", return_value=True).start()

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
        if cmd == "is-active":
            return subprocess.CompletedProcess(args, 0 if self.active else 3, "", "")
        if cmd == "is-enabled":
            return subprocess.CompletedProcess(args, 0 if self.enabled else 1, "", "")
        if cmd == "enable":
            self.assertEqual(args[3:], ["--now", owner.UNIT])
            self.active = self.enabled = True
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

    def test_service_stop_never_stops_wrong_owner(self):
        self.cli("enroll", "--device", DEVICE, "--follow-serial", SERIAL, "--ble-id", BLE)
        with patch.object(owner, "socket_identity", return_value=False):
            with patch.object(sys, "argv", ["tmk-rmk-owner", "service-stop"]):
                self.assertEqual(owner.main(), 1)
        self.assertFalse(any(c[-1] == "--stop" for c in self.calls))


if __name__ == "__main__":
    unittest.main()
