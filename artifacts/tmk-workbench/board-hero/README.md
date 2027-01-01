# Keyboard-first Workbench

The baseline is the integration candidate at `b4666fad2e01684ea1cceb501eb219f8e7645748`.
Both builds use the verified PortaJohn CAD reference and synthetic device data.
Screenshots are from running native egui windows and Chromium, with no
physical keyboard or firmware changes.

| Surface | Viewport | Before | After | Visible CAD width |
| --- | --- | --- | --- | --- |
| Native | 1440×900 | [Before](before/native-1440x900.png) | [After](after/native-1440x900.png) | 985 → 1309 px (+33%) |
| Native | 1920×1080 | [Before](before/native-1920x1080.png) | [After](after/native-1920x1080.png) | 985 → 1365 px (+39%) |
| Browser | 1440×900 | [Before](before/browser-1440x900.png) | [After](after/browser-1440x900.png) | 979 → 1309 px (+34%) |
| Browser | 1920×1080 | [Before](before/browser-1920x1080.png) | [After](after/browser-1920x1080.png) | 979 → 1363 px (+39%) |
| Browser | 390×844 | [Before](before/browser-390x844.png) | [After](after/browser-390x844.png) | Full-width board with touch zoom and pan |

CAD width is the horizontal extent of the case stroke in each PNG. The
browser baseline opens with a query prefilled. The new default starts with the
board and an empty search. [See the same query active](after/browser-search-1440x900.png).

## Interaction proof

- [Native training at 1920×1080](after/native-trainer-1920x1080.png) shows the
  candidate route, numbered caps, activation layer, and fixture telemetry.
- [Mobile alternate route](after/browser-alternate-390x844.png) shows how
  choosing another route changes the physical setup key and its instruction.
  [Mobile zoom at 130%](after/browser-zoom-390x844.png) shows the panning stage.
- [Browser WebHID fixture](after/browser-live-fixture.png) shows the shared
  status badges. These readings came from the synthetic test device.

## Verification

- Locked native Linux release build and tests passed, with 56 Workbench and
  18 editor-state tests.
- Native window fixtures exercised guarded simulated apply, first-run
  Bluetooth, stale owner recovery, the slow-layout/status-flood cancellation
  path, and layer training. The installed launcher fixture at both desktop
  sizes followed the pinned synthetic owner from USB to BLE and offline.
- The locked WASM release build passed. Chromium exercised the existing
  read-only WebHID handshake, identity refusal, manual and transport disconnect,
  offline fallback, desktop search hover and arrows, mobile zoom and selection,
  alternate route switching, and sheet dismissal.
- The browser demo has a small synthetic route example for Symbols Enter. The
  native Workbench continues to use the exact enrolled owner's agent CLI for
  real keymap route planning.

To reproduce the browser interactions after building the bundle:

```sh
bash tools/rmk-desktop/web/build.sh
node tools/rmk-desktop/web/smoke.mjs \
  "file://$PWD/tools/rmk-desktop/web-dist/index.html" /tmp/tmk-board-proof
```
