# SAM Rynk 0.4 compile-only beta

Separate migration from the known Rynk 0.3 Workbench candidate. Both firmware
and native client pin upstream RMK `c803cdf737f6f0b3395a7a0021434176a7009082`.
The crate version remains 0.3.0 for Rynk; the wire version is 0.4.
No 0.3/0.4 handshake bypass. Other keyboard firmware builds are held.

## Storage and rollback
Existing SAM app starts at 0x1000 and ends before 0xA0000. Existing runtime
storage starts at 0xA0000 for 32 4096-byte sectors (ends at 0xC0000).
The 0.6.0 reference bootloader's UF2 user flash end is 0xAD000 and bootloader
start is 0xF4000. No new partition or bootloader modifications.
References: [linker](https://github.com/adafruit/Adafruit_nRF52_Bootloader/blob/0.6.0/linker/nrf52840.ld)
and [UF2 config](https://github.com/adafruit/Adafruit_nRF52_Bootloader/blob/0.6.0/src/usb/uf2/uf2cfg.h).
This reference is not a physical clone qualification. Upstream automatically
erases incompatible storage schemas even when clear_storage=false. First boot
may reset stored keymap and Bluetooth bonds. Rollback restores the firmware,
not necessarily stored settings. Keep the known 0.3 firmware
SHA256 ef0d350655736d2add74cd1e5346119729d784398bd256ca9f145f479f136068
and matching 0.3 client before any physical trial.

## Wire changes and boundaries
0.4 adds BLE suspended status and four sleep states. Native JSON retains the
prior sleeping bool projection (Sleep/Dormant true). Sticky actions replace
legacy OneShot actions; exact sticky profile-dependent paths are not inferred
as legacy one-shot. No new write authority. Existing first-flash catalog
references rollback 0.3 firmware, not this beta. Hardware remains unqualified.
