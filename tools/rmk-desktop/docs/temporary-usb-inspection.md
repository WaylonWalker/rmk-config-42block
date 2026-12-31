# Temporary USB inspection (source-only Rynk 0.4 beta candidate)

For an already-flashed board, the installed Workbench Add board / first-run
panel has an explicit Inspect USB · Read-only action. Select the actual USB
descriptor product and non-default Rynk serial. This is not a model selection,
enrollment, first flash or unlock. Existing USB+BLE enrollment stays separate.

The GUI checks a fresh owner registry before layout and watch and refuses
the selected serial if already enrolled, including inactive owners. Other
boards continue running. No owner stop, service start, shell, pairing or
configuration writes. The native backend new explicit selected-USB mode
must match USB descriptors before Rynk open, acquire existing shared serial
lease before connect, check actual protocol identity before layout/status,
and exit rather than automatically reconnect. The UI checks both layout
and watch identity; failure clears the previous layout and lets the user
scan/select again. A busy external owner is a refusal, not a takeover.
The experimental flash/guarded editor gates remain separate; SAM still HOLD.

Tests: Rust parser and exact identity gates, fake owner/USB argv fixture,
existing other owner, selected serial already enrolled, incorrect layout
identity no watch, no automatic enrollment. No physical qualification or
release from this source-only branch. Rynk 0.3 rollback remains separate. This candidate retains the exact
0.4 handshake and sleep-state mapping; no write or flash authority.
