#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
python3 -B "$here/test_cli.py"
python3 -B "$here/test_management_cli.py"
python3 -B "$here/test_skill_install.py"
python3 -B "$here/test_keymap_inventory.py"
python3 -B "$here/test-bootloader-discovery.py"
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
source_sha=1111111111111111111111111111111111111111
export HOME="$work/home with space" XDG_DATA_HOME="$work/home with space/data" XDG_CONFIG_HOME="$work/home with space/config" XDG_RUNTIME_DIR="$work/runtime"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$work/no-service"; chmod 700 "$XDG_RUNTIME_DIR"
printf '#!/bin/sh\nexit 1\n' > "$work/no-service/systemctl"; chmod +x "$work/no-service/systemctl"
export PATH="$work/no-service:$PATH"
# Actual small native executable fixture; performs no I/O beyond printing args.
cat > "$work/fake.c" <<'C'
#include <stdio.h>
#include <stdlib.h>
int main(int argc,char **argv) { for (int i=1;i<argc;i++) puts(argv[i]); if (getenv("TMK_TEST_DISPLAY")) { const char *keys[]={"DISPLAY","WAYLAND_DISPLAY","WAYLAND_SOCKET","XDG_SESSION_TYPE"}; for (int i=0;i<4;i++) printf("%s=%s\n",keys[i],getenv(keys[i])?getenv(keys[i]):"<unset>"); } return 0; }
C
cc -O2 "$work/fake.c" -o "$work/fixture"
printf 'Fixture-only notices, not release attribution.\n' > "$work/notices.txt"
bash "$here/package-release.sh" v0.3.1 "$source_sha" "$work/fixture" "$work/fixture" "$work/v0.3.1" "$work/notices.txt"
bash "$here/package-release.sh" v0.3.2 "$source_sha" "$work/fixture" "$work/fixture" "$work/v0.3.2" "$work/notices.txt"
install_it(){ bash "$here/install.sh" --non-interactive "$@"; }
install_it --version v0.3.1 --from-dir "$work/v0.3.1" --dry-run
test ! -e "$HOME/.local/bin"
install_it --version v0.3.1 --from-dir "$work/v0.3.1"
root="$XDG_DATA_HOME/ticklemykeys/rmk"; bin="$HOME/.local/bin"
test "$(readlink "$root/current")" = releases/v0.3.1
test "$(readlink "$bin/rmk-status")" = "$root/current/rmk-status"
test ! -e "$bin/tmk" && test ! -L "$bin/tmk"
test "$("$bin/tmk-rmk" --version)" = v0.3.1
test -x "$bin/tmk-rmk-owner" && test -f "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner.service"
test ! -e "$XDG_CONFIG_HOME/systemd/user/default.target.wants/tmk-rmk-owner.service"
test -f "$root/current/tmk-rmk-owner@.service"
test ! -e "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner@.service"
# A created template is not silently removed when the user manager cannot
# be inspected. Preserve all launchers and config until a scoped uninstall.
cp "$root/current/tmk-rmk-owner@.service" "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner@.service"
if install_it --uninstall; then echo 'Unverified profile uninstall accepted' >&2; exit 1; fi
test -L "$bin/rmk-status" && test -f "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner@.service"
rm "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner@.service"
"$bin/tmk-rmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]=="v0.3.1" and d["hook_schema"]==1 and len(d["archive_sha256"])==64'
"$bin/tmk-rmk" | grep -Fx -- '--backend'
TMK_RMK_SOCKET="$work/nonexistent-explicit.sock" "$bin/tmk-rmk" | grep -Fx -- "$work/nonexistent-explicit.sock"
# Explicit compatibility mode changes only the launched process environment;
# version queries and the default helper/selection path are unchanged.
export TMK_TEST_DISPLAY=1 DISPLAY=:42 WAYLAND_DISPLAY=wayland-test WAYLAND_SOCKET=21 XDG_SESSION_TYPE=wayland
native=$("$bin/tmk-rmk")
grep -Fx 'WAYLAND_DISPLAY=wayland-test' <<<"$native"
grep -Fx 'WAYLAND_SOCKET=21' <<<"$native"
grep -Fx 'XDG_SESSION_TYPE=wayland' <<<"$native"
compat=$("$bin/tmk-rmk" --x11 --profile board-0123456789ab)
grep -Fx 'DISPLAY=:42' <<<"$compat"
grep -Fx 'WAYLAND_DISPLAY=<unset>' <<<"$compat"
grep -Fx 'WAYLAND_SOCKET=<unset>' <<<"$compat"
grep -Fx 'XDG_SESSION_TYPE=x11' <<<"$compat"
grep -Fx -- '--profile' <<<"$compat"
grep -Fx -- 'board-0123456789ab' <<<"$compat"
test "$WAYLAND_DISPLAY" = wayland-test
if env -u DISPLAY "$bin/tmk-rmk" --x11; then echo 'Missing DISPLAY accepted' >&2; exit 1; fi
unset TMK_TEST_DISPLAY DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_SESSION_TYPE
# A default existing socket cannot bypass helper enrollment in the default launcher.
python3 - "$XDG_RUNTIME_DIR" "$bin/tmk-rmk" <<'PY'
import os, pathlib, socket, subprocess, sys
path=pathlib.Path(sys.argv[1])/"tmk-rmk"/"status.sock"; path.parent.mkdir()
try:
    sock=socket.socket(socket.AF_UNIX)
    sock.bind(str(path))
