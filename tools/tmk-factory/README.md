# TMK factory project (source-only MVP)

This is a portable recipe for rebuilding a keyboard. It is not an enrollment
record, physical device identity, signed catalog authorization or firmware
update tool. No hardware IO is implemented.

Python 3.11+ (standard library); no extra Python packages. From repository root:

```sh
python3 tools/tmk-factory/tmk_factory.py new my-draft.json
python3 tools/tmk-factory/tmk_factory.py validate my-draft.json
```

Edit a copy of the `body` object from the sealed JSON, saving that object alone
as `my-recipe.json`. Unknown sections can remain null in a draft. To seal the
edited body and stage completed source into a **new** directory:

```sh
python3 tools/tmk-factory/tmk_factory.py seal my-recipe.json my-project.json
python3 tools/tmk-factory/tmk_factory.py validate --complete my-project.json
python3 tools/tmk-factory/tmk_factory.py stage my-project.json --source . --output my-source
```

The stage command copies exactly seven known Git blobs of a pinned source tree,
then writes generated TOML, the sealed project and a receipt with exact SHA256
of all generated and input files. It does not compile, download, flash, claim,
pair, or update anything. Existing output is refused. The seal detects
corruption; it is not authenticity.

For an example, see the synthetic project in `test_factory.py`. It is not a
real board. Scope: simple matrix-connected nRF52840 controller with the
Adafruit-compatible UF2 link map, a subset of GPIOs already used by the
repository, explicit diode direction, a user-confirmed wiring check, populated
row/column positions, two different physical unlock keys, 1–4 simple keymap
layers and 1–5 BLE profiles. Other controllers, analog controls, custom
behaviors, split transport, physical proof, and full CAD key geometry are not
implemented. The generated layout represents electrical row order only.
The provisional USB VID/PID is inherited from the experimental example and is
not approved as a production allocation.

Geometry metadata can include the exact catalog manifest and geometry SHA256,
plus an optional USB mating-plane anchor (integer micrometres, yaw millidegrees
CCW from +X, board-local +X right/+Y away/+Z up). SVG data and arbitrary URLs
are not embedded. A model UUID/revision/part number, typed anchor or digest
in this local project is a claim, not a trusted catalog or verified device
binding. The firmware does **not** expose a new hardware passport record yet.
A physical board UUID and controller identity are not derived from this source.

## Build boundary

The generated source uses the same pinned RMK git revision, Cargo.lock, linker
map and build inputs as the experimental Rynk 0.4 candidate. The existing
toolchain file selects stable Rust; build bit-for-bit reproducibility across
compiler versions has not been established. A cold build requires Rust,
thumbv7em-none-eabihf, llvm-tools, flip-link and Nordic prerequisites
(gcc-arm-none-eabi, libnewlib-arm-none-eabi and libclang-dev on Ubuntu).
The hosted synthetic build does not publish a UF2 or firmware image.

**HOLD for flashing any generated source:** the current RMK storage schema
can erase existing keymaps and bonds before first boot. A legacy rollback
also cannot safely assume unknown appended storage keys are readable. No
existing settings migration, controller identity proof, reserved passport
flash partition, or physical qualification is claimed. Do not flash this
project onto an existing keyboard.

## Qualified local compiler and cache

The exact isolated synthetic three-key build passed on GitHub Actions
[run 53179489167](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53179489167),
source QA commit `e33af83bfe448afcc0e4f8f1f2ee1322ccb2fe90`.
It used Rust **1.101.0** (LLVM 23.1.8), flip-link **0.1.12**, and GCC ARM
14.2.1 on x86_64 Linux. Timings for actual Cargo invocation only (not first-time
prerequisite installation): cold 64.691 s, repeat 0.156 s. Identical ELF SHA256
`f7c5acde3a10025594d965539ed89673e246711ecdb351444cd4f1972a74ea98`.
No flashable UF2 or firmware artifact was uploaded.

```sh
python3 tools/tmk-factory/tmk_factory_build.py plan my-source \\
  --rust-version 1.101.0 --host x86_64-unknown-linux-gnu --flip-link-version 0.1.12
python3 tools/tmk-factory/tmk_factory_build.py build my-source \\
  --rust-version 1.101.0 --host x86_64-unknown-linux-gnu --flip-link-version 0.1.12 \\
  --cache my-local-build-cache
```

The build command requires already-installed exact tools, never installs them.
First time users need a suitable cross compiler, newlib, libclang, Rust target,
llvm-tools and flip-link, and network or cached locked sources. An explicit
separate toolchain installation step belongs in the eventual UI. Local Cargo dependency caches are partitioned by pinned source/lock, declared
compiler versions and actual Rust/linker executable hashes. The complete recipe
has its own identity and content-addressed local ELF plus receipt. A changed
recipe or uncertain prior result forces the root application to rebuild; unchanged
source can take Cargo's verified no-op path. A local exclusive lock serializes
each compatible target; never remove an active lock, and inspect an interrupted
lock explicitly. Cargo validates its own dependency artifacts; this is not a
transportable trusted prebuilt binary cache. The result is a compile receipt,
not hardware authorization. The storage HOLD above remains unchanged.

