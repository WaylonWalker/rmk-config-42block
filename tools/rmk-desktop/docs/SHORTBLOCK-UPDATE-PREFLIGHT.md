# Shortblock 0.4 update preflight (private, no firmware transfer)

Source-only feature `shortblock-update-preview` replaces the old experimental
transfer window in an explicitly separate binary. Default Workbench and stable
0.3 remain unchanged. Do not include this feature in the public prerelease.
Build/test the native GUI with
`cargo test --target x86_64-unknown-linux-gnu --locked --manifest-path tools/rmk-desktop/Cargo.toml --features shortblock-update-preview --bin rmk-desktop`.
The feature still compiles the existing transfer modules, but the GUI has no
transfer call, no admission table entry and no write control. It does not
connect, claim, stop, enroll, reset, mount or flash a device.

1. While the user's actual Shortblock is still on known-working 0.3, retain
   its connected USB prior layout snapshot (exact Rynk serial and 42 positions,
   complete 4x12 per-layer map), locally. Existing stable 0.3.1 command:
   `~/.local/bin/rmk-status --transport usb --device shortblock --exact-device --layout > ~/shortblock-before.json`
   only if no other owner/app is holding this device; do not stop other owners.
   Verify actual serial and product; the imported JSON is owner-supplied,
   structurally checked, not live-attested by this beta. It is not a complete
   settings/macros/bond backup, and the tool does not promise automatic restore.
2. Choose exact published 0.3 rollback UF2 from
   [tmk-firmware-2026.12.28.1](https://github.com/WaylonWalker/rmk-config-42block/releases/tag/tmk-firmware-2026.12.28.1)
   asset 961944929: 827904 bytes, 1617 blocks,
   SHA256 d3ed8d305cfd0865eca3b1ac934ada484911ddfb208d1cd5841805b2837b7a78.
   It is not proof of the current installed custom firmware.
3. Obtain the exact owner-authorized private local 0.4 UF2, no release:
   source b78c8703c8a0a12567fc77fbc46d458caf312dd7,
   tree 1a00b609e8442e0c54e0087fb1e7944ff54766ae, Rynk c803cdf737f6f0b3395a7a0021434176a7009082.
   Prior compile-only run 53049371435; actual binary built offline locally
   with Rust 1.101.0. No hosted output/artifact ID.
   `shortblock-rynk04-HARDWARE-HOLD.uf2`: 849920 bytes, 1660 blocks,
   family 0xADA52840, app 0x1000..0x68c00, storage starts 0xa0000,
   SHA256 85e1b64635f706d08098e50c9c82a51830edfa4449660cb1c3b0e305433e3c90.
   No firmware bytes embedded in source.
4. Enter the actual physical Shortblock controller's bootloader manually.
   Select exact observed mounted path, verify Board-ID/version, USB bus/device
   and serial if reported. Generic bootloader identity cannot establish the
   keyboard assembly. Confirm physically that it is the same controller,
   know how to repeat bootloader entry and acknowledge the 0.4 migration
   storage reset and possible loss of custom state.
5. Review files and controller: the worker rechecks the complete mount/USB
   identity before and after bounded local file reads and exact UF2 validation.
   Snapshot has complete shape checks, no raw keymap copied out. Copy private
   receipt only when intending to share exact mount/session details for
   independent review. It contains serial and mount identity, source pins,
   backup digest, **not** contents. No automated upload/persistence.

The actual transfer gate remains empty. Do not change it based on product text
or generic USB VID/PID. Future reviewed admission must bind exact observed live
mount/USB/session (including inode and bootloader INFO), reviewed target digest
and rollback digest, the operator's explicit physical/recovery attestations,
and a one-shot nonce/confirmation. A local authenticated approval receipt may
avoid per-boot compilation, but must not be reusable or self-authorizing;
reselect/rescan after session change. Preserve existing pinned-dirfd exclusive
open and no-retry/uncertain semantics. Do not require runtime serial to equal
bootloader serial (unproven). No transfer or physical qualification is claimed.

Optional exact-byte local test, only with the authorized private UF2 and same
native source (do not upload it to hosted CI):
`TMK_SHORTBLOCK_UPDATE_FIXTURE=/absolute/private/file.uf2 cargo test --target x86_64-unknown-linux-gnu --locked --manifest-path tools/rmk-desktop/Cargo.toml --features shortblock-update-preview --bin rmk-desktop actual_pinned_target_uf2 -- --ignored`.