except PermissionError:
    if os.environ.get("TMK_TEST_ALLOW_SOCKET_SKIP")!="1": raise
    print("Socket bind unavailable in isolated local executor; CI must exercise this check.")
else:
    with sock:
        out=subprocess.check_output([sys.argv[2]],text=True)
        assert "--socket" not in out.splitlines() and "--backend" in out.splitlines()
PY
grep -F 'Exec="' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
desktop="$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
grep -Fx 'Name=TMK · Tickle My Keys (RMK Workbench)' "$desktop"
grep -Fx 'Keywords=TMK;Tickle My Keys;RMK;Keyboard;' "$desktop"
# Simulate the byte-exact launcher written by released v0.3.0 and earlier.
# Unlike a user-edited entry, it should migrate without backup consent.
sed -e 's/^Name=TMK · Tickle My Keys (RMK Workbench)$/Name=Tickle My Keys · RMK Workbench/' -e '/^Keywords=TMK;/d' "$desktop" > "$work/legacy-desktop"
cp "$work/legacy-desktop" "$desktop"
# Race the legacy snapshot once, modifying the entry after ownership check
# but before the copy. No replacement/consent must be inferred.
mkdir "$work/legacy-racepath"
cat > "$work/legacy-racepath/cp" <<'CP'
#!/usr/bin/env bash
last="${@: -1}"
if [[ $last == */previous-desktop ]]; then
  source="${@: -2:1}"
  printf '# user changed during snapshot\n' >> "$source"
fi
exec /usr/bin/cp "$@"
CP
chmod +x "$work/legacy-racepath/cp"
if PATH="$work/legacy-racepath:$PATH" install_it --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Raced legacy ownership accepted' >&2; exit 1; fi
grep -Fx '# user changed during snapshot' "$desktop"
test "$(readlink "$root/current")" = releases/v0.3.1
test ! -e "$root/.install-lock"
cp "$work/legacy-desktop" "$desktop"
mkdir "$work/legacy-failpath"
cat > "$work/legacy-failpath/mv" <<'MV'
#!/usr/bin/env bash
last="${@: -1}"
if [[ $last == */applications/com.ticklemykeys.rmk.desktop && ! -e "$TMK_LEGACY_FAIL_MARK" ]]; then
  /usr/bin/mv "$@" || exit $?
  : > "$TMK_LEGACY_FAIL_MARK"; exit 1
fi
exec /usr/bin/mv "$@"
MV
chmod +x "$work/legacy-failpath/mv"
if PATH="$work/legacy-failpath:$PATH" TMK_LEGACY_FAIL_MARK="$work/legacy-failed" install_it --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Injected managed launcher migration failure accepted' >&2; exit 1; fi
test -f "$work/legacy-failed"; cmp "$desktop" "$work/legacy-desktop"
test "$(readlink "$root/current")" = releases/v0.3.1
test ! -e "$root/.install-lock"
install_it --version v0.3.1 --from-dir "$work/v0.3.1"
grep -Fx 'Name=TMK · Tickle My Keys (RMK Workbench)' "$desktop"
grep -Fx 'Keywords=TMK;Tickle My Keys;RMK;Keyboard;' "$desktop"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"; fi

