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
"$beta/tmk" skill show --json
"$beta/tmk" skill show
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

## Discoverable agent contract (next source candidate)

`skill show --json` (or `--skill --json`) returns `tmk.agent.skill.v1`.
This is a package-specific, read-only discovery document, not a generic action
executor. Its `operations`, `unavailable`, and `unimplemented` reflect the
same fresh admission policy as `schema --json`, with absolute argv, access
and scope. Only an operation listed in `operations` can be invoked. Agent
software must re-query the registry before each operation: a previous skill
response, cached command, feature marker, action ID, or documentation is
not authority. No raw action dispatch, owner takeover, writes or firmware
transfer. Future typed action registries need their own exact admission and
explicit consent; they are not present merely because a schema mentions them.

The human skill names the exact beta-local path, not whichever stable `tmk`
happens to be on PATH. A missing, tampered, or Python-ineligible optional
component has no callable guide or optional operations. When admitted,
firmware review reports catalog/scan/result/refusal schema names; a private
receipt is an explicit new local file only. Factory reports its exact source
and toolchain prerequisites and local source-only build workflow; choose
`--offline` to forbid dependency download. Source build and any private file
creation require the appropriate explicit user approval, not a package
capability flag.

The prior d9c6 private artifact remains immutable and does **not** receive
these next-source commands retroactively. It can already use `schema --json`
and `skill show` in its verified beta-local CLI. The separate
`install_optional_beta.py` reviewer/installer is exact d9c6-only and defaults
to verify-only; see the independent OPTIONAL-INSTALL-REVIEW.md source
candidate. It is not available as a CLI command; there is no inferred
public installer URL. Any later combined package requires new exact source,
archive and manifest pins and separate qualification; never widen the
ordinary 32-file allowlist.


### Future optional local Workbench theme component (source qualification only)

The ordinary beta does not expose theme preference commands. A separately
qualified and explicitly staged native `theme-cli-lab` build may advertise
`theme.list`, `theme.get`, and `theme.set` in the exact package-local
`tmk schema --json`. Do not infer availability from the theme catalog alone.
The optional `THEME-PREFERENCE-MANIFEST.json` root marker binds the exact
source commit, tag, desktop SHA-256, shared catalog SHA-256, and dedicated
feature capability marker emitted by the native typed schema; the same
root `SHA256SUMS` must verify both the marker and executable. The installer
must be separately reviewed against that expanded inventory; no current
installer claims support for this component.

When admitted, use the absolute package-local entrypoint from the registry:

```text
tmk theme list --json
tmk theme get --json
tmk theme set KEY --json
```

List the exact available key and ask the user before a local preference
change. Set writes only the Workbench preference, not keyboard, owner,
system, or terminal configuration. Machine output is `tmk.theme.preference.v1`
with explicit no-device/no-owner changes, catalog SHA-256, and the verified
preference. If a set result becomes uncertain, inspect with `get`;
never automatically repeat the write. In terminals, the terminal retains
its foreground/background and machine-readable output is uncolored.

Explicit staging requires both reviewed digests:
`--theme-desktop-sha256` and `--theme-catalog-sha256`; supplying only one,
an unreviewed catalog, the missing dedicated capability marker (incidental
flag strings are not a capability), a non-feature executable, or mismatched bytes refuses
before staging. Default and other optional component inventories remain
unchanged unless this marker is explicitly requested. This is source-only
contract work, not a release or hardware qualification.
