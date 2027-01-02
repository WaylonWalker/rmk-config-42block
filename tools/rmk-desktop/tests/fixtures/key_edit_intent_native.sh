#!/usr/bin/env bash
set -Eeuo pipefail
bin=$(realpath "$1"); out=$(realpath -m "$2"); mode="$3"; size="$4"; fixture=$(dirname "$(realpath "$0")")
mkdir -p "$out"; temp=$(mktemp -d)
export HOME="$temp/home" XDG_STATE_HOME="$temp/state" XDG_CONFIG_HOME="$temp/config" XDG_RUNTIME_DIR="$temp/runtime" XDG_CACHE_HOME="$temp/cache"
mkdir -p "$HOME" "$XDG_STATE_HOME" "$XDG_CONFIG_HOME/ticklemykeys" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME" "$temp/bin"
chmod 700 "$XDG_RUNTIME_DIR"
printf 'graphite\n' >"$XDG_CONFIG_HOME/ticklemykeys/workbench-theme"
install -m 755 "$fixture/key_edit_intent_backend.py" "$temp/bin/rmk-status"
ln -s rmk-status "$temp/bin/tmk-rmk-owner"
export TMK_READER_FIXTURE_LOG="$out/argv.log" TMK_READER_FAIL=clean TMK_EDIT_INTENT_MISMATCH="$mode"
log="$out/argv.log"
app=""
cleanup(){ rc=$?; if [[ $rc != 0 ]];then cat "$log" "$out/native.log" "$out/current.txt" 2>/dev/null || true;fi; if [[ -n "$app" ]];then kill "$app" 2>/dev/null||true;wait "$app" 2>/dev/null||true;fi;rm -rf "$temp";return "$rc"; }
trap cleanup EXIT
"$bin" --backend "$temp/bin/rmk-status" >"$out/native.log" 2>&1 & app=$!
for _ in $(seq 1 50);do win=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1 || true);if [[ -n "$win" ]];then break;fi;sleep .2;done
test -n "$win"; if [[ "$size" == 900x700 ]];then xdotool windowsize --sync "$win" 1120 900;else xdotool windowsize --sync "$win" ${size%x*} ${size#*x};fi; xdotool windowfocus --sync "$win"; sleep 4
click(){ python3 "$fixture/click_legacy_fixture_text.py" "$win" "$out/$1.png" "$2";sleep .8; }
primary(){ python3 "$fixture/click_key_intent_primary.py" "$win" "$out/$1.png" "$2";sleep .8; }
cap(){ python3 "$fixture/click_key_intent_cap.py" "$win" "$out/$1.png" "$2";sleep .8; }
wait_copy(){ for _ in $(seq 1 35);do import -window "$win" "$out/current.png"; convert "$out/current.png" -resize 220% -colorspace Gray png:- | tesseract stdin stdout --psm 11 2>/dev/null >"$out/current.txt"; if grep -Eqi "$1" "$out/current.txt";then cp "$out/current.png" "$out/$2.png";return 0;fi;sleep .25;done;cat "$out/current.txt";return 1; }
wait_event(){ for _ in $(seq 1 100);do if grep -qx "$1" "$log" 2>/dev/null;then return;fi;sleep .15;done;cat "$log";return 1;}
click board "tmk-sam"; sleep 1
primary read "Read only";wait_event direct-open
wait_copy "Read only" "read-only"
if [[ "$size" == 900x700 ]];then xdotool windowsize --sync "$win" 900 700;sleep 1;import -window "$win" "$out/narrow-viewport.png";test "$(identify -format "%wx%h" "$out/narrow-viewport.png")" = "$size";fi
cap first-key A
wait_copy "Edit A" "access-dialog"
python3 "$fixture/click_key_intent_primary.py" "$win" "$out/primary-before-cancel.png" "Open Edit" --observe-only
! grep -qx edit-open "$log"
# Cancel the local request before the temporary owner is opened. No write,
# no owner change, the previously selected board and key stay visible.
xdotool key Escape;sleep 1
wait_copy "Read only" "access-cancelled"
! grep -qi "Edit A" "$out/current.txt"
! grep -qx edit-open "$log"
cap second-key A
wait_copy "Edit A" "access-dialog-again"
primary open-edit "Open Edit"
wait_event direct-clean
if [[ "$mode" == cancel ]];then
    wait_event edit-launching
    wait_copy "Reading the selected keyboard|Reading selected keyboard" "opening-wait"
    xdotool key Escape;sleep .8
    wait_event edit-closed
    ! grep -qx guarded-layout "$log"
    test -z "$(find "$XDG_RUNTIME_DIR/tmk-rmk" -type s -print -quit)"
    ! grep -q unexpected "$log"
    kill -0 "$app"
    printf "%s\\n" "Actual cancel during explicit exact temporary edit acquisition; no guarded layout or write; clean owner closure." >"$out/result.txt"
    exit 0
fi
wait_event edit-open;wait_event guarded-layout
python3 -c 'import sys; l=open(sys.argv[1]).read().splitlines(); assert l.index("direct-clean") < l.index("edit-open") < l.index("guarded-layout"); assert l.count("edit-open")==1' "$log"
if [[ "$mode" == yes ]];then
    wait_copy "layout or binding changed|keyboard changed|select the key again" "guarded-mismatch"
    ! grep -qi "Edit one key" "$out/current.txt"
    xdotool key Escape;sleep .8
else
    wait_copy "Edit one key" "direct-after-transition"
    grep -qi "CURRENT ACTION" "$out/current.txt"
    xdotool key f;sleep .6
    import -window "$win" "$out/captured-f.png"
    xdotool key Escape;sleep 1
    wait_copy "Close Edit" "guarded-board"
    # Now the exact board already has a fresh guarded layout. A single click
    # on the physical key must immediately show the editor, with no access
    # modal or extra far-away action. No setter is admitted in this fixture.
    cap direct-ready-key A
    wait_copy "Edit one key" "ready-one-click"
    ! grep -qi "Open Edit" "$out/current.txt"
    xdotool key Escape;sleep .8
fi
click close-edit "Close Edit";wait_event edit-closed
test -z "$(find "$XDG_RUNTIME_DIR/tmk-rmk" -type s -print -quit)"
! grep -q unexpected "$log"
! grep -Ei "panicked|Application Not Responding" "$out/native.log"
kill -0 "$app"
printf '%s\n' "Actual local key click, explicit read-only-to-guarded transition, cancellation, exact layout $mode, no writes, verified clean teardown; viewport $size." >"$out/result.txt"
