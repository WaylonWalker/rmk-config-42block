# Private optional package admission (source candidate)

This is a *separate local source-only reviewer/installer*, not a release, public URL,
stable update, or replacement for the ordinary 32-file beta installer. It admits
only the exact d9c6e3 qualified optional archive and its pinned external manifest.
The source is deliberately independent of the currently published beta or stable
website. No arbitrary archives, extra feature directories, remote downloads, install
scripts from the archive, or launch flag are accepted.

The immutable inputs are the three members of the private qualification ZIP
artifact 18429640074, from exact QA run 53207460119. The separately retained
proof is artifact 18427943584. The external manifest is 9,722 bytes, SHA256
c06a46e702380502d968e42de09fa4ce88ed119f2954c985526f832e4ffe7924.
The exact archive is 9,330,636 bytes, SHA256
71fd81b58b6b5b44733d5e7db368784b8c93d75e322ee716a372a4db8320c22e.

In a reviewed disposable environment with all three exact inputs available:

    python3 tools/rmk-install/install_optional_beta.py \
      --archive ./tmk-workbench-beta-d9c6e3d6b91f-optional-components.tar.gz \
      --manifest ./OPTIONAL-PACKAGE-MANIFEST.json \
      --sidecar ./tmk-workbench-beta-d9c6e3d6b91f-optional-components.tar.gz.sha256

Default is verify-only; it does not inspect an installed directory or write anything.
The explicit **--install** is reserved for qualified disposable installation tests
until separately reviewed public release policy and hardware qualification. It only
installs the pinned private payload under the existing beta per-tag path, which the
beta-local command requires. It will refuse any different, incomplete, symlinked,
or ordinary same-tag directory; no existing tag is replaced. Linux x86_64
glibc 2.35+ non-root only. Factory commands need Python 3.11+ and the separately
documented local Rust/ARM toolchain; on Python 3.10 the independently admitted
read-only firmware review remains available. No automatic launch, owner service,
stable link, enrollment, USB claim, or firmware transfer.

The optional schema is explicit rather than expanding the ordinary manifest:
32 ordinary paths, 12 factory paths including its root marker, six firmware-review
paths including its root marker, and six exact directory entries. The whole
archive and externally pinned manifest are checked before extraction; each member
mode, size, type, hash and the inner root and component manifest identities are
verified. Existing target is re-verified and never replaced; extraction uses
verified bytes into a private temporary directory and Linux no-replace rename.

Future public installation requires new exact reviewed pins (source, manifest,
archive, sidecar and separate release identity), proof from the actual public
immutable assets, release approval, and corresponding dedicated versioned installer
and tests. Do not change ordinary 32-file installer to accept this optional package.
Physical review is HOLD, not transfer approval; no writer compiled or linked in this
admitted package.
