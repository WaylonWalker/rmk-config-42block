# Optional TMK status tray (Linux x64)

A lightweight native freedesktop StatusNotifierItem for desktops with an SNI host, such as KDE Plasma and Steam Deck **Desktop Mode**. It uses the existing separately installed TMK desktop panel's read-only structured NDJSON owner feed; it never opens HID, Bluetooth or USB directly, starts or stops the owner, changes firmware, or alters system files. The icon follows the desktop's icon theme; keyboard names, layers, battery, Bluetooth slot/nickname and WPM are in its tooltip and menu. Legacy feeds are shown as opaque text. No density toggle is exposed until the native tray itself renders distinct density modes. Selecting a board, scrolling, and opening Workbench update only the explicit local panel preferences/target.

Prerequisite: install the separately released **TMK desktop panel v2** (or later compatible helper) under `~/.local/bin/tmk-panel`. Use your normal desktop session, **not root**. KDE/Steam Deck actual physical desktop/hardware qualification remains pending; the source test uses a real native D-Bus session and synthetic owner feed. Gaming Mode has no SNI tray; this is not a Decky plugin or a claim of Game Mode integration.

## Install

Download the exact archive and adjacent SHA-256 file. Verify both before extraction; from the extracted directory:

```bash
sha256sum -c SHA256SUMS
./install-tray --dry-run
./install-tray --apply
~/.local/bin/tmk-tray-sni
```

The installer writes only the user executable at `~/.local/bin/tmk-tray-sni`. It doesn't autostart anything. Quit from the tray menu to stop only this tray. The already-installed panel/owner is untouched.

## Reviewed upgrade and rollback

Quit the tray before altering its executable. Existing files are never overwritten by a fresh install.

```bash
sha256sum ~/.local/bin/tmk-tray-sni
./install-tray --upgrade-reviewed FULL_INSTALLED_SHA256 --dry-run
./install-tray --upgrade-reviewed FULL_INSTALLED_SHA256
```

The exact previous binary is retained below `~/.local/share/ticklemykeys/tray-sni/backups/<old-sha>/`. To roll back using the current archive, use that old SHA:

```bash
./install-tray --rollback-reviewed FULL_BACKUP_SHA256 --dry-run
./install-tray --rollback-reviewed FULL_BACKUP_SHA256
```

To uninstall this exact version, quit it and pass its reviewed current SHA to `--uninstall-reviewed` with `--dry-run` first. The executable is removed, but verified backups are retained; panel and owner settings are untouched. Symlinks, changed files, missing/untrusted checksums, foreign ownership, unsafe directories, active tray leases and unsafe rollback targets are refused.

No system packages, startup files, Plasma configuration, services, compositor files or user keyboard settings are modified. Third-party dependency license texts are included in the archive.

Proof source: locked Rust unit tests plus a real native StatusNotifierWatcher and DBusMenu test on an isolated D-Bus session. Optional source candidate only; no stable installer or release pointer changes.
