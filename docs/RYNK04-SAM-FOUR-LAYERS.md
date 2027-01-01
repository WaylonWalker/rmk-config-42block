# SAM Rynk 0.4: reserve 4 layers (compile-only candidate)

The tested SAM 0.4 firmware has one allocated layer. Rynk sends key actions to the existing layer/row/column grid. It has no command to resize that grid. A live editor (including the reference GUI) can remap existing layers but not allocate new memory in this firmware.

This isolated source candidate changes only SAM's `[keymap].layers` from 1 to 4. The exact pinned source guard reverses this one literal and verifies the original Git blob. There remains ONE explicitly defined base layer. RMK pads the other three layers transparent; no additional binding or activation key is selected for the user. Matrix pins, physical geometry, default 21-key layout, unlock chord, Bluetooth, combos, storage and protocol config remain byte-identical. Nothing changes in other variants.

Pinned upstream RMK `c803cdf737f6f0b3395a7a0021434176a7009082`:
- [Layer reservation/padding](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-config/src/keymap.rs)
- [Compile-time array dimensions](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-macro/src/codegen/keymap.rs)
- [Rynk position bounds](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/host/rynk/handlers/keymap.rs)
- [Storage schema hash](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/storage/schema.rs)

If a future owner-approved version is flashed, the editor can configure layers 1–3 (zero-based, base 0). The user then chooses a physical key for an existing layer action, such as momentary MO(1) (hold) or toggle TG(1). No new layer is active by default. Guarded editor support is separate and must prove actual readback. Do not use an unlock/bootloader chord or an unreachable key as a surprise layer binding.

The schema hash includes pinned RMK version, commit, features and relevant macro/combo/morse/group capacities, **not** layer count; the storage reader overlays only in-range saved coordinates. No intentional storage clear or schema change is introduced by this config. Existing settings and bonds may survive if actual schema matches; this is not hardware validation. Back up keymap/settings when available, retain the exact known SAM 0.4 rollback UF2 (SHA256 edb9d36a75b4b80d28f3e17a2f5c0cae4af62007d9736f35228c08cfba64192a) and matching host, and verify recovery. Never promise settings/bonds restoration.

The compile-only CI uses the existing SAM build and geometry/containment checks. No artifacts are uploaded; no installation, publication, device flash, or claim that the dead thumb row is fixed. Hardware qualification remains HOLD.
