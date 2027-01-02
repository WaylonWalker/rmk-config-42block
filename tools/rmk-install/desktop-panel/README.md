# TMK desktop panel (opt-in Linux candidate)

## Why the original Waybar shows one board

Source inspected: `WaylonWalker/rmk-config-42block@dd0e7b6e3320a84fa122b19c8cd26c4d422a6ffb`.
The shipped `tools/rmk-status/waybar.jsonc` invokes
`tmk-rmk-owner waybar`, which runs `pinned_waybar` / `find_selected` in
`tools/rmk-install/tmk-rmk-owner`. It opens exactly one verified
`watch-waybar-profile` stream. The owner registry already supports up to eight
explicit enrollment profiles; a connected but unenrolled physical device is
not automatically authorized. Workbench already has “Add another board” and
“Pin in Waybar” in `tools/rmk-desktop/src/main.rs`. Thus a single bar item is
expected even when two owners are running. We have not inspected the user's
live hardware or local registry: the other board could also be unenrolled,
stopped, missing a valid distinct serial/BLE identity, or unavailable.

Before using the panel, open Workbench, use Add another board, perform its
physical enrollment steps and start each owner. On the stock v0.3.1 bar,
Pin in Waybar changes which single board appears. This opt-in multi-device
panel now also supports the existing v0.3.1 public owner command. Never
launch a second direct status monitor to work around this.

## Requirements

Linux user session, Python 3.10+, and existing managed TMK owner services.

- **v0.3.1:** the panel detects the public `waybar --profile ID` status
  command and uses it as an opaque, already identity-checked display stream.
  It lists all enrolled boards, cycles selection/density, opens the selected
  Workbench, and shows firmware-provided WPM/BT/layer in the original
  formatted text. Compact mode shows just the connected count; medium and
  large display the legacy status text. Fields and WPM following are not
  supported because the old stream is not structured. No firmware upgrade
  is required for this compatibility path.
- **Newer candidate:** uses `telemetry --profile ID --watch` when advertised.
  Structured fields and optional WPM following are enabled. If that advertised
  command fails its capability probe, the panel refuses to silently fall
  back to an older stream.

The helper's mode is probed at panel startup; reload the panel after upgrading
TMK. Do not mix package binaries or replace the installed owner manually:
use a reviewed matching package. No additional HID access, no root, no
auto-enrollment/pairing, no owner start/stop/restart, no key logging.

```sh
# In this folder from the reviewed candidate checkout:
./install-panel --dry-run
./install-panel
~/.local/bin/tmk-panel doctor
~/.local/bin/tmk-panel doctor --discover
~/.local/bin/tmk-panel watch --format json
```

Doctor reports the detected mode (structured, legacy-display, or unavailable),
enrolled profile IDs and active state; explicit --discover
also performs the existing inert Rynk enumeration (not a connection claim),
matching USB endpoints by exact enrolled serial before redacting serials.
BLE advertisements are reported as unverified, never merged by name. An
endpoint is not a physical-board count; USB and BLE can represent one board.
The panel counts distinct enrolled profiles with live verified status only.

The installer creates a standalone executable at ~/.local/bin/tmk-panel
and copies sample files to ${XDG_DATA_HOME:-~/.local/share}/ticklemykeys/desktop-panel.
It refuses differing existing files or destination symlinks, provides a dry
run, and rolls back newly created files on failure. Existing user Waybar,
Quickshell, Omarchy, systemd, theme and TMK enrollment files are untouched.
To upgrade from either exact published optional panel archive (72c842c2f0c1 or 0e4feeb19456),
extract this new reviewed archive, verify SHA256SUMS and preview:

```sh
./install-panel --upgrade-reviewed --dry-run
./install-panel --upgrade-reviewed
```

This accepts only the complete byte-matched previous managed payload, or
reports already installed. It refuses modified files, destination links,
unexpected permissions, and partial installations. It retains a versioned
backup of all seven prior assets outside the active directory and verifies
every exchanged file. It does not edit any bar configuration, preference or
service. Before a real upgrade, stop the exact standalone TMK Quickshell
instance if running (not any existing desktop or other Quickshell shell):

```sh
panel_dir="${XDG_DATA_HOME:-$HOME/.local/share}/ticklemykeys/desktop-panel/quickshell"
qs -p "$panel_dir/shell.qml" list
# Only if that exact standalone instance exists:
qs -p "$panel_dir/shell.qml" kill
```

