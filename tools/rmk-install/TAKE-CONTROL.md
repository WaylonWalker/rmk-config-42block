# Cooperative Take control (source-only candidate)
This is an explicit same-board USB handoff from our own selected managed
read-only user service to a temporary identity-bound guarded editor. It is not
a force-claim mechanism, not automatic, and not authorization for a key write.

## Local CLI contract
First inspect with explicit selected profile, exact device, exact non-default
USB serial, exact managed socket, and current live USB owner session_generation:

    tmk-rmk-owner inspect-take-control --profile ID --expected-device PRODUCT --expected-serial SERIAL --expected-socket PATH --expected-generation N

The bounded JSON has schema 1, state ready or blocked, profile_id, product,
serial, socket, generation, reason, and owner_token only on ready. Inspection
does not open a keyboard or stop a process. The token binds actual service
MainPID, private socket inode/ctime/device and live session generation; it is a
freshness binding, not authentication. The same-user private socket boundary
remains unchanged.

After explicit user confirmation, start the following as a child with a
dedicated open stdin pipe (no input data) and captured stdout/stderr:

    tmk-rmk-owner take-control --profile ID --expected-device PRODUCT --expected-serial SERIAL --expected-socket PATH --expected-generation N --expected-owner-token TOKEN --edit-socket FRESH_GUI_EDIT_SOCKET

The new socket must be a previously absent gui-edit-PID-hex.sock path in the
same private runtime directory. The helper rechecks the exact enrollment,
USB descriptor, live managed service/peer, socket stamp and generation under
existing registry lock, and sends only the existing graceful stop command to
the verified service MainPID over that same accepted socket. A refused,
mismatched, timed-out or incomplete yield never opens an editor. No systemctl
stop/kill, kernel detach, user process kill, broad service shutdown, stale
unlink, enrollment changes, USB/BLE fallback, or firmware flash. Other boards
and login enablement are untouched.

Systemd invokes ExecStop even on process self-exit; the existing service-stop
path now treats only the exact managed unit with MainPID=0 and both selected
socket/serial lease absent as a successful no-op. See
https://www.freedesktop.org/software/systemd/man/254/systemd.service.html
(ExecStop). Handoff waits for inactive/dead/success (not merely is-active
false, which includes restart delays) and both exact paths absent. If an
external process holds USB, close it yourself. No arbitrary browser/app
termination. Do not archive a live or ambiguous lease; existing reviewed stale
lease inspection/archive remains separately explicit and unchanged.

The temporary backend acquires the existing exact serial lease and validates
actual USB descriptor and fresh protocol identity; it never accepts a name
alone. The helper independently checks new socket same-UID child PID and fresh
guarded session before emitting one JSON line:
schema 1, state acquired, profile_id, product, serial, edit_socket, child_pid,
actual session (exact existing seven-field Session). Nothing is emitted before
acquisition. The caller must compare that receipt to independently read fresh
exact bound socket status/layout and require valid locked capture. A successful
yield or receipt is NOT confirmation, unlock, or permission to change a key.
The existing ordinary single-HID preview/physical challenge/apply/relock gates
remain the only edit path. No hidden retry after an uncertain write.

Closing the parent stdin pipe (or receiving any data) cancels; before acquisition
the helper exits without opening an editor, after acquisition it closes the
temporary backend's own parent pipe and waits for graceful shutdown/relock.
No forced kill. On child failure/cancel/end, it restores ONLY the exact original
managed read-only service after clean inactive state and absence of both paths,
without enabling or replacing another service. Changed enrollment, stale or
competing lease, still-closing child, or failed unit leaves a clear refusal; use
existing exact-board Start owner/reviewed stale recovery explicitly. A helper
crash or lost stop acknowledgment is uncertain: recheck actual selected owner,
not automatic takeover or retry. No promise to restore a live edit after crash.

## Verification scope
This source candidate's tests exercise fake profiles, exact PID/socket races,
stale review/cancel, refusal, competing lease, failed child, held shutdown,
actual parser dispatch, clean self-exit and restart delay controls. Tests use
disposable fixtures only. No new device or edit command in the actual backend,
no physical board/device test, no production installation. The GUI integration
must independently validate acquisition and preserve all existing write gates.

### Teardown is not merely helper exit
A successfully acquired helper returns exit status zero only after the actual
guarded child has been waited, the dedicated edit socket is absent, and the
exact original managed owner restoration was accepted. A timeout waiting for
the guarded child, surviving edit socket, competing lease or failed restoration
returns nonzero. No force or automatic retry. The UI independently checks
socket absence and fences firmware/other owner/edit operations on any uncertain
teardown. Re-observe the exact selected read-only owner before clearing a
failure fence; a process exit alone never proves relock or ownership release.
