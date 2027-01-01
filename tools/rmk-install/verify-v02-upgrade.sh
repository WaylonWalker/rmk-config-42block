#!/usr/bin/env bash
# Actual public v0.2/v0.3 installer/archive -> exact candidate, isolated HOME.
set -euo pipefail
(( $# == 3 || $# == 4 || $# == 5 )) || { echo 'Usage: verify-v02-upgrade.sh CANDIDATE_DIR VERSION WORK_DIR [OLD_VERSION [--public-cli-update]]' >&2; exit 2; }
candidate=$(realpath "$1"); version=$2; work=$3; prior=${4:-v0.2.0}
here=$(cd "$(dirname "$0")" && pwd)
public_cli=0
locked_prior=0
if (( $# == 5 )); then
    [[ "$5" == --public-cli-update ]] || { echo 'Unrecognized fixture mode' >&2; exit 2; }
    public_cli=1
    python3 "$here/public-release-locks.py" pair "$prior" "$version"
    read -r installer_sha archive_sha sidecar_sha manifest_sha revision < <(python3 "$here/public-release-locks.py" fields "$prior")
    read -r target_installer_sha target_archive_sha target_sidecar_sha target_manifest_sha target_revision < <(python3 "$here/public-release-locks.py" fields "$version")
    python3 "$here/public-release-locks.py" check "$version" "$candidate"
    proof_dir=release-proof/public-cli-update
else
case "$prior" in
  v0.2.0) installer_sha=e40e61426c4ce263bca248db3a293529d59deae3f6257badc701d24c408db4e5; archive_sha=528fd4ed1c29a8f91ab1a073d05be7555893c96a59a79d9b1cecfbadf1b55991; sidecar_sha=a8132e507f222f1f0221393fe05fbd24779b36e0406406b3ee3bc1df77b172e4; revision=692da49bcdf71066fe7bffb7f3ed745e1517e6c3; proof_dir=release-proof/v02-upgrade;;
  v0.3.0) installer_sha=07b37a6a4cf2e0e4d45fca30a5c2124a713c7330fa95a409099ca9b95ac94950; archive_sha=d8307fe3f5e9c04aca4c0982093e5371c410eb03272ff9a44269801adea55d8d; sidecar_sha=2b29b30adda4c2eb433cea831d90dccd216f67068fddb9110157cd832dc7b882; revision=a290fe3df957139a6b27a28471e08347326147b7; proof_dir=release-proof/v03-upgrade;;
  v0.3.1) installer_sha=4b59814ab3bed821278bf43f38acbc20fbab937a9dc6415cafa824e3d3b305a9; archive_sha=08533ca1350350d439b076b5300e5e027e7af9564356baa41342d5dd716dba2d; sidecar_sha=6330757758f5c0d07d900d423eba84b058b27355b3204b10af420188a04f7d13; revision=58328cb9d99c7648f2beafedc2e7a8a392dd0548; proof_dir=release-proof/v031-upgrade;;
  v0.3.2) installer_sha=b05abd6269cef45dc6f3b60b82b61544d19976f13eefa70f203b23aab557ecca; archive_sha=0315c600d7fd333e9dc4dcb9e739691573aa8eed6e2e7aa0fd6c21b0084fcf50; sidecar_sha=cbc3cd8d38f7aa78521907a8df5beac433129f8c06398850b508459699217468; revision=68fb97be3c9a60be42b0aad675052b1a5aaa3f57; proof_dir=release-proof/v032-upgrade-rollback;;
  v0.3.3)
    # This exact public previous release is tested only against an actual
    # newer local candidate. Never upgrade a version-same main build.
    [[ $(python3 "$here/public-release-locks.py" candidate-gate "$prior" "$version") == run ]] || { echo 'Previous public canonical CLI requires a strictly newer candidate.' >&2; exit 2; }
    read -r installer_sha archive_sha sidecar_sha manifest_sha revision < <(python3 "$here/public-release-locks.py" fields "$prior")
    locked_prior=1
    proof_dir=release-proof/v033-upgrade-rollback;;
  *) echo "Unsupported old release fixture: $prior" >&2; exit 2;;
