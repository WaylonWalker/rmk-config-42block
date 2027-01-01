# Native Wayland workspace responsiveness — narrow beta candidate

## Evidence

Reported on Linux Hyprland: repeated compositor "Application Not Responding"
dialog switching workspaces while the Workbench has a live Shortblock BLE owner.
The screenshot identifies the native app. This does not prove the blocking stack
on the user's actual machine. We did not inspect a real device or change owner
services, pairing, firmware, or the compositor.

Shipped exact standalone source: `456879a0ea2a2a081a718c1407d72e8fd02ca26c`.
Its Cargo.lock pins eframe/egui-winit 0.31.1, winit 0.30.13, glutin 0.32.3,
glutin-winit 0.5.0, and Glow. Eframe 0.31.1 defaults to vsync=true and invokes
a blocking GL swap on the event-loop thread; it does not call pre_present_notify.
Workbench also asks for a repaint every 150 ms, even when unfocused, and wakes
a repaint on each changed status. Backend IO uses worker threads; this is not
evidence the BLE backend itself blocked the event loop.

Primary source:
- https://github.com/emilk/egui/blob/0.31.1/crates/eframe/src/epi.rs#L429-L432
- https://github.com/emilk/egui/blob/0.31.1/crates/eframe/src/native/glow_integration.rs#L713-L720
- https://github.com/emilk/egui/blob/0.31.1/crates/eframe/src/native/glow_integration.rs#L923-L928
- https://github.com/emilk/egui/pull/8631 (merged Oct 6, 2026): exact similar
  Hyprland/NVIDIA reproduction where hidden Glow swap blocks and missed pings
  trigger ANR; fixes nonblocking Wayland swap, compositor pacing and 250ms
  background logic watchdog. The fix is present in 0.37.0/0.38.1 and absent
  in checked 0.36.2. Full framework jump is not silently applied to the beta.
- https://github.com/rust-windowing/winit/blob/v0.30.13/src/platform_impl/linux/mod.rs#L735-L774
  Linux backend selection: nonempty UTF-8 WAYLAND_DISPLAY else WAYLAND_SOCKET,
  before DISPLAY, unless an explicit builder backend override. This app has no
  builder override. Its managed --x11 launcher unsets both Wayland variables.
- https://wayland.app/protocols/xdg-shell#xdg_wm_base:event:ping — clients must
  respond to xdg-shell pings; the dialog is not merely a graphical styling issue.

## Narrow source fix

Set NativeOptions.vsync=false only when the pinned winit selection is native
Wayland. Leave X11/XWayland and other platforms unchanged. Print a one-line
startup marker (no identity). This avoids the known blocking swap interval,
but is not a complete backport of #8631: the old integration lacks the
frame-callback pacing and separate logic watchdog. Later migrate to a tested
supported eframe version containing that fix, with native/WASM UI regression.
Do not disable the compositor's ANR checks. Do not set global vsync variables.

Unfocused idle poll 350ms (focused 150ms; event backlog 8ms). Status repaint
requests are coalesced over 16ms without dropping telemetry. No sleep, IO or
wait was added to update. A focused-but-hidden surface is not inferred from
focus; no model/view is hidden by application policy.

## Verification and local A/B handoff

The source fixture uses a real headless Sway Wayland surface and exact
standalone launcher with *synthetic* helper/backend: no hardware, enrollment,
or live owner mutation. It checks actual protocol configure acknowledgements
after repeated workspace returns, active read-only synthetic BLE layout and
close response. It does not emulate Hyprland's NVIDIA driver or require pings
from Sway. A separate X11/Xvfb launch is useful, not Wayland evidence.

T3 physical qualification: use the owner's already downloaded baseline and
candidate package in separate directories. Stop the old GUI normally before
opening the next; do not stop the owner. Run the same exact package launcher
for each. Keep the same enrolled BLE owner and do not flash/modify it.
Record compositor/device GPU/driver versions and startup pacing line. Switch
away from and back to the window 10 times, leaving it hidden >5s each time;
also cover with a maximized/full-screen window for >10s and exercise ordinary
focus/resume/close. Verify the window remains responsive, no ANR appears, and
live status/layout resumes. Count xdg_wm_base ping/pong locally if needed
(filter protocol trace at collection; do not save or upload unrelated
Wayland events/keystrokes). Repeat with candidate from a hidden workspace if
feasible. Compare identical sequence with baseline. No changes to Hyprland
settings, owner service, physical keyboard or stable installation. Record
exact archive SHA256/source SHA, counts, worst return latency and failures.
Only a real-machine green result can qualify the reported issue as resolved.
