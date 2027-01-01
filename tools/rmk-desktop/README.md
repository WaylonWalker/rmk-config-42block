# TMK Device Workbench
Native Rust / egui desktop client for RMK + Rynk. Linux Wayland or X11. No webview, no browser, no raw key capture. This first version is deliberately **read-only**: no keymap mutation, profile switch, reboot, unlock, or firmware writes.

## Offline browser demo

The browser edition is a separate eframe/WASM build that reuses the native
keyboard geometry, verified silhouette matching, search, rounded key drawing,
and layer presentation. It runs on a bundled synthetic 42-key fixture only;
it has no browser device transport. Build and protocol notes are in
[`WASM-AND-WEBHID.md`](WASM-AND-WEBHID.md).

## Run
Use Rust stable and the native host build of the adjacent rmk-status tool (2026-12-28 main, exact-device and layout support at commit b410220 or later; shared mode requires 3770ffd or later). From this folder:
    cargo +stable build --locked --release
    ./target/x86_64-unknown-linux-gnu/release/rmk-desktop --backend /absolute/path/to/rmk-status

Or put rmk-status on PATH; RMK_STATUS_BIN is also accepted. Linux build dependencies: pkg-config, libxkbcommon-dev, libgl1-mesa-dev, libwayland-dev, libx11-dev. Enable a real Wayland or X11 desktop to run.

Stop the existing Waybar rmk-status watcher before connecting a USB device here: the vendor HID interface is exclusive. The app owns one worker and one backend watcher at a time; discovery/selection stops and reaps the old watcher, reads layout in a bounded one-shot session, then starts the status stream. Close/disconnect reaps the monitor. This avoids repeated USB polling or concurrent USB claims within the app. For simultaneous Waybar and desktop, use the shared session below instead of direct mode.

The device list is discovered, not a fixture. Duplicate exact names on the same transport are not selectable because the current CLI cannot distinguish them. BLE uses the exact selected advertising name with numeric profile suffix; product identity from telemetry is checked against it. Profile labels are zero-based (BT0). Unknown status values show dashes; disconnected status is not represented as live. Layout/keymap comes from the actual device response, and is shown only while connected; no fabricated keys. Layout preview is read at connection, not a firmware edit or live keypress visualization. Common HID/layer/tap-hold faces are derived from typed Rynk actions; hover a key for its exact reported debug label and serialized action; click a layer to view that layer locally. Re-read layout explicitly stops the old monitor, refreshes the snapshot and starts the same exact selected watcher. If the device reconnects automatically, the previous layout is labeled stale until re-read. The desktop requires the backend --exact-device guard; older backends report an error rather than falling back to another device.

## First setup (installed app)
Pair/connect the keyboard in your system Bluetooth settings. The app lists already-connected compatible Rynk Bluetooth devices, not arbitrary keyboards or names. For the first board, select its exact Bluetooth entry (when more than one appears) and click **Use Bluetooth now** to read layout/status without USB. The temporary session checks the current local owner registry and holds the same runtime identity leases as the registered owner. First discovery reserves the paired BLE OS identity and reads only device identity before the serial is known; a conflicting serial lease stops further reads. The following watch reserves the exact learned serial and BLE identity before connecting and checks firmware product and serial again. The session stops on disconnect or mismatch, creates no profile, background service, pairing or write authorization, and does not claim exclusivity against unrelated legacy clients.

For automatic USB/Bluetooth switching and Waybar, leave Bluetooth connected, attach USB once, scan, select both entries, and confirm they refer to the same physical board. Only **Enroll, start & enable at login** creates the read-only owner. After the verified owner goes live, USB can be unplugged. Existing enrolled boards are selected from Your boards; use Add another board and USB association for additional boards. The temporary first-setup session does not claim a device when any registered owner exists. More than one same-label Bluetooth entry is distinguished by OS identity, never by name alone. Ambiguous identities are refused. Actual physical device behavior remains to be tested.

## Share the keyboard with Waybar

Start one explicit owner with the exact device name from `rmk-status --list`:
```sh
SOCKET="$XDG_RUNTIME_DIR/tmk-rmk/status.sock"
rmk-status --serve --socket "$SOCKET" --transport usb --device shortblock --exact-device
# OR, with the keyboard already paired/connected over Bluetooth:
rmk-status --serve --socket "$SOCKET" --transport ble --device shortblock_1 --exact-device
```
Choose only one of those owner commands, using the exact name from `--list`. The desktop and Waybar use the same socket regardless of transport; neither opens USB or BLE. Run the desktop and Waybar as subscribers in separate processes:
```sh
rmk-desktop --backend /absolute/path/to/rmk-status --socket "$SOCKET"
rmk-status --socket "$SOCKET" --watch --waybar
```
The desktop displays the owner's actual reported device and layout. It never scans,
claims USB/BLE, starts or stops the owner, or falls back to direct mode. If the
owner is unavailable, use Reconnect to owner after starting it. Re-read layout
refreshes the viewer without interrupting other subscribers. Disconnect viewer
or close the window only detaches the viewer; stop the owner explicitly with
`rmk-status --socket "$SOCKET" --stop`. Use one owner per physical keyboard.

