# Rynk 0.4 Morse/tap-dance and sticky-slot domain review

Source-only offline domain model at the exact RMK/Rynk pin
`c803cdf737f6f0b3395a7a0021434176a7009082`. No client, socket, hardware,
firmware write command, apply authorization or deployment. Independent
synthetic tests use the actual `rynk::rmk_types` and in-memory pinned
`encode_frame` codec (no substitute action/protocol definitions).

- Morse uses the real `Morse`, `MorsePattern` and packed `MorseProfile`.
  Reject zero/empty map patterns, duplicate patterns, >15 tap/hold steps and
  pattern counts beyond actual advertised/host capacity. Hold/gap inherit via
  None or explicit 1–8191ms; quick tap distinguishes inherited None and
  explicit 0 (disabled). Reject oversize rather than upstream setter clamp.
  Reject reserved/noncanonical packed profile bits rather than normalize
  through human serde; old mapping order is exact wire evidence even though
  upstream Morse PartialEq compares map contents. Prefix patterns are valid
  tap dance but shown as a wait warning. A named TapHold profile index is not
  an allocated Morse slot; global BehaviorConfig and named profile table
  editing are separate work. Empty slot is explicit and warned, not a fake
  pattern. The upstream typed map deserializer deduplicates wire entries;
  production capture still needs a strict bounded actual response boundary;
  the fixture model receives typed captures, not arbitrary untrusted bytes.
- Sticky uses exact `StickyProfile`, `StickyReleaseConditions` and
  `KeyGroup`. Slot 255 is the default even when zero named slots are
  allocated. Other unallocated indices reference default at runtime; show
  those fallback references, do not treat them as editable named slots.
  Timings are actual u16 milliseconds: 0 disables their respective check.
  Hold review when no waiting release condition remains. Built-in groups use
  no pool entries. Custom positions must be real captured keys; no duplicate
  custom items, no reserved group bits, and actual negotiated per-group and
  shared pool replacement capacity (`GetKeyGroupPoolUsage`, subtract old
  then add new) must fit. Zero-capacity builtin-only groups work.
- A snapshot requires the complete allocated Morse, sticky, combo, fork,
  encoder and dense physical-keymap tables, exact product/serial USB physical
  binding, Rynk 0.4, storage enabled, locked non-unlocking challenge from
  captured physical layout and bounded caps. No raw macro contents needed:
  macro ops only contain basic Action (no KeyAction::Morse/Sticky). Macro
  references are allocated slots only, with explicit no-content warning.
  Inventory is exact typed locations of key/encoder/combo/fork references,
  not simulated execution or collision resolution. Protected unlock key,
  combo/fork/encoder dependencies, unsafe action kinds, and layer-transition
  reachability remain HOLD when applicable. First candidate action subset:
  ordinary keyboard HID/modifiers, bounded layer and allocated macro refs
  (layer transition proof held); no bootloader/reboot/storage/system/user or
  persistent default layer changes. Read-only display may still show
  unsupported existing data; no claim feature-complete editing.
- `review_morse` / `review_sticky` return immutable typed before/after
  Review in a private-proof object, never write permission. Exact expected
  old and selected request bytes use the pinned codec; count actual logical
  COBS-decoded postcard payload, not framed length, and enforce negotiated
  single-slot maximum. The pinned allocated host driver dynamically sizes requests from
  advertised max_payload_size (u16); the generated firmware-default buffer is
  not a host ceiling. Adaptive in-memory encoding is bounded by that u16 width;
  no transport or setter retry is involved. All reference tables and unrelated behavior slots
  fingerprinted via exact typed wire serialization (KeyAction Eq ignores
  profile indexes; not used for transaction comparison). Pure
  `revalidate` and `compare_readback` compare the supplied captured state
  to expected before/predicted after under the same transaction binding;
  unresolved HOLD refuses. Postcondition only covers supplied tables/pool,
  not all device state or actual storage durability. Future owner integration
  must independently implement fresh identity/capture, explicit preview/
  confirmation, physical challenge, one setter, exact immediate readback,
  relock/cancel/unknown receipt. No implicit retry, no bulk edit.

Pinned source references:
- [Morse type/packed bits](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/morse.rs)
- [Sticky type](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/sticky.rs)
- [Key groups/pool fit](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/key_group.rs)
- [Morse handler](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/host/rynk/handlers/morse.rs)
- [Sticky handler](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/host/rynk/handlers/behavior.rs)
- [Capability allocation](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/protocol/rynk/payload/system.rs)
- [COBS/actual codec](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/protocol/rynk/message.rs)

Run in locked status crate: `cargo +stable test --locked --target x86_64-unknown-linux-gnu --test behavior_review`. No production module import yet.
