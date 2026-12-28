# Versioned local agent hooks

These hooks are for software that the keyboard owner explicitly chooses to run.
They do not upload telemetry. Never infer or collect raw presses, keystrokes,
matrix state, pairing secrets or storage contents beyond the requested status
and layout. No unrestricted remote control or network socket.

## Version probe and capability boundary

```sh
tmk-rmk --version
tmk-rmk --version-json
```

The version JSON describes the checked installed release: manifest_schema (1),
hook_schema (1), version, release_tag, platform, source_revision,
archive_sha256, glibc_min. Hook schema 1 identifies the shapes below; a caller
must inspect the installed version and `rmk-status --help` before using optional
features, not assume an unrecognized later protocol is compatible. It is a host
release contract, distinct from the Rynk firmware protocol.

## Read-only direct discovery and status

```sh
rmk-status --list
rmk-status --transport usb --device shortblock --exact-device
rmk-status --transport ble --device shortblock_2 --exact-device --watch
rmk-status --transport usb --device shortblock --exact-device --layout
```

`--list` returns one JSON object `{"devices":[{"name":"…","transport":"usb|ble"}],"errors":[]}`.
Additional discovery metadata may appear in later releases. Select the **actual**
transport and exact case-sensitive advertised name; duplicate exact labels are
refused and exact selection never falls back to another profile. No pairing or
active scan is performed. BLE requires OS-paired, connected, Rynk-capable device.

Status returns one JSON object. `--watch` streams changed newline-delimited
objects and reconnects after disconnect. Fields include `connected`, `device`,
`transport` (monitor link), `active_transport` (where input goes), `preferred_transport`,
`layer`, `layer_name`, `profile` (zero-based BT0–BT9), `profile_number` (legacy
one-based alias), `connected_profiles`, `bonded_profiles`, `wpm`, `battery_percent`,
`charge_state`, `sleeping`, `leds` (caps_lock/num_lock/scroll_lock), `error`.
Unsupported/not measured values are null, including battery on firmware without
ADC. 0 WPM is a real zero, not unavailable. Do not treat disconnected snapshots
as live. `--waybar` returns compact JSON text, tooltip and class instead.

`--layout` explicitly reads actual physical layout/keymap and passive lock status
once. Ordinary status never reads the keymap. Reply includes connected/device/
transport/error, layout, keymap, lock, device_info, capabilities or null if
unavailable. layout = {default_variant,variants}; each variant has name,keys,
encoders. Key row and col are electrical coordinates; rect {x,y,w,h} is center
and size in key-units; r is clockwise angle in degrees around that center.
Optional rect2 is a second rectangle, pivot is editor metadata, not another
transform. keymap = {rows,cols,layers,layer_names,actions,labels}; raw serde
KeyAction entries and debug labels are parallel in flat order
`(layer*rows+row)*cols+col`. Include unused matrix cells. Unknown actions remain
raw values; never coerce debug labels into write commands. This is stored
configuration metadata, not the user's typing activity.

## Shared owner (Waybar + desktop + agents)

Direct USB configuration is exclusive. Use a single owner with explicit device
selection, and subscribe without opening/claiming hardware:

```sh
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/status.sock"
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device
rmk-status --socket "$SOCKET" --watch
rmk-status --socket "$SOCKET" --layout
rmk-status --socket "$SOCKET" --watch --waybar
```

Socket clients inherit owner identity; no direct fallback, discovery or owner
start/stop. The socket is only local AF_UNIX under the user's private
`$XDG_RUNTIME_DIR/tmk-rmk/`, mode 0600 with same-UID peer checks. On this hook
schema, socket requests are one newline-terminated ASCII command: status,
watch, waybar, watch-waybar, layout; replies are JSON (one line or stream).
Prefer CLI wrapper to preserve validation and bounded IO. Stop is an explicit
local owner control (`--stop`) and is not a device command. Do not expose the
socket via TCP, proxy it to an untrusted caller, start multiple owners for the
same physical board, or kill another application to get a USB claim.

## Write authorization (future opt-in capability)

Read-only by default. If the installed backend advertises guarded edits, only
explicit owner `--allow-key-edits` enables them; always inspect installed help
and documented typed preview/apply protocol. It is never enabled by installation
or read-only UI/agent hooks. A live edit must be initiated by the owner/user,
review exact old/new typed action and physical location, explicitly confirm the
single-use same-session token, satisfy the actual physical challenge, write once,
read back and relock. Stale/cancelled/disconnected/indeterminate results must not
be retried automatically. Do not infer authorization from an agent request,
key press, telemetry, existing unlock, or previous session. No bulk writes, raw
matrix/key events, bond changes, reset, bootloader or storage clearing.
