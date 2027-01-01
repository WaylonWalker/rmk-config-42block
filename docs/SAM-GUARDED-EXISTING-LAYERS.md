# Guarded existing-layer editor — source candidate, physical HOLD
Requires matching temporary bound USB owner and already-compiled layer slots.
The GUI lists the reported allocated layer count, offers ordinary HID actions on
transparent nonbase slots, transparent fallthrough on nonbase ordinary keys, and
base ordinary key -> Hold layer N (MO). No creation of slots, TG, TO, default-layer
change, No, arbitrary bytes, macro, tap-hold, sticky or editing an existing hold
route. No flash or release.
Pinned upstream c803cdf737f6f0b3395a7a0021434176a7009082
[Action](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk-types/src/action/mod.rs),
[dispatch](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/keyboard.rs),
[held layer](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/keymap/mod.rs).
A LayerOn action calls hold_layer on press and release; held_layers removes
same-source hold on release. Require default/current layer zero, transparent
higher slots at every existing/new hold position, ordinary underlying base key,
complete bounded simple keymap and empty macro/Morse definitions; reject all
other nested actions. All possible physical-coordinate fallthrough actions are
checked against active combo/fork triggers and outputs. Protect challenge
coordinates across all layers. State proof is rechecked before confirmation and
after physical unlock (before setter); one setter and exact readback + relock,
no arbitrary raw writes or retries. Legacy ordinary-only preview remains
unchanged; agent layer plans stay read-only and do not authorize writes.
Fixture only. Physical SAM 4-slot firmware validation is separate; this source
never generates firmwares or modifies the installed package.