esac
fi
legacy="$work/legacy-$prior"
mkdir -p "$legacy" "$work/v02-home" "$work/v02-runtime" "$work/v02-fakebin"
chmod 700 "$work/v02-runtime"
export HOME="$work/v02-home" XDG_DATA_HOME="$work/v02-data" XDG_CONFIG_HOME="$work/v02-config" XDG_RUNTIME_DIR="$work/v02-runtime" XDG_STATE_HOME="$work/v02-state" XDG_CACHE_HOME="$work/v02-cache"
printf '#!/bin/sh\nexit 1\n' > "$work/v02-fakebin/systemctl"
chmod +x "$work/v02-fakebin/systemctl"
export PATH="$work/v02-fakebin:$PATH"
archive=rmk-tools-$prior-linux-x86_64.tar.gz
base=https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-$prior
if (( public_cli || locked_prior )); then
    python3 "$here/public-release-locks.py" download "$prior" "$legacy"
else
for asset in "$archive" "$archive.sha256" install.sh; do
    curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 10 --max-time 180 "$base/$asset" -o "$legacy/$asset"
done
printf '%s  %s\n' "$installer_sha" "$legacy/install.sh" | sha256sum -c -
printf '%s  %s\n' "$archive_sha" "$legacy/$archive" | sha256sum -c -
printf '%s  %s\n' "$sidecar_sha" "$legacy/$archive.sha256" | sha256sum -c -
if [[ "$prior" == v0.3.2 ]]; then
    manifest="manifest-$prior-linux-x86_64.json"
    curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 10 --max-time 180 "$base/$manifest" -o "$legacy/$manifest"
    printf '%s  %s\n' 5efe97c6a627e3fbaa26c37e4a31f9443ee516a9c4985e16306e006b96eb0072 "$legacy/$manifest" | sha256sum -c -
    python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d["version"]==sys.argv[2] and d["source_revision"]==sys.argv[3] and d["archive_sha256"]==sys.argv[4] and d["platform"]=="linux-x86_64"' "$legacy/$manifest" "$prior" "$revision" "$archive_sha"
fi
fi
bash -n "$legacy/install.sh"
bash "$legacy/install.sh" --from-dir "$legacy" --version "$prior" --non-interactive
bin="$HOME/.local/bin"
"$bin/tmk-rmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]==sys.argv[1] and d["source_revision"]==sys.argv[2]' "$prior" "$revision"
desktop="$XDG_DATA_HOME/applications/com.ticklemykeys.rmk.desktop"
if (( public_cli || locked_prior )); then
    grep -Fx 'Name=TMK · Tickle My Keys' "$desktop"; test "$("$bin/tmk" --version)" = "$prior"
else
case "$prior" in
    v0.3.1) grep -Fx 'Name=TMK · Tickle My Keys (RMK Workbench)' "$desktop" ;;
    v0.3.2) grep -Fx 'Name=TMK · Tickle My Keys' "$desktop"; test "$("$bin/tmk" --version)" = "$prior" ;;
    *) grep -Fx 'Name=Tickle My Keys · RMK Workbench' "$desktop" ;;
