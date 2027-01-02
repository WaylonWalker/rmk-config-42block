# Post-release source-only factory integration candidate

Base: exact reviewed Workbench 4e06a671dc17241567472438b6c54c5ab7e8702a.
This child is not the current release. No firmware transfer, real unit access,
owner changes or publication. The default build and default archive remain
ordinary Workbench without factory or first-flash feature.

## Scope

The newer independently qualified direct-GPIO factory module is ported (only the 32 obsolete palette constant references are converted to the active Workbench theme accessors) from
ae27c37dffa5c5bd6e895c06a6d018918ec9a55b. Its public Rust panel interface is
unchanged; preserve the exact current `main.rs` and behavior/live-preview
gates. The existing `factory-source-beta` feature is explicit Linux source
build only. Direct GPIO mode requires a rectangular position grid, explicit
low/high polarity, null holes, unique allowlisted GPIOs, exact source positions
and user wiring confirmation. No pin names or physical model inferred from a
connected device. Layer capacity reserves transparent unused defaults, 1–8.
The measured legacy matrix and direct polarity build paths are independent.

The native GUI remains one Workbench executable. It embeds the exact
public template and helpers, materializes private managed scratch only on
explicit Save/Validate/Prepare/Build, and never starts a compiler at launch.
Local recipe and ELF are private; hardware remains unverified and flash
authority false. There is no public UF2 route.

## CLI package admission

`tmk schema --json` on a source checkout lists factory operations only with
verified exact adjacent code. The *installed per-tag beta wrapper* now
explicitly disables that fallback: it permits factory only when a separately
staged package-relative component is verified, including the feature desktop
hash, immutable source/tag identity, exact file/mode/inventory and root
checksum. Any absent, damaged or partial component is unavailable, but the
ordinary read-only owner commands remain usable. No factory operations
advertised or executed from the ordinary package, even if an adjacent
checkout is present. No stable installer/update/uninstall, owner-writing,
enrollment, first flash or firmware transfer is added by this component.

For a future **separately feature-qualified** package build only, build the
desktop with `--features factory-source-beta` (not first-flash-beta) and pass
its exact measured digest to `stage_beta_cli.py --directory NEW_ROOT
--factory-desktop-sha256 HASH`. That stage writes a new `factory/` directory
with eleven exact source files and root `FACTORY-COMPONENT.json`; the
existing root checksum covers the component manifest. Runtime separately
verifies every nested file and directory. Omitting the explicit flag yields
the unchanged ordinary flat archive structure. Passing a digest is a build
receipt convention, not proof of feature compilation or device compatibility.
Before shipping, independently check actual feature compilation, extracted
archive inventory/nested hashes, no symlinks or additional entries, actual
launch and source-only UI, CLI same template/recovery recipe, and test
ordinary extractor/installer unchanged. The current release archive workflow
is intentionally untouched; do not use its flat-only extraction/install path
for the feature package until a separate opt-in archive + extraction gate
is implemented.

## User-visible prerequisites

The verified factory helper requires **Python 3.11 or newer** (stdlib
`tomllib`). The optional installed CLI must report `factory_runtime.available`
and `factory_component.admitted` before offering it; older interpreters keep
the ordinary/read-only and independent firmware-review routes usable. The
native source panel also requires the installed Python runtime and compiler
tools. The local builder's doctor performs actual read-only checks: pinned
Rust 1.101.0, thumbv7em-none-eabihf target, flip-link 0.1.12, ARM GCC,
Nordic dependency prerequisites (newlib/libclang), pinned toolchain
`llvm-objcopy`, and a private compatible Cargo cache. Missing prerequisites should show a single clear next step, not
auto-install or launch a shell. Initial dependency resolution may download
the exact pinned public dependencies; show the explicit build action first.
Use `--offline` for cached-only rebuilds. The package never configures
system Cargo or imports user credentials. Recipe changes invalidate root
artifacts while compatible dependencies can be reused.

Exact component SHA-256 pins (also enforced independently at runtime):
```json
{
  "SKILL.md": "26ab4e03ef68930fe39d0d87185275100b05a3da61a6faeae2061bc4f94eb685",
  "template/.cargo/config.toml": "4553cf91867e69a4d3ce880acbb5557b9b3bf4ac1cf21db41fea4e14e1e8d559",
  "template/Cargo.lock": "27eeb948e43e7f0330d4dbcec6b0fe306193e6743a30d6243f1fede928e827a3",
  "template/Cargo.toml": "b6e8603960cac0267c17fffd7a204c9d2223e38663ad7144b84cbf1d772109eb",
  "template/build.rs": "167ceafc7b658f393e95de39c27ba683b5a3a51cfbc3c0c9037e9c26a8019206",
  "template/memory.x": "18df1e72208e15f63ca635ef09073ff7df6494308a4dff6be06873d48790f09e",
  "template/rust-toolchain.toml": "94a58e751bb8eb5d3b848bc81caedcdc780a00fd920d2d5dda1f5a33735a2d73",
  "template/src/main.rs": "c0a93352b44e08f05984f1078b75027515847f9a4a177b2a614ec322ac3e35c0",
  "tmk_factory.py": "576487fee09507cf05e37ee016827c96297ae7655c02f20b879cac30b8a0dd66",
  "tmk_factory_build.py": "163dadb9985f66c109e0c5947f95e5a2ad21ad80627f8be29e6d8f5745cb7a15",
  "tmk_factory_cli.py": "8a0a3281f162c96c0a1f273e194f964c080fd156e7a7c4370d22735f140a54ec"
}
```

