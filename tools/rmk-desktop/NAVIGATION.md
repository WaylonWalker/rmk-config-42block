# Workbench navigation: prototype and next steps

This is a **host UI** feature. It never defines the keyboard's firmware keymap, opens a keyboard connection, unlocks a board, requests an owner mutation, or reads input outside the focused window. It is opt-in at build time with the `navigation-preview` feature, not part of the current installer.

## What familiar applications get right

| Convention | What we adopt |
|---|---|
| [W3C keyboard interface guidance](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/) | Native Tab/Shift+Tab focus traversal; arrows inside a focused group; visible focus and discoverable commands. Never trap the keyboard or steal text entry. |
| [VS Code keyboard shortcuts](https://code.visualstudio.com/docs/configure/keybindings) and [context predicates](https://code.visualstudio.com/api/references/when-clause-contexts) | Searchable actions and readable binding hints; exact scope per action; detect a duplicate before applying it. Cmd/Ctrl+Shift+P opens commands when safely focused and idle. |
| [Vim user manual](https://vimhelp.org/usr_02.txt.html) | J/K and H/L only on an explicitly focused navigation surface. Ordinary typing still types. |
| [GNU Emacs reference card](https://www.gnu.org/software/emacs/refcards/pdf/refcard.pdf) | Ctrl+P/N and Ctrl+B/F for directional movement; Ctrl+G back in the focused list. Do not adopt Emacs text editing globally. |
| [Apple keyboard guidance](https://developer.apple.com/design/human-interface-guidelines/keyboards/) | Command modifier on macOS, meaningful localized hints, preserve system and input-field conventions. |
| [SDL standardized gamepad inputs](https://wiki.libsdl.org/SDL3/SDL_GamepadButton) | Use physical positional names rather than device-specific A/B or numeric button identifiers. D-pad directions, South accept/East back with swap preference. |
| [Microsoft accessibility guideline 107](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/107) | All essential menu actions should be reachable without a mouse; don't require holds or chords for core controller navigation. Provide accurate remapped hints. |
| [Blender operator search](https://docs.blender.org/manual/en/4.3/interface/operators.html) | Optional F3 command-palette entry, not wholesale Blender viewport bindings. |

The five keyboard presets are Standard, Vim-inspired, Emacs-inspired, VS Code-inspired and CAD/Blender-inspired. They are familiar navigation shortcuts, not emulations of the original editors. Native Tab stays untouched; standard Up/Down, Enter and Escape remain available in the explicitly focused commands list even after changing preset. Main Workbench's existing Cmd/Ctrl+F text finder is reserved. No default direct device actions.

## Focus/context inventory and precedence

1. Existing firmware transfer, guarded edit/confirmation (including quick capture, batch, owner review and pending operations), behavior editor/inspection, diagnostics, key course and typing practice own input exclusively.
2. Other existing modal/work-surface routes (factory, wiring and training overlay) own their own input; navigation opens only after returning to an idle Workbench.
3. Visible text fields, existing widgets with keyboard focus and simultaneous pointer focus changes win over app navigation. The exact command-palette search box is an explicit combobox-like exception: only unmodified Up/Down/Enter/Escape navigate results; ordinary text, caret/editing shortcuts and preset-specific letters remain normal.
4. The explicit command-list focus owns arrow or preset movements. It handles only matched nonrepeat key-down events. Escape exits that list without modifying any board.
5. Idle, focused native Workbench with no widget focus may open the palette or dispatch a configured app-navigation chord. Unmatched keys remain normal input.
6. Unfocused window is inert. No global shortcuts, background keyboard reader, device event stream, or hidden telemetry.

The typed registry currently includes palette open, find keys, show boards, practice, diagnostics, key course, assembly guide, WPM history, read-only behaviors, list previous/next, panel previous/next, open command and back. Commands use the same normal Workbench routes, recheck availability before activating, and provide an unavailable reason rather than circumventing an existing safety gate. There is no bind/flash/write/force control action in this registry. Five optional commands view the previous/next layer, follow the live layer, or view the previous/next physical layout; these change only the host's current picture, never the active keyboard layer. Each checks exact connected geometry identity and bounds twice, for availability and dispatch. They have no default chords; custom Page Up/Down combinations are supported.

## Settings and agent contract

Open Navigation (Cmd/Ctrl+Shift+P when idle; search focused immediately) → Shortcuts. Choose a preset; use action search and record an individual shortcut. The draft does not take effect until Save shortcuts. Duplicate bindings in the same focus scope, reserved Tab and text/OS shortcuts, and unmodified main Workbench typing are rejected; different scopes may safely reuse a chord. Reset an action, reset custom bindings, discard unsaved changes or copy the JSON export.

Local settings schema 1 contains only preset and explicit overrides, with no board identity, password, layout contents, or device configuration. Validate on load; invalid/missing file falls back to Standard. Native save uses a private local settings file and atomic replacement. On Windows/macOS the source uses the appropriate user config location, but physical native runtime qualification is still required.

The same action registry is available from the feature-enabled binary:

```sh
rmk-desktop --navigation-schema
```

The result `tmk.navigation.v1` is a nonmutating capability description. It does not run commands. A canonical TMK CLI can expose this schema in a future qualified integration without inventing duplicate action IDs or bypassing focus gates.

## Optional controller input preview (physical qualification HOLD)

Enable the explicit `navigation-controller-preview` Cargo feature to compile the native adapter. Default packages and the browser build do not include it. It uses [Gilrs 0.11.2](https://docs.rs/crate/gilrs/latest/source/Cargo.toml.orig), Rust 1.84 minimum, Apache-2.0 OR MIT, and a standardized gamepad mapping. Direct dependencies are vec_map, uuid, log, fnv and gilrs-core; Linux requires pkg-config and libudev development files plus ordinary gamepad permissions, Windows uses WGI by default and macOS uses its native backend. Existing guarded USB owner operations are Linux-only; native Windows/macOS preview hosts fail closed before spawning an unsupported temporary owner/reader. The crate download size is not the binary delta; measure the release binary and dependency tree before adopting. Do not grant broad input-group privileges. Initial Cargo resolution added exactly 10 packages (gilrs/core, fnv, inotify/sys, libudev-sys, nix, objc2-io-kit, uuid and vec_map), changed no existing version, and used Rust-1.85-compatible versions. The reviewed lock pins these; subsequent QA must use --locked.

The settings checkbox explicitly enables controller navigation in the focused **command list only**. It does not change firmware or global shortcuts. The adapter is created only while the enabled list owns focus and the window is active, drops on focus/route/guard change, and never polls outside that scope. It accepts one mapped controller with all six D-pad/face locations; multiple eligible devices are refused in this initial preview. A first intentional press/release cycle arms each focus/connection epoch. D-pad moves, positional South opens and East goes back; swap is optional. Ignore repeats, simultaneous second buttons, unknown input and event bursts. No axis movement, rumble, device write, or background reader. Windows/Linux/macOS compilation and synthetic event tests are not physical qualification; test Xbox/PlayStation/Switch/Steam Deck hardware separately. Native keyboard navigation remains independent and works when the controller is absent or disabled.

## Remaining qualification

- Native feature and actual UI fixture tests must pass. No product/installer publication from this branch.
- Confirm Mac/Windows runtime and event modifier mapping, OS shortcut collisions and accessibility focus with actual assistive technology.
- Add full per-page focus graph (board tiles, sidebars, tabs, scrollable diagrams) after focused command-list and safety gates qualify; do not claim a complete Vim/Emacs replacement.
- Add one shared command/action routing controller as the main app navigation redesign converges. Preserve explicit owner/firmware confirmation boundaries.
