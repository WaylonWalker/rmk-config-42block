# Windows and macOS direct preview

One Rust workbench and one pinned Rynk host protocol, not separate apps.
This is a **read-only development candidate**, not a new public release.
Native runner tests do not prove a physical keyboard connects.

- Windows x86-64: unzip the candidate and keep `rmk-desktop.exe` and
  `rmk-status.exe` together; launch the desktop executable. The existing
  Rynk firmware declares a WinUSB binding for the vendor USB interface.
  The same UI uses the native Direct3D 12 renderer on Windows (including
  WARP software rendering if the OS exposes it); Linux/macOS retain Glow.
  If Windows cannot expose that interface, inspect its device enumeration
  before changing drivers; never replace the normal keyboard HID interface.
- macOS Intel: unzip the matching `TMK RMK Workbench.app` bundle.
  The binaries share one app bundle and are locally ad-hoc signed only;
  distribution signing/notarization and real-device Bluetooth permission
  validation are **not complete**. ARM64 remains a source target only; its hosted job was canceled before execution twice at the previous reviewed revision, so do not claim an ARM build or retry it automatically. Do not disable Gatekeeper.
- Connect USB or pair/connect in the OS Bluetooth settings before opening
  the device picker. Choose the exact displayed product/transport. The picker requires a unique USB descriptor serial or already-connected OS BLE ID and uses it before every open; a changed or missing identity cannot fall back to a matching name. USB also verifies the Rynk protocol serial. For either transport the layout and monitor must report the same actual Rynk product and serial. BLE watch reconnects only when it has the tuple learned from the first verified layout; same OS label/product with a different firmware serial is refused.
  Rynk BLE enumerates already-connected service devices; it does not scan or
  pair on your behalf. macOS CoreBluetooth does not expose pairing status
  through this pinned library, so a missing pairing field means unknown.
- The direct app reads live device status, layer, WPM, profile and reported
  physical layout/keymap, subject to actual firmware/transport support.
  It never writes configuration or unlocks hardware in this preview.
- Linux retains its existing v0.3 guided read-only BLE-first onboarding, installed multi-board registry, shared Unix owner, Waybar and opt-in guarded edit flow. None are offered on Windows
  or macOS yet. Choose one direct board at a time, close other configurators
  to release the vendor interface. No firmware changes are required for
  this preview.

CLI examples (use the matching binary name on Windows):

```
rmk-status --list
rmk-status --transport usb --device shortblock --exact-device --direct-usb-serial rynk:YOUR_SERIAL --watch
rmk-status --transport usb --device shortblock --exact-device --direct-usb-serial rynk:YOUR_SERIAL --layout
```

Copy the exact serial from `--list`; for BLE use `--direct-ble-id` with the exact JSON-encoded ID and explicit BLE transport/name. BLE CLI reconnect additionally requires both `--direct-expected-serial` and `--direct-expected-product` learned from the initial verified layout; without them, a read-only watch stops on disconnect. Legacy name-only CLI reads remain available; name-only watch stops rather than reattaching after disconnect. The desktop requires stable identity.

The CI proof uses native direct USB enumeration and a deliberately nonexistent
selector, checks read-only offline status/layout/watch, refuses Linux-only
commands and launches the actual workbench with a bounded discovery/render
smoke. It does not open a real keyboard, test BLE radio reliability, publish a
release, or install background services. The candidate includes a third-party
dependency notice inventory; distribution review remains required. Previous exact Windows x86-64 and Intel macOS candidates passed native CI. These older packs had two and 21 normal dependencies respectively with no standalone license text found. A separately reviewed notice-evidence proposal adds nine full-text and twelve declaration-only records; Apple SDK distribution caveats, signing/notarization, and declaration-only gaps remain unresolved. Do not publish either native package broadly until distribution review.
