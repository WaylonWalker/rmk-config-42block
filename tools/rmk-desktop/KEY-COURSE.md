# Key course — isolated native candidate

The **Key course** masthead button opens an in-window original platformer and
an optional logical-output challenge, even if the Workbench management link is
offline. Return to Workbench at any time. No firmware, binding or device changes.

Controls: A/D move; W/S climb/descend the ladder; Space jumps; Ctrl crouches
under the tunnel; Shift sprints; Move close to a numbered gate, then press its displayed 1 or 2 key. A wrong or early key gives local feedback, and both gates must open to finish. The
course is a bounded deterministic obstacle strip, not a score-based keyboard
measurement. Bumps are game collisions, never evidence a physical key failed.
All eleven core control indicators (including Enter and Esc) show held, seen, observed release, and cleared without
release. The largest observed held combination and Move+Shift/Space/Ctrl
badges give a quick combo check; holding a key for 3s is advisory only.

The title, pause and finish menus show real keyboard choices: W/S (or Up/Down) selects, Enter confirms; Esc pauses/resumes or backs out at title/finish. Click a menu button if desired. The game canvas holds focus only while in the view; no interception in Workbench. The course uses fixed-step acceleration, stronger gravity and a predictable ~0.55s full jump. Completion confetti is deterministic and bounded. Restart resets the run, while Reset clears the session. Click Start/Resume to focus the play surface. An already-held key is suppressed
until released and pressed again. Esc/Enter releases remain observable during a focused menu transition; movement inputs clear immediately. Mode change, pause, focus loss, back,
board/session/map change, or firmware transfer clear held input; no physical
release is inferred when clearing. Tab retains UI focus navigation. Reset
clears the session. Events are bounded, repeat keydown does not count as a
fresh press, and clock deltas are capped. No global key hooks, physical key
identification, textual event capture, persistent telemetry or logs.

All-key challenge shows configured readable current-layer positions and
labels if a fresh live map exists. Only known direct Single/Tap HID actions
and individual supported modifiers become testable logical outputs. Duplicate
positions mapping to the same output stay visible but cannot be individually
verified; compound tap-hold/layer/macro/unknown/reserved UI controls are
shown as not individual. No assumed SAM switch count. Ctrl/Shift/Alt are
aggregate OS modifier levels (cannot distinguish sides); OS shortcuts,
focus navigation, application interception, and other devices may affect
what reaches the window. No physical matrix, board identity, or hardware
failure claim follows from logical coverage.

Source-only native candidate based on exact shipped commit
73cebc415a39aa73e5b9ad2527d2fb87525befb9. Game engine/input/challenge tests are
in key_course.rs. Browser edition unchanged. Hosted native test/smoke is an
independent QA branch; no package/install/public release by this candidate.
