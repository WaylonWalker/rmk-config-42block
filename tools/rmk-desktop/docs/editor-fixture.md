# Native guarded editor visual fixture

This is an **offline native UI example**, not a configurator. The example uses `editor_state.rs` and the reviewed future wire envelope, with explicitly synthetic owner/identity/layout/challenge/receipt data. It contains no socket, subprocess, USB/BLE/firmware or key-setting code. It does not change the production binary or installed owner.

Run from the desktop crate:

```sh
cargo run --locked --release --example editor_fixture -- choose
cargo run --locked --release --example editor_fixture -- preview
cargo run --locked --release --example editor_fixture -- applying
cargo run --locked --release --example editor_fixture -- complete
cargo run --locked --release --example editor_fixture -- uncertain
```

The five states show candidate filtering, the exact owner preview and countdown, physical challenge and single-write/readback/relock waiting, a synthetic verified receipt, and an uncertain outcome with no retry. The fixture opens an actual egui Modal that blocks backdrop input and allows escape before application. The mock board uses an illustrative matrix and mock serial, not the user's actual device geometry. In production, render the challenge only from verified default physical geometry from the same owner capture; no fabricated challenge labels.

The dedicated CI workflow captures real Xvfb desktop screenshots of these states and checks Escape closes the candidate modal. Artifacts are visual fixture evidence, not hardware compatibility or completed key editing. The future live editor must remain read-only unless the existing owner explicitly enables guarded single-HID editing and proves the complete checked backend identity envelope.
