# Browser Workbench

The browser and native Workbench share the Rust egui keyboard, geometry checks,
case outlines, layer search and spatial preview. The browser opens on the
source-derived PortaJohn 42-key geometry and a synthetic keymap. The keymap
remains a demo when live status is connected.

## Build and check

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
bash tools/rmk-desktop/web/build.sh
node tools/rmk-desktop/web/smoke.mjs \
  "file://$PWD/tools/rmk-desktop/web-dist/index.html" /tmp/tmk-browser-proof
```

The candidate workflow uploads the static build and screenshots for review. A
developer can open the build in Chromium from a separate local browser profile:

```sh
chromium --user-data-dir="$(mktemp -d)" --allow-file-access-from-files \
  "file://$PWD/tools/rmk-desktop/web-dist/index.html"
```

For a hardware evaluation, open the bundle in a secure context, pair the
keyboard in the operating system, close any other tool configuring that board,
and choose **Connect for live status**. Explicitly select the intended
keyboard in the browser picker. Chrome and Edge on supported desktop systems
can expose WebHID. Safari and Firefox retain the offline demo. The operating
system and browser must expose the vendor HID collection for the chosen board.
[MDN WebHID compatibility](https://developer.mozilla.org/en-US/docs/Web/API/HID#browser_compatibility)

## Read-only transport

The pinned RMK source revision is `357ec559547a709292ce95663c8834aefffebd3c`.
Its browser reference uses WebHID over an existing Bluetooth HID connection.
The vendor collection uses usage page `0xFF14`, usage `0x61`, and report ID 0.
See [pinned reference client](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rynk/rynk-wasm/README.md)
and [pinned HID descriptor](https://github.com/rmk-rs/rmk/blob/357ec559547a709292ce95663c8834aefffebd3c/rmk/src/hid.rs).

Messages contain a little-endian 16-bit command, an 8-bit sequence number and,
for responses, a postcard payload. COBS frames are zero terminated and sent
in 32-byte HID reports. The browser allows only `GetVersion`,
`GetDeviceInfo`, `GetCurrentLayer`, `GetBatteryStatus`, and
`GetConnectionStatus`. It requires Rynk 0.3 and matches the selected HID
product and VID/PID to the firmware reply before polling. The full Rynk
serial stays in memory for session identity checks. The live card displays
only a short suffix when available. Browser permission and the chosen HID
handle scope the session. The browser cannot verify that the board is the
same board enrolled in a native owner profile.

The browser clears telemetry on disconnect or a failed refresh and closes the
device. It never opens a keyboard without an explicit chooser action, subscribes
to key events, reads a live keymap, changes profiles, unlocks, resets or flashes
the device. USB state and Bluetooth link counts are firmware observations,
not claims about which host receives keystrokes. The browser has no bridge to
the native private owner socket. Agents can discover browser prerequisites in
the `browser` field of `tmk schema --json`. Real CLI telemetry remains an
operation on an exact enrolled native owner.

Chromium validation used a synthetic HID device for the chooser, pinned wire
frames, live status, wrong-identity rejection, manual disconnect, transport
loss and offline fallback. Physical WebHID qualification is on the
[release checklist](RELEASE-CANDIDATE.md).
