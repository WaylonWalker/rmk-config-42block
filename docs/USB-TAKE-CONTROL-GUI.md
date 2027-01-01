# Take control in Workbench

For an already saved, connected read-only USB board, click Edit. Workbench passively reviews the exact current managed owner and exposes **Take control** only with a fresh exact ready receipt. Your click explicitly requests the cooperative handoff for that board. The helper independently rechecks identity, service PID/socket and generation before one authorized graceful yield. No force-close or external application kill. If an external application owns USB, close it yourself.

The GUI keeps the helper stdin pipe open for the temporary session. It verifies the helper's bounded acquisition receipt against a fresh independent exact status before watching, and later session changes refuse editing. Existing private bound layout, challenge, explicit preview/confirm, one setter/readback/relock remain unchanged.

Cancel or Read only closes the helper parent pipe; no forced signal. Firmware transfer and new edits remain fenced while helper teardown is pending. To release that fence require helper success and absent exact temporary socket; do not release it if teardown is unknown even if helper exited. If uncertain, an explicit Check previous keyboard action reopens only the exact saved profile read-only, and the fence clears only after a freshly verified same managed USB identity, read-only helper's new exact service/peer PID+socket+generation readiness proof, and absent exact temporary socket. A stopped, offline, changed or other board never resolves the fence. No automatic managed owner start by GUI; if restore failed, report actual state and keep protected operations blocked.

No new firmware, registry changes or hardware writes are part of Take control itself.
