#!/usr/bin/env bash
# Actual public v0.2/v0.3 installer/archive -> exact candidate, isolated HOME.
set -euo pipefail
(( $# == 3 || $# == 4 )) || { echo 'Usage: verify-v02-upgrade.sh CANDIDATE_DIR VERSION WORK_DIR [OLD_VERSION]' >&2; exit 2; }
candidate=$(realpath "$1"); version=$2; work=$3; prior=${4:-v0.2.0}
case "$prior" in
  v0.2.0) installer_sha=e40e61426c4ce263bca248db3a293529d59deae3f6257badc701d24c408db4e5; archive_sha=528fd4ed1c29a8f91ab1a073d05be7555893c96a59a79d9b1cecfbadf1b55991; sidecar_sha=a8132e507f222f1f0221393fe05fbd24779b36e0406406b3ee3bc1df77b172e4; revision=692da49bcdf71066fe7bffb7f3ed745e1517e6c3; proof_dir=release-proof/v02-upgrade;;
  v0.3.0) installer_sha=07b37a6a4cf2e0e4d45fca30a5c2124a713c7330fa95a409099ca9b95ac94950; archive_sha=d8307fe3f5e9c04aca4c0982093e5371c410eb03272ff9a44269801adea55d8d; sidecar_sha=2b29b30adda4c2eb433cea831d90dccd216f67068fddb9110157cd832dc7b882; revision=a290fe3df957139a6b27a28471e08347326147b7; proof_dir=release-proof/v03-upgrade;;
  v0.3.1) installer_sha=4b59814ab3bed821278bf43f38acbc20fbab937a9dc6415cafa824e3d3b305a9; archive_sha=08533ca1350350d439b076b5300e5e027e7af9564356baa41342d5dd716dba2d; sidecar_sha=6330757758f5c0d07d900d423eba84b058b27355b3204b10af420188a04f7d13; revision=58328cb9d99c7648f2beafedc2e7a8a392dd0548; proof_dir=release-proof/v031-upgrade;;
  *) echo "Unsupported old release fixture: $prior" >&2; exit 2;;
esac
here=$(cd "$(dirname "$0")" && pwd)
legacy="$work/legacy-$prior"
mkdir -p "$legacy" "$work/v02-home" "$work/v02-runtime" "$work/v02-fakebin"
chmod 700 "$work/v02-runtime"
export HOME="$work/v02-home" XDG_DATA_HOME="$work/v02-data" XDG_CONFIG_HOME="$work/v02-config" XDG_RUNTIME_DIR="$work/v02-runtime"
printf '#!/bin/sh\nexit 1\n' > "$work/v02-fakebin/systemctl"
chmod +x "$work/v02-fakebin/systemctl"
export PATH="$work/v02-fakebin:$PATH"
archive=rmk-tools-$prior-linux-x86_64.tar.gz
base=https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-$prior
for asset in "$archive" "$archive.sha256" install.sh; do
    curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 10 --max-time 180 "$base/$asset" -o "$legacy/$asset"
done
printf '%s  %s\n' "$installer_sha" "$legacy/install.sh" | sha256sum -c -
printf '%s  %s\n' "$archive_sha" "$legacy/$archive" | sha256sum -c -
printf '%s  %s\n' "$sidecar_sha" "$legacy/$archive.sha256" | sha256sum -c -
bash -n "$legacy/install.sh"
bash "$legacy/install.sh" --from-dir "$legacy" --version "$prior" --non-interactive
bin="$HOME/.local/bin"
"$bin/tmk-rmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]==sys.argv[1] and d["source_revision"]==sys.argv[2]' "$prior" "$revision"
desktop="$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
case "$prior" in
    v0.3.1) grep -Fx 'Name=TMK · Tickle My Keys (RMK Workbench)' "$desktop" ;;
    *) grep -Fx 'Name=Tickle My Keys · RMK Workbench' "$desktop" ;;
esac
config="$XDG_CONFIG_HOME/ticklemykeys/rmk"
units="$XDG_CONFIG_HOME/systemd/user"
mkdir -p "$config/profiles"; chmod 700 "$config" "$config/profiles"
printf '%s\n' '{"device":"shortblock","owner_identity":"rynk:old-default","ble_id":"\"fixture-a\""}' > "$config/owner.json"
printf '%s\n' '{"device":"portajohn","owner_identity":"rynk:old-secondary","ble_id":"\"fixture-b\"","alias":"Office"}' > "$config/profiles/board-0123456789ab.json"
printf '%s\n' '{"device":"ironhorse","owner_identity":"rynk:old-third","ble_id":"\"fixture-c\"","alias":"Home"}' > "$config/profiles/board-abcdef012345.json"
printf '%s\n' '{"profile_id":"board-0123456789ab"}' > "$config/pinned.json"
chmod 600 "$config/"*.json "$config/profiles/"*.json
# The template is installed lazily when a user enrolls a distinct board.
install -m 644 "$XDG_DATA_HOME/ticklemykeys/rmk/current/tmk-rmk-owner@.service" "$units/tmk-rmk-owner@.service"
mkdir -p "$units/default.target.wants"
ln -s ../tmk-rmk-owner.service "$units/default.target.wants/tmk-rmk-owner.service"
ln -s ../tmk-rmk-owner@.service "$units/default.target.wants/tmk-rmk-owner@board-0123456789ab.service"