# Same verified version is idempotent; upgrade switches current.
install_it --version v0.3.1 --from-dir "$work/v0.3.1"
# An unrelated tmk command in PATH is never overwritten by ordinary upgrade.
printf 'user tmk command\n' > "$bin/tmk"
if install_it --version v0.3.2 --from-dir "$work/v0.3.2"; then echo 'Unapproved tmk collision accepted' >&2; exit 1; fi
grep -Fx 'user tmk command' "$bin/tmk"
test "$(readlink "$root/current")" = releases/v0.3.1
rm "$bin/tmk"; ln -s "$work/nonexistent-foreign" "$bin/tmk"
if install_it --version v0.3.2 --from-dir "$work/v0.3.2"; then echo 'Unapproved foreign tmk symlink accepted' >&2; exit 1; fi
test "$(readlink "$bin/tmk")" = "$work/nonexistent-foreign"
rm "$bin/tmk"
# Failure after backup and current switch restores old current and both original files.
rm "$bin/rmk-status"; printf 'manual fixture\n' > "$bin/rmk-status"
printf 'user edit before upgrade\n' >> "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
mkdir "$work/failpath"; cat > "$work/failpath/mv" <<'MV'
#!/usr/bin/env bash
last="${@: -1}"
if [[ $last == */applications/com.ticklemykeys.rmk.desktop && ! -e "$TMK_FAIL_MARK" ]]; then
  : > "$TMK_FAIL_MARK"; exit 1
