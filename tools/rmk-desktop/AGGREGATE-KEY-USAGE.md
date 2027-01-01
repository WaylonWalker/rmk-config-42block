# Privacy-preserving key usage heatmap: proposed firmware contract

Current Workbench/Rynk status carries the active layer, WPM, sleep state, link
status and indicators. It intentionally never reads key events or matrix
state. The guarded one-shot human matrix diagnostic is not an ongoing usage
source. Therefore this release can display sampled active-layer time, including
layers not observed in the current session. It cannot truthfully claim which
individual keys were used, rarely used or never used.

A future firmware version can support a separate opt-in aggregate counter,
not keylogging:

- Off by default. Explicit per-physical-device consent, disable, reset and
  read scope; no automatic arming when Workbench opens or owner runs. Expose
  an explicit protocol capability and authenticated scoped command, never
  raw position events in the normal status stream.
- In memory only by default. A bounded counter array indexed by the *resolved
  firmware layer and physical matrix coordinate*, no key values, timestamps,
  ordering, text, host IDs, raw sequence, or individual events. Count each
  debounced physical press once at the actual resolver; auto-repeat, macro
  generated outputs, bounce, and synthetic layer actions must not inflate it.
- Define transparent fallback attribution to the layer that provided the
  action, rather than the displayed top layer. Momentary layer activation
  counts against the resolving layer at press time; later keys follow the
  resolved layer. Tap/hold, combos and forks need explicit fixture tests:
  record each participating physical position at most once using its resolved
  layer, without counting synthesized combo outputs or confusing late action
  resolution with a second physical press. Unresolvable cases report unknown
  coverage; do not guess.
- Compile-time bound on populated cells × layers, reviewed RAM/CPU budget on
  the real nRF52840 build. Example 78 keys × 16 layers × u32 = 4992 bytes
  plus validity/saturation metadata; refuse unsupported dimensions instead
  of allocating unbounded memory. Saturating counters, no wraparound.
- RAM-only collection across host switches while device is powered and
  explicitly enabled. New boot/reset starts a new coverage window; expose
  window nonce, enabled state, elapsed coverage duration, dimensions, layout
  signature, firmware version, capability, saturations and incomplete
  attribution count. Never claim powered-off or disabled time was sampled.
  No flash write per key; optional explicit export/persistence can be a
  later independently reviewed operation.
- A selected-board GET returns only bounded aggregates and coverage receipt,
  after verified device identity and scope. Stable reset requires a separate
  explicit action (confirming that history will be lost). No default upload,
  cross-device merge, telemetry subscription or background OS observation.
- UI can display per-layer physical heatmap and labels "not used in this
  counter window" only when coverage is valid and complete, and "rarely used"
  with an explicit share/absolute threshold and window. Saturated/incomplete
  counts are lower bounds; no lifetime-unused inference. Contrast/legend and
  selectable layer should make the evidence intelligible, not a raw log.

Qualification before any release: fixture exact mapping and transparent
fallback, repeated and bounced inputs, tap/hold interruptions, combos, forks,
momentary/transient layers, reconnect/host switch, sleep/off/boot, reset,
overflow, malformed/oversized request, disabled/enabled gating, lost session,
and measured firmware RAM/flash/latency and battery impact. Current SAM thumb
wiring/processed bitmap ambiguity is not valid evidence of physical position.
