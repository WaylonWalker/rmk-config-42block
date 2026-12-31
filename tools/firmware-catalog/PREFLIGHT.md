# Firmware evidence: native read-only preflight

This is the first firmware portion of the agent-native CLI. A future unpublished
archive (v0.3.2 or newer) bundles the offline helper as a sibling executable
inside its managed release directory, its pure validator, exact catalog/request
and this guide. No extra global command is installed. Unified routing is a
separate addition; already-published v0.3.1 and older archive schemas are unchanged. It does not download, mount,
unmount, claim a keyboard, unlock, erase, install, transfer, reset, or publish.

```sh
python3 -B tools/firmware-catalog/preflight.py catalog
python3 -B tools/firmware-catalog/preflight.py model tmk-sam
python3 -B tools/firmware-catalog/preflight.py verify tmk-sam /path/to/tmk-sam-rmk.uf2
python3 -B tools/firmware-catalog/preflight.py verify-release /path/to/manifest.json /path/to/SHA256SUMS
python3 -B tools/firmware-catalog/preflight.py boot-info /path/to/INFO_UF2.TXT
```

All responses are JSON schema 1. Unknown models, malformed metadata, mismatched
or cross-model assets, symlinks, nonregular files, and unexpected sizes are
refused. Exit 0 means the specific offline check passed, **not** that a physical
keyboard was identified or approved. Source and one-shot request hashes pin
the exact six reviewed entries and original CI run; a local release manifest
and checksum file can only be accepted byte-for-byte. The URLs are expected
immutable destinations, never a claim that remote assets are currently live.

The boot-info check confirms only the text's reviewed nice!nano Board-ID and
bootloader version field. An `INFO_UF2.TXT` can be forged or copied; a supported
USB mass-storage VID/PID, mount/device ID, and exact live controller must be
reviewed separately. The model is always chosen manually. Matching controller,
product name, or matrix dimensions do not prove wiring. Current test statuses
are CI-compiled and structurally verified, **not physically qualified**.

## First-flash work boundaries

- PR #30 has robust Linux mountinfo/sysfs and read-only INFO_UF2 discovery.
  A follow-on backend should reuse those identity checks, not a disk label or a
  filename alone. It must never open arbitrary mounted media.
- PR #35's data-transfer sink is deliberately feature-gated, with an empty
  independently approved spare list. Do not expose or invoke it from this CLI.
- PR #37's exact serial-bound ephemeral USB inspection reserves the same owner
  identity and refuses a competing owner. It is not part of current main; do not
  fall back to an ambiguous USB or BLE claim.
- PR #38 checks exact product, protocol serial, matrix/layer dimensions and
  canonical physical-layout digest from six compiled UF2s after reboot. It
  explicitly does not prove bootloader-to-runtime physical identity. Reuse that
  contract only after the serial-bound inspection is separately integrated.
- Future unified routing should expose `tmk firmware catalog`,
  `tmk firmware model ID`, `tmk firmware verify ID FILE`, and separately
  communicate local metadata checks versus live USB inspection. The package
  draft includes the offline helper and exact manifest/checksum allowlist.
  Unified routing and any future release remain separate review steps; no
  existing v0.3.1 files or release artifacts are changed here.

Running the regression suite with `TMK_UF2_FIXTURE_DIR=/path/to/exact-artifacts`
verifies all six real UF2 binaries and refuses the 30 cross-model matches.
No binary is committed to source.

## Optional exact CI artifact ZIP check (source-only proposal)

Use `tmk firmware verify-artifact MODEL ZIP --json` only when the runtime registry advertises it, with an explicitly selected exact model and local CI ZIP. This reads the exact pinned archive once, requires the three reviewed members, their bounds and types, exact compiled Cargo.lock and UF2 checksum sidecar, and the existing exact UF2 parser. No extraction, download, publication check, USB or device operation. An accepted archive is not permission to flash. SAM’s actual populated switches and wiring remain HOLD.
