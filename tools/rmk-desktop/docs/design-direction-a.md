# Direction A — "The board on the bench"

A repeated-use native keyboard workbench rendered as a graphite repair-bench
instrument. The physical keyboard is the work surface, seated on an etched
bench plate. One deliberate TMK lime signal marks the selected key and its
matrix registration crosshair; everything else is engraved graphite.

Mode: Operate. Build path: code-led. Surface: the connected workbench
(masthead, board rail, search, layer strip, keyboard plate, inspector,
session disclosure). Connection, recovery, guarded-edit, transport, identity
and CLI behavior are unchanged.

## Direction contract

- **THESIS:** The app is a bench instrument holding the owner's actual board,
  not a dashboard about a keyboard. It refuses the generic metric-card /
  glowing-grid default and puts the real staggered, rotated 42-key geometry at
  the center of attention.
- **OWN-WORLD:** Graphite case `#141619`, plate `#1B1E22`, etch `#3A4046`,
  keycap `#262B30` / edge `#4A5158`, ink `#E8EAE6`, dim `#9AA3A7`, one TMK lime
  `#D5F25A` (selected fill `#3E4A22`), fault `#FF977E`. Type: iA Writer Quattro
  (UI/display, real bold) + iA Writer Mono (legends, coordinates, readouts) —
  workhorse tool faces, embedded under OFL. Recognizable with content removed:
  engraved hairlines, rounded keycaps, registration ticks, mono readouts.
- **STORY:** In five seconds the owner reads: which board (rail identity),
  management link vs output (link lamp + explicit "output not reported"),
  live vs browsed layer (LIVE dot vs VIEWING outline), the selected physical
  key (lime cap + crosshair + inspector), and the next action (Edit this key /
  select-a-key hint). Search jumps across layers; technical detail lives behind
  one "Session details" disclosure.
- **FIRST VIEWPORT:** Slim instrument rail (identity · VIEWING/LIVE readout ·
  link lamp). Narrow board rail left. Center: one-row search strip, layer
  strip, the etched plate with the real keyboard and crosshair, a contextual
  inspector strip, then the single disclosure. Primary action sits in the
  inspector beside the selected key.
- **FORM:** code-led instrument composition; the brief pins the graphite/lime
  world. seed: none (pinned) — "graphite case, etched geometry, a small
  deliberate TMK lime signal … crafted instrument/repair bench".
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with
  the finish review, the verdict, DESIGN.md, and every shipping raster carrying
  its provenance".

## Signature detail

Matrix registration crosshair. Selecting a key draws lime hairlines from the
key center to the plate edges with `R{n}` / `C{n}` tick labels — the board's
actual row/column addressing, like a PCB inspection jig. The plate envelope is
derived from the reported key geometry (labeled "geometry from device"); for
source-verified models (`portajohn`, `tmk-sam`) the verified CAD silhouette
from `case_reference` replaces the derived envelope. A model name or matching
matrix alone never authorizes a CAD outline.

## Truthfulness rules kept

- Management connection (USB/BLE link) is shown separately from keystroke
  output; output host is "not reported" unless firmware reports it. No
  fabricated battery/profile/WPM — unknown fields read "not reported".
- Live vs browsed layer unmistakable (text + dot/outline, not color alone).
- Search, selected-key inspector, exact proposed edit preview, guarded edit
  enablement, Escape, and status behavior are preserved verbatim.