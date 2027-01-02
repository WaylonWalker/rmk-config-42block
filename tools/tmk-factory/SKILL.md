---
name: tmk-factory-source
description: Create, validate, stage and compile portable TMK factory recipes locally with explicit source and advice on missing prerequisites. Source-only; never flash, enroll, pair or change a real keyboard.
---

# TMK factory source workflow

Use only the qualified repository source. This standalone Python entry point is available in the source candidate.
The adjacent canonical `tmk factory` wrapper can expose it only if the exact
script bundle passes its digest gate. The public installer does not include
this experimental factory feature. Do not imply otherwise.

From the repository root:

```sh
python3 tools/tmk-factory/tmk_factory_cli.py --help
python3 tools/tmk-factory/tmk_factory_cli.py new my-draft.json
```

Read the sealed draft; a user may supply and edit its body separately.
Do not infer a model, diode direction, GPIO pinout, populated positions,
USB connector anchor or physical identity. Use the user's reviewed wiring
and layout. Unknown sections remain null. Validate, then seal an edited
body JSON as a new file:

```sh
python3 tools/tmk-factory/tmk_factory_cli.py seal my-recipe.json my-project.json
python3 tools/tmk-factory/tmk_factory_cli.py validate --complete my-project.json
```

The physical geometry reference is optional local metadata, never a public
registry assertion. Use exact reviewed model/revision/part/geometry digests
and a separately verified actual connector anchor; use null if unknown.
A local recipe may contain only a user-measured USB connector anchor, with
both lookup digests null. A non-null catalog manifest digest requires an
exact geometry digest; it does not establish registration. Coordinates are
integer micrometres from the documented board-local mechanical datum
(+X right, +Y away, +Z up); yaw is millidegrees CCW from +X at the connector
mating plane. Do not infer this from a product name or editor SVG.
No arbitrary URL or SVG is carried onboard. No passport is written.

After validation, the native source-only panel can save the exact sealed
recipe to a new private local file and reopen it on another computer.
That file contains the local keymap, physical matrix and metadata, not
Bluetooth bonds, a controller serial or flash authority. Inspect only when
the user asks to open it locally:

```sh
python3 -B tools/tmk-factory/tmk_factory_cli.py inspect my-project.json
```

Inspect verifies the complete checksumed recipe and returns private body JSON.
The GUI imports it only if it can represent the exact body; it then asks
the user to re-confirm the physical wiring and measured connector before
validating and building again. The selected-board label is only display
context, never a source of model identity or wiring defaults.

Check installed compiler prerequisites first. Defaults match the qualified
Linux x86_64 fixture: Rust 1.101.0, ARM target, flip-link 0.1.12, GCC ARM
and libclang/newlib. No automatic toolchain install. The selected cache contains private public-crate/git dependency sources; the compiler ignores user global Cargo/Git config and credentials. First use may require the network; `--offline` on prepare/build refuses downloads. No fallback to global cache.

```sh
python3 tools/tmk-factory/tmk_factory_cli.py doctor
```

The built-in template includes the seven exact audited source blobs from the pinned
commit. `tmk factory template` or the standalone `template` command verifies them
and returns a public lock receipt (no keymap). No Git checkout selection is
needed when the runtime reports `factory_source_template.packaged_verified`.
An explicit `--source /path/pinned-checkout` override is still allowed, but no
fallback is automatic if the bundled template is missing or mismatched.

With the complete recipe, verified built-in template and explicit new
local output, one command prepares source and compiles it:

```sh
python3 tools/tmk-factory/tmk_factory_cli.py --progress-file my-progress.ndjson prepare my-project.json --output my-source --cache my-local-cache
```

On success stdout is a JSON receipt for a local unqualified ELF, never flash
authority. The dependency lock receipt pins the entire transitive lock inventory
(275 entries, not all necessarily compiled for the selected target), registry
checksums and six public git revisions. The build receipt records whether
--offline was requested; success offline requires a populated private cache.
No cache export, cross-machine prebuilt trust or private recipe disclosure. A failure after staging leaves a source directory; after the user
addresses missing prerequisites, retry the explicit source compile:

```sh
python3 tools/tmk-factory/tmk_factory_cli.py build my-source --cache my-local-cache
```

Use the same cache for changed recipes: the root is forced to recompile and
the compatible dependency cache is reused. A concurrent or stale lock gives
HOLD, never auto-delete the lock. Do not trust standalone local ELF files as
prebuilt firmware. No UF2 generation or transfer is available. Do not touch
the user's stable keyboard/software settings or pairings.


## Full ELF and independently verified application payload

A build receipt has two distinct byte identities. `elf_sha256` remains the
exact full local ELF content address, including debug metadata. The nested
`loadable_payload` receipt (`tmk.factory-loadable-payload.v1`) is issued only
after independently reconstructing file-backed ARM PT_LOAD bytes within the
pinned application flash range and comparing them byte-for-byte to the
pinned toolchain's `llvm-objcopy -O binary` result. It records application
SHA-256, number of bytes, exact start/end, zero-filled gaps, segment hashes,
verifier tool digest/version and `flash_authority: false`. Temporary raw
verification bytes are discarded; no raw/UF2 export is added.

