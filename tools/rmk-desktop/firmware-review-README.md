# TMK firmware review — optional Linux x86_64 helper

This is a local, read-only companion for the exact Rynk 0.4 Macro15 and Ironhorse build-only firmware. It does not flash, claim a keyboard, enroll, pair, start or stop an owner, update the stable installation, or upload your controller details. It needs a normal Linux desktop user, not sudo.

Verify the archive's separately supplied SHA-256 and the extracted directory's `SHA256SUMS` before running it. The existing stable TMK and the usual beta app are unchanged.

From the extracted directory:

```sh
./tmk-firmware-review catalog --json
./tmk-firmware-review scan --json
```

Choose the exact physical keyboard yourself. Macro15 is the standalone 3×5 board. The Ironhorse image is only the standalone central 42-key configuration, not the nine-key View peripheral or a complete split pair. Keep your known-good original recovery UF2 and export or record your current keymap first: a Rynk 0.4 first boot may reset stored bindings and Bluetooth bonds.

Use your board's documented bootloader method, with only the intended controller connected if possible. The scan lists recognized mounted bootloaders, not a proof of keyboard identity. Substitute its actual candidate ID and the full path to the reviewed UF2:

```sh
./tmk-firmware-review review --model wyatt-macro15 \
  --candidate '<candidate from scan>' --uf2 '/absolute/path/wyatt-macro15-rynk04.uf2' --json
```

For Ironhorse choose `--model ironhorse` and `ironhorse-rynk04.uf2`. The file will be checked against the exact model hash and permitted nRF52840 application range, and the selected mount/USB identity is rechecked. Review is still a hardware HOLD; no transfer has occurred.

If you need to review the controller identity with a human, add `--receipt "$HOME/tmk-controller-review.json"` to the review command. This is an explicit, new mode-0600 **local** file containing detailed controller/mount identifiers; it never replaces an existing file. Do not share it publicly. No private serial is printed in the default JSON output. A receipt is not transfer authorization and becomes stale when the controller reconnects.

Only after physical wiring, controller identity and recovery are independently confirmed should you perform the documented manual UF2 transfer yourself. Reconnect afterward, verify the expected runtime identity and test every physical key. Never automatically retry an uncertain transfer.

Source identity, exact build-only catalog and third-party license/notice texts for the linked headless source dependency scope are included. No public firmware download location is claimed by this helper.