fi
exec /usr/bin/mv "$@"
MV
chmod +x "$work/failpath/mv"
if PATH="$work/failpath:$PATH" TMK_FAIL_MARK="$work/failed" install_it --yes --version v0.3.2 --from-dir "$work/v0.3.2"; then echo 'Injected install failure accepted' >&2; exit 1; fi
test -f "$work/failed"; test "$(readlink "$root/current")" = releases/v0.3.1
grep -Fx 'manual fixture' "$bin/rmk-status"
grep -Fx 'user edit before upgrade' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
test ! -e "$root/.install-lock"
# Retry must obtain explicit permission; then upgrade.
install_it --yes --version v0.3.2 --from-dir "$work/v0.3.2"
test "$("$bin/tmk-rmk" --version)" = v0.3.2
test -d "$root/releases/v0.3.1"
test "$(readlink "$bin/tmk")" = "$root/current/tmk"
test "$("$bin/tmk" --version)" = v0.3.2
test "$("$bin/tmk" version)" = v0.3.2
"$bin/tmk-rmk" --help | grep -F 'Tickle My Keys'
"$bin/tmk" help update | grep -F -- '--check'
"$bin/tmk" completions bash | bash -n
"$bin/tmk" completions fish | grep -F 'complete -c tmk'
"$bin/tmk" completions zsh | grep -F '#compdef tmk'
grep -F '/tmk" gui' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
TMK_NO_UPDATE_CHECK=1 "$bin/tmk" update --check --cached --json | python3 -c 'import json,sys; assert json.load(sys.stdin)["check_status"]=="disabled"'
# Headless fixture intentionally has no real user service or PATH setup.
if "$bin/tmk" doctor --json > "$work/doctor.json"; then echo 'Broken fixture reported healthy' >&2; exit 1; fi
python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); assert not d["ok"] and d["schema"]==1' "$work/doctor.json"
"$bin/tmk" schema --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert "layout.get" in [x["id"] for x in d["operations"]] and "flash" in d["unimplemented"]'
"$bin/tmk" skill show | grep -Fx 'name: tmk-agent'
test -f "$root/current/install.sh" && test -f "$root/current/UNIFIED-CLI.md"
# Offline firmware helper ships only the pure verifier and exact immutable metadata.
# No global alias or CI download/publication utility is installed.
test -x "$root/current/tmk-firmware"
test -x "$root/current/tmk-bootloaders"
test -x "$root/current/tmk-first-flash-plan"
test -f "$root/current/FIRST-FLASH-PLAN.md"
test ! -e "$bin/tmk-first-flash-plan" && test ! -L "$bin/tmk-first-flash-plan"
"$root/current/tmk-first-flash-plan" --help | grep -F "Read-only first-flash review"
test ! -e "$bin/tmk-bootloaders" && test ! -L "$bin/tmk-bootloaders"
"$root/current/tmk-bootloaders" --help | grep -F "already-mounted Linux USB MSC"
test ! -e "$bin/tmk-firmware" && test ! -L "$bin/tmk-firmware"
test ! -e "$root/current/verify_catalog.py" && test ! -e "$root/current/publication.py"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert "firmware.first-flash-plan" in [o["id"] for o in s["operations"]] and "flash" in s["unimplemented"]'
# Intentional nonexistent reviewed snapshot refuses before importing/scanning
# bootloader discovery. No real mounted device is touched by this fixture.
if "$bin/tmk" firmware first-flash-plan tmk-sam "$work/nonexistent.uf2" --candidate mount-11-usb-1-7 --observed-snapshot "$work/nonexistent-snapshot.json" --json; then echo "Missing reviewed first-flash snapshot accepted" >&2; exit 1; fi
cp "$root/current/tmk-first-flash-plan" "$work/real-first-flash-plan"
printf '\n# tampered plan helper\n' >> "$root/current/tmk-first-flash-plan"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert "firmware.first-flash-plan" in s["unavailable"] and "firmware.bootloaders" in [o["id"] for o in s["operations"]]'
if "$bin/tmk" firmware first-flash-plan tmk-sam "$work/nonexistent.uf2" --candidate mount-11-usb-1-7 --observed-snapshot "$work/nonexistent-snapshot.json"; then echo "Tampered first-flash helper accepted" >&2; exit 1; fi
cp "$work/real-first-flash-plan" "$root/current/tmk-first-flash-plan"
(cd "$root/current" && sha256sum -c SHA256SUMS >/dev/null)
"$root/current/tmk-firmware" catalog | python3 -c 'import json,sys; v=json.load(sys.stdin); assert not v["device_writes"] and not v["network_used"] and len(v["result"]["entries"])==6'
"$root/current/tmk-firmware" model tmk-sam | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["result"]["layout"]["intended_positions"]==21 and v["result"]["physical_qualification"]=="unverified"'
if "$root/current/tmk-firmware" model wyatt-macro18; then echo "Unknown model accepted" >&2; exit 1; fi
printf 'not firmware
' > "$work/bad.uf2"
if "$root/current/tmk-firmware" verify tmk-sam "$work/bad.uf2"; then echo "Invalid local firmware accepted" >&2; exit 1; fi
printf 'UF2 Bootloader 0.9.2 test
Board-ID: nRF52840-nicenano
' > "$work/INFO_UF2.TXT"
"$root/current/tmk-firmware" boot-info "$work/INFO_UF2.TXT" | python3 -c 'import json,sys; v=json.load(sys.stdin)["result"]; assert v["matches_reviewed_info_profile"] and not v["flash_authorized"] and not v["live_mount_verified"]'
test ! -e "$root/current/__pycache__"
# Unified routed firmware commands from actual future package; no real scan.
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); ids={o["id"] for o in s["operations"]}; assert {"firmware.catalog","firmware.model","firmware.verify","firmware.bootloaders"}<=ids and "flash" in s["unimplemented"]'
"$bin/tmk" firmware catalog --json | python3 -c 'import json,sys; v=json.load(sys.stdin); assert len(v["result"]["entries"])==6 and not v["network_used"]'
"$bin/tmk" firmware model tmk-sam --json | python3 -c 'import json,sys; v=json.load(sys.stdin)["result"]; assert v["layout"]["intended_positions"]==21 and v["physical_qualification"]=="unverified"'
if "$bin/tmk" firmware verify tmk-sam "$work/bad.uf2" --json; then echo "Invalid firmware accepted through router" >&2; exit 1; fi
"$bin/tmk" firmware boot-info "$work/INFO_UF2.TXT" --json | python3 -c 'import json,sys; assert not json.load(sys.stdin)["result"]["flash_authorized"]'
"$bin/tmk" firmware bootloaders --help | grep -F "JSON output"
if "$bin/tmk" firmware flash tmk-sam; then echo "Unexpected flash surface" >&2; exit 1; fi
cp "$root/current/tmk-firmware" "$work/real-firmware-helper"
printf '\n# tampered helper\n' >> "$root/current/tmk-firmware"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); ids={o["id"] for o in s["operations"]}; assert "firmware.catalog" not in ids and "firmware.bootloaders" in ids and {"firmware.catalog","firmware.first-flash-plan"}<=set(s["unavailable"])'
if "$bin/tmk" firmware catalog; then echo "Tampered firmware helper accepted" >&2; exit 1; fi
cp "$work/real-firmware-helper" "$root/current/tmk-firmware"
test ! -e "$root/current/__pycache__"


