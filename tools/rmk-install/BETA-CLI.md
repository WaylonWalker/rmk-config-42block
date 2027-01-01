# Optional beta-local agent CLI (source candidate)

This source is **not yet part of the published beta archive**. A future exact
archive must include the reviewed source, matching native status binary, the
isolated CLI entrypoint and manifest. Stable package management and systemd
services are not updated or enabled by this feature.

## Packaging

After assembling an otherwise complete Workbench release root named
`tmk-workbench-beta-<first 12 chars of SOURCE-COMMIT>`, copy the matching
`owner-inspect-source` (exact current repository `tools/rmk-install/tmk-rmk-owner`),
`rmk-status`, both owner unit templates, `SOURCE-COMMIT`, and `VERSION`.
Before generating final SHA256SUMS, run:

```sh
python3 tools/rmk-install/stage_beta_cli.py --directory /absolute/staging/tmk-workbench-beta-<source12>
```

This adds the beta-local `tmk`, `tmk-beta-owner-read`, `tmk-agent-source`,
inventory projector/doc, `BETA-CLI-MANIFEST.json`, and final `SHA256SUMS`.
It refuses any overwrite or source-helper mismatch. The outer public archive,
installer allowlist and manifest hash still must be independently verified for
that exact source; staging is not publishing or installing.

## Explicit installed entrypoint

After the exact new optional installer is published and qualified:

```sh
beta="${XDG_DATA_HOME:-$HOME/.local/share}/ticklemykeys/rmk/beta/releases/tmk-workbench-beta-<source12>"
"$beta/tmk" --help
"$beta/tmk" schema --json
"$beta/tmk" devices --json
"$beta/tmk" behaviors usb-devices --json
"$beta/tmk" behaviors inspect --profile default --json
```

An explicitly selected unowned USB keyboard may be read with
`"$beta/tmk" behaviors inspect --usb-device NAME --serial SERIAL --json`.
The request takes a temporary read-only lease and must close it before success.
Never share the discovery serials or private layout externally. Any busy or
uncertain lease is refused; no takeover or automatic retry.

The beta package uses its own exact per-tag path and local checksum manifest.
The schema only advertises the admitted read-only operations with absolute
beta-local executable paths. It cannot update, upgrade, rollback, uninstall,
write configuration, change service state, enroll, unlock, flash, or install a
skill. Use the stable canonical package for its own management operations; no
stable current symlink is read or changed.

Local checksum admission detects accidental corruption and unreviewed files; it
is not an authenticity claim against a malicious actor controlling the same
user's filesystem. The official outer pinned installer provides package
provenance. Physical USB/BLE operation remains separate from synthetic
qualification.
