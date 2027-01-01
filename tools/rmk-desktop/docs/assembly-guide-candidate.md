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

### Physical key registration follow-up

The default PortaJohn original42 reference uses the already-approved public
`assets/portajohn-original42-outline.json` (Git blob
`9fa014595dc89351014c733756b660d9049a6ac8`): source-native CAD outer envelope
from `ticklemykeys/keyboards@c00e6937aab08d5c6f04c1ed39103ff17c7a12b0`
and all 42 source CAD centers/yaws registered to
`WaylonWalker/rmk-config-42block@58328cb9d99c7648f2beafedc2e7a8a392dd0548:source/portajohn.json`.
The preexisting registration reports <0.000014 mm center residual, normalized
to 19 mm pitch. The offline reference requires the exact PortaJohn model,
42-key electrical matrix source blob `34f594efdbe2c89f9127a80057c42231f961e431`,
and exact unique matching RC position set. Tests independently compare all
center/yaw records against the authored 42 source fixture (no pivot reapplication).

The rotated illustrative key faces, original42 outer projected outline, and
selected net are shown together. Dashed links only join electrical net members;
they are not cable routing, solder terminals, detailed switch geometry or proof
of a physical installed board. Click a key for its stable RC coordinate. The
underside view mirrors the entire projection horizontally about the model
bounds, preserving the rear edge and identities. Matrix and published
electrical schematic remain independent alternate views.

Shortblock uses the separate electrical reference only, never the original42
outline. Wyatt Macro15's pinned firmware map is an orthogonal 3x5, but the
public CAD migration record at
`ticklemykeys/keyboards@d33b57880cc5da6095d01373832c37b21225831e:cad/v22/dec26-permanent-part-registry/evidence/macro15-standalone-native-equivalence.json`
proves only the hatchless service plate, not switch/body registration. Its CAD
key positions are explicitly HOLD, with an electrical matrix reference.
SAM's population mismatch remains HOLD without wiring instructions. No new
geometry, actual fit verification, print release, firmware action or physical
wiring qualification is inferred.
