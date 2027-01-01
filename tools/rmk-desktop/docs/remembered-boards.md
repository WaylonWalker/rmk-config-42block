# Remembered boards (local labels only)

Linux Workbench local storage candidate. A record is created only after one
explicit user-selected open succeeds and the existing backend verifies exact
physical USB product + non-default Rynk serial, or paired BLE product + verified
Rynk serial + exact OS BLE ID. USB and BLE records are distinct even when the
serial matches. Never infer crosslink from advertisement suffix or display
name. No automatic discovery, connection, pairing, enrollment, trust or edit.
Persist only explicit verified identities and friendly labels, never keymaps,
action contents, event history, Bluetooth bonds, or credentials.

The UI must consume a one-shot deliberate-open intent on success, and invalidate
it on cancellation, selection change, disconnect and Forget. A status/layout
poll or background scan must not call `remember_verified`. Rename and Forget
refer to the exact stored identity, never a label. Online/offline is derived
from the actual current discovery/session; no persistent connected flag. Forget
only removes the exact local record and must not affect the enrolled owner
registry, trust, firmware, Bluetooth bonds, or an active connection. Reloads
never re-create it; a new deliberate verified open can.

Version 1 local file:
`${XDG_CONFIG_HOME:-$HOME/.config}/ticklemykeys/rmk/remembered/boards-v1.json`.
Read only if present; loading an absent file creates nothing. 64 records,
128 KiB document limit, 1–64 printable-character label. Linux user-owned private
directory and file, nofollow directory traversal below XDG root, fixed file
names and pinned directory descriptor. Bounded cooperative lock, reload on
mutation, private temporary file, fsync/atomic rename/dir fsync. Corrupt or
unsupported records fail closed without overwrite. A separate file from owner
enrollment, intentionally no auto-trust permission. Storage work belongs on the
existing worker, not the paint loop. No filesystem writes from ordinary scans.

## Bluetooth advertisement name vs label

Exact pinned RMK/Rynk0.4 revision
`c803cdf737f6f0b3395a7a0021434176a7009082`: `GetDeviceInfo` reports identity;
the complete [protocol](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/docs/docs/main/docs/development/rynk_protocol.md)
does not offer a set-device-name or rename operation. The
[firmware GAP Device Name characteristic](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/ble/ble_server.rs)
is read-only. The firmware gets its base name from the
[compiled identity](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-config/src/resolved/identity.rs)
and [generated config](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-macro/src/codegen/keyboard_config.rs),
adds the enabled BLE profile suffix `_slot+1` (16 bytes total cap), and advertises
that name. Workbench friendly labels are local only, not a Bluetooth OS alias,
not a rename of the product or firmware. Actual over-air rename requires a
rebuilt/reflashed firmware with a different compiled product_name or a future
upstream guarded persistent name setter. No OS rename or device write here.

This is a source-only module; integration uses `#[cfg(target_os="linux")]`
and the actual verified-open worker. The test entry point has no device,
systemd, network or firmware actions.
