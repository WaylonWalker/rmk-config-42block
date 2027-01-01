# Workbench error recovery and fault-injection plan

Scope: source e0d3530c29e102fb14251fb29926da65273924d5 and its exact
0.4 beta lineage. These are engineering controls, not a claim of physical
SAM qualification. Prefer resolving a temporary read problem without an
interruption. Do not reinterpret an uncertain operation as successful.

## Policy

- **Recover quietly:** only a verified, side-effect-free read against the
  same live identity. Bounded retry/backoff, no repeated input or owner
  change, never adopt data from a different identity or generation.
  A useful inline progress label is enough while recovering.
- **Guide an explicit action:** disconnected keyboard, unsupported protocol,
  OS pairing/permission, ambiguous identity, unavailable capability or
  required user choice. State the actual problem and the smallest safe
  next action beside the relevant control, not a stack trace or toast.
- **HOLD:** possible or acknowledged write/flash, incomplete relock,
  uncertain owner teardown, electrical fault, physical identity mismatch.
  Keep the outcome visible, prevent repeat writes/transfer, require a
  separately verified recovery. Never automatically retry a mutation.
- **Technical details:** bounded, local, opt-in disclosure for debugging.
  Never let diagnostic stderr clear busy, grant permission, replace status,
  flood the critical event queue, or be automatically transmitted.

## Failure modes and deterministic checks

