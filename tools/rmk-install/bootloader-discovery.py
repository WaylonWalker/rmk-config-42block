#!/usr/bin/env python3
"""Read only already-mounted Linux USB MSC bootloader metadata.

No mounter, raw block/USB open, owner or Rynk claim, firmware copy, write,
unlink, reset, pairing, subprocess, or network. A candidate is not proof
of keyboard wiring/model or permission to transfer firmware.
"""
import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import stat
import sys

BOARD_ID = "nRF52840-nicenano"
VID = "239a"
PID = "00b3"
MAX_INFO = 4096
MAX_MOUNTS = 4 * 1024 * 1024
MAX_CANDIDATES = 64
READ_FLAGS = os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW | os.O_NONBLOCK


def need(ok, message):
    if not ok:
        raise ValueError(message)


@dataclass(frozen=True)
class Mount:
    mount_id: int
    major: int
    minor: int
    path: Path
    writable: bool


@dataclass(frozen=True)
class Usb:
    # Internal comparison only. These path/serial fields never reach JSON.
    parent: Path
    bus: int
    device: int
    serial: str | None
    parent_inode: tuple


def mount_field(field):
    escapes = {"040": " ", "011": "\t", "012": "\n", "134": "\\"}
    out = []
    i = 0
    while i < len(field):
        if field[i] == "\\":
            escape = field[i + 1:i + 4]
            need(escape in escapes, "Unsupported mount escape")
            out.append(escapes[escape])
            i += 4
        else:
            out.append(field[i])
            i += 1
    return "".join(out)


def decimal(value, max_value=2**32 - 1):
    need(value.isascii() and value.isdecimal() and len(value) <= 20,
         "Invalid decimal identity field")
    number = int(value)
    need(0 <= number <= max_value, "Identity field outside permitted range")
    return number


def parse_mounts(text):
    mounts = []
    seen = set()
    for line in text.splitlines():
        left, sep, right = line.partition(" - ")
        if not sep:
            continue
        l, r = left.split(), right.split()
        if len(l) < 6 or len(r) < 3 or r[0] not in ("vfat", "msdos") or l[3] != "/":
            continue
        try:
            major, minor = l[2].split(":")
            path = Path(mount_field(l[4]))
            need(path.is_absolute() and ".." not in path.parts, "Invalid absolute mount path")
            m = Mount(decimal(l[0], 2**64 - 1), decimal(major), decimal(minor),
                      path, "rw" in l[5].split(","))
            need(m.mount_id > 0, "Invalid mount ID")
        except ValueError:
            continue
        need(m.mount_id not in seen, "Duplicate mount ID in kernel snapshot")
        seen.add(m.mount_id)
        mounts.append(m)
        need(len(mounts) <= MAX_CANDIDATES, "Too many FAT mount candidates; refusing discovery")
    return mounts


def read_fd(fd, ceiling):
    data = bytearray()
    while len(data) <= ceiling:
        piece = os.read(fd, min(4096, ceiling + 1 - len(data)))
        if not piece:
            return bytes(data)
        data.extend(piece)
    raise ValueError("Read exceeds metadata limit")


def text_file(path, ceiling=MAX_INFO):
    fd = os.open(path, READ_FLAGS)
    try:
        need(stat.S_ISREG(os.fstat(fd).st_mode), "System metadata is not regular")
        return read_fd(fd, ceiling).decode("utf-8", errors="strict")
    finally:
        os.close(fd)


def optional_text(path):
    try:
        return text_file(path).strip()
    except FileNotFoundError:
        return None