These are source-only pins, not firmware artifact hashes. The controller
passport reader, physical device enrollment and hardware transfer remain
separate projects. Existing Macro15/Ironhorse HARDWARE HOLD stays unchanged.

## What the user can actually do

This is an **optional candidate**, not an instruction to install today's
ordinary Workbench. On a future admitted package, open the selected board's
source-build panel. Its selected label is context only: the panel never
discovers wiring, reads an onboard passport, or changes the board. For a
fresh DIY project, choose a local model ID, hardware revision and part number
based on the real build. Enter the actual controller and confirmed wiring
rather than assuming a clone has the same pinout as its name.

- For a diode matrix, enter distinct actual rows and columns, confirmed
  diode direction and the real populated coordinates, then key values in
  row/column order. Do not fill absent switches.
- For individually wired switches (for example, a DIY controller), select
  direct GPIO explicitly. Use one reviewed nRF52840 pin per switch, a
  rectangular grid with '-' for holes in the GUI (JSON null in the recipe),
  and confirmed active-low or active-high wiring. Both unlock coordinates
  must be actual populated switches. This is a digital keyboard firmware
  build, not proof of gamepad/analog/joystick support or a Clutch pinout.
- Optionally reserve 1–8 compiled layers, never fewer than the defined
  layers. Unused slots are transparent defaults. This consumes flash/RAM;
  it is not runtime layer allocation or an automatic settings migration.

Use **Save new draft** to retain unfinished local fields, **Validate
project** to check a complete recipe, then **Save recovery recipe** to
preserve a sealed copy in a new private file. On another machine, open the
recipe and reconfirm wiring and measured connector data before building.
The recipe contains keymap, layout and local geometry metadata; it does not
contain Bluetooth bonds, a unique controller serial, or a board restore
image. Do not post it or upload it as a routine support attachment.

Only an explicit Build starts the compiler. The managed private cache may
reuse dependency compilation across recipes; new outputs are not silent
overwrites. On a failure, review the specific prerequisite and retry
explicitly; cancellation must wait for the compiler process group to exit.
If termination or cache lock ownership cannot be verified, HOLD and retain
the scratch directory rather than automatically retrying. The visible
progress stages are fact-based and indeterminate during compilation.

An admitted CLI provides the same local workflow:

```sh
tmk schema --json
tmk skill show --json
tmk factory doctor
tmk factory template
tmk factory new my-draft.json
# Edit a separate recipe body with actual reviewed settings.
tmk factory seal my-recipe-body.json my-project.json
tmk factory validate --complete my-project.json
tmk factory prepare my-project.json --output my-source --cache my-local-cache
# A subsequent compile of the exact staged project using already cached dependencies:
tmk factory build my-source --cache my-local-cache --offline
```

If a command is absent from the runtime schema, do not bypass the wrapper
with a different executable or adjacent checkout. No automatic dependency
installation, keyboard ownership change, bootloader entry, UF2 generation,
firmware transfer or physical write is available in this factory workflow.

## Hardware passport, CAD lookup and connector position

Keep these identities separate:

| Identity | Purpose | Current authority |
| --- | --- | --- |
| Catalog model UUID + hardware revision + part/BOM reference | Hardware design and repair documentation | Exact registered catalog evidence only |
| Geometry SHA-256 + catalog manifest SHA-256 | Immutable off-device outline/parts lookup | A digest selects bytes; it does not prove device registration |
| Actual connector anchor and mechanical datum | Position an animated USB connection guide | Explicit measured/reviewed local geometry; missing means unknown |
| Unique controller identity | Distinguish individual attached devices | Verified live protocol/physical enrollment, not model name or recipe UUID |
| Local recovery recipe and full ELF receipt | Rebuild a specific private configuration | Local source/build proof only |

For the local recipe, the connector uses integer micrometres from a known
board-local mechanical datum (+X right, +Y away, +Z up), yaw in millidegrees
counterclockwise from +X at the connector mating plane. A user who lacks the
data may enter measured coordinates in the local panel, or leave everything
unknown. A local measured anchor can exist without catalog or geometry
digests; a catalog manifest digest requires a geometry digest. No arbitrary
URL or onboard SVG is accepted. An editor/CAD SVG may have a different
coordinate frame, so a product-name match or relative USB pixel position
is insufficient for a verified physical anchor. Never invent an outline or
connector animation: use the actual exact-key registered design when
available, otherwise use a plain generic connection instruction. Shortblock's
actual case remains unverified; do not substitute another 42-key case.

