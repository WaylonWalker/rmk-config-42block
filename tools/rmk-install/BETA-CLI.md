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


## Separate theme-only package variant (source candidate)

The ordinary flat32 beta remains read-only with no local theme CLI command.
The separately qualified theme-only variant has exactly the same 32 flat files
plus a single root `THEME-PREFERENCE-MANIFEST.json`; it does not include or
admit factory source/build, firmware review/transfer, profile switching,
device writes, owner management or hidden toolchain dependencies. The native
feature is `theme-cli-lab` only. Local theme controls need no Python 3.11+,
Rust or compiler installation; the supported beta CLI interpreter remains
Python 3.10 or newer.

The packaging step accepts explicit `--theme-desktop-sha256` and
`--theme-catalog-sha256` together. It stages the single marker only for the
exact expected flat ordinary base inventory and a feature ELF with the durable
catalog-specific native capability marker. Actual package qualification must
also verify the typed headless schema and real installed CLI. The ordinary
32-file default staging has no marker. The exact release archive/sidecar and
allowlist must be reviewed separately, not a general widening of the current
ordinary installer.

When the exact package-local schema admits these operations, use its absolute
entrypoint:

    tmk theme list --json
    tmk theme get --json
    tmk theme set KEY --json

Use an exact available key; ask the user before an explicit local preference
write. Read the current preference following uncertainty, never automatically
repeat a save. The actual native helper returns `tmk.theme.preference.v1` with
catalog identity, exact preference or explicit refusal. Theme changes affect
only the local Workbench appearance. Keyboard, owner, OS and terminal palettes
remain unchanged; JSON remains plain and no unsigned source helper fallback is
allowed. `tmk skill show --json` in the admitted theme-only package includes
the exact local routes. No current installer or release is claimed by this
source candidate.
