# Temporary exact USB behavior reader (backend-only candidate)

This local server has one purpose: inspect the explicitly selected physical USB keyboard through the existing private owner socket protocol. It is not an installed service, enrollment action, guarded editor or physical qualification. The later native app must stop/reap **only its own** direct reader, verify the exact selected product+serial using its existing readiness/preflight, and keep the parent stdin pipe open. It must not take over any current owner, restart a service, change the selected device or treat a stale socket as removable.

Backend invocation (not a customer install command):
```sh
rmk-status --serve --socket "$private_path" --exact-device --transport usb --device "$product" --temporary-read-serial "$serial"
```

Only status/watch/layout/behaviors commands are accepted, with private socket UID validation. No edit preview, plan, bound JSON, apply, stop, flash, ownership or enrollment operations. Parent EOF closes the sole temporary connection. The exact descriptor identity and protocol DeviceInfo must agree; the existing per-serial lease is acquired before physical USB access. No auto reconnect. The read-only owner does not construct the edit gate. Macro summaries remain redacted; see the selected-owner behavior inspector. There is no new firmware.

On parent EOF the read future/driver is dropped before serial lease and socket guard cleanup. A clean return requires **both** exact paths absent (not merely an exited watch or closed stdin). The app must still retain its exact child, generation and socket until successful process exit and exact path-absence verification, and hold any uncertain teardown for explicit review. It must not retry against another board or auto-promote to a guarded edit. Unit tests use only parser, private socket pairs and synthetic EOF; actual USB qualification remains pending.
