# Design critique and actionable checklist

## Roast

### Direction A — graphite instrument panel

- **What works:** The dark surface, etched rules, compact mono labels, and lime signal color belong to TMK's device and firmware world. The keyboard is the visual anchor. Live status and read-only preview are stated in words, so color is not carrying the whole meaning.
- **What hurt:** The first search dropdown used an oversized canvas without helping people locate a key. At wide sizes, the result list became a distant strip. The masthead badge looked over-padded, and unknown models could be mistaken for a specific case if a generic envelope was presented as a silhouette.
- **Decision:** Keep A's material and type system. Constrain its work area, give search a compact spatial companion, and draw a case contour only after exact product plus complete geometry verification.

### Direction B — warm paper and cobalt

- **What works:** Softer surfaces and approachable copy made first-use steps inviting. The information flow was easy to scan in the onboarding states.
- **What hurt:** The paper/card language read like a general productivity app. Its softer contrast reduced the feeling of a precise hardware instrument and diluted TMK's distinctive identity.
- **Decision:** Keep B's plain-language onboarding cues where they clarify an action; do not use its overall palette or card system.

## Changes to carry forward

- [x] Center the primary work area and cap it at 1240 px so ultrawide screens retain useful margins.
- [x] Keep search results readable and add a minimap beside them on wide windows; stack them on narrow windows.
- [x] Show selected key face and row/column in the minimap, plus the complete reported key geometry.
- [x] Use an approved source outline only when the exact product and every reported key center/size/rotation match. Unknown or drifted layouts show key geometry only.
- [x] Trim the masthead status badge padding and its gap from the management lamp.
- [x] Keep the textured instrument surface quiet: etched edges and small hardware ticks support structure, while lime is reserved for selection and live state.
- [x] Make search work with Ctrl+F, Up/Down, Enter, Esc, click, and result scrolling.
- [x] Keep preview and management states explicit; preserve existing read-only default and guarded-edit checks.
- [x] Drive agent capability and first-flash affordances from the installed `tmk schema --json` contract.
- [x] Keep first-flash transfer disabled; the UI can review a read-only plan only.
- [x] Label analytics as approximate layer-status sampling. Do not imply a per-key heat map without a key-event source.
- [ ] Add a top-level mode switch only as each mode has a complete, supported task flow. Pair & connect, Configure, Training, Wiring, and Maintenance can share one workbench; planned modes must not look live early.
- [ ] Add Training exercises with clear completion criteria and user-controlled practice input.
- [ ] Add Wiring only with verified model-specific schematics and traceable sources.
- [ ] Add per-key heat maps only after an opt-in event source, explicit retention rules, and user-visible privacy controls exist.
- [ ] Keep firmware transfer unavailable until the backend implements and tests its native guarded operation. The public app installer remains v0.3.1.

