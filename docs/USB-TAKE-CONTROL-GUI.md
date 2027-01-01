# Take control in Workbench

For an already saved, connected read-only USB board, click Edit. Workbench passively reviews the exact current managed owner and exposes **Take control** only with a fresh exact ready receipt. Your click explicitly requests the cooperative handoff for that board. The helper independently rechecks identity, service PID/socket and generation before the one authorized graceful yield. No force-close or external application kill. If an external application owns USB, close it yourself.

The GUI keeps the helper stdin pipe open for the temporary session. It verifies the helper's bounded exact acquisition receipt against a fresh independent backend status before watching; subsequent session changes refuse editing. Existing private bound layout, challenge, explicit preview/confirm, one setter/readback/relock remain unchanged.

Cancel or Read only closes the helper parent pipe; no forced signal. Firmware transfer and new edits remain fenced while helper teardown is pending. Once the helper exits, the GUI rechecks the exact same selected saved profile read-only (no automatic owner start by GUI); if service restoration did not succeed it reports actual status. Another selected board is not switched. No new firmware, registry changes or hardware writes are part of Take control itself.
