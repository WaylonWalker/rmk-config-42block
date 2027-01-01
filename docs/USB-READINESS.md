# USB connection readiness

Choose an exact USB product and non-default serial, then **Read only** or **Edit**. The app checks an existing local serial lease without claiming the USB interface or changing a board. This is an advisory snapshot: **Ready to open** means no local session was found, not that the OS interface claim is guaranteed. **Busy** means an exact local session or enrolled identity was found; **Availability unknown** means the check did not establish availability. External browser/configurator claims can only be discovered by the actual connection attempt.

Passive checks use the existing read-only inspect helper only, at most one in flight, bound to the selected identity and session generation, refresh after 12 seconds. No automatically archived leases or stopped owners. A leftover connection is an explicit Advanced/Connection help review; move only the reviewed stale socket aside. The exact serial is rechecked on actual open.

Explicit Edit first performs the same exact read-only identity/layout verification, then opens the guarded bound USB editor, retaining preview, physical confirmation, one setter, readback and relock. No auto edit when scanning, no enrollment, and no takeover of saved boards. Same-board cooperative handoff is separate work. Unknown can be tried explicitly; no connection is guaranteed.

If an ordinary key references a combo, re-read the layout, select the replacement and enable Review combo effects to request a read-only, exact before/after review. Guard rules continue to refuse unsafe or ambiguous changes.
