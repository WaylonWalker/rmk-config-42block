#!/usr/bin/env bash
set -euo pipefail
bin=$(realpath "$1"); backend=$(realpath "$2"); out=$(mkdir -p "$3"; realpath "$3")
fixtures=$(realpath "$(dirname "$0")")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Use actual composited root pixels rather than stale per-window pixmaps.
python3 - "$fixtures/click_fixture_text.py" "$tmp/root-locator.py" <<'PY'
import pathlib,sys
s=pathlib.Path(sys.argv[1]).read_text()
a='subprocess.run(["import","-window",window,image],check=True)'
b='"xdotool","mousemove","--window",window,'
assert s.count(a)==1 and s.count(b)==1
pathlib.Path(sys.argv[2]).write_text(s.replace(a,'subprocess.run(["import","-window","root",image],check=True)').replace(b,'"xdotool","mousemove",'))
PY
for mode in guarded unknown empty unavailable; do
    d="$tmp/$mode"; mkdir -p "$d/home" "$d/runtime/tmk-rmk" "$d/config" "$d/state" "$d/data" "$out/$mode"; chmod 700 "$d/runtime" "$d/runtime/tmk-rmk"
    mkdir -p "$d/config/ticklemykeys"; printf 'graphite\n' > "$d/config/ticklemykeys/workbench-theme"
    socket="$d/runtime/tmk-rmk/browser.sock"; log="$out/$mode/backend-events.txt"
    TMK_BROWSER_MODE="$mode" python3 "$fixtures/behavior_visual_fake_owner.py" "$socket" "$log" >"$out/$mode/backend.log" 2>&1 &
    owner=$!
    for _ in $(seq 1 50); do test -S "$socket" && break; sleep .1; done
    test -S "$socket"
    env HOME="$d/home" XDG_RUNTIME_DIR="$d/runtime" XDG_CONFIG_HOME="$d/config" XDG_STATE_HOME="$d/state" XDG_DATA_HOME="$d/data" TMK_NO_UPDATE_CHECK=1 LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 \
        xvfb-run -a -s "-screen 0 1280x900x24" bash -euc '
        proof="$4"; locator="$5"; mode="$6"; refresh_locator="$7"; tab_locator="$8"
        "$1" --backend "$2" --socket "$3" >"$proof/native.log" 2>&1 & app=$!
        trap "kill $app 2>/dev/null || true; wait $app 2>/dev/null || true" EXIT
        sleep 4; kill -0 "$app"
        win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk "{print \$1; exit}")
        test -n "$win"; xdotool windowmove "$win" 0 0; xdotool windowsize --sync "$win" 1280 900; xdotool windowfocus --sync "$win"
        click(){ python3 "$locator" "$win" "$proof/$1-click.png" "$2"; sleep 1; }
        tab(){ /usr/bin/python3 "$tab_locator" "$2" "$proof/$1-click.png"; sleep 1; }
        screen(){ import -window root "$proof/$1.png"; }
        check(){ name="$1"; shift; screen "$name"; for scale in 180 250 350; do for invert in no yes; do if [ "$invert" = yes ]; then neg="-negate"; else neg=""; fi; convert "$proof/$name.png" -resize "${scale}%" -colorspace Gray $neg png:- | tesseract stdin stdout --psm 11 2>/dev/null; done; done >"$proof/$name-ocr.txt"; for phrase in "$@"; do grep -Fqi "$phrase" "$proof/$name-ocr.txt" || { cat "$proof/$name-ocr.txt"; return 1; }; done; }
        click entry "Behaviors"; sleep 2
        if [ "$mode" = unavailable ]; then
            check unavailable "Behavior read unavailable" "Refresh"
            /usr/bin/python3 "$refresh_locator" "$proof/unavailable.png" "$proof/refresh-controls.txt"; sleep 2
            check recovered "Bootloader" "Open editor"
            click editor "Open editor"; check guide "Edit keyboard" "USB connection to edit it"
            # The direct-editor union intentionally presents a focused chooser.
            # Retain the read-only assertion on its actual small top-bar chip,
            # and prove the explicit Choose keyboard control before any write.
            exact_guide(){ for scale in 400 500 600; do for neg in "" "-negate"; do convert "$proof/guide.png" -crop "$1" +repage -resize "${scale}%" -colorspace Gray $neg png:- | tesseract stdin stdout --psm 7 2>/dev/null; done; done | grep -Fxi "$2"; }
            exact_guide 72x24+510+18 "Read only"
            exact_guide 132x26+432+482 "Choose keyboard"
        elif [ "$mode" = empty ]; then
            tab forks "Forks"; check empty-forks "No forks yet" "Add fork"
        elif [ "$mode" = unknown ]; then
            check unknown-user "Custom firmware action" "Bootloader"
        else
            check combos "Bootloader" "Esc" "Highlighted keys match this shortcut" "Verified case outline" "Bluetooth profile 3"
            # Exact prior screenshot shows the third card below the viewport.
            xdotool mousemove 1000 650; xdotool click --repeat 8 5; sleep .8
            check combo-profile-one "Bluetooth profile 1" "Left Shift" "Left Ctrl"
            xdotool mousemove 1000 650; xdotool click --repeat 12 4; sleep .8
            # Technical raw data is not the main list; expand one explicit row.
            click details "Technical details"; check raw "Single"
            tab macros "Macros"; check macros "operations" "bytes" "Read only"
            tab morse "Morse"; check morse "Add Morse" "Tap" "Hold"
            tab sticky "Sticky"; check sticky "Default profile" "After next key release"
            tab forks "Forks"; check forks "Add fork" "Trigger" "Otherwise" "Left Shift"
        fi
        kill -0 "$app"
    ' _ "$bin" "$backend" "$socket" "$out/$mode" "$tmp/root-locator.py" "$mode" "$fixtures/click_behavior_refresh.py" "$fixtures/click_behavior_tab.py" || { kill "$owner" 2>/dev/null || true; wait "$owner" 2>/dev/null || true; exit 1; }
    kill "$owner" 2>/dev/null || true; wait "$owner" 2>/dev/null || true
    grep -qx behaviors "$log"
    ! grep -q refused-write-or-unknown "$log"
done
printf '%s\n' 'Actual native UI, synthetic selected owner and exact linked SAM geometry fixture; no physical qualification or device mutation.' > "$out/README.txt"
(cd "$out"; find . -name '*.png' -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