export TMK_V02_SERVICE_LOG="$work/v02-systemctl.log"
export TMK_V02_UNITS="$units"
cat > "$work/v02-fakebin/systemctl" <<'CTL'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$TMK_V02_SERVICE_LOG"
unit=${!#}
case "$2" in
  show-environment|daemon-reload) exit 0 ;;
  show)
    case "$*" in
      *tmk-rmk-owner@*) printf 'FragmentPath=%s/tmk-rmk-owner@.service\nDropInPaths=\nMainPID=4322\n' "$TMK_V02_UNITS";;
      *) printf 'FragmentPath=%s/tmk-rmk-owner.service\nDropInPaths=\nMainPID=4321\n' "$TMK_V02_UNITS";;
    esac
    exit 0 ;;
  is-active) [[ "$unit" == tmk-rmk-owner.service ]] ;;
  is-enabled) [[ "$unit" == tmk-rmk-owner.service || "$unit" == tmk-rmk-owner@board-0123456789ab.service ]] ;;
  *) exit 1 ;;
esac
CTL
chmod +x "$work/v02-fakebin/systemctl"
# Old default running, secondary stopped but enabled, third stopped/disabled.
check_registry() {
  "$bin/tmk-rmk-owner" list | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["pinned_profile"]=="board-0123456789ab" and d["default_profile"]=="default",d
p={v["profile_id"]:v for v in d["profiles"]}
assert set(p)=={"default","board-0123456789ab","board-abcdef012345"},p
for k,product,serial,active,enabled,socket in [
("default","shortblock","rynk:old-default",True,True,"status.sock"),
("board-0123456789ab","portajohn","rynk:old-secondary",False,True,"board-0123456789ab.sock"),
("board-abcdef012345","ironhorse","rynk:old-third",False,False,"board-abcdef012345.sock"),
]:
 v=p[k]
 assert v["device"]==product and v["owner_identity"]==serial and v["active"]==active and v["enabled"]==enabled and v["socket"].endswith("/tmk-rmk/"+socket),v
'
}
check_registry
# Existing independent manual socket *path* is not an enrolled profile.
# No live hardware or systemd services run in this fixture.
mkdir -p "$XDG_RUNTIME_DIR/tmk-rmk"; chmod 700 "$XDG_RUNTIME_DIR/tmk-rmk"
printf '%s\n' 'manual-socket-path-sentinel' > "$XDG_RUNTIME_DIR/tmk-rmk/ble-preview.sock"
snapshot() {
  (cd "$config"; find owner.json pinned.json profiles -type f -print0 | sort -z | xargs -0 sha256sum; stat -c '%a %n' owner.json pinned.json profiles/*.json)
  (cd "$units"; sha256sum tmk-rmk-owner.service tmk-rmk-owner@.service; find default.target.wants -type l -printf '%p -> %l\n' | sort)
  sha256sum "$XDG_RUNTIME_DIR/tmk-rmk/ble-preview.sock"
}
snapshot > "$work/v02-before"
: > "$TMK_V02_SERVICE_LOG"
bash "$here/install.sh" --from-dir "$candidate" --version "$version" --non-interactive
! grep -Eq -- '(^| )(stop|restart|disable|enable|start)( |$)' "$TMK_V02_SERVICE_LOG"
test "$("$bin/tmk-rmk" --version)" = "$version"
grep -Fx 'Name=TMK · Tickle My Keys (RMK Workbench)' "$desktop"
grep -Fx 'Keywords=TMK;Tickle My Keys;RMK;Keyboard;' "$desktop"
desktop-file-validate "$desktop"
check_registry
snapshot > "$work/v02-after"
cmp "$work/v02-before" "$work/v02-after"
# Explicitly opening the installed GUI must not alter defined profile data.
# This uses a synthetic manager with no actual socket owner; the viewer
# should stay stopped/offline (not silently claim another board).
TMK_PROOF_DIR="$proof_dir" env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 xvfb-run -a -s "-screen 0 1280x900x24" \
  bash "$here/verify-installed-viewer.sh" "$bin/tmk-rmk"
snapshot > "$work/v02-after-viewer"
cmp "$work/v02-before" "$work/v02-after-viewer"
! grep -Eq -- '(^| )(stop|restart|disable|enable|start)( |$)' "$TMK_V02_SERVICE_LOG"
cp "$TMK_V02_SERVICE_LOG" "$proof_dir/fake-systemctl.log"
printf 'Verified actual public %s installer/archive -> %s candidate upgrade; three private enrollment files, pin, unit/template, login links and manual socket path unchanged; synthetic active/stopped states preserved and GUI opened without service changes.\n' "$prior" "$version" | tee "$proof_dir/upgrade.txt"
