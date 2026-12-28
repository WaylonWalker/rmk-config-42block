# 42block RMK — experimental spare-board firmware

An experimental Rust/RMK port of [WaylonWalker/zmk-config-42block](https://github.com/WaylonWalker/zmk-config-42block), not a replacement for the known-good ZMK daily driver.

**Status: source migration, structural checks and a successful compiler build completed; physical hardware testing is pending.** Download the most recent green [build artifact](https://github.com/WaylonWalker/rmk-config-42block/actions/workflows/build.yml), verify its checksum, and use a spare board first. The initial successful build is recorded [here](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/52348580497). The follow-up fixes the Space layer-tap to match ZMK's tap-preferred mode.

## Hardware

- nRF52840, single 42-key keyboard, 4 × 12 electrical matrix (six unpopulated positions).
- Original row/column pins and col-to-row diodes, including P0.09/P0.10 as GPIO via Embassy's `nfc-pins-as-gpio`.
- Adafruit-compatible UF2 bootloader assumed, app origin 0x1000. Flash region stops before RMK storage at 0xA0000.
- No battery ADC pin guessed, no DC/DC regulator override or custom charging hardware guessed. The generic nRF52840 RMK preset disables DC/DC; confirm the actual controller circuit before enabling it.
- Experimental identity `42block-RMK` with profile name suffixes; lab-only USB VID/PID copied from the upstream example, not a production allocation.

## What transferred

| Item | Result |
|---|---|
| Matrix | Exact physical pin order and 42-position transform |
| GUI geometry | CAD-derived PortaJohn JSON layout: column stagger, ±6° halves, six individually positioned/rotated thumbs; key coordinates and actions unchanged |
| Layers | 12 layers × 42 keys, including gaming, gaming2, symbols, numpad, vimmy, window actions, fkeys, media and Fkeys2 |
| Hold/tap | Named home-row profile: 200 ms hold, 200 ms quick tap, 75 ms prior idle; closest RMK normal-mode/flow-tap approximation |
| Space layer-tap | Tap-preferred normal mode, 200 ms, no quick/flow tap; gaming Ctrl/Escape remains hold-preferred. |
| Gaming tap dance | Triple Q enters gaming; double right-shift on gaming2 returns to base. Check holds and tap timing on hardware. |
| Macros | All three original definitions, including unused vim___w |
| Combos | 31/32 source combos represented with 140 layer-scoped entries; the guarded bootloader chord is intentionally not emitted |
| BLE | 10 bond slots and 10 requested concurrent host connections using RMK extended advertising |
| Live config | Rynk enabled, Vial disabled, storage enabled, writes require physical unlock |
| Radio / sleep | +4 dBm, 1-hour central sleep setting; not an exact replica of Zephyr connection parameters or 30s idle behavior |

See `migration.json` for every source binding and mapped action, original combo positions and timings, and layer-specific exclusions. It is an audit snapshot, not a runtime source of truth. The original source snapshots are in `source/`. `source/portajohn.json` is the corrected CAD-derived visual layout from the ZMK baseline; `source/42block.json` is the legacy approximate layout retained for provenance, not rendered. `keyboard.toml` is the editable firmware configuration.

## Intentional differences and risks

* RMK combo triggers match **actions**, not physical positions. All-layer ZMK chords are expanded into explicit layers only where the intended actions are unique and not bootloader/profile actions. On nested active layers the underlying transparent actions can differ. Test positioning and overlays; no claim of exact parity.
* Combo timing is global: 50ms window and 125ms prior-idle. Original chords with no guard or 500ms/1000ms guards are changed; the bootloader chord is removed rather than weakening it. Media/marker chords may be easier to trigger than before. Test overlapping UI/UIO and gaming chords.
* Fkeys: direct profiles 0–9 use User0–User9; current-bond clear uses User12. The former USB-select key toggles USB/BLE with User13. Former BLE-select and clear-all keys are no-op; use Rynk to manage bonds rather than using a destructive storage reset.
* Several application-launch usages in Fkeys2 have no matching RMK keycode and are explicit no-ops: browser launch, text editor, audio, database, graphics editor, network chat, AV capture. Calculator, file browser and control panel are mapped. Linux can alternatively bind shortcut keys to launch those applications.
* ZMK's asymmetric press/release debounce is approximated with RMK's 20ms setting. Native stack interval/idle settings are not identical. This build has not proven ten simultaneously connected hosts, battery life, or instant switching.
* SoftDevice-backed RMK and ZMK differ in flash use and pairing format. Keep the original ZMK UF2, verify your spare controller's recovery method and bootloader version, and be prepared to re-pair or reinstall the ZMK bootloader via SWD if required. Do not erase or replace the bootloader casually. Neither Bluetooth bonds nor Rynk edits are migrated from a live board.
* RMK and Embassy revisions are pinned to upstream source commits. `Cargo.lock` comes from the successful build and `scripts/build.sh` now uses `cargo build --locked`.
* Firmware changes do not automatically override Rynk-edited layout stored on the controller. For an existing RMK installation use a one-time `clear_layout = true` build to restore firmware layout and behavior while preserving BLE bonds, then restore `false`. A fresh RMK installation does not need this. Do not use `clear_storage = true` for layout changes.
* This is a lab experiment, not validated production firmware.

## Named firmware targets

Choose `shortblock-rmk` or `portajohn-rmk` in the Actions artifacts. They share all 42 electrical positions, exact PortaJohn-derived display layout, 12 layers, behavior, Bluetooth capacity and secure W+P unlock. Only the advertised USB and Bluetooth device identity differs: `shortblock` or `portajohn`. The existing `42block-rmk-experimental` build remains available with the `42block-RMK` identity. The `ironhorse-rmk` standalone artifact is for the Ironhorse without the optional View peripheral. It uses the original central's exact reversed 42-position transform (`col → 11-col`), same GPIO pins, all 12 layers' first 42 bindings, secure physical W+P unlock (raw positions `(0,9)` and `(0,1)`), 10 Bluetooth profiles/links and no split/OLED/extra nine View actions. Its GUI layout is a **schematic**, not a dimensioned CAD recreation; no original Ironhorse geometry was available. Do not flash this standalone image if you need the View peripheral.

### Wyatt 3×5 (15 keys; not the TMK SAM gaming model)

The separate `wyatt-macro15-rmk` artifact ports [the active Wyatt 3×5 ZMK configuration](https://github.com/wyattbubbylee/zmk-config-wyatt-3x5/tree/60f452f99fda4afc7c47f0e60da7ce3fd3c), using `config/wyatt-3x5.keymap` rather than the stale shield-local keymap. Five layers (75 active binding slots), mouse movement and buttons, layer toggles, all 15 original matrix positions and all eight original pins are mapped. GPIO direction remains col-to-row; source snapshots are checked by exact Git blob hashes. The GUI is a standard, flat 3×5 1u layout. No thumbs or dimensional CAD claims.

Rynk writes require the physical Esc + F challenge (top-left and middle-right); ten BLE slots and extended advertising are requested. The original four-corner bootloader chord is emitted only on the default layer, where all actions are unique; double-tap the physical reset button for bootloader access regardless of layer. The original Ctrl+Z-position layer-tap combo is emitted on default, layer 1, and layer 3 only. Layer 2 has a transparent trigger; music has a potentially duplicate Space; these are intentionally not emitted because RMK combos use actions, not physical positions. The source's unused tap-dance, macro, and hold-tap declarations are not instantiated; the active layer-tap combo uses the closest tap-preferred 200ms RMK profile. Mouse acceleration/step timing may differ. Layer stacking, chord timing, Bluetooth behavior and physical wiring still require real hardware tests.

Do not flash this artifact onto the TMK SAM gaming board or 42-key boards. Retain the verified original ZMK UF2 and confirm bootloader recovery before testing. The source is public; the original CAD is not included.

### TMK SAM gaming board (21 intended switch positions)

Separate source-proven target from [Wyatt's TMK SAM configuration](https://github.com/wyattbubbylee/tmk-sam/tree/dafed3618a57a3a5abe473dc8ebbf50fe4eab2c6). Do not flash onto the unrelated Wyatt 15-key 3×5. SuperMini/nice!nano nRF52840, 3×6 main field and three angled thumb positions. The installed switch count is not yet physically confirmed. The physical layout uses measured 19 mm switch centers, 11° thumb rotation in the editor; source editor's 1.5u Space cap is not physically verified, so display uses nominal 1u switches.

```text
Esc    Q W E R T
LShift A S D F G
LCtrl  Z X C V B
             1 2 Space
```

Raw rows/columns and logical keys match the production ZMK overlay. ZMK drives low rows with pull-up columns (row2col); RMK drives high columns and senses pull-down rows (row2col=false) for the same diode current direction. Five BLE profiles, BT 1–4 selection chords retained (no shortcut for profile 0 in source). T+G+B toggles preferred USB/BLE, rather than the original explicit USB selector. R+F+V explicit BLE is omitted because RMK has no separate explicit select action. Esc+T+LCtrl+B enters bootloader; 1+2 produces 3. Global combo window 50 ms and 500 ms prior idle; original bootloader and thumb windows were 300 ms, without the idle guard. Physical double reset is the reliable bootloader fallback. Rynk protected-write unlock is physical Esc+F, not a combo; no storage clear enabled.

The exact raw source and machine-checked conversion audit are in `source/tmk-sam*`. Build success does not confirm physical scan polarity or populated keys. Confirm all keys and USB before testing BLE and chords. Do not assume the 15-key firmware has compatible pins.

## Build locally (Arch Linux or a Linux server)

Install Rust via your usual rustup setup and Python 3.11+, plus the ARM C compiler and libclang required for the Nordic radio and P-256 dependencies. On Arch: `sudo pacman -S arm-none-eabi-gcc arm-none-eabi-newlib clang`. On Debian/Ubuntu: `sudo apt install gcc-arm-none-eabi libnewlib-arm-none-eabi libclang-dev`. Then:

```sh
rustup target add thumbv7em-none-eabihf
rustup component add llvm-tools
cargo install flip-link --locked
bash scripts/build.sh              # experimental 42block
bash scripts/build.sh shortblock   # dist/shortblock-rmk.uf2
bash scripts/build.sh portajohn    # dist/portajohn-rmk.uf2
bash scripts/build.sh ironhorse    # dist/ironhorse-rmk.uf2, standalone only
bash scripts/build.sh wyatt-macro15 # dist/wyatt-macro15-rmk.uf2, 15 keys only
bash scripts/build.sh tmk-sam       # dist/tmk-sam-rmk.uf2, 21 intended positions
```

The first build downloads and compiles the embedded dependencies. Later builds reuse Cargo's cache. On GitHub, use the **Build experimental RMK firmware** workflow, and download the artifact for your keyboard after a green run. Each ZIP contains its distinct UF2, checksum, and resolved Cargo.lock. The named variants are generated from the single shared `keyboard.toml`; no duplicated keymap. Ironhorse's original transform/keymap/conf/overlay snapshots under `source/` are checked at generation time to preserve exact physical positions and all 42 shared logical bindings. The Python checks alone are **not** a compiler result.

RMK revision: [357ec559](https://github.com/rmk-rs/rmk/commit/357ec559547a709292ce95663c8834aefffebd3c). ZMK baseline: [c2981d6](https://github.com/WaylonWalker/zmk-config-42block/commit/c2981d66a193c91d52fea0bcc216458244953723).

## Rynk live config over BLE

Pair the test keyboard with the OS first. Try the hosted [RMK GUI](https://gui.rmk.rs/) in Chromium first (USB and Bluetooth choices are exposed by the hosted GUI). Protocol compatibility with this pinned experimental revision has not been tested. If it cannot connect, build RMK's matching reference web client once:

```sh
git clone https://github.com/rmk-rs/rmk.git
cd rmk
git checkout 357ec559547a709292ce95663c8834aefffebd3c
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
cd rynk/rynk-wasm
wasm-pack build --target web
python3 -m http.server 8000
```

Open <http://localhost:8000> in Chromium or Chrome and choose the bonded keyboard's Rynk HID device. For protected operations (including writes), hold your variant's physical unlock chord simultaneously when prompted (see the table below). This is WebHID over the existing Bluetooth OS link, not direct Web Bluetooth. The pinned reference demo does not support USB Rynk; native Rynk USB tooling does. The hosted GUI implements WebUSB for the same vendor interface. On Linux, see the USB access instructions below.

### USB access on Linux (Arch/Omarchy)

When the hosted GUI lists the keyboard but cannot open it, permit the active local seat to open this exact firmware USB VID/PID. Other USB devices are unaffected.

```sh
printf '%s\n' 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ATTR{idVendor}=="4c4b", ATTR{idProduct}=="4643", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-42block-rmk.rules >/dev/null
sudo udevadm control --reload-rules
```

Unplug/replug and close other configurator tabs before reconnecting. Verify the device with `lsusb -d 4c4b:4643`. The USB vendor interface is not a hidraw device. Use Chromium's `chrome://device-log` for open/claim errors.

When unlocking, press and hold the appropriate two physical keys **on the RMK keyboard**, simultaneously, while the dialog is open.

| Firmware target | Physical keys on default layer | Raw matrix positions |
|---|---|---|
| 42block experimental, Shortblock, Portajohn | W + P | (0,2) and (0,10) |
| Ironhorse standalone | W + P | (0,9) and (0,1) |
| Wyatt 3×5 (15 keys only), TMK SAM | Esc + F | (0,0) and (1,4) |

Keep both held for a few seconds. The firmware reads the physical matrix, not the OS key codes, so other keyboards cannot unlock it. If progress remains zero, first verify those keys type normally, then report which keys register. The unlock chord is built into firmware, so reflashing it updates the challenge without clearing stored bonds, keymaps or layout. Do not disable the physical unlock gate.

## Spare keyboard validation checklist

For every firmware target:

- [ ] Confirm correct bootloader and exact board variant; keep original ZMK firmware and recovery access.
- [ ] Build success and verify UF2 checksum. Bootloader drive appears on double reset.
- [ ] USB typing; verify every physical key and test layer navigation.

42-key family only:

- [ ] Check all 42 keys, home-row typing/rolling, short Space rolls versus deliberate 200ms Space hold, symbol macros, UI vs UIO, gaming entry/exit.

Wyatt 3×5 (15 keys only):

- [ ] Check all 15 keys across five layers, toggles, mouse movement and clicks, default corner bootloader chord and supported layer-tap combos. The separate TMK SAM target is documented below.

Wireless and recovery, for every target:

- [ ] Pair 2 hosts; switch using the available host controls for the selected build, test first character after switching.
- [ ] Pair remaining slots incrementally (three for SAM, eight for 10-slot targets); check all configured slots stay connected and measure median and worst switch delay versus ZMK where switching is exposed.
- [ ] BLE configuration with Rynk, edit a harmless key, test unlock and restart persistence.
- [ ] Check battery drain and wake behavior over a normal day and long idle period.
- [ ] Verify rollback to ZMK and then re-pair if needed.

See [RMK Rynk documentation](https://rmk.rs/main/docs/features/rynk), [wireless documentation](https://rmk.rs/main/docs/features/wireless), and [flash instructions](https://rmk.rs/main/docs/user_guide/flash_firmware/).

The Rust entrypoint and template-derived build files are adapted from the linked RMK project (MIT OR Apache-2.0); upstream licensing applies to those portions.