| Failure / evidence | Class | Desired recovery / user-visible behavior | Deterministic synthetic regression / fault injection |
| --- | --- | --- | --- |
| Shared owner reports connected but layout GET times out, is incomplete, or arrives from another generation; previous stale-capture edit required explicit re-read | Recover quietly only for exact managed read-only owner; edit capture remains explicit | Discard stale geometry/actions/search. Two delayed read-only GET retries (350 ms, 1100 ms), same product+serial, owner session generation, GUI generation and socket. No retry while an editor, teardown, re-open, maintenance, diagnostic, transfer or mutation fence is active. Only after exhaustion offer Re-read layout. | Exact fake managed owner: first two layout GETs fail, third returns matching complete layout; no raw error on normal surface. Inject stale request ID/session change before delay; no old GET/adoption. Seed edit fence/guarded owner and verify no retry. This patch. |
| Backend warning/stderr flood was treated as Event::Error and cleared busy | Recover/diagnostic only | Rate-limited nonblocking diagnostic event; eight bounded lines under Connection details, never status or operation completion. Status and terminal outcomes still use their existing critical event channels. | Fake native watch emits 70 stderr lines while status is live; app recovers layout, no raw warning displayed. Unit test busy remains set and log bounded. This patch. |
| Manual scan yields partial USB/BLE descriptor failure | Recover quietly | Show unavailable transport rather than stale eligible device; passive discovery retries on its bounded cadence. Raw errors local details, never auto select/claim another device. | Fake transport list error followed by successful list, selected permission cleared on missing/ambiguous identity; already-covered autoscan tests plus this patch routing manual raw failures. |
| USB unplug left stale SAM row until explicit scan; reconnect feedback was opaque | Recover quietly only previous verified explicit read-only same serial | Independent passive USB/BLE enumeration. Remove stale detected row, clear old geometry and permission. Show remembered offline and brief generic reconnect guidance. Require observed absence then unique exact product+serial, existing fresh owner/lease checks, one read-only reopen; no reconnect to a different same-name board, no edit reopen. | Existing exact native fixture: unplug USB, other same-name serial, then original; exactly two read-only layout/watch pairs, no owner mutation. Stale async generation and duplicate identity tests. |
| Bluetooth keyboard still types while Waybar/Workbench is offline | Contextual; recover exact existing management link only | Typing is not evidence of a live management connection. Distinguish paired from connected and management transport from keystroke output. Existing enrolled owner may follow exact serial USB/BLE; clear stale geometry offline. Show OS pair/connect guidance only when required; do not pair, trust, enroll or restart owners automatically. | Fake exact enrolled USB→BLE→offline and paired-but-disconnected descriptor; no stale layout nor cross-serial substitution. Prior shared-identity tests; actual physical BLE transition remains qualification. |
| `claim_interface failed: interface is busy (errno 16)`; stale reservation socket / no local reservation socket | Contextual action; potentially HOLD if edit closure uncertain | Read-only precheck exact descriptor/registry and local lease; absent reservation means available, not an error. Existing managed owner clearly shown. Do not stop another process/owner. Explicit same-serial stale archive only after reviewed inode and fresh checks; use deliberate Take control flow only with exact selected owner. | Fake live/absent/stale lease, wrong serial and stale inode; read-only readiness, no auto archive; managed owner not stopped on detection, direct/take-control teardown fence tests. Prior source gates. |
| User plugs wrong board or two keyboards share product name | HOLD identity, then contextual reselect | Exact unique product+serial or verified BLE OS identity. Any conflicting identity/session fail closed; no automatic fallback to similarly named board. | Two same-name devices, duplicate serial with changed product, mismatched status/layout and stale receipt. Exact identity tests; no automatic GET retry on mismatch. |
| RMK/Rynk 0.3 vs 0.4 mismatch; older client cannot read newly flashed SAM | Contextual action | State actual incompatible wire version; use matching supported app/firmware. Do not silently downgrade, flash or reset storage. Prior 0.3 stable path remains. | Pinned synthetic 0.3 packet to 0.4 decoder and inverse; typed mismatch and explicit version guidance, no write or handshake fallback. Existing native/browser protocol tests. |
| Hidden Hyprland workspace caused native ANR | Architecture, not user recovery | Keep Wayland render/event loop responsive; bounded unfocused polling, no blocking swap on hidden window. No advice to disable compositor ANR. Direct physical Hyprland/NVIDIA gate not equivalent to Xvfb/Sway. | Existing actual headless Wayland transitions, nested compositor A/B on physical host, status flood and disconnect; direct host test still needed. |
| Layout search/capture stale after an edit; combo conflict/last momentary route | Contextual deliberate edit; uncertain mutation HOLD | Refresh locked exact capture before showing next preview. Detailed existing combo/route conflict, refuse protected edit; advanced preservation only explicitly confirmed constrained behavior. Never retry a write, simulate unlock, rewrite combo definitions, or remove last route without proof. | Prior native editor tests: stale capture generation, same-session MO inverse, ordinary combo refusal/advanced preserve, altered capture, lost readback, relock false. Keep editor UI refusal and recovery text visible. |
| Physical challenge typed/tapped wrong; SAM matrix clearance failed with unmapped R3C0 reported, thumbs unresponsive | HOLD physical evidence / uncertainty | Human-only exact diagnostic, device-reported challenge, require keys released; no capture on persistent baseline, verified relock or HOLD. Cached firmware event state is not electrical proof. Persistent unmapped bit may indicate fault; do not repeatedly press same-row keys until unpowered inspection. | Inject failed arm, nonempty baseline, disconnect before relock, identity changed, invalid bitmap dimensions. Assert no capture/values on unverified relock, no automatic retry or electrical inference. Existing SAM diagnostic tests/physical evidence. |
| Guarded direct edit or Take control process exits before verified relock/teardown | HOLD | Preserve explicit closure/recheck fence; block new edit, owner changes and flash. No generic reconnect or read-retry can clear fence. | Kill fake owner mid-transaction; stale generation completion, missing socket or retained reservation, exact recheck. Existing direct fence09b and take-control tests. |
| First-time/upgrade flash, generic bootloader cannot prove keyboard assembly; old keymap/rollback not complete | Contextual preflight then HOLD | Explicit physical keyboard/controller, exact signed-off UF2 bytes, mounted session identity, verified recovery file and reset limitation. No automatic bootloader/mount/upload, no flash without separately reviewed admission. Exclusive write, no retry on uncertain or partial copy. | Wrong family/address/digest, mount swapped before open, existing destination, short write/unplug/sync failure, missing rollback/evidence. Existing fake sink tests; private Shortblock preflight only, public default has no transfer. |
| Native binary required newer glibc than target loader | Contextual, release guard | Build and verify advertised compatibility floor, loader and no-device startup before publication; precise requirements if unsupported. No attempted installer replacement. | Read ELF symbol maximum and actual no-device launch on Ubuntu22.04 (desktop≤2.35/status≤2.35); package check. Existing portable release gate. |
| Local remembered file save/rename/forget fails or is corrupted | Contextual local operation | Storage is not trust/ownership. Explicit save/cancel, atomic bounded private file. No automatic re-creation from scans or repeated status. Show local storage issue and safe retry only after explicit user action. | Existing local storage malformed/symlink/atomic/concurrency tests; actual native Rename Save/Cancel and Forget survive reopen and passive detection. |
| Unknown physical geometry / no supported model artifact | Contextual limitation | Display exact reported layout if verified, mark absence of CAD outline honestly; no substituted design or fabricated wiring. | Unknown board, wrong revision, stale layout transport, source provenance tests. |
| Permission/USB detection unavailable, missing owner helper | Contextual setup | State data cable/device permissions or missing compatible helper. No auto sudo, arbitrary udev change, claiming or service start. | Fake permissions denied and missing helper, incomplete descriptor list; no connection/owner write. |

