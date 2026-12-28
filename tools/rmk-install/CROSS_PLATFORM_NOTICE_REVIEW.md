# Cross-platform dependency notice evidence (source-only proposal)

This is a narrowly scoped review candidate for native Windows/macOS preview
commit `9974e84bc2218298e65351625cf1923c12fc15f7`. It does not publish or
modify the current Linux release, certify distribution permissions, or invent
copyright information.

## Evidence and expected inventory changes

Inputs: actual Windows x86_64 and macOS Intel/ARM preview CI inventories.
The exact Windows DX12 candidate had 285 resolved packages, 195 located
license/notice texts and two normal dependencies without standalone texts.
Intel Mac had 289 resolved packages, 199 located texts and 21 normal
dependencies without standalone texts. All four newly added DX12 dependencies
already shipped located notice texts.

This proposal adds 21 package/version-specific upstream evidence records:
nine records with actual full license text, twelve declaration-only records.
It reuses identical upstream blobs across versions only where each exact
commit verified the same Git blob. The inventory's existing
`git_blob_sha1` validation remains mandatory on every platform. No dependency
versions, app behavior or release workflow are changed.

**Expected** (not yet rebuilt): Windows missing standalone texts 2→1;
macOS missing standalone texts 21→13. The remaining entries are intentionally
reported as missing standalone text while separately preserving their exact
published declarations. Do not count them as full license texts.

## Actual applicable full texts

| Resolved package(s) | Exact pinned source | Text |
|---|---|---|
| clipboard-win 5.5.1 | DoumanAsh/clipboard-win `f5c82a7986ab40b61fc11969cdc10a243e73c175` | BSL-1.0, LICENSE blob `36b7cd93cdfbac762f5be4c6ce276df2ea6305c2` |
| block2 0.5.1, objc-sys 0.3.5 | madsmtm/objc2 `4fc083f1c6d6784577e38b0ee8dbd344481e2fd2` | root MIT LICENSE.txt |
| objc2 0.5.3 | madsmtm/objc2 `5237cbf081d04ef75a1f6a207b4018e7c1ae7438` | same root MIT LICENSE.txt |
| objc2-app-kit, objc2-core-data, objc2-core-image, objc2-metal, objc2-quartz-core 0.2.2 | madsmtm/objc2 `e282618be4c3a3b9542957e0c8540e9588472ce8` | same root MIT LICENSE.txt |

The three older objc2 workspace source refs have identical root MIT license
blob `e9ab3babc0d8602b83dccde8a462f8f3dc1e52ad`, carrying the actual
upstream Steven Sheldon copyright notice. Scoped package/version mappings
are in `upstream-notices.json`. Do not apply that older copyright/license
text to newer versions without source evidence.

## Applicable declaration-only evidence

Exact newer objc2 source refs in the table below contain the identical
root policy `LICENSE.md` blob `540ae4c81adb5f64a9f61e222b688880da24300e`.
It identifies MIT for the listed core crates and Zlib/Apache-2.0/MIT
alternatives for the other crates, refers to canonical license terms, and
explicitly discusses Apple SDK derivative/distribution uncertainty. At
these exact source refs no additional standalone MIT/Zlib/Apache license
file was located. Preserve this root policy **as a declaration, not as a
standalone license or additional copyright notice**.

| Resolved package(s) | Exact pinned source |
|---|---|
| block2 0.6.2 | `b4167b582b2f75f9a1be75495c41b765344fd03c` |
| dispatch2 0.3.1 | `8852b424193ca41602281b3d7540d7c8ed51e49a` |
| objc2 0.6.5 | `d7d2fa23ceaa5e6096c923b081040e5d81b3b9df` |
| objc2-encode 4.1.0 | `8d214f5477365ffcbcbb7de058c86ed9a518efb7` |
| objc2-app-kit, objc2-core-bluetooth, objc2-core-foundation, objc2-core-graphics, objc2-io-surface 0.3.2 | `7b1abfd750a2cacaea71d6a56ecfb83cb7de560b` |

Legacy crates below declare MIT in their exact source Cargo.toml, with
no separate full license text located at those tagged/source commits.
The two older archives lack Cargo VCS metadata; for those, the exact
version tag was resolved to a commit and the locked crate archive and
`src/lib.rs` Git blob were independently matched. The dispatch crate and
clipboard-win crate do contain VCS records matching the pinned commits.

| Crate | Exact source commit / Cargo.toml blob | Locked published archive SHA256 |
|---|---|---|
| block 0.1.6 | SSheldon/rust-block `47178790cfc9d4a8b092051d8b413b78bd31254a` / `f414e7ef2458b35fd72cebc3014ab4a977808aa3` | `0d8c1fef690941d3e7788d328517591fecc684c084084702d6ff1641e993699a` |
| malloc_buf 0.0.6 | SSheldon/malloc_buf `a7811e5f4c6f9685dd57ad9bfe34e9bf6b0ba4f9` / `90e1270e6bf68f9ee3aa2f394426f69051ae62a8` | `62bb907fe88d54d8d9ce32a3cceab4218ed2f6b7d35617cafe9adf84e43919cb` |
| dispatch 0.2.0 | SSheldon/rust-dispatch `82d6c7a5b75dc0c71c3f46f87bb6c16a476f7748` / `8cc82a81526484217820b15c59af4bae8fb924fd` | `bd0c93bb4b0c6d9b77f4435b0ae98c24d17f1c45b2ff844c6151a07256ca923b` |

The matched `src/lib.rs` Git blobs are respectively
`b9c5d1d77479727e0c5fa3ddbe018e060684f8f9`,
`24066b69d418d50a507fb91c0db3d4f607590680`, and
`c5cd981fa25dba443e6a661475709da7d2d9a0b5`.
clipboard-win's locked published archive SHA256 is
`6972a9d60fcd316c19fb3fd476a164a844692b6941f705552e4787a66217f44c`.
All four crate archive checksums were verified from actual crates.io
downloads; none included a standalone LICENSE/NOTICE file.

hexf-parse 0.2.1 remains the existing CC0-1.0 declaration-only record,
with canonical legal-code reference. Do not relabel it as a full upstream
license text.

## Remaining publication gate

- Rebuild exact target inventories from reviewed source; verify that full
  pinned notices appear and declaration-only cases remain flagged.
- Resolve or accept the actual declaration-only attribution situation
  based on the upstream licensing policies and applicable terms; never
  create a guessed copyright or claim complete compliance merely because
  a package declares an SPDX ID.
- The newer objc2 root policy explicitly flags uncertainty about
  distribution of Apple SDK-derived crates and points to Xcode SDK terms.
  This is upstream's own caveat, not a determination of whether these
  binaries may be distributed. Obtain appropriate distribution review
  before public macOS publication.
- OS/application signature/notarization and physical keyboard tests
  remain separate release requirements.
