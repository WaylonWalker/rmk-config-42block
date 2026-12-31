# Rynk 0.4 browser status candidate

Wire schema: rmk-rs/rmk commit c803cdf737f6f0b3395a7a0021434176a7009082.

This browser-only adapter remains read-only and explicit chooser-driven. The
0.x protocol is unstable: only exactly 0.4 is accepted. A 0.3 connection is
closed after the frozen GetVersion probe, before identity or status reads; the
user is told to use the matching configurator, not reset or erase firmware.
The previous 0.3 Workbench remains the matching rollback companion. No firmware
flashing, editing, pairing, unlock, or host enrollment is provided here.

The 0.4 ConnectionStatus wire shape includes the per-profile suspended boolean.
GetSleepState (0x0806) conveys Active, Idle, Sleep, or Dormant. The renderer
reports the firmware value; it does not infer sleep from USB/BLE connection.
GetDeviceInfo, GetCurrentLayer and GetBatteryStatus retain the reviewed frozen
subset; packet encoding remains 3-byte header + postcard + COBS with 32-byte
WebHID reports. Strict unit tests use literal upstream golden frames from
rmk-types/src/protocol/rynk/snapshots/wire_frames.snap and reject truncated,
trailing, old 0.3 and invalid enum/bool payloads. The Chrome fake HID integration
also checks exact request order, old-protocol refusal before identity, and
malformed 0.4 connection replies before further telemetry.

This is source-only; physical SAM and production firmware qualification are
separate gates. Build the browser bundle and run unchanged lifecycle/startup/
exact-frame tests via .github/workflows/workbench-web.yml.
