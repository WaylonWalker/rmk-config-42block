# Tickle My Keys · native RMK tools

**v0.3.3** keeps the stable Rynk 0.3 protocol and improves setup: automatically refreshes detected USB and Bluetooth boards, lets an exact supported USB keyboard open read-only without Bluetooth, and switches the viewer without stopping another saved owner. A mismatched Rynk 0.4 board is directed to the separate beta after the actual read-only handshake; no reset, firmware update or enrollment is automatic. Physical USB hotplug remains to be qualified; the hosted native fixture checks visible fallback plug/unplug and switches.

The preceding **v0.3.2** ships the redesigned native Workbench, spatial key search, layer training, typing practice, local WPM history, and a guided entry to guarded USB edits. The package includes the canonical `tmk` CLI for users and agents, confirmed updates and rollback, daily Workbench update notifications, local diagnostics and shell completions. The enrolled owner remains read-only and preserves existing USB and Bluetooth profiles. The installer and guarded edit flow were tested with isolated fixtures.

Linux x86-64, glibc, Wayland or X11. A native keyboard workbench and Waybar-ready
status tool for the experimental RMK firmware. No browser or firmware reflash
required for the desktop software.

## Install

Once the public release and website script have both been published:

```sh
curl -fsSL https://ticklemykeys.com/install.sh | bash
```

For inspecting the installer before running it, download the script first.
It uses only pinned public GitHub Release assets from
[WaylonWalker/rmk-config-42block](https://github.com/WaylonWalker/rmk-config-42block),
checks the archive and per-file SHA256 checksums, verifies the detected glibc
and linked libraries, and installs versioned files in
`$XDG_DATA_HOME/ticklemykeys/rmk` (default `~/.local/share/ticklemykeys/rmk`)
with launchers under `~/.local/bin` and a desktop application entry.
No credentials, sudo, firmware changes, automatically enabled services, or
changes to existing Waybar config. A checksum verifies integrity, not an
independent cryptographic publisher signature.

If existing unmanaged same-name launchers exist, the installer asks before
backing them up and replacing them. In unattended mode use `--yes` only if
you approve that backup/replacement. Use `--version vMAJOR.MINOR.PATCH` to choose
an exact public release, `--dry-run` to inspect a plan, or `--uninstall`
to remove only the installer's launchers/current symlink (release cache and
backups remain). Reinstalling the same verified version is idempotent; upgrading
switches one current symlink; a failed installation rolls back prior launchers and current link. Unknown modified cached files are refused. Install/uninstall operations share a local lock. Supported home/data/config paths must be canonical, owner-owned, ordinary absolute paths (spaces allowed). The exact tag and local digest are pinned; GitHub itself may allow asset replacements, so do not assume global immutability.

## Launch and connect

Search **TMK** or open **TMK · Tickle My Keys** from your desktop application menu, or:

```sh
~/.local/bin/tmk gui
```

The default launcher starts the native GUI, which checks the adjacent
`tmk-rmk-owner status` helper before choosing any connection. With no saved enrollment, first pair/connect the keyboard in the OS Bluetooth settings. Choose its exact connected Bluetooth entry and **Use Bluetooth now** to inspect its layout/status immediately, without USB or enrollment. This temporary read-only session creates no saved board or background service and stops on disconnect or identity mismatch. For automatic USB/Bluetooth switching and Waybar, leave Bluetooth connected, attach USB once, scan, select one exact USB product/serial and paired BLE identity, confirm they belong to the same physical board, and choose **Enroll, start & enable at login**. Only that explicit action creates a saved read-only owner. The explicit enable/start action persists only this read-only service. Temporary stop keeps login enablement; disable stops it and disables future logins.
The installer installs a disabled systemd user unit but does not enable/start
it or auto-enroll anything. Configured startup verifies the saved physical
identity; unplug/reconnect follows that board only. No automatic direct-claim
fallback. If you deliberately need a manual existing socket, pass
`tmk-rmk --socket /absolute/path/to/socket` (or set TMK_RMK_SOCKET).