No automatic process stopping or reloading. Reopen with the reviewed new
helper afterwards. To restore only the exact previous optional payload,
using the same new archive:

```sh
./install-panel --rollback-reviewed --dry-run
./install-panel --rollback-reviewed
```

If this same candidate has both older releases backed up, rollback refuses to
choose automatically. Specify the exact one you want to restore, first previewing:

```sh
./install-panel --rollback-reviewed --from-release 0e4feeb19456 --dry-run
./install-panel --rollback-reviewed --from-release 0e4feeb19456
```

A later edit is never silently reverted. Keep the backup and this archive.
Remove only those reviewed installed files if desired; preferences are
private at ${XDG_CONFIG_HOME:-~/.config}/ticklemykeys/desktop-panel/settings.json.
Leave other TMK configuration alone. This is a standalone opt-in candidate,
not automatically included in the official release installer.

## Waybar (Omarchy/Hyprland)

Preview a merge without editing your config (substitute your actual config path):

```sh
tmk-panel waybar-plan --config ~/.config/waybar/config.jsonc --position right
```

Running `tmk-panel waybar-plan` without a path lists standard user config candidates; it does not prove which config is active. Confirm the actual running desktop bar first. If there is no Waybar process or config, this command is not your integration path.

For a simple single-object config, review the exact preview (including SHA256) and explicitly apply to the real file path:

```sh
tmk-panel waybar-apply --config ~/.config/waybar/config.jsonc --position right --sha256 YOUR_REVIEWED_SHA256
```

