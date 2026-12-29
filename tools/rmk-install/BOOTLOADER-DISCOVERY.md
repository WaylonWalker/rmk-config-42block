# Mounted bootloader metadata discovery

The independent backend is a standard-library-only, Linux read-only scan.
Future package candidates include it as a checksum-listed managed sibling,
`tmk-bootloaders`; no new global launcher, public release, or version bump.
The unified router is a separate change after coordinated route/config-plan
work. Run it only when the user requests actual bootloader discovery.

The backend accepts no path, label, mountpoint, device number or target from
the caller, and never opens a raw block device, USB interface or Rynk session.
It does not mount, unmount, write to storage, transfer firmware, enroll, reset,
pair, stop an owner, or start an owner. It will not identify unmounted devices.
The only target filesystem read is the fixed `INFO_UF2.TXT`, after the Linux
kernel's mount and sysfs identity checks. No disk label is trusted.

## Evidence and limitations

Based on reviewed PR #30's Rust mountinfo/sysfs/FD proof, with the same
narrow reviewed boot profile: Linux FAT root mount, USB mass-storage interface,
VID `239a`, PID `00b3`, and `nRF52840-nicenano` Board-ID.
Other clones or bootloader versions do not gain compatibility by resemblance.

1. Read bounded kernel mountinfo, only FAT root mounts, unescape names safely.
2. Resolve each block-device sysfs link into `/sys/devices`. Walk upward
   to the first USB parent and require exact VID/PID and MSC interface class.
   Record bus/device and private serial/path/inode for local recheck only.
3. Open the candidate directory read-only/no-follow; require its open-file
   mount ID and device numbers to match. Open only the fixed INFO file
   relative to that descriptor. Require a regular file on the same mount,
   bound the contents to 4 KiB, and recheck FD metadata before/after.
4. Re-scan mount and USB identity after reading and before final return. Reject duplicates, stale
   mount IDs, changed USB parent/inode, and ambiguous duplicate mount aliases.
5. Return JSON schema 1 with transient candidate ID, mount ID/device numbers,
   USB bus/device, narrow parsed bootloader version and recognized controller
   and SoftDevice tokens (arbitrary INFO labels/suffixes redacted), and explicit unverified physical
   keyboard model/compatibility and `flash_authorized:false`. No user paths,
   raw serials or arbitrary error strings leave the helper.

A mount/device ID can be reused after unplug, remount, or reboot. Never use
discovery output as a transfer token. Model selection remains manual. No
automatic matching of a bootloader candidate to a runtime Rynk keyboard.
Caller should bound this standalone process to a short wall-clock deadline
(e.g. 15 seconds) and cancel it if a mounted device stalls; the scan performs
no mounts or cleanup actions. Re-run discovery when the user explicitly asks.

PR #35's real transfer gate must stay disabled (approved spare table empty).
PR #37's exact serial-bound USB inspection and PR #38's postflash geometry
verification are separate, not invoked or bypassed by this discovery. There
is no firmware-transfer command or device write in this package.

## Test evidence

`python3 -B tools/rmk-install/test-bootloader-discovery.py` uses fake sysfs and
mount snapshots plus real disposable regular-file/FD metadata tests. It covers
wrong interface, wrong VID/PID, nonphysical path, unreadable/malformed or
symlink/FIFO INFO, duplicate mount aliases, mount/USB changes and redaction.
The installed archive fixture only exercises `--help`, never live discovery.
A source-only test pass is not physical controller qualification.
