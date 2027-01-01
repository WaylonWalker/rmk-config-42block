#!/usr/bin/env bash
set -euo pipefail
bin="$PWD/tools/rmk-desktop/target/x86_64-unknown-linux-gnu/release/rmk-desktop"
backend="$PWD/tools/rmk-desktop/tests/fixtures/key_course_backend.py"
clicker="$PWD/tools/rmk-desktop/tests/fixtures/click_fixture_text.py"
runtime=$(mktemp -d)
chmod 700 "$runtime"
export XDG_RUNTIME_DIR="$runtime"
"$bin" --backend "$backend" --socket /tmp/tmk-key-course-ci-fixture.sock >course-qa/native.log 2>&1 &
app=$!
trap 'xdotool keyup d space 1 2 Control_L Shift_L 2>/dev/null || true; kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; rm -rf "$runtime"' EXIT
sleep 5
kill -0 "$app"
win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk '{print $1; exit}')
test -n "$win"
xdotool windowfocus --sync "$win"
python3 "$clicker" "$win" course-qa/01-workbench.png "Key course"
sleep .8
python3 "$clicker" "$win" course-qa/02-course.png "Start"
sleep .8
xdotool keydown d keydown Shift_L
sleep .15
xdotool keyup Shift_L keyup d
for k in w a s Control_L; do xdotool keydown "$k"; sleep .1; xdotool keyup "$k"; done
xdotool keydown space keydown 1 keydown 2
sleep .25
import -window "$win" course-qa/03-held-core.png
xdotool keyup space keyup 1 keyup 2
sleep .4
import -window "$win" course-qa/04-released-core.png
# Assert observed core coverage via the rendered native window, not hidden state.
convert course-qa/04-released-core.png -resize 200% -colorspace Gray png:- | tesseract stdin stdout --psm 11 2>/dev/null >course-qa/released-ocr.txt
grep -Eiq 'Observed controls[[:space:]]*9/9' course-qa/released-ocr.txt
xdotool key Escape
sleep .5
import -window "$win" course-qa/05-paused.png
python3 "$clicker" "$win" course-qa/05-paused.png "All-key challenge"
sleep .5
import -window "$win" course-qa/06-challenge.png
convert course-qa/06-challenge.png -resize 200% -colorspace Gray png:- | tesseract stdin stdout --psm 11 2>/dev/null >course-qa/challenge-ocr.txt
grep -Ei 'Configured labels' course-qa/challenge-ocr.txt
kill -0 "$app"
for f in course-qa/*.png; do test "$(identify -format '%k' "$f")" -gt 100; done
