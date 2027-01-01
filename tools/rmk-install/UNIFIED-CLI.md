# Unified TMK CLI · v0.3.3 candidate
The canonical CLI shipped in v0.3.2; v0.3.3 is a stable connection and viewer-switch follow-up, preserving previous archives, first-enrollment stale recovery and owner behavior. This source candidate neither installs nor publishes anything. The canonical public CLI is `tmk`; compatibility launcher `tmk-rmk` still opens the GUI and routes help and management commands to the unified CLI.

## Commands
- `tmk --version`, `--version-json`: route to existing package launcher and reviewed local VERSION/manifest.
- `tmk gui [--profile ID] [--x11]`: same existing native GUI via sibling launcher, no shell interpolation; X11 requires an explicitly available DISPLAY and does not change the default.
- `tmk devices [--json]`: enrolled boards and explicit profile IDs, no serial or paired Bluetooth ID printed.
- `tmk status --json --profile ID`: one exact verified managed owner snapshot.
- `tmk tui --profile ID`: actual status viewer, Ctrl-C closes only subscriber. No keyboard capture.
- `tmk events --profile ID`: JSONL schema 1, snapshot on attach, changes by field, full snapshot on changed session generation, stream_end on owner loss. Source is observed status not a complete event log. A sample is not an inter-key timestamp.
- `tmk update --check [--json]`: fixed GitHub repository's public release index only, stable exact tools tags + expected archive/checksum names; no download or execution. Refuses an ambiguous/paginated index, marks failures as unknown.
- `tmk update [--version vX.Y.Z] [--yes]`: find latest eligible stable tools version or choose an exact newer release; confirmation required. `tmk upgrade --version ...` remains compatible.
- `tmk rollback [--version vX.Y.Z] [--yes]`: choose an older installed release, reverify its exact public archive, switch atomically. v0.3.1 is the only supported pre-CLI rollback and restores the old launcher.
- `tmk doctor [--json]`: local package, PATH, registry and service diagnostics. `tmk restart --profile ID` explicitly restarts only the exact selected active read-only owner without changing enablement.
- `tmk help [COMMAND]`, `tmk version`, `tmk completions bash|fish|zsh` and terminal-aware output; JSON and redirected output never contain color codes.
- `tmk uninstall [--yes]`: verified local installer and explicit current-version lease. No curl-to-shell fallback.
- Workbench checks asynchronously per installed version: successful results are cached for a day; an unavailable network check is retried after five minutes while the app is focused (not every frame). A check already in another window is rechecked after ten seconds, using the same locked cache. `TMK_NO_UPDATE_CHECK=1` disables automatic checks. Manual checks remain available. Updates are suggested, never automatically installed.

## Help and agent skill

