# Offline board repair recipe / passport (MVP, HOLD)

A wrong pin can often be fixed in firmware. The existing SAM proof is different: the original ZMK source and RMK beta agree, including thumb row P1.06. We do not know which pin, if any, is physically wrong. The test below is synthetic. It is not a repair recommendation.

This helper accepts exactly one owner-confirmed GPIO correction for the pinned experimental SAM base. No scanning, firmware build, flashing, USB/Bluetooth access, automatic pin guessing, or on-device writes are performed. Ironhorse's historical ZMK transform reversed the physical key order without changing the base scan pins; this is an example of a separate kind of repair, not a map applied to SAM. Other boards, transforms, and diode direction changes are intentionally unsupported because the 0.4 build admission is SAM-only.

The pin reference lists ordinary nice!nano Pro Micro data pins only. It is a reference, not proof of the exact SuperMini clone or spare wiring. Verify the actual controller and every listed pin's role; evidence must be a verified existing working source or owner-confirmed unpowered continuity. Never drive/probe arbitrary GPIOs. The tool cannot independently measure wiring. No real correction is in this repository.

## Recipe payload
Create JSON with schema `tmk.repair-passport.v1` and these exact keys:
- `base`: pinned source commit, exact Git blob IDs for variant/Cargo.toml/Cargo.lock, variant `tmk-sam` (see constants in repair_passport.py).
- `assembly`: random UUIDv4, explicit model, optional part_number, revision and bom_id (null when unknown).
- `controller`: reference ID, SHA256 of controller-pin-reference-v1.json, physical_verification declaration `owner-confirmed-clone-and-free-data-pins`, verified_data_pins (current matrix plus confirmed free/used replacement data pins).
- `repair`: exact row_pins, col_pins, row2col=false, active_positions from original transform; evidence method and exact single correction `{role,index,from,to}`. Don't invent an alternate pin.
- `rollback`: SHA256 of owner-retained actual prior UF2, settings_backup status `owner-retained` or `not-available-acknowledged`. Prior settings may not restore across schemas.

Use isolated clean checkout of exact pinned source (not a dirty worktree); the helper directly hashes the specified source files. From this repository:
```sh
python3 tools/repair-passport/repair_passport.py --source-root /path/to/exact/source seal /path/to/owner-verified-recipe.json > /path/to/passport.json
python3 tools/repair-passport/repair_passport.py --source-root /path/to/exact/source validate /path/to/passport.json
python3 tools/repair-passport/repair_passport.py --source-root /path/to/exact/source stage /path/to/passport.json --rollback-uf2 /path/to/retained.uf2
```
The rollback file is checked for its declared SHA256 and basic nRF52840 UF2 framing only; this cannot prove that the image matches your physical board or that flashing and restoration work. A successful stage creates a private random temporary directory containing deterministic TOML bytes, canonical passport, and an explicit build-plan receipt. It does not execute the plan or authorize flash. Review the exact base and diff first. A candidate build needs the existing SAM containment and compiled-layout checks, artifact digest, board/bootloader confirmation, owner-selected transfer, raw matrix test and documented rollback; no shortcut around existing build.sh policy. The digest detects accidental or inconsistent changes, **not a signature or proof of physical wiring**. The passport can be copied/exported/imported alongside the exact matching firmware and receipt (never raw controller serial, owner names, or credentials). Seal and stage output are private files until the owner chooses to transfer them.

Current RMK pin arrays are compile-time; no Rynk runtime GPIO editor exists. A future firmware build can embed the canonical passport and expose negotiated read-only metadata over Rynk, but this MVP does not do either. RAM/storage reset or reflashing may destroy installed metadata. Current storage at 0xA0000..0xC0000 may be erased on schema mismatch and the reference UF2 user-write ceiling is 0xAD000; verify real clone/linker/bootloader before any new partition. Do not add a partition or assume flash persistence. An independently qualified, atomic two-slot passport storage and runtime pending/rollback pin map may follow; until then, external recipe/UF2/receipt is the durable repair/resale record.

```sh
python3 -m unittest discover -s tools/repair-passport -p 'test_*.py' -v
```
