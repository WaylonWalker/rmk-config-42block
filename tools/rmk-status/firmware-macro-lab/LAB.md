# RMK macro firmware simulator lab — no deploy

Run the lab only on a disposable checkout of RMK commit c803cdf737f6f0b3395a7a0021434176a7009082. The script verifies relevant original Git blob hashes and exact HEAD before modifying it. No fork, branch, firmware release, UF2, device access, or TMK runtime change occurs. The GitHub QA child checks out upstream source separately and runs native simulator tests only.

## Why this experiment

The pinned `Macros::set_slot` clears its queue, and the flash persistence loop writes chunks after modifying RAM. The Rynk getter returns RAM; no durable transaction generation exists. The public upstream [draft #1247](https://github.com/rmk-rs/rmk/pull/1247), commits 6c6430c979fa174118e25c416b2040ffb69a1c90 and f5317ec3dfa2624f4943149c15b821cf11429a66, proposes reserving pause-release capacity and releasing tracked actions after a buffer change. The public [draft #1249](https://github.com/rmk-rs/rmk/pull/1249), commit 91f8c8d0cba849081ce119c6eafd46076078ae6f, proposes a dirty flag/full save after failure. These drafts refer to the earlier `rmk/src/keyboard/macros.rs` path; our pin has `rmk/src/keymap/macros.rs` and different storage schema API.

The lab intentionally does not merge those drafts. A bounded action list which silently drops overflow does not establish a release invariant; tracked paused slot numbers are not proven unique physical press owners. A dirty flag set only after a returned error does not cover cancellation before that return. Neither draft establishes atomic power-loss recovery.

## Baseline and experimental behavior

1. Baseline: synthetic Rynk SetMacro while an existing macro held Ctrl during a delay; observe the pinned queue-clear losing the release. Independent simulated flash fault after at least one successful low-level write; GetMacro confirms the changed volatile RAM; a later explicit save of a different slot and a simulated reboot test previous dirty bytes. The desired repair assertion should fail on the unmodified source. Do not count a compile error as reproduction.
2. Experiment: conservative Rynk Busy guard in the same keymap borrow as set_slot, refusing while the queue is nonempty or simple macro-held HID keys remain. Ambiguous actions, duplicate/unmatched ownership, overflowing the bounded hold list and paused triggers latch refusal until clean boot. It does not fix all general macro playback faults or implement automatic release. Existing pause semantics remain unchanged, so even after a balanced paused macro, writes remain refused. No silent untracked press, no auto-retry.
3. Dirty repair experiment: set the flag before any awaited flash write, leave it set on error/cancellation, and full rewrite on a later deliberate save. Acknowledgment is only the handler's successful chunk-loop return, not an independent durable readback. Test simulated failure plus explicit subsequent save and simulated restart. Real power cut while writing remains non-atomic; RAM flag is lost at reboot. No user macro writer becomes eligible.

If baseline or experiment fails to meet its intended assertion, preserve the actual log and keep HOLD. The target is a reproducible risk demonstration and a constrained firmware compatibility experiment, not production readiness.
