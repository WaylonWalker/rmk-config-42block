# Tickle My Keys · native RMK tools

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
switches one current symlink. Unknown modified cached files are refused.

## Launch and connect

Open **Tickle My Keys · RMK Workbench** from your desktop application menu, or:

```sh
~/.local/bin/tmk-rmk
```

The launcher uses an already-running standard shared owner socket, or starts the
read-only direct viewer if none exists. To use a different explicitly selected
owner socket, set `TMK_RMK_SOCKET=/absolute/path/to/socket`. An unavailable socket
does not silently switch devices. The installer does not start a daemon, scan
or auto-enroll devices by itself. If the backend and Waybar both claim USB
directly, stop that monitor first or use a shared owner (below).

```sh
rmk-status --list
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/status.sock"
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device
# In another terminal:
tmk-rmk
rmk-status --socket "$SOCKET" --watch --waybar
# Optional clean local shutdown, no keyboard command:
rmk-status --socket "$SOCKET" --stop
```

Use the exact name and transport shown by discovery, not a guessed keyboard.
For BLE, first pair and connect using your OS Bluetooth settings; select the
actual advertised profile name (e.g. shortblock_2). A dedicated owner for
automatic USB↔BLE following needs explicit physical identity enrollment and
is not automatically installed by this release packaging.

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
The native client discovers only already-connected BLE devices exposing Rynk.

For USB permission errors, inspect the optional narrow rule using
`bash install.sh --print-udev-rule`. It is scoped to TMK's USB VID/PID
`4c4b:4643`, requires your explicit system permission and a replug.
Close competing configurator tabs rather than detaching HID drivers.

## Build/release

The native release CI builds both locked Rust crates from an exact source
revision on Linux x86-64, stages a regular-file tarball, inner/outer checksums,
metadata manifest and installer. Release tags are separate from firmware:
`tmk-tools-vMAJOR.MINOR.PATCH`. Only tagging a reviewed main commit publishes
an immutable public release. Do not update the live website installer until
the exact pinned public asset and checksum can be downloaded without login.

## Software hooks

See [HOOKS.md](HOOKS.md) for version probes, JSON discovery/status/layout,
subscriptions and the safe shared owner boundary. Read-only defaults, no raw
key events or matrix capture. Live hardware operation needs validation on real
keyboards; CI uses mock and deliberately nonexistent selectors, never hardware
writes.
