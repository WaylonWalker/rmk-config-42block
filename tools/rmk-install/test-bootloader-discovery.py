"""Offline fixture tests for mounted bootloader metadata. No actual scan."""
import dataclasses
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

loader = importlib.machinery.SourceFileLoader("bootloader_discovery", str(Path(__file__).with_name("bootloader-discovery.py")))
spec = importlib.util.spec_from_loader(loader.name, loader)
m = importlib.util.module_from_spec(spec)
sys.modules[loader.name] = m
loader.exec_module(m)

INFO = b"UF2 Bootloader 0.9.2 test\r\nModel: nice!nano\r\nBoard-ID: nRF52840-nicenano\r\nSoftDevice: S140 6.1.1\r\n"


class Fixture(unittest.TestCase):
    def setUp(self):
        td = tempfile.TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.root = Path(td.name)

    def test_mount_parser_escapes_type_root_and_duplicate(self):
        a = "11 2 8:1 / /media/NICE\\040NANO rw - vfat /dev/sda1 rw"
        b = "12 2 8:2 / /media/Other ro - msdos /dev/sdb1 ro"
        c = "13 2 8:3 /nested /tmp/bind rw - vfat /dev/sdc1 rw"
        d = "14 2 8:4 / /home rw - ext4 /dev/sdd1 rw"
        malformed = "15 2 8:5 / /bad\\777 rw - vfat /dev/sde1 rw"
        result = m.parse_mounts("\n".join((a, b, c, d, malformed)))
        self.assertEqual(len(result), 2)
        self.assertEqual(result[0].path, Path("/media/NICE NANO"))
        self.assertTrue(result[0].writable)
        self.assertFalse(result[1].writable)
        with self.assertRaises(ValueError):
            m.parse_mounts(a + "\n" + a)

    def test_sysfs_requires_exact_physical_parent_msc_and_usb_ids(self):
        sysroot = self.root / "sys"
        block = sysroot / "dev/block"
        block.mkdir(parents=True)
        usb = sysroot / "devices/usb1/1-2"
        interface = usb / "1-2:1.0"
        disk = interface / "host/scsi/block/sda/sda1"
        disk.mkdir(parents=True)
        link = block / "8:1"
        link.symlink_to(disk)
        attrs = {"idVendor": "239a", "idProduct": "00B3", "busnum": "1", "devnum": "7", "serial": "private-serial"}
        for name, value in attrs.items():
            (usb / name).write_text(value)
        (interface / "bInterfaceClass").write_text("08")
        p = m.LinuxProbe(sys_root=sysroot)
        volume = m.Mount(11, 8, 1, self.root, True)
        self.assertEqual(p.usb(volume).serial, "private-serial")
        (interface / "bInterfaceClass").write_text("03")
        with self.assertRaises(ValueError):
            p.usb(volume)
        (interface / "bInterfaceClass").write_text("08")
        (usb / "idProduct").write_text("FFFF")
        with self.assertRaises(ValueError):
            p.usb(volume)
        link.unlink()
        link.symlink_to(self.root)
        with self.assertRaises(ValueError):
            p.usb(volume)

    def test_info_open_fd_mount_proof_and_no_follow(self):
        p = m.LinuxProbe()
        folder = self.root / "fixture-boot"
        folder.mkdir()
        meta = folder.stat()
        fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY)
        try:
            mount_id = p.fd_mount_id(fd)
        finally:
            os.close(fd)
        volume = m.Mount(mount_id, os.major(meta.st_dev), os.minor(meta.st_dev), folder, True)
        f = folder / "INFO_UF2.TXT"
        f.write_bytes(INFO)
        self.assertEqual(p.info(volume)["board_id"], m.BOARD_ID)
        for bad_mount in (dataclasses.replace(volume, mount_id=mount_id + 1),
                          dataclasses.replace(volume, minor=volume.minor + 1)):
            with self.assertRaises(ValueError):
                p.info(bad_mount)
        f.write_bytes(INFO + b"Board-ID: nRF52840-nicenano\n")
        with self.assertRaises(ValueError):
            p.info(volume)
        f.write_bytes(b"x" * (m.MAX_INFO + 1))
        with self.assertRaises(ValueError):
            p.info(volume)
        f.unlink()
        target = folder / "target"
        target.write_bytes(INFO)
        f.symlink_to(target)
        with self.assertRaises(OSError):
            p.info(volume)
        f.unlink()
        os.mkfifo(f)
        with self.assertRaises(ValueError):
            p.info(volume)

    def test_skip_unrelated_never_read_and_redact_private_identity(self):
        own = m.Mount(11, 8, 1, Path("/private/boot"), True)
        unrelated = m.Mount(12, 8, 2, Path("/private/other"), True)
        usb = m.Usb(Path("/sys/devices/private"), 1, 7, "private-serial", (1, 2))

        class Fake:
            def __init__(self):
                self.reads = []

            def mounts(self):
                return [own, unrelated]

            def usb(self, volume):
                if volume == own:
                    return usb
                raise ValueError("unrelated")

            def info(self, volume):
                self.reads.append(volume)
                return m.parse_info(INFO)

        p = Fake()
        result = m.scan(p)
        self.assertEqual(p.reads, [own])
        self.assertEqual(len(result["candidates"]), 1)
        row = result["candidates"][0]
        self.assertTrue(row["mount_identity_verified"])
        self.assertFalse(row["flash_authorized"])
        self.assertIsNone(row["physical_keyboard_model"])
        self.assertNotIn("private", json.dumps(result))
        self.assertFalse(result["device_writes"])
        self.assertEqual(row["bootloader_version"], "0.9.2")
        self.assertEqual(row["boot_controller_model"], "nice!nano")
        self.assertEqual(row["softdevice_version"], "S140 6.1.1")
        # Controller-controlled label/suffix is not a trusted instruction.
        untrusted = m.parse_info(INFO.replace(b"test", b"private-prompt").
                                 replace(b"nice!nano", b"private-controller").
                                 replace(b"S140 6.1.1", b"private-softdevice"))
        public = m.public_info(untrusted)
        self.assertNotIn("private", json.dumps(public))
        self.assertEqual(public["bootloader_version"], "0.9.2")
        self.assertIsNone(public["boot_controller_model"])
        self.assertIsNone(public["softdevice_version"])

    def test_mount_or_usb_change_and_duplicate_mount_refused(self):
        own = m.Mount(11, 8, 1, Path("/private/boot"), True)
        other = m.Mount(12, 8, 1, Path("/private/other"), True)
        usb = m.Usb(Path("/sys/devices/private"), 1, 7, None, (1, 2))

        class Fake:
            def __init__(self, mode):
                self.mode = mode
                self.reads = 0
                self.snapshots = 0

            def mounts(self):
                self.snapshots += 1
                if self.mode == "final-vanished" and self.snapshots >= 3:
                    return []
                if self.mode == "duplicate" or (self.mode == "new-duplicate" and self.reads):
                    return [own, other]
                if self.mode == "remount" and self.reads:
                    return [dataclasses.replace(own, mount_id=99)]
                return [own]

            def usb(self, volume):
                if self.mode == "usb-replaced" and self.reads:
                    return dataclasses.replace(usb, parent_inode=(1, 9))
                return usb

            def info(self, volume):
                self.reads += 1
                return m.parse_info(INFO)

        for mode in ("duplicate", "new-duplicate", "remount", "usb-replaced", "final-vanished"):
            p = Fake(mode)
            result = m.scan(p)
            self.assertFalse(result["candidates"], mode)
            self.assertTrue(result["warnings"], mode)
            if mode == "duplicate":
                self.assertEqual(p.reads, 0)


if __name__ == "__main__":
    unittest.main()
