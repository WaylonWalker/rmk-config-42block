# Layer training route contract

The native Workbench treats the existing `tmk find --paths --json` result as
the route contract. It requests the exact selected profile and physical
layer/row/column. The Python CLI planner is authoritative; the egui app does not
reimplement RMK transition rules. Requests run off the UI thread, stale requests
are cancelled, and the reply must match the selected coordinates before it is
shown.

## Result shape

Each physical match keeps the original `access_path` value for existing agent
consumers and adds `access_paths`, a bounded list of up to three candidate
routes. A route contains `status`, `physically_verified`, `start_layer`,
`active_layers_at_binding`, `persistent_layers_after_target`, `assumptions`,
and ordered `steps`. Each physical step identifies a source layer, matrix
position and geometry so TMK can highlight that coordinate. The list is sorted
by step count and coordinate signature; that order does not claim reliability.

Possible statuses are:

- `candidate`: the typed bounded model produced a manual candidate sequence.
- `unknown_target_gesture`: the binding is reachable but its physical target
  gesture is ambiguous or unsupported.
- `not_found_within_model`: no route appeared within the supported graph and
  search bounds. This does not prove the binding impossible.
- `unknown`: the owner did not provide a stable reported default or a valid
  typed action projection.

`path_model` reports bounds and whether they were reached. Current limits are
four held setup keys, eight setup transitions, 1024 route states, 65,536 key
resolutions, three alternatives per match and 100 matches per `--paths` query.

## Pinned RMK semantics

The checked RMK source is revision
`357ec559547a709292ce95663c8834aefffebd3c`, matching the repository's pinned
dependency. Layer resolution starts from the exact reported default layer,
chooses the highest active layer, and falls through only through explicit
`Transparent` actions.

- `Single(LayerOn(n))` becomes a conditional hold step. The target is resolved
  while the setup key remains down; setup keys are released in reverse order.
- `TapHold(..., LayerOn(n), ...)` uses `hold_wait_for_layer`. The step depends
  on the firmware's configured TapHold threshold. A target TapHold stays
  `unknown_target_gesture` unless its Tap/Hold branch is identified by an exact
  HID hint or the agent explicitly supplies `--gesture tap|hold`.
- `LayerToggle(n)` takes effect on release. The route emits
  `tap_to_toggle`; its layer remains active after the target step.
- `LayerToggleOnly(n)` takes effect on press, clears other persistent layer
  state except the default, and activates `n`. The route emits
  `tap_to_toggle_only` and preserves any still-physical setup release steps.
- `OneShotLayer(n)` activates on press and remains armed after release. It
  stays active across modeled layer setup keys and the target action must
  happen before the configured timeout. A route emits `tap_to_arm_layer` and
  marks the timeout assumption because the configured timeout is not exposed
  by the owner protocol. Mixed one-shot and toggle paths are not expanded.
- The pinned built-in `TriLayerLower` and `TriLayerUpper` contribute only their
  explicit 1 + 2 → 3 held behavior. Ordinary `LayerOn(1)` and `LayerOn(2)` do
  not imply a configurable tri-layer.
- A direct `TriggerMacro(n)` binding can be a target press/release. The planner
  never reads macro contents or expands macro-triggered layer changes.

`DefaultLayer` and `PersistentDefaultLayer` do not become training edges.
`LayerOff`, modifier-bearing layer actions, sticky/Morse actions, combos,
forks, arbitrary user actions and configurable tri-layer remain unsupported.
No route captures keys or changes configuration.

## Native interaction

Selecting a search result requests a route from the selected enrolled owner
profile. If `tmk schema --json` does not advertise `find --paths`, or no enrolled
profile is selected, the card explains why the route is unknown. The selected
route highlights the exact matrix positions on the returned keyboard geometry;
search results remain available above it. The floating overlay displays only
the layer from owner status and the selected training target. It does not
observe, count or store keypresses.

The native screenshot fixture starts the actual egui app with a synthetic
owner/backend and a synthetic structured route CLI. Fixture labels state that
data is not hardware. No physical transport, owner service or keyboard write is
used.
