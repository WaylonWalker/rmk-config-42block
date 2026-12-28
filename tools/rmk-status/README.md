# rmk-status

A small native **read-only by default** Linux status client for the project's experimental RMK
firmware. Uses the upstream Rynk host libraries pinned to the exact firmware
revision `357ec559547a709292ce95663c8834aefffebd3c` (protocol 0.3), not a
second implementation of the wire protocol. No firmware changes required.

It reads the actual current layer, selected BLE profile, input transport, charge
state, battery level (when measured), estimated WPM, sleep state, and lock LEDs.
RMK reports the layer number; the matching names on this family's known
firmware come from the single shared `keyboard.toml` at host build time. It
does not read keypresses or matrix state, send keystrokes,
unlock the device, write configuration, pair devices, or change profiles in default mode. Ordinary status mode does not read keymap
contents; the explicit `--layout` mode is a read-only inspection.

**USB:** Uses the same vendor bulk interface as the Rynk browser GUI. Apply this
repo's existing per-device `uaccess` rule if Linux denies access. Close the
browser configurator before taking the monitor's USB interface, and stop the
monitor before configuring.

**BLE:** Uses the native Rynk GATT client over BlueZ, discovering only already
connected, OS-paired keyboards that expose the Rynk service. No active scans or
new pairing. Ensure Bluetooth is on. BLE profile advertisements use one-based
suffixes (e.g. `shortblock_1`). A USB-connected session takes preference in
`auto` mode when it matches the requested keyboard.

The current firmware variants intentionally haven't configured a measured
battery ADC, so battery percentage may be unavailable; the tool reports
`null` rather than zero or a made-up charge.

## Install from CI (Linux x86-64)

Download the `rmk-status-linux-x86_64` archive from the native-status workflow.
Extract it, check `sha256sum -c SHA256SUMS`, and install the binary:

```sh
mkdir -p ~/.local/bin
install -m 755 rmk-status ~/.local/bin/rmk-status
```

If you build locally, use Rust stable 1.95+ and BlueZ/DBus development packages
as appropriate. This is a separate native crate; explicitly select the host
target to override the firmware repo's ARM target.

Arch: `sudo pacman -S rust pkgconf dbus bluez` (or your normal rustup setup).
Ubuntu/Debian: `sudo apt install libdbus-1-dev pkg-config`.

```sh
cd tools/rmk-status
cargo build --locked --release --target x86_64-unknown-linux-gnu
install -m 755 target/x86_64-unknown-linux-gnu/release/rmk-status ~/.local/bin/rmk-status
```

## Use

```sh
rmk-status --list
rmk-status --device shortblock
rmk-status --transport usb --device portajohn --watch
rmk-status --transport ble --device ironhorse --watch
```

One JSON status record is printed by default. `--watch` keeps one session and
emits a JSON line when status changes. Best-effort Rynk topics provide immediate
layer/status changes; every 30 seconds it re-reads status to recover from a
dropped topic. On disconnect, it emits an offline record, then tries again
every three seconds with bounded discovery and request timeouts.
If several keyboards match, the tool asks you to choose a name using
`--device` instead of silently selecting a different board. Desktop selectors
should specify `--exact-device --transport usb|ble --device NAME` from `--list`:
that matches the case-sensitive advertised device label and never falls back
to a different profile or transport. Duplicate exact labels are ambiguous and
refused. Existing commands without this flag retain product/profile aliases. Separate monitors
can select distinct device names. BLE GATT and USB configuration sessions may be
exclusive to a given device; don't run multiple monitors against one keyboard.

The protocol `profile` field is zero-based and Waybar displays it directly
as BT0–BT9, matching the firmware. `profile_number` is a legacy one-based
alias for the BLE advertisement suffix, retained for existing JSON consumers. `transport` is the monitor's USB/BLE link;
`active_transport` is where keyboard input is going, which can differ. Missing
or unsupported values are `null`. WPM is firmware's estimate, not logged
keystrokes.

## Waybar / Hyprland

Copy the entry from `waybar.jsonc` into your Waybar config and add
`"custom/rmk"` to the appropriate modules array. Change the device name if you
want a particular board. This streams the live firmware layer name, profile,
estimated WPM, battery if available, and Caps Lock, with additional hover
details. Zero WPM means idle; — WPM means unavailable. The compact layer badges
show abbreviated names (BASE, SYM, NUM, VIM, FN, etc.); the tooltip shows the
exact firmware layer name and index. Standard Unicode symbols avoid a required
Nerd Font. Optional `waybar.css` provides per-layer accents; import it into
`~/.config/waybar/style.css` (keep your existing theme intact), or copy its
rules into your current stylesheet. Both `custom/rmk` and `custom/rmk-status`
IDs are supported by the stylesheet.

Example output: `⌨ shortblock · ◆ SYM · BT0 · 73 WPM`.

```sh
rmk-status --device shortblock --watch --waybar
```

The process stays alive when unplugged and reconnects. Do not set an interval
on this continuous module. Remove `--device shortblock` to accept any one
connected RMK keyboard, or duplicate the module with explicit distinct names.