"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert {"inventory","firmware.verify-device","config.layer-plan"}<={o["id"] for o in s["operations"]}'
if "$bin/tmk" config layer-plan --profile default --layer 1 --row 2 --col 3 --expect Hid:A --set LayerOn:2 --json; then echo 'Layer plan claimed without owner' >&2; exit 1; fi
if "$bin/tmk" firmware verify-device tmk-sam --profile default --expected-generation 1 --json; then echo 'Firmware comparison claimed without owner' >&2; exit 1; fi
if "$bin/tmk" inventory --profile default --json; then echo 'Inventory claimed without owner' >&2; exit 1; fi
cp "$root/current/keymap_inventory.py" "$work/real-inventory-module"
printf '\n# tampered inventory\n' >> "$root/current/keymap_inventory.py"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert "inventory" in s["unavailable"]'
if "$bin/tmk" inventory --profile default --json; then echo 'Tampered inventory module accepted' >&2; exit 1; fi
cp "$work/real-inventory-module" "$root/current/keymap_inventory.py"
cp "$root/current/tmk-rmk-owner" "$work/real-inventory-owner"
printf '\n# tampered owner\n' >> "$root/current/tmk-rmk-owner"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert {"inventory","firmware.verify-device","config.layer-plan"}<=set(s["unavailable"])'
if "$bin/tmk" firmware verify-device tmk-sam --profile default --expected-generation 1; then echo "Tampered owner verification accepted" >&2; exit 1; fi
cp "$work/real-inventory-owner" "$root/current/tmk-rmk-owner"
cp "$root/current/rmk-status" "$work/real-layer-backend"
printf '\n# tampered backend\n' >> "$root/current/rmk-status"
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert "config.layer-plan" in s["unavailable"]'
if "$bin/tmk" config layer-plan --profile default --layer 1 --row 2 --col 3 --expect Hid:A --set LayerOn:2; then echo "Tampered layer backend accepted" >&2; exit 1; fi
cp "$work/real-layer-backend" "$root/current/rmk-status"
test ! -e "$root/current/__pycache__"

# Skill install is explicit, checksum-bound, non-overwriting and side-effect free at plan.
"$bin/tmk" schema --json | python3 -c 'import json,sys; s=json.load(sys.stdin); ids={o["id"] for o in s["operations"]}; assert {"skill.install.plan","skill.install.confirm"}<=ids'
mkdir -p "$HOME/agent-skills"
skill_dest="$HOME/agent-skills/tmk-agent"
skill_digest=$("$bin/tmk" skill install --dest "$skill_dest" --plan --json | python3 -c 'import json,sys; s=json.load(sys.stdin); assert s["status"]=="planned" and not s["changed"]; print(s["confirm_digest"])')
test ! -e "$skill_dest"
if "$bin/tmk" skill install --dest "$skill_dest" --confirm "$(printf '%064d' 0)"; then echo 'Wrong skill digest accepted' >&2; exit 1; fi
test ! -e "$skill_dest"
"$bin/tmk" skill install --dest "$skill_dest" --confirm "$skill_digest" | python3 -c 'import json,sys; s=json.load(sys.stdin); assert s["status"]=="installed" and s["changed"]'
"$bin/tmk" skill show | cmp - "$skill_dest/SKILL.md"
"$bin/tmk" skill install --dest "$skill_dest" --plan | python3 -c 'import json,sys; s=json.load(sys.stdin); assert s["status"]=="already_installed" and not s["changed"]'
printf 'user content\n' > "$skill_dest/SKILL.md"
if "$bin/tmk" skill install --dest "$skill_dest" --plan; then echo 'Different existing skill accepted' >&2; exit 1; fi
test "$(cat "$skill_dest/SKILL.md")" = 'user content'
cp "$root/current/skill_install.py" "$work/real-skill-module"
printf '\n# tampered\n' >> "$root/current/skill_install.py"
if "$bin/tmk" skill install --dest "$skill_dest" --plan; then echo 'Tampered skill module accepted' >&2; exit 1; fi
cp "$work/real-skill-module" "$root/current/skill_install.py"
cp "$root/current/tmk" "$work/real-tmk-cli"
printf '\n# tampered\n' >> "$root/current/tmk"
if "$bin/tmk" skill install --dest "$skill_dest" --plan; then echo 'Tampered skill source CLI accepted' >&2; exit 1; fi
cp "$work/real-tmk-cli" "$root/current/tmk"
test ! -e "$root/current/__pycache__"

