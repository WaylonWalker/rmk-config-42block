# Background board discovery and unified board list (candidate)
Source 73cebc415a39 baseline. The manual Scan devices action used to reset the
session and serial worker, including stopping its watcher, before running one
backend list. Automatic scans now run independent read-only lanes:
USB every 2s focused / 5s unfocused, already-connected BLE every 6s / 15s.
At most one process per transport; bounded capture/size and generation
cancellation, no interface open, HID claim, pair/connect, owner mutation or
device selection. The pinned backend `--list --transport ...` enumerates
descriptors and connected BLE devices; paired status is a separate check.
No new dependency or OS-specific background service.

Exact user-selected Device identity is remapped through list reordering;
missing/ambiguous selections clear confirmation and lease review. Transport
failure makes its detected choices unavailable but does not infer an active
owner/session disconnected. Confirmed missing direct read-only identity clears
layout, key/search and status and detaches only the temporary viewer. Shared
owner remains independent and may follow USB to BLE. Active editing, enrollment,
maintenance, diagnostic and firmware transfer windows pause background updates;
results from obsolete generation or busy operations are discarded.

BOARDS shows saved profiles and detected/session rows together. Only exact
USB product+serial can deduplicate a saved profile; similar names and
unproven BLE identity remain separate. Connected temporary SAM appears as
read-only/editing session, not silently enrolled. Selecting a detected row
only highlights it in existing explicit onboarding; no automatic board
substitution or claim. 
Explicit previously verified temporary USB viewers may remember one pending
read-only reconnect within this app session. A successful discovery snapshot
must first prove absence of the exact serial, then a later snapshot must show
its unique exact product+serial; existing selected USB inspector repeats its
registry and exact lease checks. Ambiguous/mismatched identity, failed attempt,
manual cancellation or any explicit new selection prevents automatic retry.
Never reopen an edit or claim an enrolled board. Generic cable/port illustration
is not CAD; one short focused animation respects egui animation time and
TMK_REDUCE_MOTION=1, static while unfocused. Actual physical USB/BLE qualification remains pending.

At integration, clear any independent reservation readiness cache and pending
USB edit consent in `invalidate_discovery_selection()` as well as the existing
confirmation/lease fields. Do not turn a discovery snapshot into write authority.

Test entry: cargo test --target x86_64-unknown-linux-gnu --locked --manifest-path
tools/rmk-desktop/Cargo.toml --bin rmk-desktop. The native synthetic fixture
`tests/fixtures/autoscan_native.sh` captures actual Xvfb app screenshots before
and after USB removal, without clicking Scan. It then explicitly opens the
synthetic USB reader once, unplugs, rejects a different same-name serial,
and verifies exactly one automatic read-only reopen of the original. No
real device operation or authority is involved.

## Remembered boards
Linux loads the bounded local memory store in a separate worker. Only an
explicit USB or paired BLE read/open whose accepted status proves runtime
identity consumes the one-shot remember intent. Automatic replug, discovery,
polls, edit sessions and saved managed owner status cannot create records.
Bluetooth records keep verified Rynk serial/product and exact OS ID separate
from USB, even with the same serial. Local Forget removes only the memory
record, cancels any pending remember intent, and never changes pairing,
firmware or managed owner/service. Remembered offline is displayed only after
a successful transport snapshot; unavailable scans are not proof of offline.
See remembered-boards.md for atomic storage rules. The actual native synthetic
fixture isolates XDG_CONFIG_HOME, verifies no file from passive detection and
one exact record after explicit read and automatic reconnect.

## Local nickname
Every remembered record (live, detected, offline; or an exact remembered
USB identity also shown as a managed profile) exposes Rename and explicit
Save/Cancel. The draft is bounded to 64 characters; the same storage validator
limits UTF-8 bytes, strips only surrounding whitespace, rejects controls and
hidden formatting. Typing or cancelling never writes. Save queues a single
atomic local rename through the memory worker; product, Rynk serial, transport
and BLE OS identity remain unchanged. A managed owner alias, enrollment and
service remain untouched. The active header and disconnected banner may show
the exact verified record's local nickname; protocol and geometry matching use
the real product, never the display label. Forget removes only this local
record, not current viewer/owner/pairing. The synthetic native test covers
nickname persistence after replug and process reopening and Forget persistence
after a later app reopen and passive discovery.
