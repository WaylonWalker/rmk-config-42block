#!/usr/bin/env bash
# Real immutable public v0.1 package -> exact candidate archive, isolated HOME.
set -euo pipefail
(( $# == 3 )) || { echo 'Usage: verify-legacy-upgrade.sh CANDIDATE_DIR VERSION WORK_DIR' >&2; exit 2; }
candidate=$(realpath "$1"); version=$2; work=$3
here=$(cd "$(dirname "$0")" && pwd)
legacy="$work/legacy-v0.1.0"
mkdir -p "$legacy" "$work/legacy-home" "$work/legacy-runtime" "$work/legacy-fakebin"
chmod 700 "$work/legacy-runtime"
export HOME="$work/legacy-home" XDG_DATA_HOME="$work/legacy-data" XDG_CONFIG_HOME="$work/legacy-config" XDG_RUNTIME_DIR="$work/legacy-runtime"
printf '#!/bin/sh\nexit 1\n' > "$work/legacy-fakebin/systemctl"
chmod +x "$work/legacy-fakebin/systemctl"
export PATH="$work/legacy-fakebin:$PATH"
archive=rmk-tools-v0.1.0-linux-x86_64.tar.gz
base=https://github.com/WaylonWalker/rmk-config-42block/releases/download/tmk-tools-v0.1.0
curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 "$base/$archive" -o "$legacy/$archive"
curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 "$base/$archive.sha256" -o "$legacy/$archive.sha256"
curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' --retry 2 "$base/install.sh" -o "$legacy/install.sh"
printf '%s  %s\n' 45740c05762478ba77022b4e9085e161abf97a45717c1e913cf228f9adf9be55 "$legacy/install.sh" | sha256sum -c -
bash -n "$legacy/install.sh"
printf '%s  %s\n' 2488c6012ed178d423a25f7342515f4ab7389532592e257fd1129832b567ee43 "$legacy/$archive" | sha256sum -c -
printf '%s  %s\n' 5b287301723b7d306744a06b990f552eb8631a3ae549b0a9b610e38e92b0ffb0 "$legacy/$archive.sha256" | sha256sum -c -
bash "$legacy/install.sh" --from-dir "$legacy" --version v0.1.0 --non-interactive
bin="$HOME/.local/bin"
"$bin/tmk-rmk" --version-json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["version"]=="v0.1.0" and d["source_revision"]=="d1f74741f0f2339581d5110b76825a7629a046b2"'
config="$XDG_CONFIG_HOME/ticklemykeys/rmk"
mkdir -p "$config"; chmod 700 "$config"
printf '%s\n' '{"device":"shortblock","owner_identity":"rynk:legacy-fixture","ble_id":"\"fixture-legacy\""}' > "$config/owner.json"
chmod 600 "$config/owner.json"
cp "$config/owner.json" "$work/legacy-owner-expected.json"
"$bin/tmk-rmk-owner" status | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["configured"] and d["owner_identity"]=="rynk:legacy-fixture" and not d["active"]'
# Simulate a running, enabled old owner. The real installer must not call
# systemctl stop/restart/disable/enable during an upgrade. Device/peer restart
# is separately covered by exact helper tests; no actual service runs here.
export TMK_LEGACY_SERVICE_LOG="$work/legacy-systemctl.log"
export TMK_LEGACY_UNIT="$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner.service"
cat > "$work/legacy-fakebin/systemctl" <<'CTL'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$TMK_LEGACY_SERVICE_LOG"
case "$2" in
  show-environment|is-active|is-enabled) exit 0 ;;
  show) printf 'FragmentPath=%s\nDropInPaths=\nMainPID=4321\n' "$TMK_LEGACY_UNIT"; exit 0 ;;
  *) exit 1 ;;
esac
CTL
chmod +x "$work/legacy-fakebin/systemctl"
"$bin/tmk-rmk-owner" status | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["active"] and d["enabled"]'
: > "$TMK_LEGACY_SERVICE_LOG"
bash "$here/install.sh" --from-dir "$candidate" --version "$version" --non-interactive
! grep -Eq -- '(^| )(stop|restart|disable|enable)( |$)' "$TMK_LEGACY_SERVICE_LOG"
"$bin/tmk-rmk-owner" status | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["configured"] and d["active"] and d["enabled"] and d["profile_id"]=="default"'
# Ending the synthetic active state changes no actual service. Use the
# unavailable-manager fixture for the no-device screenshot and uninstall.
printf '#!/bin/sh\nexit 1\n' > "$work/legacy-fakebin/systemctl"
test "$("$bin/tmk-rmk" --version)" = "$version"
cmp "$config/owner.json" "$work/legacy-owner-expected.json"
test "$(stat -c %a "$config/owner.json")" = 600
test ! -e "$config/profiles"
test ! -e "$XDG_CONFIG_HOME/systemd/user/tmk-rmk-owner@.service"
test ! -e "$XDG_CONFIG_HOME/systemd/user/default.target.wants/tmk-rmk-owner.service"
"$bin/tmk-rmk-owner" list | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["pinned_profile"]=="default" and d["default_profile"]=="default" and len(d["profiles"])==1; p=d["profiles"][0]; assert p["profile_id"]=="default" and p["owner_identity"]=="rynk:legacy-fixture" and p["device"]=="shortblock" and p["socket"].endswith("/tmk-rmk/status.sock") and not p["active"]'
TMK_PROOF_DIR=release-proof/legacy-upgrade env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 xvfb-run -a -s "-screen 0 1280x900x24" \
  bash "$here/verify-installed-viewer.sh" "$bin/tmk-rmk"
bash "$here/install.sh" --uninstall
test ! -L "$bin/rmk-status"
cmp "$config/owner.json" "$work/legacy-owner-expected.json"
cp "$TMK_LEGACY_SERVICE_LOG" release-proof/legacy-upgrade/fake-systemctl.log
printf 'Verified actual public v0.1.0 installer/archive -> %s candidate upgrade; default enrollment retained byte-for-byte; fake active-owner upgrade issued no service stop/restart/enable/disable.\n' "$version" | tee release-proof/legacy-upgrade/upgrade.txt
