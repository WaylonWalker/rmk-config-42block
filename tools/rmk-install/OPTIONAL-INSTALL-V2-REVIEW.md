# Private optional component package v2 admission (source-only)

This is the separate local reviewer for **one exact 51-file** qualification
package. It is not the ordinary 32-file beta installer, the 50-file v1
reviewer, a public release or downloader, or a replacement for stable TMK.
No remote URL or auto-launch is supported. Existing tags are never replaced.

Exact immutable source 4c65d2a687dfdc6b1677b2185b6e00b073840775,
tree 4133a1b9da4835c0e7c34a7e1385fb9c7495f042. Actual qualification
run 53346596857, package artifact 18486120368, proof artifact 18486110405.
The external manifest v2 is 10,350 bytes, SHA-256
2c3c89135717227715d92d38ba068c59d9ca65671bc8c4ea76c7ed8bcf49a8c2.
The tar archive is 9,411,020 bytes, SHA-256
38eb29cd76925ed870230b6752caefee63db2ba30afcc9587a4ed719e7e268a8.
The exact qualification ZIP is 9,402,844 bytes, SHA-256
612848805daeb2d494713b782c8f643abedc0aa1f0c3a2bdf02a31e7765bfca2.

The package contains only the 32 ordinary root paths, 12 factory source
paths, six firmware-review paths, one root theme capability marker, and
six exact directory entries including archive root. The exact native feature
ELF emits a catalog-specific typed capability marker; both its executable
and component manifest are separately pinned. The local theme preference
component is not hardware authority. Factory source/build-only requires
Python 3.11+ and separately available local Rust/ARM tooling; Python 3.10
retains only the independently admitted firmware review and local theme
operations. No hardware transfer writer is compiled or admitted.

In a reviewed disposable environment with all three exact local inputs:

    python3 tools/rmk-install/install_optional_beta_v2.py \
      --archive ./tmk-workbench-beta-4c65d2a687df-optional-components.tar.gz \
      --manifest ./OPTIONAL-PACKAGE-MANIFEST.json \
      --sidecar ./tmk-workbench-beta-4c65d2a687df-optional-components.tar.gz.sha256

Default is verify-only, reading only the supplied exact files. Explicit
`--install` is reserved for qualified disposable installation tests until
separately approved release policy; it uses the exact per-tag beta directory,
Linux x86_64 non-root glibc 2.35+, no-replace atomic commit, mode/hash
verification and refusal of any unexpected pre-existing same-tag directory.
Neither prior v1 nor ordinary same-tag files may be overwritten or reinterpreted.
No stable links, owner/service changes, enrollment, firmware transfer, or launch.

The actual qualification already exercised the extracted package-local
`tmk theme` list/get/set through the exact native feature ELF, strict local
preference and symlink refusal, and a live GUI watcher without device writes.
This reviewer separately verifies immutable package bytes before any extraction.
Release or user-facing installation requires separate exact reviewed scope,
public immutable receipts, and a dedicated versioned installer activation.
Physical compatibility remains HOLD.
