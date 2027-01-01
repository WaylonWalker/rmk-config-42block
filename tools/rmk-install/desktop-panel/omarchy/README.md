# Native Omarchy bar widget (qualification candidate)

This uses the documented Omarchy Quattro 4.5+ bar-widget API, not Waybar and not
a second Quickshell process. One shared read-only status model drives both
the native bar item and its bar-anchored panel. Click the bar to open/close,
right-click for Workbench, middle-click for density, scroll to choose boards.
The native popout delegates focus/edge/other-panel dismissal to Omarchy.

The plugin is staged independently from the optional panel. It is NOT an
automatic install, replacement bar, service manager or firmware writer. First
install the reviewed TMK panel helper. Build the plugin folder with
`install-omarchy-plugin --stage OUTPUT`, review it, and validate with your
local Omarchy version:

```sh
omarchy plugin validate OUTPUT
qmllint -I /usr/share/omarchy/shell OUTPUT/BarWidget.qml OUTPUT/Panel.qml
```

Do not enable if either fails. For a compatible local build, explicitly stage
under the user-owned Omarchy plugins directory with the install command (which
refuses existing differing files). Follow Omarchy's normal plugin rescan/enable
workflow; this does not replace the current bar or remove its old TMK module.
Keep the old widget until this one runs; then remove only that old widget using
Omarchy's normal bar editor. This candidate has native Qt component tests, but
the exact installed Omarchy host/compositor still needs physical user validation.

Official API: https://omarchy.org/manual/shell-plugins/ and
https://plugins.omarchy.org/develop.html.