### One-click Waybar manager

Install both matching binaries into `~/.local/bin`, then start the owner once
using the exact device selection shown above. Copy the adjacent
`tools/rmk-status/waybar.jsonc` module named `custom/rmk` into your Waybar config.
Its status process and left-click launch use the exact same owner socket. The launcher uses `flock` (util-linux) to allow one Waybar-launched manager at a time; if already open, switch to its existing window with your window manager. It does not claim to raise the window automatically.

```jsonc
"exec": "$HOME/.local/bin/rmk-status --socket \"$XDG_RUNTIME_DIR/tmk-rmk/status.sock\" --watch --waybar",
"on-click": "flock -n -o \"$XDG_RUNTIME_DIR/tmk-rmk-viewer.lock\" \"$HOME/.local/bin/rmk-desktop\" --backend \"$HOME/.local/bin/rmk-status\" --socket \"$XDG_RUNTIME_DIR/tmk-rmk/status.sock\""
```

The legacy direct monitor is available as `custom/rmk-direct`; do not start it
for a keyboard already owned by the shared process. No second USB claim or
firmware flash is necessary.

## Find any binding across layers

Ctrl+F focuses global key search. Query by action/key face, layer name or
number, aliases (return, spacebar, escape, control, super), modifier combos
(e.g. `ctrl+a`) or matrix position. Combine terms:
`layer:symbols key:enter`, `layer:8`, `row:3 col:4`.
Results group by layer and include actual action label and coordinates. Numeric layer selectors are exact; Ctrl+A searches a real modified key action, not a tap/hold with Ctrl on hold. Search stays visible while moving through the keyboard; all matching entries remain scrollable. Arrow
keys navigate, Enter or click jumps to the exact physical key and previews its
layer locally; a selected key is outlined and its raw binding remains visible.
Esc or Clear empties the search. Only positions present in the selected live
layout appear; unused matrix cells are excluded. No typing data is captured and
no keyboard action, active layer change or configuration write is sent.
Hovering a result moves the minimap focus and highlights its board position;
clicking or pressing Enter still jumps to the source layer.

Search `layer` to list layer-access keys, `to:symbols` / `access:1` to find
keys that enter a destination layer, or `layer:symbols` to include both keys on
that layer and keys that enter it. `M01` is accepted as a visual alias for
`MO1`. Access results say which layer they open, and the selected key is shown
on a board minimap. The layer preview also has a **Find keys to L#** action.

## Layer training

Select a search result to ask the installed `tmk find --paths --json` planner
for routes from the selected owner's reported default layer. The training card
shows ordered physical holds, taps, target action and reverse releases; numbered
badges mark the same coordinates on the real returned keyboard geometry. Select
another numbered route to compare bounded alternatives. A TapHold target has
explicit Tap and Hold branch controls when the binding itself does not identify
one branch. Direct macro triggers are shown as target keypresses; macro bodies
and layer changes inside macros are not expanded.

The planner models pinned RMK semantics: `LayerToggle` changes state on key
release, `LayerToggleOnly` clears other persistent layers except the default,
and `OneShotLayer` stays armed across layer setup keys. The target action must
happen before its configured timeout; the owner does not expose that timeout.
Mixed one-shot/toggle routes are not expanded. One-shot timing and TapHold thresholds make these candidates
conditional. Unsupported actions remain unknown; `not_found_within_model`
means only that the bounded model found no route. Routes are never marked
physically verified, and TMK does not synthesize presses. The optional floating
overlay follows the owner-reported active layer and reads no keypresses.

Agent callers use `tmk schema --json` to check `find` and its optional `--paths`
and `--gesture` flags. `tmk find ... --paths --json` retains `access_path` for
existing consumers and adds `access_paths` for up to three alternatives per
match. The full route contract and pinned RMK semantics are documented in
[`LAYER-TRAINING.md`](LAYER-TRAINING.md).

## Layer activity

The in-session activity card separates layer time sampled while typing, idle,
or with unknown activity status. Typing and idle are inferred from the owner’s
reported WPM and sleep state; the viewer still does not collect keypresses.
Only short intervals between status observations are attributed, so long
disconnects or stalls are excluded. The summary is an estimate of time on the
reported layer, not a switch count or per-key heat map.

## Verification
Unit tests cover schema, zero profile and WPM, matrix/layer indexing, exact device/transport identity, geometry rotation, a test-only 42-key fixture derived from the authored source layout, capture cancellation and serial layout/monitor lifecycle with an explicitly fake test backend. Tests also verify shared viewer only invokes socket layout/watch commands, never direct claims or owner stop. CI builds native binaries and captures Xvfb screenshots with real no-device backends. Separate explicitly labeled CI fixtures exercise search and route training against source-derived 42-key geometry and synthetic bindings, never live hardware.


