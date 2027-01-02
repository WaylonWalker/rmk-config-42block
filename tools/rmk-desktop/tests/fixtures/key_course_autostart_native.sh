#!/usr/bin/env bash
# Native synthetic keyboard input in a sealed no-device fixture; no hardware.
set -euo pipefail
if [[ "${1-}" == "--inside" ]]; then
    shift; bin=$1; temp=$2; out=$3; locator=$4
    "$bin" --backend "$temp/bin/rmk-status" >"$out/native.log" 2>&1 &
    app=$!
    trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
    win=""
    for _ in $(seq 1 80); do
        kill -0 "$app"
        while read -r candidate; do
            if xwininfo -id "$candidate" | grep -q 'Map State: IsViewable'; then win=$candidate; break; fi
        done < <(xdotool search --onlyvisible --name 'TMK.*Device Workbench' 2>/dev/null || true)
        [[ -n "$win" ]] && break
        sleep .25
    done
    test -n "$win"; xdotool windowfocus --sync "$win"
    xwininfo -id "$win" >"$out/window-info.txt"
    cat >"$temp/capture" <<'CAP'
#!/usr/bin/env bash
set -euo pipefail
ffmpeg -hide_banner -loglevel error -y -f x11grab -video_size 1280x900 -framerate 30 -i "${DISPLAY}+0,0" -frames:v 1 -threads 1 -update 1 "$1"
CAP
    chmod +x "$temp/capture"
    python3 - "$locator" "$temp/root-locator.py" "$temp/capture" <<'PY'
import pathlib,sys
src=pathlib.Path(sys.argv[1]).read_text()
old='subprocess.run(["import","-window",window,image],check=True)'
target='"xdotool","mousemove","--window",window,'
assert src.count(old)==1 and src.count(target)==1
src=src.replace(old,'subprocess.run(['+repr(sys.argv[3])+',image],check=True)').replace(target,'"xdotool","mousemove",')
pathlib.Path(sys.argv[2]).write_text(src)
PY
    click(){ python3 "$temp/root-locator.py" "$win" "$out/locator.png" "$1"; sleep .7; }
    screen(){ "$temp/capture" "$out/$1.png"; for scale in 150 225 300; do for invert in no yes; do if [ "$invert" = yes ]; then neg="-negate"; else neg=""; fi; convert "$out/$1.png" -resize "${scale}%" -colorspace Gray $neg png:- | tesseract stdin stdout --psm 11 2>/dev/null; done; done >"$out/$1.txt"; }
    press(){ xdotool keydown "$1"; sleep .12; xdotool keyup "$1"; sleep .12; }
    hold(){ xdotool keydown "$1"; sleep "$2"; xdotool keyup "$1"; sleep .18; }
    sleep .8; click "Key course"; screen playing
    grep -qi "Input active" "$out/playing.txt"
    ! grep -qi "START COURSE" "$out/playing.txt"
    press Escape; screen paused; grep -qi "PAUSED" "$out/paused.txt"; grep -qi "Resume" "$out/paused.txt"
    press Return; sleep .4
    press a
    xdotool keydown Shift_L keydown d; sleep 1.1; xdotool keyup d keyup Shift_L; sleep .18
    xdotool keydown d keydown space; sleep .12; xdotool keyup space; sleep 1.0; xdotool keyup d
    xdotool keydown Control_L keydown d; sleep 1.5; xdotool keyup d keyup Control_L
    hold d 1.7
    screen ladder-before; grep -Eqi 'Ladder 0/8' "$out/ladder-before.txt"
    xdotool keydown d keydown space; sleep .15; xdotool keyup space; sleep .8; xdotool keyup d
    screen ladder-blocked; grep -Eqi 'Ladder 0/8' "$out/ladder-blocked.txt"
    hold w 1.3
    screen ladder-up; grep -Eqi 'Ladder 4/8' "$out/ladder-up.txt"
    hold s 1.3
    screen ladder-complete; grep -Eqi 'Ladder 8/8' "$out/ladder-complete.txt"
    hold d 1.8
    screen gate-one; grep -Eqi 'GATE 1.*PRESS.*1' "$out/gate-one.txt"
    press 2; screen wrong-gate; grep -Eqi 'Wrong key.*press.*1' "$out/wrong-gate.txt"
    press 1; screen open-one; grep -Eqi 'Gates 1/2' "$out/open-one.txt"
    hold d 1.6; screen gate-two; grep -Eqi 'Gate 2.*PRESS.*2' "$out/gate-two.txt"
    press 2
    # Complete while moving and capture before the confetti has finished.
    xdotool keydown d; sleep 1.15; screen finish; xdotool keyup d
    grep -qi 'COURSE COMPLETE' "$out/finish.txt"
    grep -Eqi 'Gates 2/2' "$out/finish.txt"
    grep -Eqi 'Observed controls 11/11' "$out/finish.txt"
    click "All-key challenge"; screen challenge-autostart
    grep -qi "Input active" "$out/challenge-autostart.txt"
    grep -qi "Next output" "$out/challenge-autostart.txt"
    ! grep -qi "A/D move" "$out/challenge-autostart.txt"
    kill -0 "$app"; exit 0
fi
bin=$(realpath "$1"); out=$(mkdir -p "$2"; realpath "$2"); self=$(realpath "$0")
locator=$(realpath "$(dirname "$0")/click_fixture_text.py")
temp=$(mktemp -d); trap 'rm -rf "$temp"' EXIT
mkdir -p "$temp/bin" "$temp/home" "$temp/runtime" "$temp/config/ticklemykeys"; chmod 700 "$temp/runtime"
printf 'graphite\n' > "$temp/config/ticklemykeys/workbench-theme"
cat >"$temp/bin/rmk-status" <<'BACK'
#!/bin/sh
if [ "$*" = "--list" ]; then printf '%s\n' '{"devices":[],"errors":[]}'; exit 0; fi
exit 2
BACK
chmod 755 "$temp/bin/rmk-status"
env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 HOME="$temp/home" XDG_CONFIG_HOME="$temp/config" XDG_RUNTIME_DIR="$temp/runtime" xvfb-run -a -s "-screen 0 1280x900x24" bash "$self" --inside "$bin" "$temp" "$out" "$locator"
