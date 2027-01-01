# Alternate 0.4 wiring and setup review (source only)

This reference is an additive preview, not the active setup guide and not a
flash permission. It shares exact source evidence with the independent
`rynk04-review-source.json` catalog, when that review is integrated. The
existing 0.3 matrix, catalog and first-flash guard remain unchanged.

## Matching the two boards

- **Wyatt Macro15:** 15 switches in three rows of five, no thumb keys. Use the
  exact existing source, not the calibration shield or SAM.
- **Ironhorse standalone:** 42 switches. The original source's 51-key map
  comprises 42 central keys (reversed columns) plus an optional 9-key View.
  This candidate does not support that View. The typing-side schematic must
  show C11 on the left, C0 on the right, and bottom populated columns C8–C3.

Both use row2col=false (column → switch → diode anode → banded cathode → row).
Electrical source net labels are not evidence of a real harness, controller
revision, diode orientation in an individual's board, dimensions or case
geometry. No case SVG/USB anchor is specified. Do not translate a source GPIO
label into a particular controller header position unless its revision is
verified.

The independently built alternate UF2 receipts are still HOLD: no public
download link, no physical compatibility claim, no first-flash action and no
auto transfer. Before any authorized transfer, confirm exact physical variant
and controller, exact selected unit/serial/volume, save known-good existing
firmware and configuration, warn that upgrading RMK may reset bindings and
bonds, and verify all positions after reboot. Never admit on shared USB VID/PID.

## Native integration after separate review

The current immutable 0.3 assets and their validation in `wiring_guide.rs`,
`guide_viewport.rs`, and `verify_wiring_sources.py` stay as-is. Add this
version-scoped dataset as a distinct read-only reference mode, pin its exact
hash and source tree, require exact model selection, and derive net step and
position drawing from the manifest. Keep the source schematic fallback when
CAD registration is absent; don't assign a PortaJohn outline to another
model. For Ironhorse the old 0.3 guide deliberately has no reviewed mapping;
do not silently unlock that mode. A separate catalog review may show compiled
0.4 candidate metadata; no flash action is attached to either reference.

Test old 0.3 guide unchanged, new model selection, all 8 or 16 net steps,
correct C11→C0 orientation in Ironhorse, holes, back/next/keyboard navigation,
unknown-model HOLD, no connector/case annotation, no side effects and no
transfer affordance. Pin any raster derivative to the reviewed SVG bytes.
Use the same manifest/diagrams on the site (not a second maintained pin table).

## Optional local factory tool in Workbench

The independently tested isolated optional factory preview is source-build
only (no flash or owner service), but user should not have to install two apps
long-term. Keep a single user-facing Workbench package, with an optional
**Build firmware** route and a separately validated subprocess/tool module,
not a separate application launcher. Component launch is explicit and uses
exact package-relative verified files; local source recipes are saved in
private managed paths. Do not download toolchains or build on startup.
`tmk schema --json` may advertise factory only when the exact staged
component, template/cache contract and version match; otherwise report not
available with a clear setup action. Existing stable/beta packages must not
accidentally expose unavailable methods.

Start with the currently qualified isolated preview, then integrate the
feature into a new per-tag candidate with hardened packaging tests:
manifest hashes/permissions; no overwritten installs or owner configuration;
no raw firmware export/transfer; same exact CLI/GUI API and source templates;
no checkout required; cold prerequisites explicitly accepted; warm cache
and changed recipe reuse; direct-pin holes/active-low/active-high and legacy
matrix exactness; decline/cancel/recovery/launch from ordinary UI; extracted
archive from a clean isolated profile; stable and previous beta byte
identities unchanged. Keep build-only until the separate physical identity,
bootloader, recovery and transfer path is proven.
