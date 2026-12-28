#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
source_sha=1111111111111111111111111111111111111111
export HOME="$work/home with space" XDG_DATA_HOME="$work/home with space/data" XDG_RUNTIME_DIR="$work/runtime"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
# Actual small native executable fixture; performs no I/O beyond printing args.
cat > "$work/fake.c" <<'C'
#include <stdio.h>
int main(int argc,char **argv) { for (int i=1;i<argc;i++) puts(argv[i]); return 0; }
C
cc -O2 "$work/fake.c" -o "$work/fixture"
bash "$here/package-release.sh" v0.1.0 "$source_sha" "$work/fixture" "$work/fixture" "$work/v0.1.0"
bash "$here/package-release.sh" v0.1.1 "$source_sha" "$work/fixture" "$work/fixture" "$work/v0.1.1"
install_it(){ bash "$here/install.sh" --non-interactive "$@"; }
install_it --from-dir "$work/v0.1.0" --dry-run
test ! -e "$HOME/.local/bin"
install_it --from-dir "$work/v0.1.0"
root="$XDG_DATA_HOME/ticklemykeys/rmk"; bin="$HOME/.local/bin"
test "$(readlink "$root/current")" = releases/v0.1.0
test "$(readlink "$bin/rmk-status")" = "$root/current/rmk-status"
test "$("$bin/tmk-rmk" --version)" = v0.1.0
"$bin/tmk-rmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]=="v0.1.0" and d["hook_schema"]==1 and len(d["archive_sha256"])==64'
"$bin/tmk-rmk" | grep -Fx -- '--backend'
TMK_RMK_SOCKET="$work/nonexistent-explicit.sock" "$bin/tmk-rmk" | grep -Fx -- "$work/nonexistent-explicit.sock"
grep -F 'Exec="' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"; fi

# Same version is immutable and idempotent; upgrade switches current.
install_it --from-dir "$work/v0.1.0"
install_it --version v0.1.1 --from-dir "$work/v0.1.1"
test "$("$bin/tmk-rmk" --version)" = v0.1.1
test -d "$root/releases/v0.1.0"

# Refuse a damaged archive before changing current.
bad="$work/bad"; mkdir "$bad"; cp "$work/v0.1.0/"*.tar.gz* "$bad/"
printf 'tampered' >> "$bad/rmk-tools-v0.1.0-linux-x86_64.tar.gz"
if install_it --from-dir "$bad"; then echo 'Damaged archive accepted' >&2; exit 1; fi
test "$("$bin/tmk-rmk" --version)" = v0.1.1

# Even a valid outer checksum cannot authorize unexpected/symlink tar entries.
mal="$work/mal"; mkdir "$mal" "$mal/stage"
tar -xzf "$work/v0.1.0/rmk-tools-v0.1.0-linux-x86_64.tar.gz" -C "$mal/stage"
rm "$mal/stage/README.md"; ln -s /etc/passwd "$mal/stage/README.md"
(cd "$mal/stage" && tar -czf "$mal/rmk-tools-v0.1.0-linux-x86_64.tar.gz" *)
(cd "$mal" && sha256sum rmk-tools-v0.1.0-linux-x86_64.tar.gz > rmk-tools-v0.1.0-linux-x86_64.tar.gz.sha256)
if install_it --from-dir "$mal"; then echo 'Symlink archive accepted' >&2; exit 1; fi
test "$("$bin/tmk-rmk" --version)" = v0.1.1

# Uninstall only managed symlinks and marked application entry; leave cache and
# user-modified files alone.
rm "$bin/rmk-status"; printf 'my own command\n' > "$bin/rmk-status"
printf 'my desktop file\n' >> "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
install_it --uninstall
grep -Fx 'my own command' "$bin/rmk-status"
grep -Fx 'my desktop file' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
test ! -e "$bin/rmk-desktop" && test ! -L "$bin/rmk-desktop"
test ! -L "$root/current"; test -d "$root/releases/v0.1.1"

# First install over previous manual binaries needs affirmative consent; backup
# survives an explicit --yes installation.
if install_it --from-dir "$work/v0.1.0"; then echo 'Unapproved replacement accepted' >&2; exit 1; fi
grep -Fx 'my own command' "$bin/rmk-status"
install_it --yes --from-dir "$work/v0.1.0"
test "$("$bin/tmk-rmk" --version)" = v0.1.0
grep -Fx 'my own command' "$root"/backup.*/rmk-status
install_it --uninstall
test ! -L "$bin/rmk-status" && test ! -e "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"

# Unsupported platform has no install side effects.
mkdir "$work/fakepath"; cat > "$work/fakepath/uname" <<'UNAME'
#!/bin/sh
case "$1" in -s) echo Darwin;; -m) echo arm64;; esac
UNAME
chmod +x "$work/fakepath/uname"
if PATH="$work/fakepath:$PATH" install_it --dry-run --from-dir "$work/v0.1.0"; then echo 'Unsupported platform accepted' >&2; exit 1; fi
bash "$here/install.sh" --print-udev-rule | grep -F 'ATTR{idVendor}=="4c4b"'
echo 'PASS: exact release install/upgrade/rollback link, SHA checks, archive refusal, owner-only launcher removal, backup consent, unsupported platform.'
