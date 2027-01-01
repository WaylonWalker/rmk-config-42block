# Desktop and gaming integration qualification plan

## Current, verified boundaries

This Linux panel is a read-only subscriber to enrolled owner telemetry. It does
not create another device connection. It uses the same stable profile IDs
for local selection, displayed WPM and raw Bluetooth slot names. Its local
slot aliases do not change pairing, the advertised name or firmware memory.
Following typing is deliberately opt-in and approximate (increasing WPM,
not a key event). Use `benchmark_latency.py` for a synthetic FIFO-to-panel
NDJSON latency measurement; it excludes HID, BLE, physical keyboard, owner
server transport, compositor rendering and display latency.

The native QtQuick indicator/control components can be instantiated and
tested with a synthetic model using the Qt test runtime. Actual Quickshell
shell/process/IPC and Waybar/compositor behavior still require real desktop
qualification. No mandatory Qt or Quickshell dependency is introduced.

The existing main native package is Linux x86_64. Its paired owner uses
systemd user services and Linux AF_UNIX peer identity/security; the v0.4
beta status implementation's shared module uses Unix filesystem semantics
and Linux process identity. Workbench has non-Linux direct-viewer branches,
but this is not a portable managed owner. Separate build-only native
Mac/Windows probes must verify matching host and desktop binaries before
even claiming direct-viewer availability. No GUI, USB, BLE or tray claim
follows from a successful native compile.

## Cross-platform tray

Prefer a small Rust-native tray client, not an Electron/WebView runtime.
[tray-icon](https://github.com/tauri-apps/tray-icon) supports desktop OS
tray backends: Windows and Linux need the relevant event loop on the tray
thread; macOS needs its event loop on the main thread. Its Linux backend
adds GTK3 and AppIndicator; keep it optional rather than forcing these
dependencies on existing GNOME/KDE/Waybar users. macOS can use
[NSStatusBar/NSStatusItem](https://developer.apple.com/documentation/appkit/nsstatusbar/system);
Windows has its [notification area API](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area).

Before tray work, qualify a per-user owner protocol adapter on Windows
(local named pipe with restricted ACL/peer identity and session fencing)
and macOS (private per-user Unix IPC with platform-appropriate peer
credentials and launchd agent). Same read-only telemetry vocabulary and
stop/identity semantics; do not substitute localhost TCP or launch a
second HID connection from the tray. Tray menus select among enrolled
boards, show per-board battery/WPM/slot and launch Workbench by explicit
identity. Commands that mutate firmware remain disabled until the owner
advertises an independently verified authorized capability. No OS-wide key
hooks. Event-loop wake on owner update; no arbitrary user shell commands.

Portable build probes: use explicit native Rust target triples (Windows
`x86_64-pc-windows-msvc` and macOS `aarch64-apple-darwin` initially), locked
host/viewer builds, native smoke checks, exact source/checksums, and
separate artifact names. Native GUI render, code signing/notarization,
driver/access permissions, BLE bonding behaviors and packaging/uninstall
are distinct release gates. Add Intel macOS and Windows ARM only after
actual runners and their dependency support are verified.

## Steam Deck / Bazzite

[Decky Loader's official plugin template](https://github.com/SteamDeckHomebrew/decky-plugin-template)
uses a Quick Access UI and optional backend. A TMK plugin is plausible,
but the Decky environment/backend lifecycle, privilege boundary, SteamOS
updates, Gamescope and controller focus need actual tests.

The plugin must not open HID or call a mutable user-controlled script as a
privileged backend. Prefer an independently installed unprivileged per-user
TMK owner/bridge that exports only bounded redacted read-only telemetry;
authenticate the socket peer and bind each request to exact enrolled
profile/session. If the Decky privilege context cannot safely consume
that user service, fail closed and show unavailable. No implicit privilege
drop based on an environment variable and no root-managed user dotfiles.
Persist only selected UI preferences, keep owner enrollment separate.
Use the official template's pinned build dependencies, test controller
navigation and menu lifecycle on actual SteamOS hardware, and keep
persistent in-game Gamescope overlay experimental. No in-game firmware
flash in the initial plugin.

## Device switch semantics (Rynk 0.4)

Exact pinned RMK c803cdf737f6f0b3395a7a0021434176a7009082
[protocol documentation](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/docs/docs/main/docs/development/rynk_protocol.md)
defines host slots 0..num_ble_profiles, optional dongle index, and
SwitchBleProfile (0x0704). It keeps the bond and does not require firmware
unlock. Acceptance is not observation: watch ConnectionChange or verify
exact fresh readback. The command may close its own BLE request link,
so a lost response is unknown and must not be retried blindly.
SetDefaultLayer changes the persistent default; it is not a command for
temporary active layer selection. The current panel stays read-only.

An intentionally conservative future initial owner path should allow
only verified USB control transport (separate from USB/BLE input
preference), exact identity and owner/session checks, fresh capability and
connection evidence, explicit slot authorization and a once-only token.
No automatic switching on a WPM change, selection change or popup opening.
Require same-session accepted-and-observed evidence and keep unknown on
lost acknowledgement or disconnect. Physical USB/BLE handoff and bond
retention qualification precede write enablement.
