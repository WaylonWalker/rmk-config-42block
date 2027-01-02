#!/usr/bin/env bash
set -Eeuo pipefail
bin=$(realpath "$1"); out=$(realpath -m "$2"); mode="$3"; fixture=$(dirname "$(realpath "$0")")
mkdir -p "$out"; temp=$(mktemp -d)
export HOME="$temp/home" XDG_STATE_HOME="$temp/state" XDG_CONFIG_HOME="$temp/config" XDG_RUNTIME_DIR="$temp/runtime" XDG_CACHE_HOME="$temp/cache"
mkdir -p "$HOME" "$XDG_STATE_HOME" "$XDG_CONFIG_HOME/ticklemykeys" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME" "$temp/bin";chmod 700 "$XDG_RUNTIME_DIR"
printf 'graphite\n' >"$XDG_CONFIG_HOME/ticklemykeys/workbench-theme"
install -m755 "$fixture/key_edit_managed_backend.py" "$temp/bin/rmk-status";ln -s rmk-status "$temp/bin/tmk-rmk-owner"
export TMK_MANAGED_KEY_FIXTURE="$out" TMK_MANAGED_KEY_MODE="$mode"
log="$out/events.txt";app=""
cleanup(){ rc=$?;if ((rc));then cat "$log" "$out/calls.jsonl" "$out/native.log" "$out/current.txt" 2>/dev/null||true;fi;if [[ -n "$app" ]];then kill "$app" 2>/dev/null||true;wait "$app" 2>/dev/null||true;fi;rm -rf "$temp";return "$rc";}
trap cleanup EXIT
"$bin" --backend "$temp/bin/rmk-status" >"$out/native.log" 2>&1 & app=$!
for _ in $(seq 1 50);do win=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1 || true);if [[ -n "$win" ]];then break;fi;sleep .2;done
test -n "$win";xdotool windowsize --sync "$win" 1623 1058;xdotool windowfocus --sync "$win"
wait_event(){ for _ in $(seq 1 100);do if grep -qx "$1" "$log" 2>/dev/null;then return;fi;sleep .15;done;cat "$log";return 1;}
wait_copy(){ for _ in $(seq 1 30);do import -window "$win" "$out/current.png";convert "$out/current.png" -resize 220% -colorspace Gray png:- | tesseract stdin stdout --psm 11 2>/dev/null >"$out/current.txt";if grep -Eqi "$1" "$out/current.txt";then cp "$out/current.png" "$out/$2.png";return;fi;sleep .25;done;cat "$out/current.txt";return 1;}
wait_event managed-read-open;wait_event managed-read-layout;sleep 1
python3 "$fixture/click_key_intent_cap.py" "$win" "$out/click-key.png" A;sleep .5
wait_copy "Edit A" "managed-access"
wait_event readiness-inspected
! grep -qx managed-handoff-open "$log"
if [[ "$mode" == mismatch ]];then
    wait_copy "This connection is not ready for Edit" "readiness-refused"
    ! grep -qx managed-handoff-open "$log"
    xdotool key Escape;sleep .8
    ! grep -q unexpected "$log"
    kill -0 "$app"
    exit 0
fi
# Readiness is asynchronous. Verify exact visible primary before a single
# user-authorized session handoff; do not click stale/disabled controls.
sleep 2
python3 "$fixture/click_key_intent_primary.py" "$win" "$out/open-edit.png" "Open Edit"
wait_event managed-handoff-open;wait_event guarded-view-open;wait_event guarded-layout
wait_copy "Edit one key" "managed-direct-editor"
xdotool key Escape;sleep 1
python3 "$fixture/click_legacy_fixture_text.py" "$win" "$out/restore-read-only.png" "Read only" --exact-line
wait_event managed-handoff-closed
for _ in $(seq 1 100);do if [[ "$(grep -cx managed-read-open "$log")" == 2 ]];then break;fi;sleep .2;done
test "$(grep -cx managed-read-open "$log")" = 2
test "$(grep -cx managed-handoff-open "$log")" = 1
! grep -q unexpected "$log"
test -z "$(find "$XDG_RUNTIME_DIR/tmk-rmk" -type s -print -quit)"
kill -0 "$app"
wait_copy "Read only" "restored-managed"
python3 - "$out/calls.jsonl" <<'PY'
import json,sys
rows=[json.loads(l) for l in open(sys.argv[1])]
assert len([r for r in rows if r["args"] and r["args"][0]=="take-control"])==1
assert not any(set(r["args"])&{"enroll","start","restart","stop","--allow-key-edits","--serve","apply"} for r in rows)
PY
printf '%s\n' "One exact user-authorized cooperative handoff; fresh selected key opened, no firmware operation, managed read-only viewer restored." >"$out/result.txt"