Do not identify a full ELF by the payload digest, trust a standalone ELF,
or treat matching application bytes as physical compatibility or permission
to flash. Preserve the exact full ELF receipt independently. A moved source
path can change debug metadata without changing application bytes; the root
is conservatively rebuilt on a new path, and compatible dependencies can
still be reused. Same-path cached reuse must keep the full ELF exact.

Synthetic source experiment (exact recipe
`ba0acea4019b11faac48a1291fcdcd42fd202bba7e668567d4e19aac1a1486c7`,
CI run 53208336894): cold **69.458s**, moved-path offline **17.955s**,
same-path offline **0.157s**. New path changed only `.debug_info` and
`.debug_str` (absolute path markers); all file-backed PT_LOAD bytes,
allocated sections and independently objcopied 398492-byte application
payload were identical. Same-path full ELF was byte-identical. These are
specific synthetic Linux runner results, not a guarantee for other boards.
The actual factory GUI cold build in run53207503911 took **95.906s**;
extracted CLI moved-path offline compile took **16.889s** with separate
full ELF hashes. That earlier run did not preserve raw payload evidence,
so do not retroactively assert its two binary payloads were identical.

`payload_verification_ms` measures the independent post-compile check,
separate from `elapsed_ms` compiler time. Missing llvm-tools is a clear
prerequisite HOLD; no automatic install. `tmk factory doctor` reports the
verified local payload inspection tool as well as the compiler tools.

## Progress protocol

The optional progress path must be absent. NDJSON is separate from stdout
receipt and stderr diagnostics. Every record includes:

- `schema: "tmk.factory-progress.v1"`
- monotonic integer `sequence`, starting at 1
- typed `stage`, pinned `source_sha`, `recipe_sha256` when known
- `flash_authority: false`

Actual stages include validation, source preparation, checking installed
toolchain, checking cache and lock, optional root invalidation, indeterminate
compilation (`network_may_be_required` is true unless offline), output verification, and terminal `ready_source_only`,
`ready_project_only`, `held`, or `cancelled`. No invented numeric percent.
Terminal ready is still not a physical success. Check process exit status and
the final receipt. A future GUI must cancel the full compiler process group,
wait for exit, and retain uncertainty if termination is not verified.

Progress carries no raw paths, key values, identity or Bluetooth secrets.
Show technical stderr only in a bounded diagnostics view. Preserve prior
verified build artifacts; do not replay a failed build automatically.

## Hardware HOLD

Firmware may erase existing RMK flash settings on schema version changes,
even with clear_storage=false. Prior research also reproduced old decoder
failure when unknown appended keys share the storage map. No safe migration
or independently reserved writable passport partition has been demonstrated.
The project record is not a controller or assembled-board identity, and no
physical test or flashing is authorized by this skill.

## Compiled layer reservation (source-only)

Omitting `features.layer_capacity` preserves exactly the defined keymap layer
count. Optional integer capacity 1–8 must be at least the number of defined
layers. For example, one defined layer plus `"layer_capacity": 4` generates
`[keymap] layers = 4` while retaining only the single configured layer block.
Pinned RMK pads unused compiled slots with transparent defaults. This is not
live allocation, and existing keymap bindings are not silently edited.
Additional slots consume flash/RAM, so the local build validates actual ARM ELF
PT_LOAD bounds against the exact pinned application/RAM regions. The receipt
shows defined/allocated/reserved layer counts and flash/RAM high-water bounds;
these are not runtime stack/heap guarantees. Changing capacity on an existing
board is a separate migration/flash procedure which may reset layout or bonds.
Preserve current artifacts/settings and require physical reboot/readback and
explicit review. Neither this builder nor its receipt authorizes flashing.

## Direct GPIO wiring (source-only DIY)

The original diode matrix recipe is unchanged. For individually wired switches, choose the explicit alternative matrix body with exactly these fields: `matrix_type: "direct_pin"`, `direct_pin_low_active: true/false` (confirmed actual switch polarity, not a default), and `direct_pins` rectangular rows of reviewed GPIO names or JSON null for absent positions. Each row/column must contain a populated switch. The non-null cells must exactly equal sorted `layout.positions`; unlock positions must be two distinct populated cells. Every direct GPIO must be distinct and in the reviewed supported nRF52840 subset; all other, duplicated, unconfirmed or reserved pins fail closed. Confirm the user's exact controller pin availability; no Clutch or controller-name inference. A synthetic null cell becomes RMK's `_` electrical hole and one-key-unit layout gap, not an active key. The real compile receipt reports direct wiring mode, rows/columns, populated switches, holes and polarity but never physical wiring proof, no raw device data, no flash. Legacy diode matrix recipe digests and generated source remain unchanged.
