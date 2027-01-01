# Stable Rynk 0.3 discovery and read-only connection candidate

This is an isolated source candidate, not a release. Both Rust hosts keep
the exact Rynk 0.3 dependency pin; the optional 0.4 beta is separate.

USB and paired Bluetooth discovery are independent bounded read-only
enumerations, never owner claims. USB uses passive Linux kernel USB-device
hotplug dirty hints (debounced 125 ms), no USB access, native monitor stopped
on application shutdown. Fallback USB scans every 2s while focused / 5s
while unfocused; paired Bluetooth every 6s / 15s. A failed or ambiguous
scan cannot certify presence. Selection is carried by complete exact row,
not list position. An explicit USB read-only open requires unique product
and descriptor serial, a fresh verified registry excluding that serial,
the shared serial lease, and matching read-only handshake identity/layout.
It never requires Bluetooth enrollment or opens a second transport. Switch
detaches and reaps the prior viewer, never the saved owner service, before
opening a new exact USB identity. A protocol mismatch from negotiation shows
the matching 0.4 beta guide; no reset or firmware transfer. USB disconnect
clears direct viewer geometry and returns to explicit selection (no auto
reopen or edit). Existing explicit USB+Bluetooth enrollment remains optional.

Actual Xvfb synthetic fixture tests plug/unplug fallback render latency,
switching from active saved BLE view and after local viewer disconnection,
and actual mismatch copy. No physical hardware or native uevent latency
is claimed by that fixture. Unit tests cover raw uevent dirty-hint parser,
selection stability and exact selected USB CLI/identity restrictions.
