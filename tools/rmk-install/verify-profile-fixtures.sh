#!/usr/bin/env bash
# Native installed v0.2 viewer + explicit synthetic owner/backend fixtures.
set -euo pipefail
(( $# == 2 )) || { echo 'Usage: verify-profile-fixtures.sh INSTALLED_VIEWER WORK_DIR' >&2; exit 2; }
viewer=$1; work=$2
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
fixtures="$work/profile-fixtures"
mkdir -p "$fixtures"
install -m 755 "$repo/tools/rmk-desktop/tests/fixtures/profile_fixture.py" "$fixtures/rmk-status"
install -m 755 "$repo/tools/rmk-desktop/tests/fixtures/profile_fixture.py" "$fixtures/tmk-rmk-owner"
cp "$repo/tools/rmk-desktop/tests/fixtures/42-source-layout.json" "$fixtures/"
for mode in registry onboarding; do
  export TMK_PROFILE_FIXTURE_MODE=$mode
  export TMK_PROFILE_FIXTURE_LOG="$work/$mode-argv.jsonl"
  export TMK_PROOF_READY_FILE="$work/$mode-ready"
  export TMK_PROOF_DIR="release-proof/$mode-fixture"
  env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 xvfb-run -a -s "-screen 0 1280x900x24" \
    bash "$here/verify-installed-viewer.sh" "$viewer" --backend "$fixtures/rmk-status"
  python3 - "$mode" "$TMK_PROFILE_FIXTURE_LOG" <<'PY'
import json, sys, os
mode, log = sys.argv[1:]
rows = [json.loads(line) for line in open(log)]
calls = [(row["program"], row["args"]) for row in rows]
assert ("tmk-rmk-owner", ["list"]) in calls
assert not any(any(x in args for x in ("--serve", "--stop", "--allow-key-edits", "enroll", "start")) for _, args in calls)
scan=lambda args:args==["--list"] or (len(args)==3 and args[:2]==["--list","--transport"] and args[2] in ("usb","ble"))
assert all("--transport" not in args or scan(args) for _,args in calls)
if mode == "registry":
    profile = "board-0123456789ab"
    socket = os.path.join(os.environ["XDG_RUNTIME_DIR"], "tmk-rmk", profile + ".sock")
    assert ("tmk-rmk-owner", ["status", "--profile", profile]) in calls
    assert ("rmk-status", ["--socket", socket, "--watch"]) in calls
    assert ("rmk-status", ["--socket", socket, "--layout"]) in calls
    assert all(program != "rmk-status" or args[:2] == ["--socket", socket] or scan(args) for program, args in calls)
else:
    assert ("tmk-rmk-owner", ["status"]) in calls
    assert any(program=="rmk-status" and scan(args) for program,args in calls)
    assert all(program != "rmk-status" or scan(args) for program, args in calls)
print("Native", mode, "fixture used exact read-only profile or inert discovery; no device claims")
PY
  cp "$TMK_PROFILE_FIXTURE_LOG" "$TMK_PROOF_DIR/fixture-argv.jsonl"
done