def parse_info(raw):
    # Same reviewed profile as first-flash PR30 and offline preflight.
    values = {}
    prefixes = {"UF2 Bootloader ": "bootloader", "Board-ID:": "board_id",
                "Model:": "boot_model", "SoftDevice:": "softdevice"}
    for line in raw.decode("utf-8", errors="strict").split("\n"):
        for prefix, key in prefixes.items():
            if line.startswith(prefix):
                value = line[len(prefix):].strip()
                need(key not in values and 0 < len(value) <= 160 and value.isprintable(),
                     "Invalid or duplicate INFO_UF2 field")
                values[key] = value
    need(values.get("board_id") == BOARD_ID and bool(values.get("bootloader")),
         "Unrecognized or incomplete bootloader metadata")
    return values


def public_info(fields):
    # INFO is controller-provided, not a trusted instruction or a physical
    # board name. Expose only the narrow expected identity tokens to agents.
    # Never return vendor suffixes, arbitrary labels or unknown SoftDevice text.
    version = re.match(r"^([0-9]{1,4}(?:\.[0-9]{1,4}){1,3})(?:\s|$)", fields["bootloader"])
    softdevice = fields.get("softdevice", "")
    return {
        "board_id": BOARD_ID,
        "bootloader_version": version.group(1) if version else None,
        "boot_controller_model": "nice!nano" if fields.get("boot_model") == "nice!nano" else None,
        "softdevice_version": softdevice if re.fullmatch(r"S[0-9]{3} [0-9]{1,4}(?:\.[0-9]{1,4}){1,3}", softdevice) else None,
        "untrusted_metadata_redacted": True,
    }


class LinuxProbe:
    # Non-default roots exist only for local unit fixture tests. CLI never
    # accepts a root, path, disk, mountpoint or USB identity from the caller.
    def __init__(self, sys_root=Path("/sys"), proc_root=Path("/proc")):
        self.sys_root = sys_root
        self.proc_root = proc_root

    def mounts(self):
        return parse_mounts(text_file(self.proc_root / "self/mountinfo", MAX_MOUNTS))

    def usb(self, mount):
        devices = self.sys_root / "devices"
        start = (self.sys_root / f"dev/block/{mount.major}:{mount.minor}").resolve(strict=True)
        need(start.is_relative_to(devices), "Not a physical sysfs device")
        msc = False
        for parent in (start, *start.parents):
            if not parent.is_relative_to(devices):
                break
            interface = optional_text(parent / "bInterfaceClass")
            if interface is not None:
                msc = msc or interface.lower() == "08"
            vid = optional_text(parent / "idVendor")
            pid = optional_text(parent / "idProduct")
            if vid is None and pid is None:
                continue
            # The first USB device ancestor is decisive. Do not continue up
            # through hubs, bridges or a different controller.
            need(msc and (vid or "").lower() == VID and (pid or "").lower() == PID,
                 "Not the reviewed USB mass-storage profile")
            bus = decimal(text_file(parent / "busnum").strip(), 65535)
            device = decimal(text_file(parent / "devnum").strip(), 65535)
            need(bus > 0 and device > 0, "Invalid USB session descriptor")
            serial = optional_text(parent / "serial")
            need(serial is None or (0 < len(serial) <= 160 and serial.isprintable()),
                 "Invalid USB serial descriptor")
            info = parent.stat()
            need(stat.S_ISDIR(info.st_mode), "USB ancestor is not a directory")
            return Usb(parent, bus, device, serial, (info.st_dev, info.st_ino))
        raise ValueError("No reviewed USB mass-storage ancestor")

    def fd_mount_id(self, fd):
        text = text_file(self.proc_root / "self/fdinfo" / str(fd))
        ids = [line.removeprefix("mnt_id:").strip() for line in text.splitlines()
               if line.startswith("mnt_id:")]
        need(len(ids) == 1, "No unique open-file mount ID")
        return decimal(ids[0], 2**64 - 1)

    def verify_fd(self, fd, mount, directory):
        info = os.fstat(fd)
        kind = stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)
        need(kind and os.major(info.st_dev) == mount.major and os.minor(info.st_dev) == mount.minor
             and self.fd_mount_id(fd) == mount.mount_id, "Open file is not on the reviewed mount")
        return info

    def info(self, mount):
        # Fixed name opened on an already-proven mount directory FD. A symlink,
        # nested mount, special file or remount must not yield metadata.
        directory = os.open(mount.path, READ_FLAGS | os.O_DIRECTORY)
        try:
            self.verify_fd(directory, mount, True)
            fd = os.open("INFO_UF2.TXT", READ_FLAGS, dir_fd=directory)
            try:
                before = self.verify_fd(fd, mount, False)
                data = read_fd(fd, MAX_INFO)
                after = self.verify_fd(fd, mount, False)
                self.verify_fd(directory, mount, True)
                need((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns)
                     == (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns),
                     "Boot metadata changed during read")
                return parse_info(data)
            finally:
                os.close(fd)
        finally:
            os.close(directory)


