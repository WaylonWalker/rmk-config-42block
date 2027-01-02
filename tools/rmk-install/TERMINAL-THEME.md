# Terminal theme contract (source candidate)

CLI and TUI use the shared semantic role vocabulary rather than raw color
codes at call sites. The terminal remains responsible for its own actual
palette and background. Workbench, panel and future CLI theme preference
commands use the same local key file
`$XDG_CONFIG_HOME/ticklemykeys/workbench-theme` (default
`$HOME/.config/ticklemykeys/workbench-theme`), but rendering CLI/TUI does
not read, overwrite or force that palette into a terminal.

| Semantic roles | Terminal representation |
| --- | --- |
| canvas, surface, raised, ink, muted, accent_ink, accent_fill, border | Existing terminal default foreground/background; never dim |
| accent | User terminal ANSI cyan + emphasis |
| success | User terminal ANSI green + explicit status label |
| warning | User terminal ANSI yellow + explicit status label |
| error | User terminal ANSI red + explicit status label |
| heading | Emphasis only |

Color is supplemental: every state has a plain word/icon and text. An
arbitrary user terminal palette may not meet a measurable fixed contrast
ratio; relying on the terminal default colors for body, muted and surface
roles avoids introducing unreadable fixed RGB backgrounds or gray text.
No 24-bit/256-color sequences, no background colors, no OSC palette
changes, no palette writes, no shell command execution.

Output is uncolored on non-TTY, TERM=dumb/unset, NO_COLOR (even empty),
CLICOLOR=0, and all machine-oriented JSON/NDJSON operations including
diagnostics on a TTY. Force-color environment variables are never used
to override those choices. TUI alternate-screen/cursor positioning is
separate from color, and is restored on normal exit or interruption.
The theme preference command is a separate feature: only a verified
packaged implementation may advertise list/get/set. This adapter neither
adds such a command nor accesses any user's real settings.
