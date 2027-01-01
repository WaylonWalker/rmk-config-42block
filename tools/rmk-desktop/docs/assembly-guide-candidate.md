# Full surface assembly / wiring reference (candidate, no release)

The workbench now opens an isolated in-app full surface, keeps background status
polling, blocks opening while an editor or firmware setup is active, and
does not draw underlying editing/maintenance controls. It provides explicit
model/step selection, previous/next/first/last navigation, arrow/Home/End/Escape
keyboard use, zoom/pan/fit, source-derived electrical matrix with the current
net highlighted, and offline original electrical schematic previews. Step
position is not a verified completion state. The existing experimental firmware
handoff is separate, suggestion-only, and limited to previously reviewed
source-matched models and firmware preparation/manual steps. It never grants
a flash or a physical fit.

Mechanical/repair assets are explicitly held where no revision-matched
exploded CAD sequence exists. The PortaJohn original42 approved outer stock
outline is displayed only for the PortaJohn manual source reference; it is
not the internal or assembled CAD. SAM and unreviewed models do not expose
wiring steps, substitute diagrams or flash handoff. The conceptual power/reset
diagram is labeled conceptual and requires exact actual hardware documentation.

Tested locally with Rust stable 1.101.0 at shipped base 456879a0:
- original immutable source bundle 5/5; separate assembly SVG/PNG integrity 3/3
- all runnable default native tests 70 unit + 18 integration PASS
- five unchanged editor transport UNIX-socket tests fail at bind with
  Operation not permitted in the restricted environment (no changes to that module)
- beta guide 6/6 and viewport 3/3, and native headless egui actual shape output
  at 1280x900 and 390x740, no physical or network access
- actual native window screenshot could not be collected: isolated local Xvfb
  fails to establish UNIX listening sockets in this environment. Did not bypass.
  A future native X11 fixture is provided (syntax checked, not run):
  `bash tools/rmk-desktop/tests/fixtures/assembly_guide_native.sh /path/to/rmk-desktop /tmp/guide-fixture`.
  It uses a no-device mock backend and captures mechanical, wire and exact
  SVG-raster viewport screenshots via the actual GUI. It is not a release check
  until exercised in a permitted environment.

No production hardware, public deployment, installer, firmware, or private
full-body CAD files changed.
