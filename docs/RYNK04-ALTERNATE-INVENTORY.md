# Rynk 0.4 alternate firmware inventory – compile only

Pinned upstream c803cdf737f6f0b3395a7a0021434176a7009082, exact existing
0.3 catalog config source 9ca386e2621d68d08f4c95d253207379e59290c4.
SAM Rev1 is the separately qualified software beta; real SAM remains physically
unqualified. This branch never generates UF2s or uploads binaries and cannot
alter the SAM-only production build restriction.

| Variant | Positions | Layers | BLE profiles | Existing config caveat |
| --- | ---: | ---: | ---: | --- |
| Experimental 42block-RMK | 42 | 12 | 10 | Legacy identity, 42-key matrix |
| Shortblock | 42 | 12 | 10 | PortaJohn-derived layout geometry; exact physical short body not guaranteed |
| PortaJohn | 42 | 12 | 10 | Source geometry, actual fit/scan unverified |
| Ironhorse standalone | 42 | 12 | 10 | Reversed columns, schematic geometry; no optional View peripheral |
| Wyatt Macro15 | 15 | 5 | 10 | Plain 3x5 no thumbs; not the gaming 3x5+3 or SAM |
| SAM Rev1 (separate beta) | 21 | 1 | 5 | Source 3x6+3, exact compiled map; real board check pending |

All existing variants retain configured 0x1000 app start, 0xA0000 app/storage
boundary, 32 x 4096 bytes storage ending at 0xC0000. Reference bootloader user
flash ends 0xAD000, bootloader begins 0xF4000. Physical clone layout not verified.
Exact generated binary containment and linked vector table are checked; no
bootloader change. Old stored keymap and Bluetooth bonds may be reset by upstream
schema change. Rollback is firmware only, not stored keymap/bonds. Keep the
existing 0.3 catalog's exact artifact IDs and checksums; no release changes.

42-family source has 504 initial layer bindings, 140 combos, three whole-slot
macros, two tap dances, 10 host profiles and distinct timing profiles. Existing
Wyatt has five layers and four combos, distinct matrix layout. 0.4 sticky
actions replace legacy OneShot variants; these initial TOMLs do not use OneShot
syntax but live remapping semantics, macro behavior, navigation timing, profile
switching and split paths need physical trials. No claim of complete ZMK parity.
Current 0.4 clients intentionally reject 0.3 wire protocol rather than reset.
Later physical gate: test SAM, then named boards one at a time; confirm matrix,
locked and unlocked sessions, actual default and layer bindings, combo timing,
tap hold/tap dance, macro slots, transport switching, BLE bond/profile switching,
battery/status, sleep/wake, bootloader/recovery and rollback. Keep View and
unsupported future model firmware out of release. No change to firmware catalog.
