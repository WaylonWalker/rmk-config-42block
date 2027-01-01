# Windows selected read-only transport experiment — hardware hold

This branch is a source experiment, not a released or advertised capability. The concrete `read_exact_layer` function lives only in a Cargo integration-test crate, outside all actual CLI/GUI entry points. No automated test calls it. The production status binary still rejects every selected USB session on Windows before enumeration or claim; managed ownership, Bluetooth and writes remain disabled.

## Actual pinned interfaces

- `nusb 0.2.11`: `DeviceInfo::instance_id`, `parent_instance_id`, `port_number`, VID/PID, cached product and cached serial, and opaque enumeration identity `DeviceId`. This is passive cached enumeration; never fetch unavailable string descriptors. See https://github.com/kevinmehall/nusb/blob/v0.2.11/src/enumeration.rs .
- `rynk-usb` pinned c803cdf737f6f0b3395a7a0021434176a7009082: discovery filters cached vendor interface triple; it does not open devices. Connect opens the selected device and claims its vendor bulk interface. See https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rynk/rynk-usb/src/lib.rs .
- Only protocol DeviceInfo and GetCurrentLayer reads are attempted by this candidate. Those read operations necessarily transmit USB request frames, but no setting changes, matrix/key capture, unlock, update, bootloader or flash commands are implemented here.

## Session sequence

1. Explicit expected product, serial, canonical Windows device-instance ID, parent-hub ID+port, and TMK VID/PID. Reject unavailable descriptors, invalid serial/default identity, duplicate Rynk interfaces, or ambiguous same serial/instance/port.
2. Native per-account private handle reservation on exact serial, device instance, and parent/port; all three must succeed. No wait, no fallback/adoption, all failure paths release earlier reservations.
3. Re-enumerate and compare the exact opaque devinst plus cached identity, then match exactly one upstream vendor handle and fence enumeration again.
4. Connect only that handle and bound the handshake/read timeouts. Compare real protocol identity and passive enumeration after claim, read a single layer, and verify both again before returning it.
5. No retry or auto-select; driver/client drop before reservations. Cross-user ownership and arbitrary other vendor applications are not protected by this TMK account-scoped lock.

The three locks prevent two cooperating processes from using the same serial, same OS instance or same physical port under the same account. The nusb opaque ID is not persisted across plug events. The same port is not proof the same board is attached. Re-enumeration and protocol fences detect known identity changes, but cannot eliminate the OS-level hot-unplug/replug race around interface claim.

## Before enabling

Validate Windows nUSB cached descriptors and real WinUSB composite vendor interface on every supported physical board, verify actual identity stability and Windows driver install requirements, qualify cancellation/reconnect while claims are pending, establish authenticated named-pipe owner and per-user peer/SID ownership, investigate process/user coexistence, and assess stale or spoofed USB serial handling. Only then consider a limited read-only beta. macOS native runner unavailable; no compatibility claim.