If a Linux Wayland compositor reports repeated native window freezes, try
`tmk-rmk --x11` as an explicit compatibility launch. It requires an available
X11/XWayland `DISPLAY`, changes only the viewer process environment, retains
the same helper/profile/transport selection and does not stop or re-enroll a
board. Normal launch continues to use the window-system default. The flag can
be followed by the normal `--profile ID` or `--socket PATH` selection.
See [locked winit backend selection](https://github.com/rust-windowing/winit/blob/v0.30.13/src/platform_impl/linux/mod.rs).


```sh
rmk-status --list
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/status.sock"
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device
# In another terminal:
tmk-rmk --socket "$SOCKET"
rmk-status --socket "$SOCKET" --watch --waybar
# Optional clean local shutdown, no keyboard command:
rmk-status --socket "$SOCKET" --stop
```

Use the exact name and transport shown by discovery, not a guessed keyboard.
For BLE, first pair and connect using your OS Bluetooth settings; select the
actual advertised profile name (e.g. shortblock_2). The optional managed read-only owner follows USB↔BLE only after explicit physical identity enrollment; it cannot authorize an edit. The GUI offers start/reconnect for an existing enrollment without a terminal. No system-wide service or pairing changes.

Waybar sample config and CSS are in the installed release directory. Add
`"custom/rmk"` to your bar and point its exec to the shared status command
above. Set `"on-click": "$HOME/.local/bin/tmk-rmk"`; do not automatically
overwrite your existing bar or reload it during installation.

## Runtime and access

The archive records the actual minimum glibc from both built executables.
Other Linux architectures, musl/Alpine, macOS and Windows are not released.
On Arch/Omarchy, typical native runtime packages are `dbus`, `bluez`,
`libxkbcommon`, `libxkbcommon-x11`, `libglvnd`, `wayland`, `libx11`.
On other glibc distributions install the equivalent X11/Wayland/OpenGL and
BlueZ/DBus runtime packages if missing; nothing is installed with sudo.
The native client discovers only already-connected BLE devices exposing Rynk. Python3 is used by the small enrollment/service helper. The enabled follow owner requires a functioning systemd --user manager; without one the enrollment UI reports unavailable; direct read-only status CLI remains usable. A shadowed user unit or any systemd drop-ins are refused instead of starting/stopping a modified service. The helper checks the actual managed PID before graceful socket shutdown.

For USB permission errors, inspect the optional narrow rule using
`bash install.sh --print-udev-rule`. It is scoped to TMK's USB VID/PID
`4c4b:4643`, requires your explicit system permission and a replug.
Close competing configurator tabs rather than detaching HID drivers.

## Build/release

The native release CI builds both locked Rust crates from an exact source
revision on Linux x86-64, stages a regular-file tarball, inner/outer checksums,
metadata manifest, third-party dependency license inventory/shipped notices,
and installer. For the pinned native dependencies, the inventory includes byte-verified pinned upstream
license texts, including fonts and build-only dependencies. Three packages
(`custom_debug`, `custom_debug_derive`, and `hexf-parse`) have upstream Cargo
manifest license declarations but no standalone license text located at the
pinned commits; these are separately identified with source and canonical terms
references. This is attribution evidence, not a license-compliance guarantee.
Review any newly unresolved dependency before publishing. Release tags are separate from firmware:
`tmk-tools-vMAJOR.MINOR.PATCH`. Only tagging a reviewed main commit publishes
a versioned public release. Do not update the live website installer until
the exact pinned public asset and checksum can be downloaded without login.

## Software hooks

See [HOOKS.md](HOOKS.md) for version probes, JSON discovery/status/layout,
subscriptions and the safe shared owner boundary. Read-only defaults, no raw
key events or matrix capture. Live hardware operation needs validation on real
keyboards; CI uses mock and deliberately nonexistent selectors, never hardware
writes.


### Multiple enrolled boards (v0.2.0 experimental)

The existing `owner.json`, `status.sock`, and `tmk-rmk-owner.service` remain the **default** profile unchanged. Add another board in the desktop's Your Boards panel. Select its exact USB serial and already-paired BLE OS identity, confirm both are the same physical board, give it a label, and explicitly enroll/start/enable at login. New profiles use private `profiles/board-<id>.json`, independent `board-<id>.sock` and `tmk-rmk-owner@board-<id>.service` instances. Serial and canonical BLE identity are unique across all profiles. A same-name board is not automatically trusted. Starting a new profile installs the byte-identical packaged service template only if its destination is empty, never overwrites a user template. Selecting a board only detaches the viewer; all other owners remain running. Read-only is unchanged.

Pin a board in the native registry for Waybar. `tmk-rmk-owner waybar` follows the explicit pinned profile (legacy default if not changed), and `tmk-rmk-owner open-pinned` opens the same profile through the verified local helper, not a direct transport. Workbench can chart reported WPM and sleep telemetry locally while it is open.

For local agent/CLI use: `tmk-rmk-owner list`, `tmk-rmk-owner status --profile ID`, `start --profile ID`, `stop --profile ID` (temporary), `disable --profile ID` (stops and disables login), `pin --profile ID`. New enrollment requires `enroll --new --alias LABEL --device EXACT_PRODUCT --follow-serial SERIAL --ble-id JSON_ID --start`. Keep local identities private. The default commands without `--profile` are unchanged. Uninstall refuses to remove launchers if managed profile instances cannot be safely disabled or a foreign unit/template is in the way; private enrollment files are retained.

**Upgrading a running owner:** the installer deliberately leaves already-running read-only owners alone and does not change login enablement. A v0.1 owner may therefore continue using its old socket protocol until you explicitly restart that selected owner. In the current desktop, select the saved board and click **Restart selected owner** to load the new backend. The helper verifies the exact saved profile, product, serial, socket and managed systemd PID; it refuses a mismatched or foreign socket and does not restart other owners. A stopped owner still requires the separate **Start & enable at login** action. The pinned Waybar viewer needs the v0.2 owner protocol. No automatic firmware or keyboard writes.


## TMK CLI

Once the v0.3.3 candidate is published and the website bootstrap points at it, install using the instructions above. v0.3.2 remains available for exact rollback. Existing v0.3.1 has no `tmk`; `tmk-rmk` is the old GUI launcher. After upgrading, it remains compatible, including `tmk-rmk --help`.

```sh
tmk --help
tmk gui
tmk devices
tmk status --profile ID --json
tmk tui --profile ID
tmk doctor
tmk update --check
tmk update
tmk rollback
tmk restart --profile ID
tmk uninstall
```

`tmk update` finds the newest stable tools release and asks for confirmation; use `tmk update --version vX.Y.Z` to install an exact newer version, or `--yes` to approve only that operation in automation. `tmk upgrade --version ...` remains compatible. `tmk rollback` defaults to the newest older installed release and verifies its exact public archive again (network required); use `--version` to choose another cached release. Rolling back to v0.3.1 removes the owned `tmk` launcher, restoring `tmk-rmk`. No older pre-CLI rollback is supported. Never downgrade implicitly.

Both update and rollback preserve enrollment, preferences and running services. Relaunch Workbench after switching versions; when ready, explicitly restart the selected read-only owner using Workbench or `tmk restart --profile ID`. This does not change login enablement or stop another board. `tmk uninstall` removes managed launchers and services after confirmation; it retains enrollment, settings and release cache. Management executes the checksum-verified local installer with a current-version lease; it does not execute a new remote shell script. A package checksum supplies integrity, not an independent publisher signature.

Workbench asynchronously checks for stable tools releases no more than once per day per installed version, caching attempts (including offline failures) in the XDG cache. Set `TMK_NO_UPDATE_CHECK=1` in your launch environment to disable automatic checks. The Updates panel can check manually. Nothing installs automatically; no firmware downloads or flashes, and no update network requests from owner status or Waybar polling.

Commands use concise help when no command is supplied, conventional help and error exit codes, human output in terminals and stable JSON with `--json`. Color respects `NO_COLOR`, noninteractive pipes and dumb terminals. `tmk tui` is an optional live status view; Ctrl-C closes only the viewer. Generate shell completions in your preferred configuration directory, for example:

```fish
mkdir -p ~/.config/fish/completions
tmk completions fish > ~/.config/fish/completions/tmk.fish
```

```bash
source <(tmk completions bash)
```

For Zsh, save `tmk completions zsh` to `_tmk` in a directory in `fpath` before running `compinit`.

See [UNIFIED-CLI.md](UNIFIED-CLI.md) for capabilities and protocol safety boundaries. No raw keypress capture or automatic keyboard changes.

The Workbench also provides approximate session activity and local WPM history. Use `tmk --skill` for the installed CLI's generated agent contract.
