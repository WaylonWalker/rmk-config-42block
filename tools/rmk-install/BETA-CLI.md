# Optional beta-local agent CLI (source candidate)

The ordinary beta-local CLI has its own exact per-tag package. The two optional components below are source candidates, not part of the ordinary or previously published archive. Stable package management and systemd services are not updated or enabled by these features.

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

## Optional components (separate qualification; not ordinary package content)

The default staging command above must keep the ordinary flat 32-file archive shape. It does not stage a factory component, review helper, writer, or hidden dependency. The explicit optional factory source component is admitted only when its root `FACTORY-COMPONENT.json` and all 11 pinned package-relative source/template files match. The optional firmware-review component uses the separate root `FIRMWARE-REVIEW-COMPONENT.json` and a fixed five-file `firmware-review/` directory. An outer exact installer/allowlist must independently qualify any expanded archive; do not reuse the ordinary installer for it.

For a separate combined build from the exact same source, compile `rmk-desktop` with `factory-source-beta,first-flash-review-beta` and the native `tmk-firmware-review` helper with `first-flash-review-beta` (never `first-flash-beta`, the private writer experiment). Prepare only these files in a new component directory: `tmk-firmware-review`, `rynk04-review-source.json`, `README.md`, `THIRD-PARTY-NOTICES.txt`, `NOTICE-INVENTORY.json`. The catalog and guide must match the reviewed source; use the scoped dependency notice collector and exact linker-map proof. Then stage explicitly:

```sh
python3 tools/rmk-install/stage_beta_cli.py --directory /absolute/staging/tmk-workbench-beta-<source12> \\
  --factory-desktop-sha256 <reviewed-desktop-sha256> \\
  --firmware-review-component-dir /absolute/review-component \\
  --firmware-review-desktop-sha256 <same-reviewed-desktop-sha256> \\
  --firmware-review-binary-sha256 <reviewed-review-helper-sha256>
```

Either optional component may be staged independently with its own flags; all three review flags are required together. Root checksum entries pin the separate component markers, whose exact nested file inventories and hashes are rechecked before advertisement and execution. No PATH/adjacent source executable fallback. The wrapper executes only the checksum-verified native review ELF descriptor, without inherited loader injection variables; it cannot invoke a writer.

When admitted by the installed per-tag schema:

```sh
"$beta/tmk" firmware catalog --json
"$beta/tmk" firmware scan --json
"$beta/tmk" firmware review --model wyatt-macro15 --candidate ID --uf2 /absolute/file.uf2 --json
"$beta/tmk" factory doctor
"$beta/tmk" factory template
"$beta/tmk" factory new /absolute/new-draft.json
```

Review accepts only the exact build-only Rynk 0.4 Macro15 and standalone central 42-key Ironhorse models. The 9-key View peripheral and physical wiring remain HOLD. Exact local UF2 bytes/range and selected mounted controller are rechecked; no transfer occurs. `--receipt NEW_ABSOLUTE_FILE` explicitly creates a new private mode-0600 local identity receipt, never automatically shared. Factory uses its exact package-relative source/template by default, requires a separately explicit local build/output/cache and Python 3.11+ and available Rust/Nordic toolchain; it never installs dependencies or flashes. `--offline` forbids dependency download. On Python 3.10 the factory component is deliberately unavailable, even if staged; the ordinary read-only CLI and firmware-review route remain usable. No runtime Python or toolchain is installed automatically. No owner, firmware writer, updater or stable management command is enabled by either component.