### Enrolled transport follow

Connect the desktop to the existing enrolled owner's socket. The viewer watches first, accepts transport changes only for the same nonempty owner identity with advancing session generation, and discards the prior layout, keymap, search index and selection on disconnect or generation change. It requests a fresh layout through that same socket, never directly claims USB/BLE, and rejects an identity mismatch or regressing generation. Legacy owners without enrollment identity retain strict product/transport matching. All operations remain read-only.

When the packaged `tmk-rmk-owner` helper is installed beside `rmk-status` (or available on an absolute PATH entry), launch the desktop without `--socket`. It checks the local owner's configuration. If already configured and active, it opens only that socket and verifies the configured serial and product even on the first status event. If unconfigured, connect your existing Bluetooth profile and USB, scan, select one exact USB serial and already-paired Bluetooth OS ID, confirm they belong to the same physical keyboard, and choose **Enroll & start read-only owner**. That explicitly asks the installed helper to validate fresh discovery, persist the local enrollment and start/enable the user service. No implicit pairing, device trust, keymap writes, shell interpolation, or direct fallback occurs. Existing configurations are not overwritten from this screen. If the helper is not installed, the existing standalone explicit direct/`--socket` modes remain available. Systemd helper installation is provided separately by the host package.


### Board registry (v0.2.0 experimental)

With the matching installed owner helper, Your Boards lists explicitly enrolled labels and last checked owner-service state. Select a board to open its independently verified private socket. Adding another board uses the same USB + paired BLE physical confirmation, with a label; disconnecting or switching the viewer never stops other owners. The selected board has its actual USB/BLE link shown in live status; other rows show service state, not assumed device connectivity. Pin a board to select it for Waybar and default app launch. `tmk-rmk --profile ID` requests an exact saved profile (validated via the helper); it cannot combine with `--socket`. Existing explicit socket and standalone direct modes remain available without the installed helper, but a requested profile never falls back to a direct claim. No automatic writes or activity-based switching.

After upgrading, an existing read-only owner is not interrupted automatically. **Restart selected owner** explicitly restarts only the verified selected profile to load the newly installed backend, preserving login enablement and other owners. If stopped, use the separately labeled **Start & enable at login**. A v0.1 owner lacks the new pinned Waybar protocol until restarted.

## Typing practice and WPM history

Choose **Practice** to type a short passage with live WPM and accuracy. Workbench
highlights matching bindings on the displayed layer from text entered in the
practice field. This is a binding preview. The browser uses its synthetic keymap
for practice. The desktop uses the current layout and its reported layer.

Choose **WPM history** to see owner-reported typing speed for the selected
keyboard. Use **5 min**, **Hour**, **Day**, or **Week**, drag across the chart, or
enter a range under **Select time window**. **Include idle** counts reported
idle and sleep as zero WPM. Disconnects, missing telemetry, and long sampling
gaps remain gaps in either mode.

The desktop records five-second WPM aggregates while Workbench is open. It
keeps up to a week available per verified board under
`$XDG_STATE_HOME/tmk-workbench/wpm-v1` (default `~/.local/state/tmk-workbench/wpm-v1`).
Legacy connections without a verified identity have session-only history.
Saved aggregates contain timestamps, duration and WPM totals. Practice text is
cleared when you leave practice and is never added to history.

## Experimental guarded single-key editor (Linux USB source build)

Choose **Edit access** in the header, key inspector, or session details for
the current blocker and the next step. The enrolled owner supports browsing on
USB and Bluetooth. For editing, use a separately started identity-bound USB
owner and matching source builds of the backend and desktop. Verify the exact
product and non-default Rynk serial on a spare keyboard. If its enrolled owner
is running, temporarily stop only that board’s profile with
`tmk-rmk-owner stop --profile PROFILE_ID`. The guide offers the selected
profile's command when available. Run the source-built backend in a terminal:

```sh
rmk-status --serve --socket "$XDG_RUNTIME_DIR/tmk-rmk/edit.sock" \
  --allow-key-edits --exact-device --transport usb \
  --device 'EXACT_PRODUCT' --bound-edit-serial 'rynk:EXACT_SERIAL'
```

Then open the matching desktop with the explicit socket:

```sh
rmk-desktop --socket "$XDG_RUNTIME_DIR/tmk-rmk/edit.sock"
```

Pick an ordinary physical key on the default layout and the layer you want to
edit. Choose **Edit this key**, pick the replacement, and choose **Check change**.
Review the diff, choose **Confirm & hold keys**, then hold the two highlighted
physical keys together. The owner checks the change, reads it back and verifies
the relock. If interrupted, re-read the same verified board and lock before
attempting another edit. The physical challenge keys themselves are protected.
CI exercises this path with a synthetic owner.
