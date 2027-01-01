# SAM physical matrix check — isolated Rynk 0.4 diagnostic

**Not firmware and not a normal release.** This is a human-only one-shot
diagnostic for an already-flashed Rynk 0.4 USB keyboard. It does not change
keymaps, macros, storage, BLE bonds, firmware, settings or enrollment. It
does not record raw key events, key labels, timestamps, OS typing or history.
The only reported observations are aggregate firmware-reported processed-event row/column positions,
whether a press/release was observed and whether still held at the end. This
is not a live GPIO read. On a clearance HOLD, only the final checked nonempty
baseline positions can be reported after verified relock; no test starts.

## Use

1. Close only the SAM viewer/configurator session normally; leave other
   keyboards' existing owners running. Never kill another owner/service.
2. Extract this isolated diagnostic package to its own directory, run
   `sha256sum -c SHA256SUMS`, then list local identities:
   ```sh
   ./rmk-status --list
   ```
   Select the exact real SAM USB product/serial. Keep identity metadata local.
3. Run in a human-controlled terminal (not an agent pipe/background job):
   ```sh
   ./rmk-status --transport usb --device tmk-sam --exact-device \
     --selected-usb-serial 'rynk:REPLACE_WITH_EXACT_SAM_USB_SERIAL' --matrix-check
   ```
   Do not copy a guessed serial. The driver refuses an occupied exact owner,
   duplicate USB identity or mismatched protocol and never reconnects.
4. Read the live device-reported physical challenge coordinates (zero-based
   row and column). Only if you agree to this one five-second capture, type
   `ARM` with a different keyboard and Enter; then hold those physical
   challenge keys on SAM. Never infer or simulate them. There is a 15-second
   challenge window. Release every key when asked (up to 10 seconds). The test does not
   start until two consecutive empty matrix snapshots.
5. Keep this diagnostic terminal focused; do not type commands or passwords.
   Physical presses can also reach the host as HID. The diagnostic does not
   read them as terminal input after ARM and best-effort clears pending input
   on exit. A failed flush or force kill requires clearing the shell line with
   Ctrl-U (never Enter); the diagnostic does not touch input outside this terminal.
   When TESTING appears, press/release **only the key under test**. A five-second
   sample ends automatically. First use a known working main key; repeat for
   each thumb. A multi-key result is ambiguous, not a successful single-key
   test. Take note of final physical coordinates, not any emitted text.
6. If `phase:baseline_not_clear` appears, this is a HOLD, not a test result.
   The final checked cached pressed positions identify challenge coordinates
   (`challenge:true`) versus other coordinates. A reported pressed flag can
   be a delayed/missing firmware release event, a physically held key, or a
   stuck electrical switch; it is not proof of any one. No five-second
   capture took place and no history/timing was collected. Do not immediately
   retry; compare physical release behavior and review these coordinates.
7. Final complete result is emitted only after the same session explicitly
   relocks and verifies locked, no armed attempt, exact identity. Normally
   returns exit 0 (including no_press); HOLD/refused returns exit 1. Ctrl-C or
   SIGTERM cancels and attempts the same cleanup; never keep using a session
   where relock wasn't verified. If connection is lost or a process is
   forcibly terminated, there is no same-session acknowledgement: clear any
   pending terminal input (Ctrl-U, never Enter), discard
   observations, physically disconnect the USB cable to end the session.
   Do not reset or erase firmware to repair a version mismatch.

This captures no history, does not read macro payloads, and does not open any
other keyboard. The diagnostic is not offered through ordinary status,
watch, layout, owner sockets, agent CLI or GUI. Same existing exact serial
lease prevents competing owner claims. A successful sample does not prove
physical wiring or label correctness; no_press alone can be timing or a
dead electrical path. Compare with a known working key. A consistent missing
thumb electrical row across repeated trials identifies a region to inspect,
not a proof of a particular solder joint or firmware defect.

## Source evidence and limits

Exact upstream `rmk-rs/rmk c803cdf737f6f0b3395a7a0021434176a7009082`:
- `rmk/src/host/rynk/mod.rs`: GetMatrixState (0x0802) always requires a
  physically unlocked connection, regardless of write_requires_unlock.
- `rmk/src/host/lock.rs`: LockStatus reports physical challenge RC,
  UnlockPoll samples challenge and refreshes a 500ms arm; Lock clears
  unlocked but armed may remain until timeout. Explicit cleanup checks both.
- `rmk/src/host/rynk/handlers/status.rs` returns a fixed 32-byte bitmap.
- `rmk/src/keymap/mod.rs` and
  `rmk-types/src/protocol/rynk/payload/status.rs`: each row is padded to whole
  bytes, LSB = first column. Host checks dimensions against live capabilities,
  zero tail and row padding. `keyboard.rs::next_queue_step` updates
  `KeyMap::update_matrix_state` from processed press/release events, before
  action dispatch. The bitmap therefore reflects cached processed events,
  not instantaneous physical electrical scan; upstream unit explicitly
  verifies a processed release clears its flag. Default layout supplies mapped flags,
  not inferred labels. Unexpected electrical coordinates are shown as unmapped.
- Same-session lock is checked after waiting >500ms; driver loss results in
  HOLD and no captured positions. Upstream explicitly tests independent
  per-connection locks. On physical connection loss or force kill, no host
  can prove a device acknowledged relock.

No physical result is claimed by the fixture tests or package. A normal
read-only viewer must not use this gated operation without a separately
reviewed, explicit human-consent integration.