The CLI follows the human-first, discoverable, composable help and output guidance in [clig.dev](https://clig.dev/): `tmk` gives a short introduction and examples; `tmk --help` and `tmk -h` show the command catalog; every command has examples and its own `--help`; and `tmk help COMMAND` is available for terminal-only lookup. Errors go to stderr, JSON/JSONL goes to stdout, and exit codes distinguish success, runtime failure, usage errors, and Ctrl-C.

`tmk --skill` prints an agent-oriented Markdown contract from the installed CLI parser itself. It includes the exact current top-level and per-command help plus owner selection, output schemas, offline/session semantics, privacy boundaries, and user-authorization rules. The skill does not query a device or network, and command names/flags are generated from the same parser the CLI uses, so they cannot drift from the installed binary’s interface.

Use `tmk devices --json` to discover valid explicit profile IDs, then `tmk status --profile ID --json` or `tmk events --profile ID`. `events` is an observed, best-effort status stream; host observation times are not firmware event times, and rapid transitions can be missed. It is not a complete activity log.

## Session analytics boundary

The desktop can show approximate time spent on each **reported layer** while that viewer session is open. It is derived from short gaps between existing owner status samples, is discarded on app exit or owner-session change, and is not a count of switches or key presses. Long sampling gaps are excluded.

The current firmware status stream has no per-key push events. WPM cannot be used to infer a key heat map. A separate physical matrix snapshot requires a deliberate unlocked diagnostic session and only shows current pressed positions; it is not passive history. The viewer and `tmk` do not enable keypress capture, matrix polling, persistent key histories, or OS input monitoring. Per-key analytics would require a separately designed explicit telemetry source and privacy boundary.

## Protocol evidence (exact RMK pin `357ec559547a709292ce95663c8834aefffebd3c`)
- [Topic command table](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk-types/src/protocol/rynk/command.rs) (blob 9fe9e2f3091b60686febc22a94a33bb46ec21260): 0x8001 layer, 0x8002 WPM, 0x8003 connection, 0x8004 sleep, 0x8005 LED, 0x8006 battery. No per-key push.
- [Host driver](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rynk/src/driver.rs) (blob de8855f0a998152cef7e3cf473a51c68be200c32): topic queue capacity 8 drops oldest on overflow. Existing shared owner stores latest watch-channel state and periodically refreshes snapshots. Thus sequence in our stream only sequences locally observed changes.
- [Status bitmap](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk-types/src/protocol/rynk/payload/status.rs) (blob 73d2ec949f35120d5eb9677b73fc39d68b7d86db): GetMatrixState 0x0802 is a 32-byte maximum current physical bitmap, row-major bit0 col0, each row ceil(cols/8), dims from capabilities. [Dispatch lock gate](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/host/rynk/mod.rs) (blob 2a603eca8b0782703fcff5b7740ea5214e354eab) requires a deliberately unlocked session for MatrixState. [Firmware handler](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/host/rynk/handlers/status.rs) returns bitmap snapshot, not edges.
- No global OS input monitoring, no inferred presses from WPM, no raw bitmap or per-key stream by default. If a future explicit foreground **physical key tester** is wanted, use one exact selected owner, separately authorized visible physical unlock on same session, bounded sampling, no persistent data/log/hook or HID character inference, relock on close/error, clear on generation/disconnect. It shows current pressed positions and may miss very short taps. Existing auto-follow owner does not allow guarded edits or inherited unlock, so this requires separate scoped design and tests, not a hidden option.

## Ownership and management
The new helper command reuses already-verified MainPID and SO_PEERCRED on the actual same private socket; it checks exact enrolled device + Rynk owner identity for every frame and fails closed if profile is changed. It forwards only allowlisted telemetry, never raw identity, edit session or unknown payload. CLI doesn't spawn owners, pair, switch device/transport, request raw events, unlock, edit, flash or stop service. It never falls back to direct mode. Consumers must treat stream_end and disconnected status as terminal/stale, not replay last live state. Explicit profile selection prevents a pin change from silently switching boards.

Current v0.3.1 package has an exact file allowlist but does not include a local installer. The v0.3.2+ packaging and v0.3.3 candidate implement the following (v0.3.2/v0.3.3 mock archives are also used as isolated test fixtures):
1. Add `tmk`, this command guide, and a versioned `install.sh` to exact archive regular-file allowlist/SHA256SUMS. Preserve legacy immutable archive allowlists by exact version, including v0.1 and v0.3.1. Existing old installers unable to accept new archive form should instruct explicit new trusted bootstrap; don't weaken arbitrary contents validation.
2. Add only new owned symlink `~/.local/bin/tmk → <managed-root>/current/tmk`. If collision with another user's executable, fail closed or offer explicit backup/replace under existing installer choice. No overwrite by default. Keep tmk-rmk, rmk-status, rmk-desktop, owner aliases.
3. For management operations, check package dir, local installer regular file permissions/ownership and SHA256SUMS against trusted installed manifest; execute exact checked in-memory script bytes with current-version lease rechecked inside installer lock, never execute arbitrary path/link. Upgrade selects the latest eligible stable release or an explicit exact version; same fixed release source asset basename and detached integrity hash verified before extraction; existing transactional staging/rollback and hash allowlist. Same-origin hash is integrity, not signature/authenticity. Pass --non-interactive (do not pass generic --yes to silently overwrite unrelated application just because user authorized upgrade). Preserve private profiles/Waybar config; no automatic restart of active owners. Uninstall means installer-owned launchers, managed service/current link only; retain release cache, private profiles, backups. Require interactive typed confirmation or explicit operation-specific --yes. No network needed for uninstall.
4. Test old actual archive upgrade, new name collision including symlinks, foreign units, locally modified installer/hash, private registry retention, transactional rollback, support explicit unsupported platforms, default aliases. No real-machine operation in CI.
5. Daily Workbench-only notification checks; no auto-install, owner polling network, curl pipe to bash from CLI, or auto firmware changes. Release request separate.

## Panel / hooks
Stable local JSONL can serve scripts, Waybar and any compatible panel. Existing hook/config APIs remain intact. See the repository panel-examples (all optional configuration examples; do not install). Windows and macOS cross-platform preview requires a real shared owner before these commands become available; avoid two direct clients. Native trays/menu bars later.

## Evidence
Local isolated fixture owner subprocess and helper tests, packaged launcher/installer fixture; no live controller or hardware writes. Public version remains v0.3.1.

## Native agent read-only slice (merged CLI source + separate query draft)

This slice extends the shared enrolled-owner path, not the UI or another Rynk connection:

```sh
tmk schema --json
tmk skill show
tmk devices --json
# Choose the exact profile ID shown above:
tmk inspect --profile ID --json
tmk layout get --profile ID --json
tmk find --profile ID --query Enter --json
tmk find --profile ID --layer Base --row 0 --json
```

Schema advertises only implemented operations, plus a clear unimplemented list; it does not claim a specific device is online. Skill show prints packaged CLI-owned source (no filesystem side effect); the user can write it into an explicitly chosen skill directory as SKILL.md. No extra archive schema or downloaded scripts.

Inspect/layout/find require a live exact enrolled Linux owner. The helper verifies MainPID and peer credentials on the same private connection, sends **only** the existing layout request, confirms exact owner and fresh protocol product/serial, checks the enrollment before and after reading, then excludes raw identity, raw typed actions, unused matrix cells, macro content, edit tokens, unlock positions and arbitrary extra fields. Default geometry keys are sorted by row/column. `keymap.binding_labels[layer][key_index]` corresponds to that physical key in `layout.keys`, not the full electrical matrix. Labels are display-only; do not parse as protocol actions. An empty or corrupt physical layout is rejected rather than guessed.

Inspect presents firmware-reported capabilities, not enablement of a write API. Find is literal case-insensitive substring matching within display labels with optional exact layer name/index and row/column filters. At least one filter is required, default result limit 100 (1–500), and total/truncated explicitly reported. Semantic combo or activation route solving is not implemented. Searches remain local, read only, and do not execute keystrokes. Offline/mismatched owner returns a nonzero code; no direct fallback or owner changes. No writes, first-flash, enrollment, macro/layer edits, or MCP are supplied in this slice.

Verification: source-derived 42-key geometry with synthetic bindings, explicitly fake owner and local subprocess. Reject wrong device/serial, changed enrollment, missing layout, invalid dimensions/geometry and duplicate coordinates; verify private fields are excluded, unused cells are never searched, exact filters and result truncation. Package fixture exercises installed schema and skill without hardware. No live keyboard or physical persistence claim.

## Candidate binding paths (read-only)
```sh
tmk find --profile ID --query Enter --paths --json
tmk find --profile ID --layer fkeys --row 0 --col 5 --paths --json
```

The exact pinned native backend now optionally reads GetDefaultLayer before/after the same live keymap inspection. Only equal valid observations become the path starting index; missing/changing default means paths are unknown (never guess layer zero). The regular layout query remains read-only; older source binaries without this field still provide layout/search but not paths. The owner projects pinned serde KeyAction types into a small safe model; it never exposes whole raw actions or parses debug strings. Static HID hints, when present, describe configured binding halves, not typed events or matrix state.

With `--paths`, each literal search result keeps the compatible singular `access_path` and adds `access_paths`, a bounded list of alternative candidates. Ordered hold, hold-wait-for-layer, tap-to-toggle, tap-to-toggle-only, tap-to-arm-layer, target and reverse-release steps carry exact physical row/col, resolved source layer and key geometry to highlight. The search respects highest-active-layer priority and **only** explicit Transparent fallback. `LayerToggle` takes effect on release, `LayerToggleOnly` clears other persistent active layers except the default, and `OneShotLayer` stays armed across modeled layer setup keys; the target action must happen before the configured timeout. Use `--gesture tap|hold` to explicitly choose an ambiguous TapHold target branch. Pinned special `TriLayerLower/Upper` actions update the fixed 1+2→3 layer on their event; ordinary LayerOn 1 and 2 alone do not imply that triangle. Configurable tri-layer is not readable via this protocol. A directly bound `TriggerMacro` is shown as a physical press/release target, but its body and macro-triggered layer changes are not expanded. If a physical binding is reachable but its target gesture is unsupported or ambiguous, the path status is explicitly unknown_target_gesture, not candidate. Goal is access to the binding, not executing it.

The routes are candidates, never physically verified. They assume the observed default is the only starting layer (no keys held and no preexisting persistent layer state). Tap-hold setup depends on the configured timing. One-shot state stays armed across layer setup keys and the target action must occur before its configured timeout, which is not exposed by the owner protocol; mixed one-shot/toggle paths are not expanded. Toggle routes leave their target layer active after the target action. Use the physical keyboard to validate; don't synthesize presses. A missing route is explicitly `not_found_within_model`, not global unreachable. Missing live default or action projection returns `unknown`. Limits: 4 held setup keys, 8 total setup transitions, 1024 states, 65536 key resolutions, 3 alternatives per physical binding, up to 100 returned matches with `--paths`. The response reports search bounds reached. No device writes or GUI changes.

Upstream evidence at the exact RMK pin:
- [GetDefaultLayer API](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rynk/src/api.rs)
- [Typed KeyAction](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk-types/src/action/key_action.rs)
- [Layer resolution/cache and tri-layer state](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/keymap/mod.rs)
- [Built-in tri-layer event dispatch](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/keyboard.rs)
- [Morse/flow tap behavior](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/keyboard/morse.rs)

Tests cover actual typed projection, nested tap/hold and hold steps, nonzero default, built-in tri-layer with transparent fallback, opaque blocking, ordinary holds not inventing a tri-layer, invalid targets, unavailable default, search bounds and real CLI fake-owner subprocess. Source fixtures are not a physical test.

## Native config plan · one ordinary HID, no token or apply
```sh
tmk devices --json
# Choose the exact physical profile and read its layout; example values only:
tmk config plan --profile ID --layer 1 --row 2 --col 3 --expect A --set F11 --json
```

This is a guard **eligibility check only** on the already enrolled and live USB read-only owner. No manual edit owner is started, no service is stopped, no BLE pairing/fallback or second device claim. The owner validates exact product+serial, pinned USB VID/PID and current generation, then reuses the existing guarded-edit read snapshot and validation: exact captured old ordinary HID and requested new ordinary HID, physical default-layout position, storage, fresh locked challenge, challenge-key protection, combo/fork references. Read identity is rechecked after the eligibility assessment. The helper emits a sanitized receipt with the exact proposed diff, opaque selected profile, generation, eligibility or fixed error code; no raw serial, challenge contents, token, or pending edit state. On error the command returns nonzero and still reports a non-mutating refusal.

A positive result **does not authorize applying**: `eligible=true, write_attempted=false, apply_authorized=false`. No unlock poll, lock, setter, raw capture or new apply path. The existing separate manual identity-bound USB guarded viewer is still required for any mutation and has its own fresh capture, explicit user confirmation and physical unlock, readback/relock. A plan is not a write approval or persistent receipt and may become stale; re-read before any later human-authorized action. The normal enrolled owner remains read-only. Already-unlocked, BLE, unavailable hardware, unsupported/complex actions and ambiguous or changed identity fail closed. Do not auto retry or substitute a different keyboard.

Validation uses the same pinned Rust guard; fake EditLink tests count zero unlock polls/setters/relocks for successful and rejected plans. Socket fixture confirms only the read-only plan request on a verified enrolled USB owner; unbound/BLE/edit owners refuse. CLI subprocess/fixture tests cover exact arguments and rejected malformed/tampered receipt. There is no physical hardware claim.

## Native firmware preflight · never a flash authorization

In a future archive containing the checksum-listed firmware helper siblings:
```sh
tmk schema --json
tmk firmware catalog --json
tmk firmware model tmk-sam --json
tmk firmware verify tmk-sam /path/to/tmk-sam-rmk.uf2 --json
tmk firmware verify-release /path/to/manifest.json /path/to/SHA256SUMS --json
tmk firmware boot-info /path/to/INFO_UF2.TXT --json
# Only when the user explicitly asks to discover mounted bootloaders:
tmk firmware bootloaders --json
```

The runtime registry advertises each firmware group only when its complete,
regular owner-owned, checksum-listed local sibling set is present. Missing or
changed firmware helpers are reported in `unavailable` and invocation refuses
with a machine-readable result. The checksum check detects installed-file
damage, not a digital signature or malicious modifications by the same local
user. Dispatch uses the exact local Python helper, explicit arguments, no
shell, no PATH fallback, no Python user environment, and a 15-second deadline.
The installed fixtures run catalog/model/local checks and fake bootloader
metadata subprocess tests; they never scan attached real hardware.

The catalog pins six reviewed experimental firmware records and expected
immutable release destinations, not current remote availability. The user
chooses the exact physical keyboard model. Local `verify` checks exact
UF2 digest and structure; `verify-release` verifies the explicit local
manifest/checksum bytes and `boot-info` only checks the explicit text file.
None of these commands download, install, or transfer firmware.

Explicit `bootloaders` discovery uses kernel FAT root mount, USB MSC
VID/PID, fixed INFO file and open-file mount identity, and rechecks every
candidate before returning. Untrusted optional controller labels/suffixes,
raw serials, host paths and arbitrary error details are redacted. A returned
candidate is one transient mount/USB observation, not physical model
identification, a selection, wiring verification, or a transfer token.
No mount/unmount, device claim, reset, erase, owner change or flash command is
provided. Unsupported or ambiguous devices are refused; do not fall back to
direct USB, Rynk, or a raw write. See the bundled FIRMWARE-PREFLIGHT and
BOOTLOADER-DISCOVERY guides. Existing v0.3.1 and earlier releases are unchanged.

### Installing the native agent skill (source-only)

Choose an existing parent directory inside your home (for example, OpenCode's `$HOME/.config/opencode/skills`) explicitly. If the runtime advertises both install operations:

```sh
tmk skill install --dest "$HOME/.config/opencode/skills/tmk-agent" --plan --json
# Review exact destination, source/content hashes and action; obtain user approval.
tmk skill install --dest "$HOME/.config/opencode/skills/tmk-agent" --confirm DIGEST --json
```
Only the embedded skill is written, without overwrite, network, or agent settings changes. Existing identical bytes are a no-op. A changed source or destination invalidates the plan. The current managed package, CLI and helper bytes must pass checksum verification. See [SKILL-INSTALL.md](SKILL-INSTALL.md). This is not in the public v0.3.1 package.

### Read-only physical configuration inventory (source-only)

`tmk inventory --profile ID --json` is conditional on the current checksum-covered package. It reuses the selected verified owner's layout read, no new Rynk connection or requests. Exact typed No/Transparent/assigned/unknown counts, direct layer and macro index references, firmware-declared capacity. Does not read macro contents, prove occupancy/remaining capacity, identify a free layer or execute any action. See [KEYMAP-INVENTORY.md](KEYMAP-INVENTORY.md).

`tmk firmware verify-device MODEL --profile ID --expected-generation GENERATION --json` is conditional on the current exact owner package. Choose the physical model explicitly and obtain generation from a fresh live USB status. This verifies reviewed compiled physical geometry on the exact enrolled model, not exact binary, stored keymap, wiring, physical function, or bootloader-to-runtime identity. No flash/transfer; no new device claim.

### Existing-layer binding plan (source-only)

When `config.layer-plan` is advertised, `tmk config layer-plan --profile ID --layer L --row R --col C --expect OLD_ACTION --set NEW_ACTION --json` checks one exact selected enrolled USB position. Old may be `No`, `Transparent`, `LayerOn:INDEX` or `Hid:NAME` (ordinary HID); new may only be No/Transparent/LayerOn:INDEX. It uses the same guarded physical/storage/lock and dependency checks, verifies exact typed current action and compiled bounds. Route and indirect references are expressly unknown; warnings explain fallthrough/blocking and lost hold routes. This is review only: no token, layer creation, unlock, lock, apply or hardware write. Existing ordinary HID plan/editor is unchanged.

### First-flash review (source-only managed candidate)

Only if the runtime advertises `firmware.first-flash-plan`, save the existing
explicitly requested bootloader discovery response to a user-chosen local
file (not to the device). Ask the user to choose the exact physical model and
a unique candidate. Then:

```sh
tmk firmware first-flash-plan MODEL /path/to/selected.uf2 --candidate ID --observed-snapshot /path/to/reviewed-snapshot.json --json
```

This verifies the exact pinned local UF2 and compares the selected redacted
mount/USB observation before and after that verification against the reviewed
snapshot. The combined checksum-listed helper set is required; missing or changed
siblings disable only dependent operations. The bounded process does not claim an
owner or write to the controller. A success reports `flash_authorized=false`,
`transfer_attempted=false` and no reusable authorization; it cannot establish
physical identity continuity, model/wiring, firmware state or recovery. Candidate
IDs may be reused, so the receipt is not a transfer lease. Verify known-good
firmware and actual manual recovery route separately. No physical transfer or
public release is provided. See [FIRST-FLASH-PLAN.md](FIRST-FLASH-PLAN.md).