# A stale/replaced running CLI cannot mutate the currently active release.
if install_it --expected-current v0.3.1 --uninstall; then echo 'Stale management lease accepted' >&2; exit 1; fi
test "$(readlink "$root/current")" = releases/v0.3.2
# Local installer integrity check must precede any management action.
cp "$root/current/install.sh" "$work/real-local-installer"
printf '\n# tampered\n' >> "$root/current/install.sh"
if "$bin/tmk" uninstall --yes; then echo 'Tampered local installer accepted' >&2; exit 1; fi
test -L "$bin/tmk"; test "$(readlink "$root/current")" = releases/v0.3.2
cp "$work/real-local-installer" "$root/current/install.sh"
# Same-new version failure before any network request.
if "$bin/tmk" upgrade --version v0.3.2 --yes; then echo 'Same-release upgrade accepted' >&2; exit 1; fi
mkdir "$root/.install-lock"
if install_it --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Concurrent install accepted' >&2; exit 1; fi
if install_it --uninstall; then echo 'Concurrent uninstall accepted' >&2; exit 1; fi
rmdir "$root/.install-lock"
test "$("$bin/tmk-rmk" --version)" = v0.3.2

# Refuse a damaged archive before changing current.
bad="$work/bad"; mkdir "$bad"; cp "$work/v0.3.2/"*.tar.gz* "$bad/"
printf 'tampered' >> "$bad/rmk-tools-v0.3.2-linux-x86_64.tar.gz"
if install_it --version v0.3.2 --from-dir "$bad"; then echo 'Damaged archive accepted' >&2; exit 1; fi
test "$("$bin/tmk-rmk" --version)" = v0.3.2

# Even a valid outer checksum cannot authorize unexpected/symlink tar entries.
mal="$work/mal"; mkdir "$mal" "$mal/stage"
tar -xzf "$work/v0.3.2/rmk-tools-v0.3.2-linux-x86_64.tar.gz" -C "$mal/stage"
rm "$mal/stage/README.md"; ln -s /etc/passwd "$mal/stage/README.md"
(cd "$mal/stage" && tar -czf "$mal/rmk-tools-v0.3.2-linux-x86_64.tar.gz" *)
(cd "$mal" && sha256sum rmk-tools-v0.3.2-linux-x86_64.tar.gz > rmk-tools-v0.3.2-linux-x86_64.tar.gz.sha256)
if install_it --version v0.3.2 --from-dir "$mal"; then echo 'Symlink archive accepted' >&2; exit 1; fi
test "$("$bin/tmk-rmk" --version)" = v0.3.2

# Effective systemd unit verification must precede any uninstall action.
mkdir "$work/shadow-systemctl"; cat > "$work/shadow-systemctl/systemctl" <<'CTL'
#!/usr/bin/env bash
case "$2" in
  show-environment|daemon-reload) exit 0;;
  show)
    if [[ $TMK_TEST_MODE == dropin ]]; then printf 'FragmentPath=%s\nDropInPaths=/different/override.conf\n' "$TMK_TEST_UNIT"
    else printf 'FragmentPath=/different/unit.service\nDropInPaths=\n'; fi;;
  *) printf 'unexpected action\n' >> "$TMK_TEST_ACTION"; exit 1;;
esac
CTL
chmod +x "$work/shadow-systemctl/systemctl"
for mode in dropin shadow; do
  if PATH="$work/shadow-systemctl:$PATH" TMK_TEST_MODE="$mode" TMK_TEST_UNIT="$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner.service" TMK_TEST_ACTION="$work/unexpected-action" install_it --uninstall; then
    echo 'Overridden effective user unit accepted' >&2; exit 1
  fi
  test ! -e "$work/unexpected-action"
  test -L "$bin/rmk-status" && test -f "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner.service"
done

# Uninstall only managed symlinks and marked application entry; leave cache and
# user-modified files alone.
rm "$bin/rmk-status"; printf 'my own command\n' > "$bin/rmk-status"
printf 'my desktop file\n' >> "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
"$bin/tmk" uninstall --yes
test ! -L "$bin/tmk"
grep -Fx 'my own command' "$bin/rmk-status"
grep -Fx 'my desktop file' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
test ! -e "$bin/rmk-desktop" && test ! -L "$bin/rmk-desktop"
test ! -L "$root/current"; test -d "$root/releases/v0.3.2"

