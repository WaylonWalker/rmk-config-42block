# Case outline reference

**PortaJohn original42 outer stock** and **TMK SAM Rev 1** have separately verified reference outlines.
The UI verifies the exact product name and all reported row/column positions,
centers, widths, heights and rotations (tolerance 0.0001 key unit) before
drawing the envelope; unknown or changed layouts explicitly show no outline.
A model name or identical electrical matrix is insufficient. This is a CAD
reference revision, not a scan of the user's assembled physical case.

Source: [native outer stock, public exact source](https://github.com/ticklemykeys/keyboards/blob/c00e6937aab08d5c6f04c1ed39103ff17c7a12b0/cad/v22/dec26-joined-family-full-source-ci/case_outer.py)
and [same revision layout constraints](https://github.com/ticklemykeys/keyboards/blob/c00e6937aab08d5c6f04c1ed39103ff17c7a12b0/cad/v22/dec26-joined-family-full-source-ci/layout_exact.py).
CadQuery 2.7.0 built one valid solid through the dimensioned extrude, wrist
subtract/mirror, R20 transition fillets, R15 corners, 4 mm top chamfer and
R2 chamfer-boundary fillets. The unique bottom outer wire was sampled at
0.4 mm arc spacing and simplified by 0.05 mm; 104 points remain. All 14,711
vertices of the complete 0.06 mm / 0.1 rad tessellation are inside the
projected perimeter at 0.25 mm containment tolerance. No private CAD/mesh
operands or source photos were used.

Native CAD coordinates map into firmware/display key units by
`x_u=x_mm/19+9.691652476190475` and
`y_u=-y_mm/19+4.001951630175419`.
All 42 public CAD switch centers and yaw match the pinned
`source/portajohn.json` fixture (maximum center residual <0.000014 mm).
The data in `assets/portajohn-original42-outline.json` contains the reference
only; no inferred shell for Shortblock or Ironhorse. Any additional
model should use a separately reviewed, source-proven outline registered to
its actual key geometry.

## SAM Rev 1

The original owner-provided board geometry was projected from every mesh
triangle onto a 0.05 mm XY grid; the exterior contour was traced after filling
internal holes, then simplified by RDP at 0.07 mm. The result has 72 points;
all 433,147 unique projected source vertices are inside the contour at
0.20 mm tolerance. The 19 mm pitch frame maps native coordinates as
`x_u=x_mm/19+5.5`, `y_u=-y_mm/19+1.5`. The 21 measured source switch centers
match the actual linked Rynk layout from firmware source 9ca386e2621d68d08f4c95d253207379e59290c4
(maximum residual <0.000008 mm, main yaw zero, thumb yaw +11 degrees in
editor-down coordinates). Only the owner-authorized derived 2D silhouette
and already linked layout are distributed; no original mesh, private CAD or
photos are included.

Native UI tests cover exact model/geometry gating and rotated rounded-key
rendering. CI screenshots display a synthetic source-layout fixture, not
a hardware-captured case. Key interactions use the same original bounds;
only visible corners and the display envelope are changed.
