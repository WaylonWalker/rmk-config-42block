# Optional panel examples (not installed automatically)

Linux currently provides the actual shared-owner service; these examples consume the proposed common JSON contract. The Windows and macOS native direct viewers are separate read-only previews. Do **not** run a second direct monitor just to make a panel widget; those platforms need one shared native owner or an equivalent multiplexed read-only transport before the same profile CLI can be delivered. No native tray integration or OS panel compatibility is claimed.

Replace absolute paths and the explicit profile ID from `tmk devices`. The formatter polls one read-only shared-owner snapshot and never starts an owner. Stale/failed snapshot displays offline. Put it in any user-chosen location.

## Waybar (Linux; current existing helper preferred)

For a real enrolled owner on current releases this streams changes efficiently:
```json
"custom/tmk": {
  "exec": "tmk-rmk-owner waybar --profile default",
  "return-type": "json",
  "on-click": "tmk gui --profile default"
}
```
Existing v0.3.1 users use `tmk-rmk --profile default` on click until unified CLI is installed. Future common CLI periodic formatter example:
```json
"custom/tmk": {
  "exec": "python3 /absolute/tmk-panel.py --tmk /home/me/.local/bin/tmk --profile default --format waybar",
  "return-type": "json",
  "interval": 5,
  "on-click": "tmk gui --profile default"
}
```
Do not start another owner or monitor from on-click.

## Windows YASB (sample only; shared Windows backend prerequisite)

Official [Custom widget docs](https://github.com/amnweb/yasb/wiki/%28Widget%29-Custom) describe script output and the `exec_options` payload. Version must support these documented keys. Adjust executable path and profile. This is configuration text, not a tested native Windows widget.
```yaml
tmk:
  type: "yasb.custom.CustomWidget"
  options:
    label: "{data[text]}"
    label_alt: "{data[detail]}"
    exec_options:
      run_cmd: 'python "C:\\Users\\me\\tmk-panel.py" --tmk "C:\\Users\\me\\tmk.exe" --profile default --format yasb'
      run_interval: 5000
      return_format: json
    callbacks:
      on_left: 'exec "C:\\Users\\me\\tmk.exe" gui --profile default'
```

## macOS SwiftBar (sample only; shared macOS backend prerequisite)

A user-placed executable plugin named e.g. `tmk.5s.sh` can run:
```sh
#!/bin/sh
exec python3 /absolute/tmk-panel.py --tmk /absolute/tmk --profile default --format swiftbar
```
The official [SwiftBar plugin API](https://github.com/swiftbar/SwiftBar/blob/main/README.md) defines line-oriented output and static `bash`/parameters for click actions. Formatter emits no arbitrary device label or raw command into click attributes. Paths containing spaces need manual adaptation; no permission setup performed.

## Ubuntu GNOME / KDE Plasma

With an installed, shell-version-compatible [Argos](https://github.com/p-e-w/argos) extension, a user-placed `tmk.5s.sh` can run the same script with `--format argos`. No claim it supports every Ubuntu/GNOME version.

On a Plasma version supported by [Kargos](https://github.com/lipido/kargos), configure its command to run `python3 /absolute/tmk-panel.py --tmk /home/me/.local/bin/tmk --profile default --format kargos`. Generic command widgets can use `--format text`. No shell extension/plasmoid is installed here; panel-specific syntax and actual display must be verified on target version.

All samples remain read-only. Hooks are user-authored consumers of the JSONL stream, not arbitrary commands executed by the daemon. Unplug/remount, generation changes and subscriber loss reset live status. No raw key presses are collected.
