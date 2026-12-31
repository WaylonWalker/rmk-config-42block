# Experimental native transfer coordinator (private source candidate)

Base: exact PR70 f42d6f7963b63813290b21baac427f892a28a0aa. This adds only a
Linux `first-flash-beta` feature-gated panel to Workbench (the existing
native host feature). It reuses the same `first_flash::select_model`,
`discover`, `select_candidate`, `first_flash_transfer::Plan`,
`approved_spare`, and `Plan::execute_mounted`. No second writer,
subprocess shell, TTY emulation, owner changes, or agent API. Normal GUI,
browser, package, and installer do not enable the feature or transfer.

Explicit model (never inferred) → manual bootloader entry → explicit Scan →
select one exact controller → exact local absolute UF2 → Review. Reviews
run off the UI thread, compare full privately retained selection before and
after Plan prepares the exact immutable bytes, and are discarded on input
change or close. Read-only worker cancellation invalidates its result but
retains its slot until completion. Native Plan retains the bytes in process.
The user sees redacted model, candidate, UF2 sha256/size and fresh review
phrase. The actual physical and known-good recovery checks and exact typed
phrase are required together; no automated confirmation. The plan moves
once into the native sink worker. Start requires an empty local owner/editor operation fence, no pending enrollment,
refresh, training/edit/maintenance task or event backlog. UI generation resets
never clear the fence: stale skipped requests and completed requests settle
through the event queue; no in-flight operation is cancelled to make room.
The panel runs last after other app interactions, and active transfer is
checked before event draining on later frames. During transfer other workbench
interaction is suspended and ordinary close requests are cancelled; force-kill/unplug
remains uncertain. No automatic retry. Host acknowledged bytes only, no
runtime success. The independent enrolled-device verification and physical
key test must follow separately after reboot. SAM remains an explicit HOLD.

The approved-spare list remains empty. The feature's panel can review
explicit local UF2 and selected controller, but confirmation and transfer
are disabled for all current physical controllers. Real qualification and
an independently reviewed private local admission mechanism remain needed.
Do not publish or bundle this feature in the standard package yet. No ZIP
transfer; read-only ZIP evidence remains separate.

Private unit test command (no live controller required):
```sh
cd tools/rmk-desktop
cargo +stable test --locked --release --target x86_64-unknown-linux-gnu --features first-flash-beta --bin rmk-desktop
```
This checks the synthetic panel/state fixtures and shared native sink fixture
tests; default tests and browser/package jobs remain unchanged. The existing
host target already has its own separate explicit feature test in CI. No
Rust compilation claim for this proposal until the new exact source runs.
