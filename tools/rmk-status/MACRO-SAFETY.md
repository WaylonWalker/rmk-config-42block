# Macro inspection and future editor safety

This is a source-only owner-queue hardening experiment. It does not add a macro writer, playback mode, export, or firmware change.

## Current boundary

- The public `behaviors` owner response and its CLI/UI parsers expose only slot number, configured flag, encoded byte count, operation count and text-step count. They do not expose characters, individual operations or raw macro bytes. The firmware capability `macro_writable` is descriptive, not host permission.
- The pinned Rynk 0.4 client has no metadata-only macro getter. The owner obtains each actual macro locally to derive counts: the raw macro temporarily exists in process memory. Do not call this zero-access or secure erasure.
- The exact enrolled or specifically selected owner and same-UID Unix socket peer checks stay in place. A behavior summary is explicit; default status, discovery, and watch must never ask for macro contents. The bounded owner queue must not turn a flood of agent queries into many consecutive macro reads.
- Admit at most one queued or executing behavior summary per owner. The queue retains a permit until the request finishes, even if the requesting client disconnects. On cancellation, check between device requests and avoid beginning the next one; no added transport cancellation or retry is performed mid-request. Existing per-section and overall deadlines remain.
- Reject macro metadata if the sum of actual encoded slot lengths exceeds the advertised shared macro storage. Checked arithmetic prevents overflow. Do not expose partial raw content or substitute an empty macro on an incomplete read.
- Neither legacy socket command strings nor strict v2 requests support macro writes or raw reads. Tests prove unknown macro commands never enqueue or echo injected content. All existing behavior mutation remains subject to its existing typed policy and owner gate.

## Before implementing macro writes

1. Pin the actual firmware protocol and inspect its macro serialization, shared buffer replacement behavior, supported operation types, execution limits, and persistence semantics.
2. Treat viewing macro content as a separate explicit action, only for the selected slot. Never include contents in status, automated discoveries, agent-readable listings, logs, or broad exports. Do not auto-read actual text as part of editing another behavior. Consider a distinct metadata-only firmware API.
3. Review the exact typed old/new bytes and replacement capacity, detect stale capture or related references, and prohibit accidental mutation of other slots. Show text/scripts only in the local user's explicit editor, rather than a generic telemetry log.
4. Reuse the existing exact identity, request/capture binding, physical unlock, single-setter, complete readback and verified relock transaction. Never auto-play a macro or run an implicit retry after an unknown write outcome.
5. Require synthetic refused/accepted/stale/timeout tests plus explicit physical qualification before making the writer available publicly. Do not claim reboot persistence without a separate checked test.

No assertion of macro-edit parity or device behavior beyond verified metadata is made by this branch.
