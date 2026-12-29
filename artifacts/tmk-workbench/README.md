# TMK Workbench design pass

## Selected direction

Direction A is the shipped-in-branch design: graphite instrument panel, restrained acid-lime status color, mono instrument labels, and a board surface that uses the geometry the device reports. OpenCode's design review scored A 91/100 and B 66/100. A is more specific to TMK hardware and makes live, preview, shared, and guarded states easier to tell apart. B is calmer and friendlier, but its warm card treatment felt less like a keyboard workbench.

The Codex review called out three concrete misses in A: the search overlay stretched too far on wide monitors, its header badge had loose side padding, and results gave no spatial cue for the selected key. The current pass narrows the work surface, tightens the badge, and pairs the result list with a board minimap. Narrow windows stack the list and map.

## Silhouette handoff

The downloaded handoff's two app-compatible outline JSON files have the same SHA-256 hashes as the assets already in `tools/rmk-desktop/assets/`. No private mechanical catalog files were copied into the repository. The search minimap calls the same exact product and complete-geometry matcher as the main keyboard view. A mismatch shows key positions only and explicitly says there is no verified case match. The native screenshots use a synthetic CI layout fixture, so their minimaps correctly omit case contours.

## Mode plan

| Mode | State in this branch | User-visible scope |
| --- | --- | --- |
| Pair & connect | Available through board onboarding and the board rail | Explicit board selection, pairing, and identity checks |
| Configure | Available | Read-only browsing by default; guarded single-key edit only when the existing owner contract is eligible |
| Training | Planned | Guided, opt-in exercises; no keypress history is captured by the viewer |
| Wiring | Planned | Add only after source-verified wiring diagrams and model mapping exist |
| Maintenance | First-flash review UX is implemented and schema-gated | Pinned catalog, explicit model/file, verification, bootloader discovery, and read-only plan when advertised; transfer remains disabled |

These are product modes, not separate processes. Only the current capabilities are shown as available in the app. This source-only checkout reports firmware helper operations as unavailable because the checksum-covered installed siblings are absent, so the app disables those controls safely.

## Artifacts

- `A/` and `B/` contain the competing implementation screenshots.
- `before/` and `after/` contain native Linux desktop captures at multiple window sizes using a test-only synthetic layout and keymap.
- `local-preview/` contains native captures from this machine showing the installed preview before and after the current source-built backend and UI update. These use the already-running shared owner socket in read-only mode; no owner state or keyboard configuration is changed.
- Agent CLI contract: [UNIFIED-CLI.md](../../tools/rmk-install/UNIFIED-CLI.md) and [tmk-agent skill](../../skills/tmk-agent/SKILL.md).