The separate synthetic immutable TMKH v1 experiment
(`b4bc87c0cca7dd5de391c14d852ef06501989fe5`) demonstrated a retained
224-byte public record in existing application flash, not writable RMK
settings. It carries public model/revision/part/name and optional exact
lookup/BOM digests; anchor data is admitted only with a verified datum and
geometry pair in that experimental format. Missing anchors are absent,
not a zero coordinate. CRC32 detects accidental corruption, not
authentication. It excludes controller serial, Bluetooth identity/bonds,
keymap and recovery recipe. A separate read-core experiment
(`4064ba34928af2176dd290d74ed4f7db4cc68dd0`) models capability and bounds,
but establishes no shipped Rynk opcode, runtime reader or actual hardware
readback. Neither is part of this factory candidate. Do not append unknown
keys to the existing RMK storage format; rollback decoding and migration
remain unqualified. A future passport protocol must be versioned and
optional, with old firmware refusal, strict length/checksum, exact identity
and separate physical qualification.

## Physical flash and recovery

A successful compiler receipt means a local source build, never
"ready to flash". The separate firmware review capability uses individual
verified artifact provenance and remains hardware HOLD until actual model,
controller, wiring and selected-device identity are confirmed. Macro15 is
the exact Wyatt 3×5 variant; Ironhorse is standalone central 42 only, not
the optional 9-key View peripheral. Do not infer either from a shared VID/PID.
Before any later separately qualified firmware transfer, retain the known
working artifact and applicable keymap backup, confirm a tested recovery
path, disclose that RMK schema/version changes can clear saved layout and
Bluetooth bonds, and explicitly confirm the exact selected board. A clean
build or matching payload digest cannot substitute for physical reboot
and readback. No hardware transfer is authorized by this guide.

## Independent local application payload identity

Full ELF SHA-256 remains the exact artifact identity. `loadable_payload` is a separate independently verified application digest: file-backed PT_LOAD reconstruction, pinned llvm-objcopy byte comparison, exact bounds and segment hashes. No raw payload export, no UF2, no transfer authority. See factory skill for explicit schema and measured source-path reproducibility. The synthetic run53208336894 proved moved-path debug metadata differences only (69.458s cold, 17.955s moved-path offline, 157ms same-path exact full ELF). Later builds measure independent payload verification overhead separately.

The later exact production receipt gate
[run 53209378070](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53209378070)
(source `b6ff70557deaf4dfd23ef8bb5f1107abdb287d74`) tested the same synthetic
recipe digest `ba0acea4019b11faac48a1291fcdcd42fd202bba7e668567d4e19aac1a1486c7`.

| Build scenario | Compiler time | Independent verification time |
| --- | ---: | ---: |
| Fresh private cache | 72.251 s | 14 ms |
| Moved source path, populated cache, offline | 18.673 s | 16 ms |
| Same source path, populated cache, offline | 163 ms | 18 ms |

All three independently reconstructed and objcopy-checked application
payloads were 398492 bytes with SHA-256
`0b8ae13746a67e2687adf15d81f5b1f09d023d1e0c61d1b165d1117c91a033f5`.
The full ELF matched on same-path reuse but changed on moved-path rebuild.
The prior separate ELF analysis established that source path differences
were debug-info/string metadata; no application-byte change was observed.
These are Linux x86_64 synthetic measurements, not a guarantee for real
boards, different toolchains, or first dependency downloads (which vary
with cache/network). Only the JSON receipt was retained; temporary raw
payload bytes were discarded.

Consolidated source `d1c11d5be9aeb7756c45d3336499f92a90319bc5` reuses the
exact qualified factory helper/UI blobs and independently qualified the
admitted/default/tampered CLI paths under Python 3.10/3.12:
[run 53210450198](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53210450198),
63 passing host tests. Python 3.10 explicitly refuses optional factory
while ordinary/read-only and admitted firmware review remain usable.
A fresh actual combined feature archive is still required before delivery.
No publication or hardware change followed from these tests.

## Build tools check (candidate)

The optional native source panel now offers **Check build tools** separately
from Build. It executes the same embedded verified `tmk factory doctor`
contract without a project, network resolution, or cache creation. It checks
installed Python/import support, exact Rust/compiler target, flip-link, ARM GCC
and llvm-objcopy identities. It does not prove newlib/libclang, dependency
availability, source compatibility, or hardware readiness; the actual compile
still validates output. Missing prerequisites show a specific suggested
manual action. No command is executed for installation. Technical diagnostics
are collapsed. Cancellation is scoped to the check process group and a
20-second timeout stops a nonresponding check. Reduced-motion mode keeps
text stages without a spinner or periodic repaint; typed worker events wake
the UI. No additional program files are installed or downloaded.
