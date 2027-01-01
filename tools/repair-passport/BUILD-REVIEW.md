# Offline repair build review (source only; no repair firmware)

The existing pinned `scripts/build.sh tmk-sam` is the production baseline. It invokes exact original-overlay validation before compiling, and intentionally rejects changes to the original row/column assignments. It also does not select an offline repaired configuration. Do **not** disable that check, dynamically patch the original ZMK overlay, substitute a corrected variant in place, or pass arbitrary command strings to Cargo. Corrected build admission remains HOLD.

This workflow uses exactly the original 0.4 source commit 23eeff118548c3e87f0a4e46ca0ddf937cee05e6 and its clean detached checkout/tree (not this helper's worktree). It verifies pinned source files, invokes the actual pinned original SAM validator on the original variant, verifies the explicit single-pin correction and owner-held passport, and recognizes only two exact known SAM rollback hashes (0.3 documented, 0.4 owner-tested protocol/CI build; no guarantee all switches worked or settings/pairing restore). Unknown rollback images HOLD. No code execution from a passport or artifact. Candidate file bytes are merely inspected by existing pinned verifier scripts.

## Use
From the helper checkout, after owner independently confirms the exact replacement GPIO and retains rollback:
```sh
python3 tools/repair-passport/review_build.py --source-root /path/to/clean-exact-base review /path/to/passport.json --rollback-uf2 /path/to/retained.uf2
```
Returns a portable review digest, source hashes, correction, isolation directory, config hash, rollback identity, fixed proposed offline arguments and explicit HOLD. This is not a signed authorization, build command execution, permission to flash, or proof of physical wiring. No downloadable firmware is created.

If an independently reviewed future build has produced artifacts, an explicit read-only verification operation may inspect the exact local files:
```sh
python3 tools/repair-passport/review_build.py --source-root /path/to/clean-exact-base verify /path/to/passport.json --rollback-uf2 /path/to/retained.uf2 --review-sha256 REVIEW_DIGEST --config /path/to/staged/keyboard.toml --binary /path/to/candidate.bin --uf2 /path/to/candidate.uf2
```
It rejects changed review digest/config/base and wrong product identity, then uses exact pinned compiled-layout decoder and UF2 binary/address/vector containment checks. The files are copied to private temporary storage for consistent byte verification and never executed. Results remain `source_to_binary_provenance=UNPROVEN`, `compiled_gpio_map=UNPROVEN`, `physical_qualification=HOLD`, `flash_authorized=false`. A matching layout, binary identity, and storage bounds do not prove the actual firmware was built with the intended GPIOs. The operation does not release or copy to a device.

## Future UI / agent contract
1. Read-only select explicit board; present source vs changed GPIO, exact evidence and allowed controller pins. Preserve original transform and defaults.
2. Review recipe and source/digest, known rollback UF2 and settings backup status. Show repair as HOLD until physical map confirmed. Show plain reason, not lengthy technical warnings on every screen.
3. New independently reviewed, narrow repair-admission mode in the existing build script: first run the strict original source validator unchanged against exact baseline; require owner-confirmed reviewed packet digest and actual clean exact isolated source; derive exact sole pin diff in private directory; pass only fixed generated TOML and offline Cargo arguments with pinned lock / prepopulated verified cache. No network fallback, no arbitrary flags, no background flash. No default path bypass. Verify actual linked layout, identity, addresses/vector/UF2 and record immutable source+config+toolchain+lock+artifact digests; add compiled GPIO evidence and trusted local build provenance. This mode is not implemented and the current build runner refuses execution.
4. Separate owner-approved physical test/transfer with exact mounted bootloader selection, recovery and known retained prior image. No automatic settings/bonds restoration. Record actual 21-switch qualification, then export portable recipe+passport+repair receipts. No device passport partition until real clone memory/storage qualification.

The current tests use synthetic evidence and a fake runner (no cargo, no device, no actual firmware). No claim of actual candidate build verification. Use `python3 -m unittest discover -s tools/repair-passport -p 'test_*.py' -v`.