The helper creates an exclusive backup, changes only the module and array,
validates the parsed result against the expected semantics and preserves
unrelated JSONC bytes, then atomically replaces the reviewed file. It
refuses symlinks, shared hardlinks, differing existing modules, changes
since preview, and ambiguous configurations. No reload or service action
occurs; inspect the result and reload normally. For symlinks explicitly
preview the resolved real file after checking its intended use. Manual
merge remains an option for all supported and unsupported config forms.
Merge the installed waybar.jsonc module into your actual Waybar config and
add `"custom/tmk"` to your chosen modules array, removing `custom/rmk` from
that array to avoid showing two indicators. Merge the optional small CSS
snippet only if desired; no theme edits required. Reload through your normal
desktop mechanism after reviewing the change. Use the exact active config
location, since distributions can use includes and symlinks. Do not reset
Omarchy's configuration. See
[Waybar custom module manual](https://manpages.ubuntu.com/manpages/noble/man5/waybar-custom.5.html).

- Left click opens/toggles the Quickshell popup, or opens Workbench when Quickshell is absent. Right click opens Workbench for the selected ID.
- Middle click cycles small / medium / large without restarting the stream.
- Scroll up/down cycles enrolled profile IDs (including offline boards).
- Hover lists all boards, live telemetry and selected board.
- Structured mode: small = count + selected fields; medium = name +
  selected fields; large = name and all available fields. Legacy mode:
  small = count; medium and large = full existing formatted status text.
  No custom fixed bar height.
- Field preferences apply in small and medium; large deliberately adds all
  fields. BT numbers are raw **zero-based** firmware indices, not the
  one-based advertisement suffix. Unknown telemetry is shown as unknown.
- Selecting a device only changes the panel preference; it does not switch
  host transport, firmware layer or the existing Workbench pin.

```sh
tmk-panel select board-0123456789ab  # substitute actual ID from doctor / tmk devices
tmk-panel next
tmk-panel density medium
# These next preference commands require structured telemetry:
tmk-panel fields wpm bt layer
tmk-panel fields                   # icon/count only in small
tmk-panel follow on
tmk-panel follow off
```

Local Bluetooth slot display names are scoped to an **exact enrolled board ID** and zero-based slot number:

```sh
tmk-panel bt-name --profile board-0123456789ab 0 --name "Steam Deck"
tmk-panel bt-name --profile board-0123456789ab 0 --clear
```

The local alias appears alongside the raw numeric slot in Waybar and the
Quickshell controls. It does not rename the Bluetooth advertisement, change
the active host, or write firmware. Names are private local preferences bound to the current enrolled identity, not inherited when that profile is re-enrolled. They are not
synchronized across machines. A future on-device passport would be separate.
The editor uses the selected connected board and captured slot; if the active
selection changes while editing, save and clear are disabled. Existing
preference files migrate in memory on read and are written only on an
explicit preference action.

Manual select/scroll disables follow. Follow uses only an increase in the
same live session's aggregate firmware WPM, not raw key event, and cannot
detect typing at a constant WPM or reliably determine the actual last key.
It ignores initial snapshots, decay and generation changes. The last
inferred panel selection is stored so click actions and different panels
agree. If an explicitly selected device goes offline it stays selected;
live values disappear immediately rather than silently targeting another
device. The default fallback is the existing owner pin, then sorted ID.

## Optional Quickshell standalone or reusable components

Use an existing Quickshell installation (documented 0.2-style Process /
SplitParser / IpcHandler / PanelWindow APIs). With the optional files installed:

```sh
tmk-panel popup --show  # launch/show explicitly
tmk-panel popup         # toggle if already running
tmk-panel popup --close # close without launching
```

The helper addresses the exact installed shell path. If it is absent it uses
Quickshell's no-duplicate daemon launch, then retries an idempotent show.
The raw shell is hidden by default for opt-in autostart. On older panel
packages these helper commands do not exist; install only a reviewed matching
package, never overwrite differing installed files manually.

The updated Waybar sample has the popup on left click and Workbench on right click. No Quickshell install or autostart is required. Do not run this as a replacement
for your entire existing Quickshell/Omarchy shell. Add to autostart only after
validating it on your desktop. No compositor or Waybar is required for the
JSON stream itself. In a native Quickshell setup import the local directory
containing the QML:

```qml
TmkModel { id: tmkState }
TmkIndicator { tmkModel: tmkState; onOpenRequested: /* toggle your popup */ {} }
TmkControl { model: tmkState } // content of your own panel/popup
```

The example shell uses a non-reserving top-right window with a 150 ms fade, a visible Close button and Escape when focused. Keyboard focus is on demand only while open; it never requests exclusive focus. A reusable TmkControl stays without a close button unless `showClose: true` is requested by the embedding shell.
The controls explicitly color every visible surface and text role for readable contrast. They follow the same local Workbench theme preference; on Omarchy the exact active theme palette is used, otherwise Qt system colors. The shared embedded catalog is tested against the canonical source registry. Waybar/embedded bar text remains host-colored rather than forcing a terminal or desktop palette. The controls offer board selection, fields,
size (S/M/L), follow and Workbench launch. Named Bluetooth slots display their local name; unnamed slots retain the numeric BT index. Compact typing status uses lowercase `wpm`. Standalone and Waybar can run together,
but each creates its own read-only subscriber per active profile. Reuse one
TmkModel in a native shell rather than creating one per widget. QML calls
argument-vector commands only; labels are rendered as plain text. Quickshell
is optional and no Qt dependency is added to TMK packages.

Quickshell API references:
[Process](https://quickshell.org/docs/v0.2.0/types/Quickshell.Io/Process/),
[SplitParser](https://quickshell.org/docs/v0.2.1/types/Quickshell.Io/SplitParser/),
[IpcHandler](https://quickshell.org/docs/v0.2.1/types/Quickshell.Io/IpcHandler/),
[PanelWindow](https://quickshell.org/docs/v0.2.0/types/Quickshell/PanelWindow/).

## Security and capability boundary

The adapter uses the owner helper's public list and telemetry commands
(or its public Waybar stream in legacy-display mode). The helper itself
validates the private socket, exact managed service MainPID and SO_PEERCRED,
and the enrolled product + protocol serial. The adapter validates profile
IDs, device names, schema, generation and numeric ranges in structured mode.
For legacy mode the class and safely escaped opaque status text are checked;
individual fields never get reconstructed from a display string. Legacy
tooltip/error details are not forwarded. Enrollment identities stay
internal and are compared at registry refresh: changing the serial of a
profile invalidates its prior subscriber, even with a matching product/name.
Legacy helper streams validate the enrollment at attach; re-enrollment
detection is bounded by registry refresh (15 s), or earlier subscriber loss.
 No direct transport or firmware request can be made by this
adapter. It consumes owner-published change streams; registry refresh runs
every 15 s, preference checks every 250 ms, and disconnected watchers retry
every 3 seconds. No polling of the keyboard by the adapter. On subscriber
loss, clear live telemetry; do not replay last live readings. Local display
preferences use private atomic files and a lock.

Current firmware pin:
[RMK 357ec559 command definitions](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk-types/src/protocol/rynk/command.rs)
and [protocol documentation](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/docs/docs/main/docs/development/rynk_protocol.md).
It has SwitchBleProfile (0x0704, no firmware unlock), SetDefaultLayer
(0x0104, can require physical unlock), and GetCurrentLayer (read).
The managed auto-follow owner deliberately has **no write dispatch** for
these controls; its native socket accepts read-only requests and only
separate manually opted-in guarded edit owners may write a single allowed
key. Default layer is not momentary active layer. Neither Write nor Clear
BLE nor unlock are supported by this panel; capabilities explicitly false.
No switch is performed by tricking a key press or opening another Rynk link.

Future guarded switch PR: add exact selected profile/serial/generation and
fresh verified capability-and-target checks on the same owner; explicitly
opt in to live device actions separate from edit permission; confirm exact
destination, never automatically retry when BLE may disconnect itself,
distinguish accepted/observed/unknown; use firmware physical gate as needed
for persistent default layer and do not unlock on behalf of the user. Test
reconnect, USB/BLE race and pairing retention on real boards before enabling.
Persistent device-level Bluetooth names and hardware metadata are a separate
firmware schema migration; the UI's aliases are local display names only.

## Verification and limitations

```sh
python3 -m unittest -v test_panel
python3 benchmark_idle.py
```

Twelve local Python tests passed including two same-product live mock
profile streams in both structured and legacy modes, stable exact selection,
WPM follow and disconnect, legacy capability probing and no downgrade
on a failing advertised structured command, opaque text escaping, registry
identity change detection/redaction, preference safety and installer dry-run/
conflict handling. The exact v0.3.1 owner source was also exercised with its
public help commands and reported legacy-display. A dedicated CI workflow
runs the suite.
The initial #73 benchmark measured in the isolated Linux sandbox over 20 seconds with two inert mock
owner producers: panel RSS 17.75 MiB, three-process summed RSS 31.50 MiB,
CPU 0.60% of one core including reaped registry command time. RSS is not PSS;
shared pages may be double counted. This is not a measurement of the native
owner, actual Waybar or Quickshell, and is above the original aspirational
<5 MiB / <0.1% adapter budget. The next optimization should move fan-in to a
single native owner-side aggregate stream with event-driven registry changes
and avoid one Python subscriber per board; do not claim a performance win.

Target-hardware checklist:
- On the current Omarchy installation identify Waybar vs native shell,
  installed tools version, and actual config paths; inspect doctor results.
- Enroll 42block and Sam independently with unique identities; ensure both
  owner units are active and both telemetry streams live, without EBUSY.
- Test two USB boards, USB + paired BLE, two BLE boards, same product with
  distinct serials, unplug / reconnect, transport handoff, owner stop/start,
  and registry addition/removal. Confirm no unrelated owner is restarted.
- Verify scrolling, manual selection while follow is enabled, density and
  field changes, WPM estimates, raw BT index interpretation, and no stale
  status or cross-target Workbench launch. Verify multi-monitor instances.
- Run actual Waybar config and Quickshell popup, test keyboard/mouse,
  theme switching, reload and removal; QtQuick component qualification uses a synthetic model on an offscreen Qt runtime;
  the actual Quickshell shell, its IPC, and compositor behavior still need hardware testing.
- Repeat idle CPU/RSS/PSS with real owner services and one/two bar clients.
- Current Windows/macOS direct viewers are not a shared owner service;
  this adapter is Linux-only. Native tray, Decky/SteamOS, on-device names,
  Workbench one-click setup and release packaging are follow-up work.

Coordination: PR #72 canonical CLI, #68 Workbench integration, #71
Hyprland qualification and related branches were open during inspection.
This change adds only a separate optional directory and CI workflow. Do
not replace existing CLI/installer/owner/Workbench files or force-push any
of those branches. Future canonical `tmk integration` can wrap this
adapter after package/upgrade ownership is agreed. Existing commands
`tmk devices --json`, `tmk status --profile ID --json`, `tmk events --profile ID`,
and `tmk gui --profile ID` remain intact.
