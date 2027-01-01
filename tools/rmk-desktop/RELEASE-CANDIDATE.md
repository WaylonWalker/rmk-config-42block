# TMK Workbench candidate handoff

Integration branch `codex/tmk-workbench-integration-20261229` contains the native
redesign, visual layer trainer, and Rust WASM browser edition. Use the latest
branch head for review. The browser workflow produces candidate artifacts. The
public firmware catalog and native installer are unchanged.

## What was checked

| Area | Local result |
| --- | --- |
| Native desktop | Locked release build, 56 Workbench tests, 18 guarded editor state tests |
| Native owner/status | Locked release build, 43 status/owner tests, 15 edit identity tests |
| Native package and launcher | Local candidate installed in a temporary home. The real launcher found two synthetic same-product enrollments, followed only the pinned socket from USB to BLE, and cleared the board when offline. |
| Native setup and editing | Actual Xvfb windows exercised first-run Bluetooth without USB, stale socket recovery, search and route training, one guarded simulated apply, and an offline transition during a synthetic status flood and slow layout. |
| CLI and installer | 48 CLI/helper tests and 21 owner helper tests. Installer fixtures passed clean installation, migration, upgrade, rollback, archive refusal and guarded uninstall. `tmk skill show` matches the checked-in skill. |
| Browser | Locked WASM release build, 5 pinned codec tests, and Chromium chooser, telemetry, wrong-identity refusal, transport loss, manual disconnect, offline fallback and spatial search at desktop and mobile widths. HID responses were synthetic. |

The native event queue preserves identity and status order and limits the work per frame.
The stress fixture checks that Disconnect cancels both synthetic child processes
and that the window renders offline while they are under load.

The installed fixture test uses the real package, launcher and socket client
against fake owners. Xvfb and Chromium screenshots below show actual rendering.
They contain test data and do not establish physical Bluetooth compatibility.

- [Native before](../../artifacts/tmk-workbench/before/1440x900.png) and [native PortaJohn candidate](../../artifacts/tmk-workbench/candidate/native-installed-portajohn.png)
- [Native offline](../../artifacts/tmk-workbench/candidate/native-installed-offline.png) [native trainer](../../artifacts/tmk-workbench/candidate/native-trainer.png) and [native stress fixture](../../artifacts/tmk-workbench/candidate/native-stress-offline.png)
- [Browser desktop](../../artifacts/tmk-workbench/candidate/browser-desktop.png), [mobile](../../artifacts/tmk-workbench/candidate/browser-mobile.png) and [browser WebHID fixture](../../artifacts/tmk-workbench/candidate/browser-webhid-fixture.png)

## Reproduce

From the repository root on Linux x86_64, with the dependencies in the native
CI workflows installed:

```sh
cargo +stable test --manifest-path tools/rmk-desktop/Cargo.toml --locked --release --target x86_64-unknown-linux-gnu
cargo +stable build --manifest-path tools/rmk-desktop/Cargo.toml --locked --release --target x86_64-unknown-linux-gnu
(cd tools/rmk-status && cargo +stable test --locked --release --target x86_64-unknown-linux-gnu)
(cd tools/rmk-status && cargo +stable build --locked --release --target x86_64-unknown-linux-gnu)
python3 -m unittest discover -s tools/rmk-install -p 'test_*.py'
python3 tools/rmk-install/test-owner.py
bash tools/rmk-install/test-install.sh

mkdir -p dist
python3 tools/rmk-install/make-notices.py dist/candidate-notices.txt
bash tools/rmk-install/package-release.sh v0.3.2 "$(git rev-parse HEAD)" \
  "$PWD/tools/rmk-status/target/x86_64-unknown-linux-gnu/release/rmk-status" \
  "$PWD/tools/rmk-desktop/target/x86_64-unknown-linux-gnu/release/rmk-desktop" \
  "$PWD/dist/native-candidate" "$PWD/dist/candidate-notices.txt"
LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 \
  xvfb-run -a -s '-screen 0 1440x1040x24' \
  python3 tools/rmk-desktop/tests/fixtures/installed_candidate.py \
  "$PWD/dist/native-candidate" /tmp/tmk-installed-candidate.png
```

Run the owner Cargo commands from the host crate directory. Running them from
the firmware root can select its hardware-only keyboard configuration. The
local package version is only a fixture version. Use the native candidate CI
artifact for a build with the runner's glibc baseline. See the
[browser build and test commands](WASM-AND-WEBHID.md).

## Before public release

- [ ] Qualify WebHID on an explicitly selected, already paired TMK board.
  Confirm the intended identity when two identical boards are nearby, compare
  layer and battery reports, then test radio loss, reconnect and manual close.
- [ ] Confirm real USB to BLE to USB owner follow with two enrolled boards.
  Verify the inactive board stays unclaimed and the layout clears when the
  selected board drops out.
- [ ] Measure native frame and event latency using a large synthetic keymap
  and bursty status fixture. Layer selection is local UI state; live updates
  depend on the device's reported layer. The browser samples status at 1.5
  seconds plus round trips. These intervals are not measured latency.
- [ ] Review the package notice report for inherited dependencies with no
  located license text and confirm the CI package on the supported Linux
  baseline.
- [ ] Review final CI and decide when to promote the candidate. The browser
  artifact workflow has no publishing step. Keep firmware transfer out of the
  release unless separately qualified and authorized.