## Implemented in this narrow source candidate

Shared layout recovery only; no watch-service restart or spontaneous HID
open. Eligibility checks exact configured active managed profile, live status,
product+serial+session+socket, GUI generation, and no active unsafe fence.
Incomplete and same-owner generation-stale layout replies are discarded;
different product/owner or contradictory same-generation transport stop the
viewer. A successful matching complete reply clears the retry budget. The
caller explicitly resets it on new session/explicit Re-read. Each queued GET
has a retry permit which any explicit owner action clears, including while
that GET is still in flight; a late failure cannot schedule a retry after
an operator action. A dedicated regression covers the late failure.

Diagnostic stderr is separated from operation errors, capped/rate-limited
and never clears busy. Normal offline status uses existing waiting and
reconnect UI; raw status errors are retained in local Connection details.
Manual discovery raw failures are also details, while passive retry remains
bounded. Actual owner/action errors and all uncertain editor/transfer outcomes
remain visible. Future next patch: split typed owner helper read completions
from mutations and design same-owner subscription reconnect with explicit
proof; no blanket retry in this source.

Test: native locked default and first-flash feature regressions plus
`tests/fixtures/read_recovery_native.sh` under software-rendered Xvfb.
No real hardware or private user data involved. No publication.

## Follow-up: owner helper reads

The read-only `list`, `status` and exact `status --profile ID` requests have their own completion type and explicit generation/ticket. One bounded retry after 350 ms is allowed only on process/capture/JSON failure (10-second timeout per attempt); structured service or identity errors are not automatically retried, and ordinary identity checks remain in force. Explicit owner intent or generation reset cancels the worker read and its backoff. Registry or status completion from an obsolete request cannot consume pending enrollment or mark a newer owner operation complete. No owner start, restart, pin, enrollment, stale archive, edit, upload, or flash command participates. Native synthetic fixture exercises a failed then recovered list and exact profile status plus prior layout retries; targeted worker fixture checks structured errors and cancellation.

## Event-driven recovery matrix (b7 candidate baseline)

This is a source-only extension of the earlier typed read recovery, rebased onto the frozen b7 Workbench candidate. A managed viewer reconnect opens only its existing exact read-only Unix status socket. It preserves last verified product, serial, owner profile, socket and firmware generation as a verification floor, not old layout or write authority. Two attempts at 350 ms and 1100 ms, five-second first-status bound, reset budget after 10 seconds verified live; no service restart or alternate board. A valid same-owner offline report remains offline and waits on that socket. Explicit Disconnect/selection/owner action cancels recovery. Changed serial, regressed generation, malformed identity, guarded status, open/uncertain editor, transfer and operation fence do not auto-recover.

| Injected event | Expected recovery | Authority boundary |
| --- | --- | --- |
| Exact managed watch EOF, first reopen EOF, second verifies | Two same-socket opens; fresh layout; stale events ignored | No physical HID claim, enrollment, service restart or write |
| Same-name wrong serial, lower generation, guarded state, explicit disconnect | Stop; no automatic rebind | Old geometry and plan cleared; exact explicit recovery |
| Unverified direct USB busy or permissions | Contextual reason and local diagnostic detail | No raw string triggers a claim, retry, unlock or archive |
| Unplug during guarded edit; old completion or physical return | Fence remains until matched clean actual closure | No automatic Edit; uncertain closure requires explicit read-only review |
| Clean guarded close then explicit reload | Exact selected USB inspector only | No stale edit session or automatic mutation |
| Verified direct USB EOF, old scan/status/layout, same-name other serial, then exact physical return | Existing absent-then-unique exact read-only reopen | No edit, auto-enrollment or trust substitution |

Queued synthetic tests invoke real Desktop event drain, generation gates and recovery ticks. Native Xvfb fixture runs actual built window and fake helpers (no real boards): initial list/status and layout faults plus exact watch EOF/reopen exhaustion path. Raw argv allowlist proves read-only socket opens and passive enumeration only. Physical Hyprland/BLE/USB unplug and hardware lease behavior remain unqualified; synthetic validation is not physical proof.
