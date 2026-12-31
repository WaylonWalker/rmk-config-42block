# Local exact keyboard UF2 host (private experiment, no public release)

Source port of PR35 a588aecbb5e4aa5caaa9bdd8b74a97cf3eac8b02
(`first_flash.rs`, original blob d05ea12d67cc55351628fc6671894dfb1fc9029f;
`first_flash_transfer.rs`, original blob 6c0d74209c050b6f25b2a3734e4f8e0538259536)
onto exact Workbench 4a72a4521ec327dac1171b8828b27f65fdb29bd2.
No current GUI, installer, production firmware catalog, package version, or
public agent command is changed. Linux-only binary requires explicit
`first-flash-beta`; normal desktop/browser builds and package scripts never
enable this feature.

## Source-only qualified boundary

Compile private unit fixtures first, without attaching a keyboard:
```sh
cd tools/rmk-desktop
cargo +stable test --locked --release --target x86_64-unknown-linux-gnu --features first-flash-beta --bin tmk-first-flash-host
```
The existing desktop CI job additionally runs this targeted test command.
Tests use synthetic in-memory sinks or disposable ordinary temp directories
only, never a live bootloader. The old ignored exact-UF2 test can be run with
the exact extracted reviewed six fixture assets via TMK_UF2_FIXTURE_DIR.
No Rust execution is claimed from this proposal's read-only environment.

The initial native host takes **one explicitly selected absolute local UF2**,
not a ZIP or suffix guess, model and candidate IDs. It embeds the existing
reviewed catalog source and verifies its pinned SHA before parsing the six
entries. Product names are distinct from model ID. No duplicate firmware
table or arbitrary download. The selected recognized FAT USB MSC volume
must be writable, unique and unchanged in full private mount/USB/INFO
identity throughout local exact byte review and at pinned-FD creation.
No scan results infer physical keyboard model, installed wiring or capability.
SAM is hard refused before discovery: physical populated switches and wiring
remain unresolved. Explicit unknown model is refused before discovery.

`review` prints only redacted evidence, no writes. A later explicit local
`transfer` invocation performs its OWN fresh review, never accepts a saved
review digest as authority, pins the selected volume before exclusive
creation, and requires manual terminal PHYSICAL, RECOVERY and exact
FLASH MODEL REVIEW_DIGEST entries. No noninteractive confirmation argument,
remote API, raw key capture or generic destination. A TTY is an operational
local confirmation requirement, NOT a cryptographic proof of human presence;
do not expose transfer mode to agent RPC or unattended automation. The GUI
must eventually call the same local native state machine, display exact
model/asset/candidate, have one user-facing confirmation and consume plan
on cancel or attempt. UI integration is separate. No implicit enrichment of
the current public read-only agent schema.

**Approved spare table remains empty.** Even a feature build, TTY and valid
UF2 cannot currently create a file. Future exact physical admission requires
independent qualification of the actual known controller/bootloader, wiring,
recovery firmware digest and known-good recovery path, plus exact fresh
session identity; no generic clone assumption. Keep private identity/review
evidence local, never commit user serials or mount paths. The reviewed gate
must remain empty in shared source until a separately approved strategy
exists. No real transfer in CI or ordinary packages.

The existing PR35 native sink uses pinned mount directory FD with fixed
TMK-FIRMWARE.UF2 literal, exclusive no-follow open, fresh private identity
recheck and created FD verification. This port adds bounded write slices,
explicit sync and one close attempt. Existing file/known noncreation
refuses; other creation failures, partial or failed write/sync/close are
uncertain, never retry, overwrite, unlink, remount, reset or select another
device. Host acknowledges bytes only. Successful copy is
copied-awaiting-runtime-verification; use existing separately selected
enrolled USB verify-device plus physical key test and actual recovery check
after reboot, no automatic claim of runtime identity continuity or success.

ZIP verification and ZIP plan remain separate read-only proposals; actual
future ZIP transfer needs one verified immutable member-byte handoff into
this native transaction, no extraction or reopening on the selected device.
