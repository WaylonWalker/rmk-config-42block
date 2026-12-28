# rmk-status

A small native **read-only** Linux status client for the project's experimental RMK
firmware. Uses the upstream Rynk host libraries pinned to the exact firmware
revision `357ec559547a709292ce95663c8834aefffebd3c` (protocol 0.3), not a
second implementation of the wire protocol. No firmware changes required.

It reads the actual current layer, selected BLE profile, input transport, charge
state, battery level (when measured), estimated WPM, sleep state, and lock LEDs.
RMK reports the layer number; the matching names on this family's known
firmware come from the single shared `keyboard.toml` at host build time. It
does not read keypresses or matrix state, send keystrokes,
unlock the device, write configuration, pair devices, or change profiles. Ordinary status mode does not read keymap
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
