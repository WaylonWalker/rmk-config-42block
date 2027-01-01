# Read-only behavior counts for local agents

Use the exact installed package's `tmk schema --json` first. The following source candidate is not a released capability.

* `tmk behaviors inspect --profile ID --json` reuses one explicit enrolled read-only owner. The helper verifies identical managed service PID and socket inode, enrollment and protocol identity before/after the bounded read. No second device claimant, restart or fallback.
* `tmk behaviors usb-devices --json` enumerates local exact USB identities, including the enrolled profile if any. The serial is local selection data, never send it externally.
* `tmk behaviors inspect --usb-device NAME --serial SERIAL --json` is an explicit temporary read-only USB claim for one exact unowned serial only. A live, stale, ambiguous or unavailable lease refuses. The pinned backend owns the single atomic lease and checks the Rynk descriptor/protocol identity. Helper verifies peer PID and owner UID for each request. Success requires parent EOF, child exit 0 and absence of both its socket and exact serial lease. No automatic recovery, mutation, unlock, firmware, enrollment, service or takeover.

`tmk.behaviors.summary.v1` returns per-category state, reported slot count and configured count when available; sticky reports named and default profiles read without inventing occupancy. Macro read is a redacted aggregate of encoded bytes, operation count, and text-step count; no macro content or action labels leave the owner. Unavailable/unsupported counts are null, not 0. Timing scalars and firmware-declared macro capacity/writable flag are not authority, measured free storage, or execution guarantees. Contract protocol version 0.4 refers to the included verified backend, not inferred firmware revision. A failed/uncertain close produces refusal and no counts. Profile snapshots are not proof of physical key behavior.

Requires a checksum-matched current full TMK tools installation; standalone graphical beta archive alone does not include the CLI. All tests use synthetic private Unix sockets and fake USB enumeration; no physical qualification.
