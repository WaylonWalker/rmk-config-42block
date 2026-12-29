# Build, tests, and screenshot review

## Native desktop

- Release build and tests: `cargo +stable test --locked --release --target x86_64-unknown-linux-gnu --manifest-path tools/rmk-desktop/Cargo.toml` — **53 passed** in the desktop suite and **18 passed** in editor state. New coverage checks WPM/sleep-based typing vs idle attribution and destination-layer search (`layer`, `to:`, `access:`, and `M01`). The window now registers as `com.ticklemykeys.rmk` with Wayland/compositors so desktop launchers and diagnostic prompts can identify it.
- Read-only status backend: `KEYBOARD_TOML_PATH=/tmp/tmk-native-empty-keyboard.toml cargo +stable test --locked --release --target x86_64-unknown-linux-gnu --manifest-path tools/rmk-status/Cargo.toml` — **43 passed** in the backend suite and **15 passed** in edit identity state. The empty host override avoids a firmware-only `ext_adv` build constraint; it does not change the shared runtime status contract.
- Native Linux window captures use Xvfb, software rendering, and `tools/rmk-desktop/tests/fixtures/search_backend.py`. This backend is explicitly synthetic; no physical keyboard was opened or changed.
- Capture sizes: 960×640, 1120×760, 1440×900, 2560×1440, and a 1.25-scale run. The screenshot scripts verify the native process, window, output image, and color content.
- Visual review caught and fixed a child-layout inheritance issue that had collapsed the result rows and minimap labels into a narrow strip.
- Native captures from the current machine are in `local-preview/`. The before image is the earlier running app; the after image is the installed preview running against the same read-only owner socket with the rebuilt source backend and UI. It shows the live BLE identity, reported board geometry, and local layer-time summary.

## CLI and firmware checks

| Command | Result |
| --- | --- |
| `python3 tools/rmk-install/test_cli.py` | 25 passed |
| `python3 tools/firmware-catalog/test_first_flash_plan.py` | 13 passed, 1 skipped |
| `python3 tools/rmk-install/test_keymap_inventory.py` | 6 passed |
| `python3 tools/rmk-install/test_skill_install.py` | 13 passed |
| `python3 tools/firmware-catalog/test_preflight.py` | 5 passed, 1 skipped |
| `python3 tools/rmk-install/test-bootloader-discovery.py` | 5 passed |
| `PATH=/usr/bin:/usr/local/bin:$PATH bash tools/rmk-install/test-install.sh` | Passed release install/upgrade/rollback, checksum, archive refusal, owner-only removal, backup consent, and unsupported-platform checks |

The CLI remains the source of truth for agent operations through `tmk schema --json`; the app does not guess unavailable capabilities. In this source-only checkout, the registry reports 16 operations and lists 13 optional operations under `unavailable`, including firmware catalog/model/verify/bootloaders/first-flash-plan, inventory, and config layer-plan. Their helper implementations are not checksum-covered installed siblings in this checkout, so the UI disables the corresponding actions. The schema unit test verifies the app recognizes all requested conditional operation IDs. `tmk --help` exposes the command catalog and `--skill`; the unified CLI guide documents clig.dev behavior and generated help/skill parity. No installer release was made; the public installer remains v0.3.1.

## Existing owner-guard test limitation

`python3 tools/rmk-install/test-owner.py` ran 21 tests: 18 passed, 1 failed, and 2 errored. The stale-socket fixtures were classified as **live** because this host's kernel still reports an owner bound to the fixture path. The follow-on tests therefore had no stale-recovery token. The conservative live-socket guard was left intact; no socket was archived and no device protection was weakened.

