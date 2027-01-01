# Native assembly guide — pinned references, not product assembly release

The three electrical SVGs are exact bytes of the original public
`ticklemykeys/keyboards` source diagrams: 42-key and Wyatt Macro15 at
`d33b57880cc5da6095d01373832c37b21225831e`; conceptual power/reset at
`88309ffe04c9328426e639007643185365dbbb19`. Their Git blobs and SHA256 are
recorded in `source-provenance.json`. These are schematics, not machining
or observed hardware drawings. SAM map is deliberately excluded pending
population audit; no wiring or flash guidance is shown for SAM or unknown
model identities.

The PortaJohn SVG contains the literal polygon from the already bundled,
approved 104-point CAD-derived envelope
`../portajohn-original42-outline.json`, source-native original42 stock,
`ticklemykeys/keyboards` commit `c00e6937aab08d5c6f04c1ed39103ff17c7a12b0`,
`cad/v22/dec26-joined-family-full-source-ci/case_outer.py`.
This is not a complete CAD assembly, an exploded view, observed hardware,
or a proof of compatibility. It must not be reused for Shortblock, SAM or
other models. No internal model geometry, private CAD or unpublished imagery
is included. No model/revision-matched exploded build/repair sequence is
available in this reviewed source; the mechanical page remains explicitly HOLD.

PNGs are offline preview derivatives of these literal SVGs, rasterized with
Inkscape 1.4 at width 1440 without altering the SVG. The original SVG bytes are
retained and checked against the independent asset pin file. No live asset
fetching or SVG execution occurs inside the application. License is the
existing `../wiring/LICENSE` (MIT). Native runtime only decodes the PNG.
Advancing a guide view does not authorize firmware, repair, or an electrical action.