# First install over previous manual binaries needs affirmative consent; backup
# survives an explicit --yes installation.
if install_it --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Unapproved replacement accepted' >&2; exit 1; fi
grep -Fx 'my own command' "$bin/rmk-status"
install_it --yes --version v0.3.1 --from-dir "$work/v0.3.1"
test "$("$bin/tmk-rmk" --version)" = v0.3.1
grep -hFx 'my own command' "$root"/backup.*/rmk-status
install_it --uninstall
test ! -L "$bin/rmk-status" && test ! -e "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
test ! -e "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner.service"
# Symlink-managed root and reserved Desktop Exec characters are refused.
mkdir -p "$work/symlink-data/ticklemykeys" "$work/untouched"
ln -s "$work/untouched" "$work/symlink-data/ticklemykeys/rmk"
if XDG_DATA_HOME="$work/symlink-data" install_it --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Symlink root accepted' >&2; exit 1; fi
test -z "$(ls -A "$work/untouched")"
if HOME="$work/home%reserved" install_it --dry-run --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Reserved path accepted' >&2; exit 1; fi

# Unsupported platform has no install side effects.
mkdir "$work/fakepath"; cat > "$work/fakepath/uname" <<'UNAME'
#!/bin/sh
case "$1" in -s) echo Darwin;; -m) echo arm64;; esac
UNAME
chmod +x "$work/fakepath/uname"
if PATH="$work/fakepath:$PATH" install_it --dry-run --version v0.3.1 --from-dir "$work/v0.3.1"; then echo 'Unsupported platform accepted' >&2; exit 1; fi
bash "$here/install.sh" --print-udev-rule | grep -F 'ATTR{idVendor}=="4c4b"'
# Real CLI upgrade in separate temporary installation. The only network
# operation is redirected to an exact isolated fixture on the expected URLs.
# Verify installed local helper execution, pinned download and lease.
bash "$here/package-release.sh" v0.3.3 "$source_sha" "$work/fixture" "$work/fixture" "$work/v0.3.3" "$work/notices.txt"
export HOME="$work/cli-upgrade-home" XDG_DATA_HOME="$work/cli-upgrade-home/data" XDG_CONFIG_HOME="$work/cli-upgrade-home/config" XDG_RUNTIME_DIR="$work/cli-upgrade-runtime"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
install_it --version v0.3.1 --from-dir "$work/v0.3.1"
install_it --version v0.3.2 --from-dir "$work/v0.3.2"
root="$XDG_DATA_HOME/ticklemykeys/rmk"; bin="$HOME/.local/bin"
mkdir "$work/fixture-curl"
cat > "$work/fixture-curl/curl" <<'CURL'
#!/usr/bin/env bash
set -euo pipefail
src= dest=
while (($#)); do
 case "$1" in
  https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.3/rmk-tools-v0.3.3-linux-x86_64.tar.gz|https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.3/rmk-tools-v0.3.3-linux-x86_64.tar.gz.sha256|https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.2/rmk-tools-v0.3.2-linux-x86_64.tar.gz|https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.2/rmk-tools-v0.3.2-linux-x86_64.tar.gz.sha256|https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.1/rmk-tools-v0.3.1-linux-x86_64.tar.gz|https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.3.1/rmk-tools-v0.3.1-linux-x86_64.tar.gz.sha256) src=$1;;
  -o) shift; dest=$1;;
  --proto|--proto-redir|--retry|--connect-timeout|--max-time) shift;;
  --fail|--silent|--show-error|--location|--tlsv1.2) ;;
  *) echo 'Unexpected curl option/URL' >&2; exit 1;;
 esac
 shift
