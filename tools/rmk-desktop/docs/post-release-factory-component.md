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

The local builder's doctor performs actual read-only checks: pinned Rust
1.101.0, thumbv7em-none-eabihf target, flip-link 0.1.12, ARM GCC, Nordic
dependency prerequisites (newlib/libclang), and a private compatible Cargo
cache. Missing prerequisites should show a single clear next step, not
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

## Independent local application payload identity

Full ELF SHA-256 remains the exact artifact identity. `loadable_payload` is a separate independently verified application digest: file-backed PT_LOAD reconstruction, pinned llvm-objcopy byte comparison, exact bounds and segment hashes. No raw payload export, no UF2, no transfer authority. See factory skill for explicit schema and measured source-path reproducibility. The synthetic run53208336894 proved moved-path debug metadata differences only (69.458s cold, 17.955s moved-path offline, 157ms same-path exact full ELF). Later builds measure independent payload verification overhead separately.