## Changed source dependency-cache experiment (separate research)

[Run 53180003004](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53180003004), exact QA source `0a87bd804e4dd57310b8e6aa30f71a233f00ccf4`.

| Synthetic three-key recipe | Shared dependencies, root forced | Independent cold |
|---|---:|---:|
| Base | — | 64.514 s |
| One ordinary key A → D | 16.094 s | 52.306 s |
| One GPIO P1_15 → P0_02 | 15.333 s | 50.698 s |

The cold builds compiled 237 dependencies plus the root; each reuse compiled
3 dependencies plus the root. Each changed recipe's raw application bytes
matched its independent cold build exactly, and both differed from the base and
one another. Raw application SHA256: changed key
`d95f426467538b0bcbc9c55afb41c4eff5344de7c7b6a7fc168cd08e5535b675`,
changed GPIO
`a6b0f0dc7bd874a721e4d4446d2e7b5ce37f677a7cf4c69b6eb45ae5cf418394`.
The unchanged warm 0.156 s result above is a no-op build, not firmware
recompilation. None of these timings includes toolchain installation. This
experiment does not validate physical operation or authorize any flash.

## Qualified actual compatible-cache CLI

[Run 53181283783](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53181283783),
exact QA source `d512de88746a65c164ea70b993b35ee461e7519c`. All nine source
and cache logic tests plus the real CLI experiment passed.

| Actual synthetic factory build | Compatible cache | Independent cold |
|---|---:|---:|
| Initial base | 79.993 s | — |
| Unchanged repeat | 0.193 s | — |
| Changed ordinary key | 19.438 s | 61.410 s |
| Changed wiring pin | 19.067 s | 62.370 s |

Both changed raw apps exactly matched the independently built images, and each
differed from the base and the other recipe. The CLI verified prior local ELF
integrity, forced root recompiles for changed inputs, reused one compatible
cache, and preserved the original recipe's content-addressed output and receipt.
No timings include toolchain installation, no UF2 was uploaded, and physical
keyboard behavior is not qualified.

## Standalone frontend / agent integration

The standalone `tmk_factory_cli.py` offers one local source preparation and
compilation command, using the already-installed exact tools. It is not
included in the current public Workbench beta and is not a canonical
installed `tmk factory` route yet.

```sh
python3 tools/tmk-factory/tmk_factory_cli.py doctor
python3 tools/tmk-factory/tmk_factory_cli.py --progress-file progress.ndjson prepare my-project.json --output my-source --cache my-local-cache
```

The namespace also supports `new`, `seal`, `validate`, `stage`, `plan`,
and `build`. Use `--help` for arguments. The optional progress file is fresh
NDJSON separate from stdout receipt and stderr diagnostics. Compile progress is
indeterminate and driven by actual stages; no fabricated percent or flash
status. A build can only create a local source/ELF receipt; no transfer.
See [the agent-facing skill](SKILL.md) for contract, safe retry and limits.

## Private dependency installation boundary

Qualified source stage and compile use the explicit cache's private
`cargo-home` for pinned public crates/git dependencies, an isolated build
HOME, a neutral temporary working directory and only the pinned source Cargo
config/manifest. No fallback to the user's global dependency cache, config,
credentials or environment tokens; only the bounded installed linker package
receipt is read to identify the already-installed tool. No automatic toolchain
installation. The first build may need network access; add `--offline` to
`prepare` or `build` to refuse network downloads and use only the existing
private dependency cache.

[Run 53183257926](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53183257926),
exact QA source `821a51a9ecb0a204ec3ac4fe80ce6f3fa495024d`. All 12 source,
cache and frontend tests passed, followed by actual poisoned global-home
canary unchanged, no private credential copy, initial public dependency fetch
and subsequent offline builds:

| Actual private-home synthetic CLI | Compatible cache | Independent fresh target, same private home |
|---|---:|---:|
| Initial prepare | 89.668 s | — |
| Unchanged offline repeat | 0.208 s | — |
| Changed ordinary key offline | 22.961 s | 72.129 s |
| Changed wiring pin offline | 22.758 s | 71.727 s |

Changed raw images matched their independent fresh-target references exactly:
key `86a1974e627f5339b748b6a6f70d750910f645a02fb7af4f63b65f1bb1b118ff`,
pin `11576278c04a17c6ca72487d43875dd1d2b9a82a65c76aa05b0889a1fda535c9`.
They differ from the base and each other. These SHA256s also differ from the
earlier global Cargo-home environment despite the same synthetic recipes.
We do not claim byte reproducibility across arbitrary build environments.
Timings exclude installed compiler prerequisites. No UF2 was generated or
uploaded, and no physical device was tested.