done
[[ -n $src && -n $dest ]]
printf '%s\n' "$src" >> "$TMK_FIXTURE_CURL_LOG"
cp -- "$TMK_FIXTURE_RELEASE/${src##*/}" "$dest"
CURL
chmod +x "$work/fixture-curl/curl"
# Exercise the transition back across the CLI schema boundary as well.
PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$work/v0.3.1" TMK_FIXTURE_CURL_LOG="$work/legacy-rollback-log" "$bin/tmk" rollback --version v0.3.1 --yes
test "$("$bin/tmk-rmk" --version)" = v0.3.1
test ! -e "$bin/tmk" && test ! -L "$bin/tmk"
grep -F '/tmk-rmk"' "$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
install_it --version v0.3.2 --from-dir "$work/v0.3.2"
test "$("$bin/tmk" version)" = v0.3.2
# A noninteractive command needs explicit operation consent before touching network.
if PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$work/v0.3.3" TMK_FIXTURE_CURL_LOG="$work/curl-log" "$bin/tmk" upgrade --version v0.3.3 </dev/null; then echo 'Unconfirmed CLI upgrade accepted' >&2; exit 1; fi
test ! -e "$work/curl-log"
PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$work/v0.3.3" TMK_FIXTURE_CURL_LOG="$work/curl-log" "$bin/tmk" upgrade --version v0.3.3 --yes
test "$(wc -l < "$work/curl-log")" = 2
test "$("$bin/tmk" --version)" = v0.3.3
test "$(readlink "$root/current")" = releases/v0.3.3
test "$(readlink "$bin/tmk")" = "$root/current/tmk"
# Roll back explicitly to the cached prior unified release using pinned
# archive verification; no owner or registry mutation.
PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$work/v0.3.2" TMK_FIXTURE_CURL_LOG="$work/curl-log" "$bin/tmk" rollback --yes
test "$("$bin/tmk" version)" = v0.3.2
PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$work/v0.3.3" TMK_FIXTURE_CURL_LOG="$work/curl-log" "$bin/tmk" update --version v0.3.3 --yes
test "$("$bin/tmk" version)" = v0.3.3
if "$root/releases/v0.3.2/tmk" uninstall --yes; then echo 'Stale installed CLI accepted' >&2; exit 1; fi
test "$("$bin/tmk" --version)" = v0.3.3
mkdir -p "$XDG_CONFIG_HOME/ticklemykeys/rmk"
printf 'private configuration fixture\n' > "$XDG_CONFIG_HOME/ticklemykeys/rmk/private-fixture"
if "$bin/tmk" uninstall </dev/null; then echo 'Unconfirmed CLI uninstall accepted' >&2; exit 1; fi
test -L "$bin/tmk"
"$bin/tmk" uninstall --yes
test ! -L "$bin/tmk" && test -d "$root/releases/v0.3.3"
test "$(cat "$skill_dest/SKILL.md")" = "user content"
grep -Fx 'private configuration fixture' "$XDG_CONFIG_HOME/ticklemykeys/rmk/private-fixture"
# Optional prior immutable public archive fixture, independently pinned;
# CI may supply it from the exact reviewed release without changing any tag.
if [[ -n ${TMK_TEST_PUBLISHED_V031_DIR:-} ]]; then
  old_archive="$TMK_TEST_PUBLISHED_V031_DIR/rmk-tools-v0.3.1-linux-x86_64.tar.gz"
  printf '%s  %s\n' 08533ca1350350d439b076b5300e5e027e7af9564356baa41342d5dd716dba2d "$old_archive" | sha256sum -c -
  export HOME="$work/actual-old-home" XDG_DATA_HOME="$work/actual-old-home/data" XDG_CONFIG_HOME="$work/actual-old-home/config" XDG_RUNTIME_DIR="$work/actual-old-runtime"
  mkdir -p "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
  install_it --version v0.3.1 --from-dir "$TMK_TEST_PUBLISHED_V031_DIR"
  root="$XDG_DATA_HOME/ticklemykeys/rmk"; bin="$HOME/.local/bin"
  test "$("$bin/tmk-rmk" --version)" = v0.3.1
  test "$(cat "$root/current/SOURCE_REVISION")" = 58328cb9d99c7648f2beafedc2e7a8a392dd0548
  test ! -e "$bin/tmk" && test ! -L "$bin/tmk"
  install_it --version v0.3.2 --from-dir "$work/v0.3.2"
  test "$("$bin/tmk" --version)" = v0.3.2
  test -d "$root/releases/v0.3.1"
  PATH="$work/fixture-curl:$PATH" TMK_FIXTURE_RELEASE="$TMK_TEST_PUBLISHED_V031_DIR" TMK_FIXTURE_CURL_LOG="$work/curl-log" "$bin/tmk" rollback --version v0.3.1 --yes
  test "$("$bin/tmk-rmk" --version)" = v0.3.1
  test ! -L "$bin/tmk"
  install_it --version v0.3.2 --from-dir "$work/v0.3.2"
  "$bin/tmk" uninstall --yes
  test ! -L "$bin/tmk" && test -d "$root/releases/v0.3.1"
  echo 'PASS: exact immutable public v0.3.1 upgrade fixture'
fi
echo 'PASS: exact release install/upgrade/rollback link, SHA checks, archive refusal, owner-only launcher removal, backup consent, unsupported platform.'
