# Aggregate key usage lab (not deployed)

Pure no_std, bounded RAM-only model with no dependencies. There is no firmware
hook, Rynk opcode, host command, background telemetry, release or device
connection. The state machine accepts only distinct debounced physical press
tokens, carries them through requeue and combo resolution, and finalizes each
once at its actual resolved layer. Synthesized events never produce tokens.
The receipt is aggregate count cells plus coverage and exact window identity;
zero means not used only within complete nonempty coverage. It cannot export
the press sequence or input values.

Exact pinned upstream RMK c803cdf737f6f0b3395a7a0021434176a7009082:
`rmk/src/keyboard.rs::next_queue_step` initially resolves input before combos,
`resolve_key` can reread the source layer and requeue on sticky/morse decisions;
`rmk/src/keymap/mod.rs::pressed_layer` exposes the cached resolved source
layer. Integrating must carry a token through those paths, not count in
`get_action_with_layer_cache` (called twice) or `execute_action` (synthetic
outputs). Combo constituent tokens must finalize once; failed/ambiguous
attribution abandons token and marks coverage incomplete. The current Rynk
`GetMatrixState` command requires physical unlock and is not a heatmap source.

Run `cargo test --manifest-path tools/aggregate-key-usage-lab/Cargo.toml --target x86_64-unknown-linux-gnu` (choose your actual host target; the parent firmware repository defaults to Cortex-M4)
and `cargo check --manifest-path tools/aggregate-key-usage-lab/Cargo.toml --target thumbv7em-none-eabihf`.
Before firmware integration measure actual nRF bytes (counter array, pending
and down state), time, power and full queue semantics; no per-press flash.

## Pinned actual queue host experiment

`patch_queue_host.py` instruments a **clean detached checkout** of the exact
upstream RMK pin above. Every addition to RMK runtime source is `cfg(test)`;
there is no opcode, firmware build, or user/device input. It carries a copied
token and binding layer in the actual HeldKey through queue processing. The
combo path must retain its ingress binding layer because a release resets the
per-position cache before a delayed combo is triggered. Plain queued presses
update the saved layer from the existing reread, then finalize only after
the sticky and previous-Morse requeue exits.

```sh
git clone https://github.com/rmk-rs/rmk /tmp/rmk-aggregate-host
git -C /tmp/rmk-aggregate-host checkout --detach c803cdf737f6f0b3395a7a0021434176a7009082
python3 tools/aggregate-key-usage-lab/patch_queue_host.py /tmp/rmk-aggregate-host
cd /tmp/rmk-aggregate-host
cargo +stable nextest run --manifest-path rmk/Cargo.toml --target x86_64-unknown-linux-gnu --no-default-features --release --lib -E 'test(aggregate_queue_)' --success-output immediate --test-threads 1
```

The test uses the upstream mock clock to exercise actual queue layer reread,
combo member consumption, synthesized-key exclusion, and full-buffer previous
Morse requeue. A separate synthetic no-action queue microbenchmark reports
five paired opt-in-disabled/enabled host timings and test-struct sizes (not
MCU timing, RAM utilization, or power). Its results are experimental, not a
firmware release approval, and cannot prove coverage under split disconnect,
pairing, real matrix errors or untouched hardware.