esac
fi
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
mkdir -p "$XDG_CONFIG_HOME/waybar" "$XDG_STATE_HOME/tmk-workbench/wpm-v1"
printf '%s\n' '{"custom/rmk":{"exec":"user-kept-waybar"}}' > "$XDG_CONFIG_HOME/waybar/config.jsonc"
printf '%s\n' '{"fixture":"private history must remain unchanged"}' > "$XDG_STATE_HOME/tmk-workbench/wpm-v1/review-sentinel.json"
snapshot() {
  (cd "$config"; find owner.json pinned.json profiles -type f -print0 | sort -z | xargs -0 sha256sum; stat -c '%a %n' owner.json pinned.json profiles/*.json)
  (cd "$units"; sha256sum tmk-rmk-owner.service tmk-rmk-owner@.service; find default.target.wants -type l -printf '%p -> %l\n' | sort)
  sha256sum "$XDG_RUNTIME_DIR/tmk-rmk/ble-preview.sock" "$XDG_CONFIG_HOME/waybar/config.jsonc" "$XDG_STATE_HOME/tmk-workbench/wpm-v1/review-sentinel.json"
}
snapshot > "$work/v02-before"
: > "$TMK_V02_SERVICE_LOG"
if (( public_cli )); then
    "$bin/tmk" update --check --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["installed"]==sys.argv[1] and d["latest_stable"]==sys.argv[2] and d["update_available"] is True,d' "$prior" "$version"
    "$bin/tmk" update --version "$version" --yes
    "$bin/tmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]==sys.argv[1] and d["source_revision"]==sys.argv[2] and d["archive_sha256"]==sys.argv[3],d' "$version" "$target_revision" "$target_archive_sha"
    "$bin/tmk" update --check --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["installed"]==sys.argv[1] and d["latest_stable"]==sys.argv[1] and d["update_available"] is False,d' "$version"
else
    bash "$here/install.sh" --from-dir "$candidate" --version "$version" --non-interactive
    if (( locked_prior )); then
        # The candidate is local, not yet public. Verify its installed
        # canonical metadata against the exact package manifest itself.
        "$bin/tmk" --version-json | python3 -c 'import json,sys; actual=json.load(sys.stdin); expected=json.load(open(sys.argv[1])); assert expected["version"]==sys.argv[2] and expected["platform"]=="linux-x86_64" and all(actual[k]==expected[k] for k in ("version","source_revision","archive_sha256","platform")), (actual,expected)' "$candidate/manifest-$version-linux-x86_64.json" "$version"
    fi
fi
! grep -Eq -- '(^| )(stop|restart|disable|enable|start)( |$)' "$TMK_V02_SERVICE_LOG"
test "$("$bin/tmk-rmk" --version)" = "$version"
grep -Fx 'Name=TMK · Tickle My Keys' "$desktop"
grep -Fx 'Keywords=TMK;Tickle My Keys;Keyboard;' "$desktop"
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
if (( public_cli || locked_prior )) || [[ "$prior" == v0.3.2 ]]; then
  # Exact target release-local CLI must restore the immutable actual public
  # prior package, retaining both canonical launchers and all user state.
  test "$("$bin/tmk" --version)" = "$version"
  "$bin/tmk" rollback --version "$prior" --yes
  test "$(readlink "$XDG_DATA_HOME/ticklemykeys/rmk/current")" = "releases/$prior"
  test "$("$bin/tmk" --version)" = "$prior"
  "$bin/tmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]==sys.argv[1] and d["source_revision"]==sys.argv[2] and d["archive_sha256"]==sys.argv[3]' "$prior" "$revision" "$archive_sha"
  test -d "$XDG_DATA_HOME/ticklemykeys/rmk/releases/$version"
  check_registry
  snapshot > "$work/v032-after-rollback"
  cmp "$work/v02-before" "$work/v032-after-rollback"
  ! grep -Eq -- '(^| )(stop|restart|disable|enable|start)( |$)' "$TMK_V02_SERVICE_LOG"
  printf 'Verified actual candidate rollback to immutable public %s with canonical CLI, pinned profile, login/owner state, WPM and Waybar preferences preserved.\n' "$prior" | tee "$proof_dir/rollback.txt"
fi
cp "$TMK_V02_SERVICE_LOG" "$proof_dir/fake-systemctl.log"
operation='candidate upgrade'
if (( public_cli )); then operation='canonical prior-release CLI update'; fi
printf 'Verified actual public %s installer/archive -> %s %s; three private enrollment files, pin, unit/template, login links and manual socket path unchanged; synthetic active/stopped states preserved and GUI opened without service changes.\n' "$prior" "$version" "$operation" | tee "$proof_dir/upgrade.txt"
