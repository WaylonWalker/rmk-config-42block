#!/usr/bin/env bash
# Synthetic native onboarding only, actual rendered Workbench Xvfb screenshots.
set -Eeuo pipefail
bin=$(realpath "$1")
out=$(realpath -m "$2")
mkdir -p "$out"
tmp=$(mktemp -d)
pid=
stage=setup
cleanup(){ local rc=$?; if ((rc)); then echo "guided fixture failed stage $stage" >&2; for f in "$tmp/argv.log" "$out/native.log" "$out/current.txt";do if [[ -f "$f" ]];then echo "--- $f" >&2; tail -60 "$f" >&2;fi;done;fi; if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$tmp"; return "$rc"; }
trap cleanup EXIT
export GUIDE_FIXTURE="$tmp" XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config"
mkdir -m700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"
mkdir -p "$XDG_CONFIG_HOME/ticklemykeys"; printf 'graphite\n' > "$XDG_CONFIG_HOME/ticklemykeys/workbench-theme"
printf off > "$tmp/usb"
printf off > "$tmp/ble"
printf absent > "$tmp/lease"
cat > "$tmp/rmk-status" <<'PY'
#!/usr/bin/env python3
import json, os, sys, time
from pathlib import Path
r=Path(os.environ["GUIDE_FIXTURE"])
args=sys.argv[1:]
with (r/"argv.log").open("a") as f:f.write("status "+" ".join(args)+"\n")
def emit(x): print(json.dumps(x),flush=True)
if args==["--list"] or args in (["--list","--transport","usb"],["--list","--transport","ble"]):
    rows=[]
    if (r/"usb").read_text()=="on" and (args==["--list"] or args[-1]=="usb"): rows.append(dict(name="workshop-sam",transport="usb",usb_serial="rynk:guide-fixture"))
    if (r/"ble").read_text()=="on" and (args==["--list"] or args[-1]=="ble"): rows.append(dict(name="workshop-sam_2",transport="ble",ble_id="guide-os-id",paired=True))
    errors=["Permission denied (synthetic USB access)"] if args==["--list"] and (r/"permission").exists() else []
    emit(dict(devices=rows,errors=errors))
elif args==["--transport","usb","--device","workshop-sam","--exact-device","--selected-usb-serial","rynk:guide-fixture","--layout"]:
    if (r/"usb").read_text()!="on":sys.exit(10)
    emit(dict(connected=True,device="workshop-sam",transport="usb",direct_serial="rynk:guide-fixture",layout=dict(default_variant=0,variants=[dict(name="Fixture",keys=[dict(row=0,col=0,rect=dict(x=0,y=0,w=1,h=1))])]),keymap=dict(rows=1,cols=1,layers=1,labels=["A"],actions=[{"Single":{"KeyCode":"A"}}],layer_names=["Base"])))
elif args==["--transport","usb","--device","workshop-sam","--exact-device","--selected-usb-serial","rynk:guide-fixture","--watch"]:
    emit(dict(connected=True,device="workshop-sam",transport="usb",direct_serial="rynk:guide-fixture",layer=0))
    while (r/"usb").read_text()=="on":time.sleep(.2)
    emit(dict(connected=False,device="workshop-sam",transport="usb",error="synthetic cable removed"))
else:sys.exit(9)
PY
cat > "$tmp/tmk-rmk-owner" <<'PY'
#!/usr/bin/env python3
import json,os,sys
from pathlib import Path
r=Path(os.environ["GUIDE_FIXTURE"]);args=sys.argv[1:]
with (r/"argv.log").open("a") as f:f.write("owner "+" ".join(args)+"\n")
def emit(x):print(json.dumps(x),flush=True)
if args==["list"]:emit(dict(profiles=[],service_available=True))
elif args==["status"]:emit(dict(configured=False,service_available=True,active=False,enabled=False))
elif args==["inspect-serial-lease","--device","workshop-sam","--serial","rynk:guide-fixture"]:emit(dict(product="workshop-sam",serial="rynk:guide-fixture",state=(r/"lease").read_text(),reason="synthetic local lease",token=None,archive=None))
else:sys.exit(9)
PY
chmod 755 "$tmp/rmk-status" "$tmp/tmk-rmk-owner"
"$bin" --backend "$tmp/rmk-status" > "$out/native.log" 2>&1 & pid=$!
for i in $(seq 1 40); do window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1 || true); [[ -n "$window" ]] && break; sleep .25; done
test -n "$window"
xdotool windowfocus --sync "$window"
snap(){ import -window "$window" "$out/current.png"; convert "$out/current.png" -resize 180% -colorspace Gray -negate -contrast-stretch 3%x3% "$out/ocr.png"; OMP_THREAD_LIMIT=1 tesseract "$out/ocr.png" stdout --psm 11 2>/dev/null > "$out/current.txt"; }
wait_text(){ local pattern="$1"; for i in $(seq 1 25); do kill -0 "$pid"; snap; if grep -Eqi "$pattern" "$out/current.txt"; then return; fi; sleep .25; done; grep -Eqi "$pattern" "$out/current.txt"; }
capture(){ snap; ! grep -Eqi "(first|second) use of widget" "$out/current.txt"; cp "$out/current.png" "$out/$1.png"; cp "$out/current.txt" "$out/$1.txt"; }
click(){ python3 "$(dirname "$0")/click_legacy_fixture_text.py" "$window" "$out/click.png" "$1"; sleep .3; }
stage=empty
wait_text 'Connect your keyboard'
wait_text 'USB data cable'
wait_text 'Bluetooth'
sleep 1.2; capture waiting
stage=narrow
xdotool windowsize --sync "$window" 760 520
wait_text 'Show boards'
capture narrow-empty-compact
! grep -qi 'New keyboard?' "$out/current.txt"
# The actual 760×520 toolbar's label occupies x100..211, y118..140.
# The whole-window OCR misses Collapse after the sidebar expands; verify
# the measured fresh label before the single real click.
compact_toggle_label(){
    local expect="$1" label
    for _ in $(seq 1 15);do
        import -window "$window" "$out/compact-toggle.png"
        label=$(convert "$out/compact-toggle.png" -crop 111x22+100+118 +repage -resize 500% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null | xargs)
        if [[ "$label" == "$expect" ]];then return 0;fi
        sleep .25
    done
    echo "Expected rendered compact toggle: $expect; found $label" >&2;return 1
}
click_compact_toggle(){
    local expect="$1"
    compact_toggle_label "$expect"
    xdotool mousemove --window "$window" 150 129
    compact_toggle_label "$expect"
    xdotool mousedown 1;sleep .16;xdotool mouseup 1;sleep .3
}
click_compact_toggle 'Show boards'
compact_toggle_label 'Collapse boards';capture narrow-empty-expanded
grep -qi 'New keyboard?' "$out/current.txt"
click_compact_toggle 'Collapse boards'
compact_toggle_label 'Show boards';capture narrow-empty-compact-again
! grep -qi 'New keyboard?' "$out/current.txt"
xdotool windowsize --sync "$window" 1120 900
sleep .6
test ! -e "$XDG_CONFIG_HOME/ticklemykeys/rmk/remembered/boards-v1.json"
stage=detected
printf on > "$tmp/usb";printf on > "$tmp/ble"
wait_text 'workshop.sam'
sleep 1.2; capture detected
test ! -e "$XDG_CONFIG_HOME/ticklemykeys/rmk/remembered/boards-v1.json"
stage=ready
xdotool windowsize --sync "$window" 900 700
wait_text 'Show boards';wait_text 'workshop.sam';capture narrow-detected-main
click workshop-sam
wait_text 'Ready to open';capture narrow-ready
python3 "$(dirname "$0")/click_key_intent_primary.py" "$window" "$out/narrow-ready-primary.png" "Read only" --observe-only --all-width
xdotool windowsize --sync "$window" 1120 900
sleep 1.2;capture ready
stage=busy
printf live > "$tmp/lease"
click 'Check again'
wait_text 'Connection in use'
sleep 1.2;capture busy
stage=permissions
touch "$tmp/permission"
click 'Scan devices'
wait_text 'USB access.*permission'
capture permissions
rm "$tmp/permission"
# Explicit fresh scan clears the previous guidance before a new attempt.
click "Scan devices"
wait_text "workshop.sam"
stage=read-only
printf absent > "$tmp/lease"
# Manual scan may retain selection; choose exact visible card again.
click workshop-sam
click 'Check again'
wait_text 'Ready to open'
click 'Read only'
memory="$XDG_CONFIG_HOME/ticklemykeys/rmk/remembered/boards-v1.json"
for i in $(seq 1 30); do [[ -f "$memory" ]] && break; sleep .25; done
python3 - "$memory" <<'PY'
import json,sys
v=json.load(open(sys.argv[1]));assert len(v["boards"])==1
assert v["boards"][0]["identity"]["product"]=="workshop-sam"
assert v["boards"][0]["identity"]["link"]=={"transport":"usb","serial":"rynk:guide-fixture"}
PY
capture connected
xdotool windowsize --sync "$window" 900 700
# Actual 900×700 active-board screenshot shows the two adjacent
# labels in distinct semantic bounds, though whole-window OCR misses Show.
active_strip_visible(){
    local identity toggle
    import -window "$window" "$out/active-strip.png"
    identity=$(convert "$out/active-strip.png" -crop 210x22+12+118 +repage -resize 500% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null | xargs)
    toggle=$(convert "$out/active-strip.png" -crop 105x22+260+118 +repage -resize 500% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null | xargs)
    [[ "$identity" == "Active board - workshop-sam" || "$identity" == "Active board · workshop-sam" ]] && [[ "$toggle" == "Show boards" ]]
}
for _ in $(seq 1 15);do if active_strip_visible;then break;fi;sleep .25;done
active_strip_visible;capture narrow-active-strip
stage=replug
printf off > "$tmp/usb"
wait_text 'Reconnect your keyboard'
# Exact observed 900×700 saved offline row, not the main copy.
narrow_saved_rail_visible(){
    import -window "$window" "$out/narrow-rail.png"
    local saved offline
    saved=$(convert "$out/narrow-rail.png" -crop 145x19+21+236 +repage -resize 600% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null | xargs)
    offline=$(convert "$out/narrow-rail.png" -crop 170x21+20+216 +repage -resize 600% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null | xargs)
    printf '%s\n%s\n' "$saved" "$offline" >"$out/narrow-rail.txt"
    [[ "$saved" == "Saved on this computer" ]] &&
    [[ "$offline" == "USB - remembered offline" || "$offline" == "USB · remembered offline" ]]
}
for _ in $(seq 1 15);do if narrow_saved_rail_visible;then break;fi;sleep .25;done
narrow_saved_rail_visible;capture narrow-saved-disconnected
xdotool windowsize --sync "$window" 1120 900
sleep 1.2;capture replug
stage=reduce-motion
click 'Reduce motion'
sleep 1.2;capture reduced-motion
stage=forget
# Actual prior CI screenshot proves the saved card is visible. Full-window
# OCR failed on the small rail. Crop the same real window and require exact
# words; transform the observed bounding boxes back into window coordinates.
rail_wait(){
  local pattern="$1"
  for i in $(seq 1 15); do
    import -window "$window" "$out/rail.png"
    convert "$out/rail.png" -crop 204x850+0+45 +repage -resize 400% -colorspace Gray -contrast-stretch 5%x5% png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 6 2>/dev/null > "$out/rail.txt"
    grep -Eqi "$pattern" "$out/rail.txt" && return 0
    sleep .25
  done
  cat "$out/rail.txt"; return 1
}
rail_click(){
  python3 "$(dirname "$0")/rail_exact_click.py" "$window" "$out/rail-action.png" "$1"
  sleep .3
}
rail_wait 'Saved on this computer'
rail_click Forget
# The actual stable-action confirmation heading wraps across two lines.
# Read the measured rail heading interior independently from the action;
# never infer consent just from a similarly named button.
forget_heading_visible(){
    import -window "$window" "$out/rail.png"
    for geo in "160x42+15+285" "155x45+20+282" "175x52+10+280" "160x42+15+275" "160x42+15+295";do
        local label
        label=$(convert "$out/rail.png" -crop "$geo" +repage -resize 600% -colorspace Gray -negate png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 6 2>/dev/null | xargs)
        if [[ "$label" == "Forget this saved board?" ]];then return 0;fi
    done
    return 1
}
for _ in $(seq 1 5);do if forget_heading_visible;then break;fi;sleep .2;done
forget_heading_visible
capture forget-confirm
python3 - "$memory" <<'PY'
import json,sys
assert len(json.load(open(sys.argv[1]))["boards"])==1
PY
rail_click 'Forget locally'
for i in $(seq 1 20); do if python3 -c 'import json,sys;assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory" 2>/dev/null; then break; fi;sleep .2;done
python3 -c 'import json,sys;assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory"
capture forgotten
printf on > "$tmp/usb";sleep 2
python3 -c 'import json,sys;assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory"
test "$(grep -c ' --selected-usb-serial rynk:guide-fixture --watch$' "$tmp/argv.log")" = 1
! grep -Ev '^(owner (list|status|inspect-serial-lease --device workshop-sam --serial rynk:guide-fixture)|status --list( --transport (usb|ble))?|status --transport usb --device workshop-sam --exact-device --selected-usb-serial rynk:guide-fixture --(layout|watch))$' "$tmp/argv.log"
cp "$tmp/argv.log" "$out/argv.log"
printf '%s\n' 'Actual native setup: waiting, detected, ready, busy, permission guidance; exact explicit read-only autosave, replug, reduced motion, local forget confirmation and no passive re-add or other owner/device actions.' > "$out/result.txt"
