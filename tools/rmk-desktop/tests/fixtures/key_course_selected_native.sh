#!/usr/bin/env bash
# Exact selected synthetic owner; actual focused native game, no device IO.
set -euo pipefail
bin=$(realpath "$1"); backend=$(realpath "$2"); out=$(mkdir -p "$3"; realpath "$3")
fixtures=$(realpath "$(dirname "$0")"); tmp=$(mktemp -d)
mkdir -p "$tmp/home" "$tmp/runtime/tmk-rmk" "$tmp/config" "$tmp/state" "$tmp/data"; chmod 700 "$tmp/runtime" "$tmp/runtime/tmk-rmk"
mkdir -p "$tmp/config/ticklemykeys"; printf 'graphite\n' > "$tmp/config/ticklemykeys/workbench-theme"
socket="$tmp/runtime/tmk-rmk/browser.sock"; log="$out/backend-events.txt"
TMK_BROWSER_MODE=guarded python3 "$fixtures/behavior_visual_fake_owner.py" "$socket" "$log" >"$out/backend.log" 2>&1 & owner=$!
trap 'kill "$owner" 2>/dev/null || true; wait "$owner" 2>/dev/null || true; rm -rf "$tmp"' EXIT
for _ in $(seq 1 50); do test -S "$socket" && break; sleep .1; done
test -S "$socket"
python3 - "$fixtures/click_fixture_text.py" "$tmp/root-locator.py" <<'PY'
import pathlib,sys
s=pathlib.Path(sys.argv[1]).read_text()
a='subprocess.run(["import","-window",window,image],check=True)'
b='"xdotool","mousemove","--window",window,'
assert s.count(a)==1 and s.count(b)==1
pathlib.Path(sys.argv[2]).write_text(s.replace(a,'subprocess.run(["import","-window","root",image],check=True)').replace(b,'"xdotool","mousemove",'))
PY
env HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config" XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data" TMK_NO_UPDATE_CHECK=1 LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 xvfb-run -a -s "-screen 0 1280x900x24" bash -euc '
  proof="$4"; locator="$5"
  "$1" --backend "$2" --socket "$3" >"$proof/native.log" 2>&1 & app=$!; other=
  cleanup(){ kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; if [[ -n "$other" ]];then kill "$other" 2>/dev/null || true; wait "$other" 2>/dev/null || true;fi; }; trap cleanup EXIT
  sleep 5; kill -0 "$app"
  win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk "{print \$1; exit}"); test -n "$win"
  xdotool windowmove "$win" 0 0; xdotool windowsize --sync "$win" 1280 900; xdotool windowfocus --sync "$win"
  click(){ python3 "$locator" "$win" "$proof/$1-click.png" "$2"; sleep 1; }
  press(){ xdotool keydown "$1"; sleep .15; xdotool keyup "$1"; sleep .2; }
  check(){ name="$1"; shift; import -window root "$proof/$name.png"; for scale in 180 250; do for invert in no yes; do neg=""; if [ "$invert" = yes ];then neg="-negate";fi; convert "$proof/$name.png" -resize "${scale}%" -colorspace Gray $neg png:- | tesseract stdin stdout --psm 11 2>/dev/null; done;done >"$proof/$name-ocr.txt"; convert "$proof/$name.png" -crop 100x24+460+55 +repage -resize 600% -colorspace Gray -negate png:- | tesseract stdin stdout --psm 7 2>/dev/null >>"$proof/$name-ocr.txt"; for phrase in "$@";do grep -Fqi "$phrase" "$proof/$name-ocr.txt" || { cat "$proof/$name-ocr.txt";return 1; };done; }
  click entry "Key course"; check auto-course "Input active"
  click all-key "All-key challenge"; check auto-challenge "Input active" "Verified case outline" "duplicate positions"
  ! grep -Fqi "A/D move" "$proof/auto-challenge-ocr.txt"
  press a; check first-output "Logical outputs seen 1/5"
  xmessage -title tmk-external-focus-fixture -center -buttons OK:0 "External focus fixture" >/dev/null 2>&1 & other=$!
  sleep .5; otherwin=$(xdotool search --name tmk-external-focus-fixture | head -1); test -n "$otherwin";xdotool windowfocus --sync "$otherwin"
  press b; sleep .5;kill "$other" 2>/dev/null || true;wait "$other" 2>/dev/null || true;other=
  xdotool windowfocus --sync "$win"; sleep .5
  check focus-lost "Input cleared" "Logical outputs seen 1/5"
  click resume "Resume"; press b; check resumed "Logical outputs seen 2/5"
  press Escape; check paused "Paused" "Logical outputs seen 3/5"
  xdotool windowsize --sync "$win" 800 650; sleep .5
  click reset-narrow "Reset"; check narrow-challenge "Input active" "Verified case outline" "duplicate positions"
  press a; check narrow-first "Logical outputs seen 1/5"
  kill -0 "$app"
' _ "$bin" "$backend" "$socket" "$out" "$tmp/root-locator.py"
! grep -q refused-write-or-unknown "$log"
(cd "$out"; sha256sum *.png > SHA256SUMS)
