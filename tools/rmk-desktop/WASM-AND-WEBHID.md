# Browser edition and future BLE read-only access

The browser edition is a Rust `eframe`/`egui` build. It reuses the same
portable geometry parsing, case-outline matching, key labels, layer search,
rounded key drawing, minimap, and search presentation as the native desktop.
The web entry point has no subprocess, Unix socket, USB, Bluetooth, WebHID, or
WebBluetooth transport code. Its data comes from the checked-in, clearly
labeled source-derived 42-key fixture and a deterministic synthetic keymap.

## Build the browser demo

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
bash tools/rmk-desktop/web/build.sh
```

Publish the generated `tools/rmk-desktop/web-dist/` directory as static files.
The main branch publishes only this bundle to GitHub Pages. For a local
Chromium smoke run, use a separate browser profile:

```sh
chromium --user-data-dir="$(mktemp -d)" --allow-file-access-from-files \
  "file://$PWD/tools/rmk-desktop/web-dist/index.html"
```

## Pinned Rynk browser protocol research

The pinned RMK source is `357ec559547a709292ce95663c8834aefffebd3c`, matching the
repository lockfiles. RMK's documented browser path for an already paired BLE
keyboard is **WebHID** over the operating system's Bluetooth HID connection.
Its report uses usage page `0xFF14`, usage `0x61`; this is not a WebBluetooth
GATT connection. See the pinned
`rynk/rynk-wasm/README.md`, `rmk/src/hid.rs` (`RynkHidReport`), and
`rmk/src/ble/ble_server.rs` (`RynkHidService`) in that pinned checkout.

Rynk messages use a little-endian 16-bit command, an 8-bit sequence number,
and a postcard payload, then COBS framing terminated by `0x00`. BLE HID moves
these bytes in 32-byte reports. A WebHID implementation must assemble and
validate those reports before decoding the pinned protocol; it cannot treat
reports as JSON. See `rmk-types/src/protocol/rynk/mod.rs`,
`rmk-types/src/protocol/rynk/message.rs`, and `rynk/src/lib.rs` in the pinned
checkout.

The pinned docs describe WebHID as available in secure Chromium contexts such
as Chrome and Edge. Firefox and Safari do not provide the documented WebHID
path; browser support is not evidence that a particular keyboard will be
accessible. This repository's `rmk-mobile-probe` contains an experimental WebBluetooth
GATT route, but its own documentation warns that bonded HID devices may not be
available through WebBluetooth. Its mock tests do not prove live radio support.

The existing native owner serves viewers over a private Unix socket. A web
page cannot join that socket, and neither the native owner nor the browser demo
contains a browser bridge. The probe's direct device access is also not an
owner-socket adapter. A future WebHID client would need an explicit user
selection, fresh product/serial checks, bounded framing and timeouts, disconnect
cleanup, and a strict allowlist for read-only commands. A small status snapshot
could allow `GetDeviceInfo`, `GetVersion`, `GetCurrentLayer`,
`GetBatteryStatus`, `GetConnectionStatus`, and `GetWpm` reads. It should exclude setters, profile controls, reset,
reboot, bootloader, firmware update, unlock, keymap editing, matrix capture,
and key-event topics. The protocol and its output reports are not intrinsically
read-only, so the browser client must enforce that boundary itself.

No browser device transport is implemented in this slice. The WebHID protocol
research is a design handoff only; the shipped page is an offline demo.

## Rendering checks

The real Chromium application was captured at 1280 × 900 and 390 × 844.
Both views show the verified PortaJohn case and the spatial results for
`to:symbols`. The demo uses source geometry and synthetic key actions.

[Desktop PNG](../../artifacts/tmk-workbench/browser/desktop.png) ·
[Mobile PNG](../../artifacts/tmk-workbench/browser/mobile.png)
