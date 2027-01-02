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
| accent | Supplementary diamond in user ANSI cyan; label default |
| success | Supplementary dot in user ANSI green; label default |
| warning | Supplementary ring in user ANSI yellow; label default |
| error | Supplementary exclamation in user ANSI red; label default |
| heading | Emphasis only |

Color is supplemental: no status label text is colored. The API accepts only the exact known signal marker for the four colored roles; all other text keeps the terminal foreground. Every state has a plain word/icon and text. An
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

## Measured upstream terminal palette contrast

The immutable source audit `TERMINAL-CONTRAST-AUDIT.json` records all 24
Omarchy v4.6.3 terminal themes at commit 470ba00c2fc246eaa5903863d9a81c48225687e1,
individual source blob IDs and declared normal/bright ANSI colors against each
actual declared background. 28 role/theme combinations across 13 of 24 themes
have at least one variant below 4.5:1, while all 24 declared default foregrounds
pass. For example, Latte green 2.96:1, Rose Pine yellow 2.05:1 and Solitude bright
green 1.68:1. Colors are therefore confined to supplementary tiny markers;
labels use the user's default foreground. This audit is of declared upstream
palettes, not a claim about the person's live terminal or custom palette.
No terminal queries, preference reads, background replacement or forced RGB.