def supported_mounts(probe):
    found = []
    for mount in probe.mounts():
        try:
            found.append((mount, probe.usb(mount)))
        except (OSError, ValueError):
            # Never read INFO or any file on unrelated or unverified media.
            continue
    return found


def usb_session(usb):
    return usb.bus, usb.device


def scan(probe):
    verified = []
    warnings = []
    supported = supported_mounts(probe)
    for mount, usb in supported:
        if sum(usb_session(other) == usb_session(usb) for _, other in supported) != 1:
            warnings.append({"mount_id": mount.mount_id, "reason": "Ambiguous duplicate USB mount"})
            continue
        try:
            fields = probe.info(mount)
            current = [(current_mount, current_usb) for current_mount, current_usb
                       in supported_mounts(probe) if usb_session(current_usb) == usb_session(usb)]
            need(current == [(mount, usb)], "USB or mount identity changed or became ambiguous")
            row = {
                "candidate_id": f"mount-{mount.mount_id}-usb-{usb.bus}-{usb.device}",
                "mount_id": mount.mount_id, "mount_major": mount.major, "mount_minor": mount.minor,
                "usb_bus": usb.bus, "usb_device": usb.device, "usb_vid": VID, "usb_pid": PID,
                "mount_writable": mount.writable, **public_info(fields),
                "mount_identity_verified": True, "usb_identity_verified": True,
                "physical_keyboard_model": None, "physical_compatibility": "unverified",
                "flash_authorized": False,
            }
            verified.append((mount, usb, row))
        except (OSError, ValueError):
            # Do not leak untrusted text, mount paths or the controller serial.
            warnings.append({"mount_id": mount.mount_id,
                             "reason": "Recognized USB profile but metadata or live mount could not be verified"})
    # Discard an earlier candidate if it vanished while later candidates
    # were read. Even the final snapshot is transient, never a transfer token.
    final = supported_mounts(probe) if verified else []
    results = []
    for mount, usb, row in verified:
        current = [(candidate_mount, candidate_usb) for candidate_mount, candidate_usb in final
                   if usb_session(candidate_usb) == usb_session(usb)]
        if current == [(mount, usb)]:
            results.append(row)
        else:
            warnings.append({"mount_id": mount.mount_id, "reason": "Candidate changed before final snapshot"})
    return {"schema": 1, "operation": "bootloaders", "candidates": results, "warnings": warnings,
            "read_only": True, "device_writes": False, "network_used": False,
            "note": "Mounted, recognized bootloader candidate only; select physical keyboard model manually. No transfer authorization."}

def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--json", action="store_true", help="Emit JSON (default)")
    p.parse_args(argv)
    try:
        need(sys.platform.startswith("linux"), "Linux-only bootloader metadata discovery")
        print(json.dumps(scan(LinuxProbe()), separators=(",", ":"), allow_nan=False))
        return 0
    except (OSError, ValueError):
        print(json.dumps({"schema": 1, "operation": "bootloaders", "status": "refused",
                          "reason": "Linux mount metadata could not be verified",
                          "read_only": True, "device_writes": False, "network_used": False}))
        return 1


if __name__ == "__main__":
    sys.exit(main())