## Verification

Unit tests cover actual protocol status topic types, layer labeling, missing
battery, zero-based profile display, live/zero/unavailable WPM, LEDs, and offline Waybar records. CI builds
the native Linux executable and exercises real USB discovery with a deliberately
nonexistent device selector to test the offline path. It cannot physically
connect to your keyboard; USB and BLE hardware operation still need testing.

Upstream libraries: [Rynk](https://github.com/rmk-rs/rmk/tree/357ec559547a709292ce95663c8834aefffebd3c/rynk).

## Read-only layout and management UI API

```sh
rmk-status --transport usb --device shortblock --layout
```

This is a one-shot JSON snapshot from the pinned firmware's actual GetLayout,
GetKeymapBulk, GetDeviceInfo, GetCapabilities and GetLockStatus endpoints — no
unlock attempt or write. Stop any status watcher/browser session before the
request and resume afterwards. The JSON is an object with `connected`,
`device`, `transport`, `error`, `layout`, `keymap`, `lock`, `device_info`,
`capabilities`. Failure/offline records retain these fields, with null layout,
keymap and metadata. A missing physical map is represented by the firmware's
empty variants, never made-up geometry. A layout snapshot does not sample live
matrix presses. It may take longer over BLE (bounded at 30 seconds).

The upstream decoded `layout` is `{default_variant, variants}`, each variant has
`name`, `keys`, `encoders`. Each key is `{row,col,rect,r,rect2,pivot}`; rect
`{x,y,w,h}` is a center and size in key units, rotate clockwise by `r` degrees
around that center. `rect2` is the optional second rectangle for L-shaped keys;
pivot is editor metadata, not an additional transform. The firmware may
provide schematic rather than dimensionally verified layout metadata; the host
shows the actual values without claiming mechanical accuracy.

`keymap` contains `rows`, `cols`, `layers`, `layer_names`, flat `actions` and equally
sized `labels`. The flat index is `(layer*rows+row)*cols+col` including unused
matrix cells. Raw actions are upstream serde KeyAction values; labels are debug
representations for display, not protocol strings to parse. For example,
`{"Single":{"LayerOn":1}}` has the label `Single(LayerOn(1))`. Names come from the
shared config for known products otherwise L0, L1 etc. A complete keymap is
required; incomplete snapshots return an explicit error.

## Opt-in shared session (experimental Linux)

Run one owner in a terminal, choosing the exact transport/name from `--list`:

```sh
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/status.sock"
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device
```

In separate terminals:

```sh
rmk-status --socket "$SOCKET" --watch --waybar
rmk-status --socket "$SOCKET" --watch
rmk-status --socket "$SOCKET" --layout
rmk-status --socket "$SOCKET" --stop
```

Only the owner opens a Rynk link; status subscribers receive the same live
snapshot and explicitly requested layout reads use that same session. Stop any
direct-mode watcher/browser before starting the owner. Client commands cannot
select a different device or fall back to direct transport. The selected
keyboard reconnects only by the same exact advertised label and transport;
duplicate labels remain ambiguous. Only a duplicate bind of the **same socket path**
is rejected by the local owner guard. This is not a system-wide keyboard lock:
different socket filenames or direct-mode clients can still contend for the
same physical interface. Choose one owner per keyboard. No device commands are sent by `--stop`. Guarded edits require a separate explicit owner option; the default owner is read-only.
Use it instead of killing the owner to remove its socket cleanly. If a crash
leaves a stale socket, check no owner process is running and manually remove
that socket before restarting. The owner deliberately refuses to unlink any
pre-existing path. No TCP listener or raw key/matrix requests. Configuration writes and unlock attempts
are disabled by default (see separate guarded-edit opt-in below).

The socket is a named Unix stream under `$XDG_RUNTIME_DIR/tmk-rmk/`. Its directory
must be owned by the current user and not accessible by others; the socket
mode is 0600 and accepted peers must have the same UID. It serves only a small
bounded request vocabulary (status/watch/layout/stop and Waybar variants).
Slow clients time out, request queues and concurrent peers are bounded; layout
requests remain read-only and may briefly delay status updates while fetching
the live snapshot. There is no persisted daemon state or automatic process
management. The desktop UI can adopt socket mode separately; direct mode
remains unchanged.

For Waybar, use an explicit absolute path in the custom module exec, e.g.
`$HOME/.local/bin/rmk-status --socket "$XDG_RUNTIME_DIR/tmk-rmk/status.sock" --watch --waybar`.

## Experimental guarded single-key edits (explicit owner opt-in)

**Default is still read-only.** Do not use this until testing on a spare board.
Start one owner with the extra explicit flag; close other editors first.

```sh
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device --allow-key-edits
# Use real, observed matrix coordinates from --layout; example only:
rmk-status --socket "$SOCKET" --edit-preview 1 2 3 F11
# Read the returned position, old_action, new_action, physical challenge and token.
# Only if you agree with precisely that change:
rmk-status --socket "$SOCKET" --edit-apply TOKEN_FROM_PREVIEW
```

A successful preview creates one 60-second, single-use confirmation token
bound to the current owner Rynk session, exact coordinate, observed old and
proposed new typed actions, and actual firmware challenge coordinates.
Preview is read-only and does not arm the unlock. The apply command is the
explicit confirmation. After revalidation, press and hold all physical challenge
keys simultaneously (usually W+P on this family, but the actual reported
coordinates govern). Polling is bounded (~150 ms, 20 s window) and never
performed until the apply command. No insecure/already-unlocked or missing
challenge is accepted. Cancel before the set request by closing the client;
after it starts, owner finishes readback/relock even if the client disconnects.
Local stop is refused while an apply is in progress.

Only existing ordinary single HID keys and a small allowlist of replacement
HID keys (letters, top-row digits as Kc0–Kc9, ordinary punctuation, navigation,
F1–F12, Space, Tab, Enter, Escape, Backspace, Delete) are supported. Physical
unlock positions, layer/macro/boot/other complex actions, combo-referenced
old/new actions (including outputs), and fork trigger references are refused.
The actual default physical layout and storage capability are checked.
One write only is attempted; exact serialized readback and explicit relock
follow. A storage error or timeout can have changed RAM even without
acknowledged flash persistence. The response then marks persistence
indeterminate and shows the readback if available. Never automatically retry:
reconnect and read the current key first. An interrupted apply with an unknown
write state is reported as indeterminate as well. A successful response means
the firmware acknowledged the write and the same session read it back; it is
not a physical reboot/power-loss persistence test.

Use `ok`, `write_attempted`, `persistence`, `readback_action`, and
`lock_verified` from the JSON result. To undo an acknowledged ordinary-key
change, explicitly preview the exact old ordinary HID again and repeat the
same physical confirmation; there is no blind undo. Existing status
subscribers keep receiving live topics; inspection and writes are serialized
through one owner. This is not a global lock against other physical
transport sessions. No bulk key writes, bond management, bootloader, reset,
storage clearing, raw matrix or key capture. This CLI is a backend experiment,
not a desktop edit UI.


## Enrolled USB ↔ BLE owner (read-only)

For the same physical keyboard, use explicit local enrollment rather than
trusting any device with the same name or VID/PID. Run `rmk-status --list`
with your intended board plugged in and its existing paired BLE profile
connected when available. USB entries include `usb_serial`; BLE entries
include an opaque JSON-encoded `ble_id` and `paired` (true only when verified).
This discovery does not open a Rynk session, scan, pair, or connect Bluetooth.
Select the exact USB product/serial and the already-paired BLE ID that you
have confirmed belong to your board. Never select by name alone. If the
device lacks a non-default serial, use the existing explicit exact owner
instead. An installer/GUI may present these fields for explicit enrollment;
it must not silently accept a device or start an enrolled owner without them.

```sh
# Values below are placeholders; copy the exact discovered values.
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/shortblock.sock"
rmk-status --serve --socket "$SOCKET" --device shortblock \
  --follow-serial 'rynk:YOUR_ACTUAL_SERIAL' --ble-id "$ENROLLED_BLE_ID_JSON"
rmk-status --socket "$SOCKET" --watch --waybar
```

The owner prefilters USB by the exact serial descriptor and checks the
protocol product and serial after each handshake. BLE must match the exact
OS identifier AND be paired/connected, then report the same protocol serial
and product. It prefers verified USB, falls back to the enrolled BLE device
when USB is gone or temporarily blocked, and returns to USB after inert
descriptor discovery and dropping BLE first. Platform USB enumeration errors permit fallback to only the enrolled,
paired BLE identity. Ambiguous USB identities and product mismatches are
refused; an existing verified BLE session remains on that board rather than
switching to an ambiguous USB device. A USB failure gives a 10-second retry
cooldown to avoid thrashing a live BLE status session. There is no raw key
capture, automatic pairing, profile switch or firmware modification.

The nRF default Rynk serial is a 24-bit hash of its hardware identity, not
a cryptographic proof or worldwide unique hardware serial. Duplicates
visible on USB fail closed; an undetected collision or spoof is not made
impossible. Prefer explicitly provisioned unique serials for production.
Enrollment is local identity selection, **not write permission**:
`--allow-key-edits` is forbidden in auto-follow mode. Existing exact owner
guarded edit flow stays separate. Retain the same socket across transport
switches; status includes `owner_identity` and `session_generation` so
viewers can invalidate stale layout snapshots and re-read after a switch.

For multiple keyboards, give each confirmed physical board its own
enrollment, serial and socket (for example shortblock.sock and portajohn.sock).
Private runtime socket guards prevent two enrolled owners with the same
serial or same canonical BLE ID even under different socket names. It does not stop legacy
direct clients or owners on another user/session. Waybar can subscribe to
each socket independently; choosing an active device based on WPM/status,
a GUI enrollment/registry and persistent user-service lifecycle are separate
host UI work. Do not infer actual typing events or authorize writes from WPM.
No enrollment data or serials should be sent to a public log or Git.
