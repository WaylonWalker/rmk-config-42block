# Exact compiled-layout evidence on an explicitly enrolled USB owner

This is a backend-only, read-only source slice. It is not a flash feature or
a unified CLI route yet. The future caller must first explicitly choose the
physical keyboard model and an enrolled profile, read fresh live USB status,
and require its exact reported session generation. Example **only**:

```sh
tmk status --profile ID --json
# From the selected live USB owner, use the actual session_generation:
tmk-rmk-owner verify-firmware --profile ID --model tmk-sam --expected-generation GENERATION
```

The existing owner helper verifies its exact installed managed unit/MainPID
and same socket peer, then sends one existing `layout` read command. It
checks the explicit enrollment before and after reading, and validates the
raw protocol product and serial locally, USB transport and the selected
session generation. No second device claim, direct USB inspection, BLE
fallback, owner restart, enrollment, unlock or write. If the new keyboard
is not already enrolled under the exact selected model, or its owner is
offline/BLE/changed, this route refuses; it never selects automatically.
PR #37's exact serial-bound ephemeral direct USB inspection remains a
separate unmerged route with a single-owner lease and should not be bypassed.

## Model evidence, not firmware image proof

The normal public layout query intentionally sorts keys and omits pivots,
extra variants and encoders. Re-hashing that projection is not valid.
The new comparison occurs inside the verified owner on the bounded raw
layout reply before any projection. It requires exact product, matrix and
layer dimensions, zero encoders, one default variant and exact key count.
It reconstructs the reviewed pinned postcard subset with original key order,
f32 bit representation, rotation, optional second rectangles and pivots;
missing/extra fields, duplicate coordinates, nonfinite values, and changed
geometry refuse. The raw layout, serial, actions and labels never leave this
new helper response.

The digest is tied to the six reviewed experimental UF2s from exact
firmware source `9ca386e2621d68d08f4c95d253207379e59290c4` and successful
CI run `52408585852`. Geometry match is not enough on its own: Shortblock,
PortaJohn and Experimental 42block share the same compiled geometry digest
but have different expected protocol products. The user must manually select
the exact identity and model. The five other safety conclusions are explicit
false/unverified: exact binary, stored keymap, bootloader-to-runtime identity,
physical compatibility and flash authorization. The result is a transient
comparison, not a flash token, automatic enrollment or physical qualification.
A no-match or unavailable result means no verified evidence, not a
recommendation to reset/erase/reflash.

The comparison alone does not confirm wiring, every physical key, bootloader
identity, stored edits/bonds, or that a previous transfer succeeded.
Any later write or transfer feature requires separate device-specific review
and physical consent. This source does not add such a feature.

## Fixture provenance

`fixtures/compiled-layout-v1.json` contains only physical layout geometry
decoded from six exact already-public UF2s. Downloaded read-only from the
immutable experimental release, verified every UF2 SHA/structure against
the committed catalog, then used the exact PR #38 test extractor at
`2c4b60b4f8bb38a959079d2072f1ec069db299cb`:
[extract_uf2_layout_fixture.py](https://github.com/WaylonWalker/rmk-config-42block/blob/2c4b60b4f8bb38a959079d2072f1ec069db299cb/tools/rmk-desktop/tests/fixtures/extract_uf2_layout_fixture.py).
The original six extracted postcard digests match the reviewed PR38 values
and the new Python canonicalization exactly. No binary is checked in.
The upstream pinned
[LayoutInfo schema](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk-config/src/layout.rs)
uses explicit serialized optional rect2/pivot fields and ordered vectors.
The fixture's protocol serial, generation, connection and keymap-shape
envelopes in tests are synthetic; no physical controller is scanned.

Run the new fixtures:
```sh
python3 -B tools/rmk-install/test-owner.py FirmwareVerifyFixture
```
Tests verify all six exact public geometry digests and catalog pins,
wrong-model identity even when geometry matches, wrong serial/generation,
BLE/disconnected, missing/extra/changed geometry, duplicate coordinates,
extra variants/encoders, and registry-change/one-layout-request boundaries.
The existing native package CI runs the complete owner fixture suite.
No release, archive schema, GUI, firmware source, or unified router was changed.
