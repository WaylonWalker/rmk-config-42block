# Standalone first-flash plan review (not released)

This is **not a flash workflow**. It composes the reviewed offline catalog/UF2
verifier and existing mounted bootloader discovery. It does not open a raw USB
interface, claim or stop an owner, mount/unmount, reset, backup, transfer, erase,
authenticate a physical keyboard, change firmware or create a reusable token.
The next managed archive bundles the exact reviewed helper and this guide; the
runtime schema advertises it only when all required siblings verify. No public
release, GUI or physical behavior is changed. v0.3.1 and older archives retain
their original schema.

Use only on the user's explicit request to inspect a mounted bootloader for a
manually selected exact model. First verify the candidate in the existing
discovery output, independently identify which physical keyboard is attached
and choose an exact catalog model. A nice!nano controller or matching product
name cannot tell us matrix wiring or PCB/keyboard model.

Source checkout example (review-only; snapshot saved outside the mounted device
to a user-selected local file):

```sh
python3 -B tools/firmware-catalog/preflight.py catalog
# Capture/read existing discovery and let the user review one candidate.
timeout 15s python3 -B tools/rmk-install/bootloader-discovery.py --json > /path/to/reviewed-snapshot.json
# Choose MODEL and CANDIDATE_ID explicitly; no defaults or automatic matching.
timeout 15s python3 -B tools/firmware-catalog/first_flash_plan.py MODEL /path/to/selected.uf2 \
  --candidate CANDIDATE_ID --observed-snapshot /path/to/reviewed-snapshot.json
```

For a reviewed installed candidate that advertises the operation via
`tmk schema --json`, use the existing bootloader scan to save a local reviewed
snapshot (never on the device), then:

```sh
tmk firmware first-flash-plan MODEL /path/to/selected.uf2 --candidate CANDIDATE_ID --observed-snapshot /path/to/reviewed-snapshot.json --json
```

For an explicitly selected downloaded CI artifact ZIP, use the same plan with
`--artifact-zip` and the exact local ZIP instead of a UF2. The format is never
inferred from the filename. The offline ZIP verifier reads the container once,
validates the pinned ZIP size/hash, exact UF2 member, checksum sidecar and
Cargo.lock, and validates the same in-memory UF2 bytes between the two scanner
observations. No extraction or staging is performed. The archive receipt
adds its exact digest/size and explicit SAM flash HOLD; it is not proof of
release publication, physical identity, wiring or authority to transfer.

The managed router bounds the process and verifies the checksum-covered exact
firmware verifier, discovery and plan siblings before invocation. This is not
an independently signed package or a transfer authorization.

A snapshot is an explicitly reviewed **local regular JSON file**, not a trusted
authorization or secret. Input size is bounded; duplicate JSON keys or nonfinite
values are refused. The selected row must be unique in the reviewed snapshot
and **equal to the fresh scanner's redacted row before and after verifying the
exact local UF2**. Reuses the existing pinned source and exact digest/structure
validation; no replacement validators or permissive file/mount fallbacks.
Equality is strict JSON type/field equality; unrelated candidate movement is
not treated as selection or proof. Stale, absent, changed or ambiguous matching
rows and verification failures refuse with fixed redacted errors. Read-only
mounts may be reviewed but are not transfer-capable. Do not retry on another
candidate automatically.

The reviewed discovery profile remains exact Linux FAT root / USB MSC
`239a:00b3` / `nRF52840-nicenano` recognized INFO metadata. Other controller
clones or bootloaders are not admitted merely because their board looks similar.
No target filename or copy operation is defined here. Candidate ID is transient
and kernel session IDs can be reused after unplug/remount/reboot; equality of
redacted observations is not proof of uninterrupted physical identity, the
physical model, actual installed firmware, wiring, storage contents, or
bootloader-to-runtime identity. The local digest proves the bytes read at the
time of verification, not the contents of a future reopening. The receipt
contains no local paths, raw serials, arbitrary metadata, transfer token,
or write authorization. Exit zero is only read-only evidence, never permission
to flash or claim success.

For a separately reviewed future physical test, retain the known-good firmware
for the exact board first, confirm how to put that actual controller back into
its bootloader, and plan recovery with a spare test unit rather than a daily
driver. The [genuine nice!nano getting-started guide](https://nicekeyboards.com/docs/nice-nano/getting-started/)
describes manual double-reset bootloader entry; do not assume every inexpensive
clone has the same bootloader or recovery procedure. The [nice!nano
troubleshooting guide](https://nicekeyboards.com/docs/nice-nano/troubleshooting/)
distinguishes recoverable USB bootloader access from bootloader loss requiring
separate programmer service. This script neither performs reset nor claims a
backup, restoration or physical recovery has been verified. A later human
hardware test needs an independently chosen model, approved physical spare,
fresh identity proof, separately reviewed transfer gate and an independently
validated post-flash runtime check. The draft transfer gate in PR #35 remains
disabled/empty approved-spare table. No copy, automatic retry, bootloader
repair, erase or raw device write is introduced.

## Evidence

`python3 -B tools/firmware-catalog/test_first_flash_plan.py` exercises the actual
scanner with a fake sysfs/mount/INFO probe, pinned source catalog, positive
composition with explicit verifier fixture, actual rejection of a nonregular
asset, strict selected-row equality, stale/duplicate/malformed observations,
changed mount, verification ordering, privacy and fixed errors. When
`TMK_UF2_FIXTURE_DIR` points to the existing exact firmware-catalog artifacts,
the added test validates all six real UF2s using the existing verifier and
fake bootloader; no physical controller. This is added only to the catalog
dry-run workflow; no firmware source or native-package code changed. The
existing general firmware CI path filter also ran incidentally and passed at
the reviewed implementation revision 837d6ed1. Package/CLI exposure remains
subject to the separately reviewed exact managed archive and source-only
router tests. There is no public release.
