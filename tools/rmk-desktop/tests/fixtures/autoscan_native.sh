#!/usr/bin/env bash
# Actual native Workbench with only synthetic descriptors. Run inside Xvfb.
set -Eeuo pipefail
stage=setup
trap 'echo "Failed stage $stage, line $LINENO: $BASH_COMMAND" >&2' ERR
bin=$(realpath "$1")
out=$(realpath -m "$2")
mkdir -p "$out"
tmp=$(mktemp -d)
pid=
cleanup(){ local rc=$?; if ((rc)); then echo "Synthetic autoscan fixture failed ($rc) at $stage" >&2; for f in "$tmp/argv.log" "$out/current.txt" "$out/main.tsv" "$out/sidebar-action.tsv" "$out/native.log" "$tmp/config/ticklemykeys/rmk/remembered/boards-v1.json"; do if [[ -f "$f" ]]; then echo "--- $(basename "$f")" >&2; tail -80 "$f" >&2; fi; done; fi; if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$tmp"; return "$rc"; }
trap cleanup EXIT
export AUTOSCAN_FIXTURE="$tmp" XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config"
mkdir -m700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"
printf on > "$tmp/present"
cat > "$tmp/rmk-status" <<'EOF'
#!/bin/sh
printf 'status %s\n' "$*" >> "$AUTOSCAN_FIXTURE/argv.log"
case "$*" in
  '--list --transport usb'|'--list')
    state=$(cat "$AUTOSCAN_FIXTURE/present")
    if [ "$state" = on ]; then serial=rynk:fixture-one
    elif [ "$state" = other ]; then serial=rynk:fixture-other
    else printf '%s\n' '{"devices":[],"errors":[]}'; exit 0; fi
    printf '%s\n' '{"devices":[{"name":"autoscan-sam","transport":"usb","usb_serial":"'"$serial"'"}],"errors":[]}';;
  '--transport usb --device autoscan-sam --exact-device --selected-usb-serial rynk:fixture-one --layout')
    [ "$(cat "$AUTOSCAN_FIXTURE/present")" = on ] || exit 14
    printf '%s\n' '{"connected":true,"device":"autoscan-sam","transport":"usb","direct_serial":"rynk:fixture-one","layout":{"default_variant":0,"variants":[{"name":"Fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},"keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"KeyCode":"A"}}],"layer_names":["Base"]}}';;
  '--transport usb --device autoscan-sam --exact-device --selected-usb-serial rynk:fixture-one --watch')
    [ "$(cat "$AUTOSCAN_FIXTURE/present")" = on ] || exit 14
    printf '%s\n' '{"connected":true,"device":"autoscan-sam","transport":"usb","direct_serial":"rynk:fixture-one","layer":0}'
    while [ "$(cat "$AUTOSCAN_FIXTURE/present")" = on ]; do sleep .2; done
    printf '%s\n' '{"connected":false,"device":"autoscan-sam","transport":"usb","error":"synthetic cable removed"}';;
  '--list --transport ble')
    printf '%s\n' '{"devices":[{"name":"fixture-ble","transport":"ble","ble_id":"fixture-os-id","paired":true}],"errors":[]}';;
  *) exit 12;;
esac
EOF
cat > "$tmp/tmk-rmk-owner" <<'EOF'
#!/bin/sh
printf 'owner %s\n' "$*" >> "$AUTOSCAN_FIXTURE/argv.log"
if [ "$*" = 'inspect-serial-lease --device autoscan-sam --serial rynk:fixture-one' ]; then
  printf '%s\n' '{"product":"autoscan-sam","serial":"rynk:fixture-one","state":"absent","reason":"fixture","token":null,"archive":null}'
  exit 0
fi
[ "$*" = list ] || exit 12
printf '%s\n' '{"profiles":[{"configured":true,"profile_id":"board-aaaaaaaaaaaa","alias":"saved-shortblock","device":"shortblock","owner_identity":"rynk:saved","service_available":true,"active":true,"enabled":true,"socket":"/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock"}],"service_available":true}'
EOF
chmod 755 "$tmp/rmk-status" "$tmp/tmk-rmk-owner"
"$bin" --backend "$tmp/rmk-status" >"$out/native.log" 2>&1 &
pid=$!
snapshot(){ import -window root "$out/current.png"; convert "$out/current.png" -crop 204x430+0+45 +repage -resize 300% -colorspace Gray -negate -contrast-stretch 5%x5% "$out/sidebar-ocr.png"; tesseract "$out/sidebar-ocr.png" stdout --psm 6 2>/dev/null >"$out/current.txt"; }
for i in $(seq 1 20); do
  kill -0 "$pid"
  snapshot
  if grep -qi 'autoscan' "$out/current.txt" && grep -qi 'shortblock' "$out/current.txt" && grep -qi 'fixture.ble' "$out/current.txt"; then break; fi
  sleep .5
done
grep -qi 'autoscan' "$out/current.txt"
grep -qi 'shortblock' "$out/current.txt"
grep -qi 'fixture.ble' "$out/current.txt"
cp "$out/current.png" "$out/plugged.png"
cp "$out/current.txt" "$out/plugged.txt"
test ! -e "$XDG_CONFIG_HOME/ticklemykeys/rmk/remembered/boards-v1.json"
# No click, no scan button, no reconnect. Simulate removal at the backend.
printf off > "$tmp/present"
for i in $(seq 1 20); do
  kill -0 "$pid"
  snapshot
  if ! grep -qi 'autoscan' "$out/current.txt" && grep -qi 'shortblock' "$out/current.txt" && grep -qi 'fixture.ble' "$out/current.txt"; then break; fi
  sleep .5
done
! grep -qi 'autoscan' "$out/current.txt"
grep -qi 'shortblock' "$out/current.txt"
grep -qi 'fixture.ble' "$out/current.txt"
cp "$out/current.png" "$out/unplugged.png"
cp "$out/current.txt" "$out/unplugged.txt"
# Explicit open, then no clicks for unplug/replug.
printf on > "$tmp/present"
for i in $(seq 1 20); do snapshot; if grep -qi 'autoscan' "$out/current.txt"; then break; fi; sleep .5; done
grep -qi 'autoscan' "$out/current.txt"
stage=choose-board
window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)
xdotool windowfocus --sync "$window"
python3 "$(dirname "$0")/click_fixture_text.py" "$window" "$out/add-board.png" "Add another board" --left-rail
click_text(){
  local needle="$1"
  for i in $(seq 1 20); do
    import -window root "$out/current-full.png"
    convert "$out/current-full.png" -crop 610x750+210+60 +repage -resize 300% -colorspace Gray -negate -level 10%,90% -threshold 65% "$out/main-ocr.png"
    tesseract "$out/main-ocr.png" stdout --psm 6 tsv 2>/dev/null >"$out/main.tsv"
    coords=$(python3 - "$needle" "$out/main.tsv" <<'PY'
import csv,re,sys,collections
lines=collections.defaultdict(list)
for row in csv.DictReader(open(sys.argv[2]),delimiter='\t'):
 if row.get('text','').strip() and row.get('level')=='5':
  k=tuple(row[x] for x in ('block_num','par_num','line_num'))
  lines[k].append(row)
needle=sys.argv[1]
for group in lines.values():
 # A horizontal row may contain several adjacent buttons. An anchored
 # label must match consecutive words, and clicking only that bbox is
 # required (never click the midpoint of the entire row).
 candidates=(group[i:j] for i in range(len(group)) for j in range(i+1,len(group)+1)) if needle.startswith('^') and needle.endswith('$') else [group]
 for words in candidates:
  text=' '.join(r['text'] for r in words)
  if re.search(needle,text,re.I):
   l=min(int(r['left']) for r in words);r=max(int(x['left'])+int(x['width']) for x in words)
   top=min(int(x['top']) for x in words);bot=max(int(x['top'])+int(x['height']) for x in words)
   print(210+(l+r)//6,60+(top+bot)//6);sys.exit(0)
PY
)
    if [[ -n "$coords" ]]; then read -r x y <<< "$coords"; xdotool mousemove "$x" "$y" click 1; return 0; fi
    sleep .5
  done
  return 1
}
stage=select-usb
click_text 'autoscan.?sam'
stage=open-read-only
click_text '^Read.only$'
for i in $(seq 1 30); do
  if grep -q ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log"; then break; fi
  sleep .3
done
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 1
sleep 1
import -window root "$out/explicit-read-only.png"
memory="$XDG_CONFIG_HOME/ticklemykeys/rmk/remembered/boards-v1.json"
verify_memory(){
  python3 - "$memory" "${1:-}" <<'PY'
import json,sys
v=json.load(open(sys.argv[1]))
assert v['schema_version']==1 and len(v['boards'])==1
r=v['boards'][0];assert r['identity']['product']=='autoscan-sam' and r['identity']['link']=={'transport':'usb','serial':'rynk:fixture-one'}
assert r['label']==(sys.argv[2] or None)
PY
}
wait_memory(){
  for i in $(seq 1 20); do if verify_memory "${1:-}" 2>/dev/null; then return; fi; sleep .2; done
  verify_memory "${1:-}"
}
click_sidebar_word(){
  local word="$1"
  for i in $(seq 1 20); do
    import -window root "$out/sidebar-current.png"
    convert "$out/sidebar-current.png" -crop 204x850+0+45 +repage -resize 400% -colorspace Gray -negate -contrast-stretch 5%x5% "$out/sidebar-action-ocr.png"
    OMP_THREAD_LIMIT=1 tesseract "$out/sidebar-action-ocr.png" stdout --psm 11 tsv 2>/dev/null >"$out/sidebar-action.tsv"
    coords=$(python3 - "$word" "$out/sidebar-action.tsv" <<'PY'
import csv,sys
for r in csv.DictReader(open(sys.argv[2]),delimiter='\t'):
 if r.get('level')=='5' and r.get('text','').strip().casefold()==sys.argv[1].casefold():
  print((int(r['left'])+int(r['width'])//2)//4,45+(int(r['top'])+int(r['height'])//2)//4);break
PY
)
    if [[ -n "$coords" ]]; then read -r x y <<< "$coords"; last_sidebar_y="$y"; xdotool mousemove "$x" "$y" click 1; return; fi
    sleep .5
  done
  return 1
}
type_nickname(){
  sleep .4
  local window
  window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)
  xdotool windowfocus --sync "$window"
  # The real rename editor requests keyboard focus when opened.
  sleep .2
  xdotool getwindowfocus getwindowname > "$out/focus.txt"
  xdotool key --clearmodifiers ctrl+a
  xdotool type --clearmodifiers --delay 20 "$1"
  sleep .4
  import -window root "$out/typed-nickname.png"
}
for i in $(seq 1 20); do if [[ -f "$memory" ]]; then break; fi; sleep .2; done
verify_memory
# Live remembered row: explicit draft/cancel must not persist anything.
stage=open-device-rail
snapshot
if ! grep -qi '^BOARDS' "$out/current.txt"; then
  window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)
  xdotool windowfocus --sync "$window"
  python3 "$(dirname "$0")/click_fixture_text.py" "$window" "$out/device-rail.png" "Devices"
fi
sleep .4
stage=rename-cancel
click_sidebar_word Rename
type_nickname "Draft only"
verify_memory
click_sidebar_word Cancel
verify_memory
# Save the nickname through the actual UI, not by editing the file.
stage=rename-save-live
click_sidebar_word Rename
type_nickname "Workshop Sam"
verify_memory
click_sidebar_word Save
wait_memory "Workshop Sam" || { cp "$memory" "$out/memory-at-failure.json"; exit 1; }
import -window root "$out/renamed-online.png"
stage=disconnect-read-only
printf off > "$tmp/present"
sleep 3
import -window root "$out/waiting-replug.png"
# Offline record offers exactly the same explicit local editor.
stage=rename-offline
click_sidebar_word Rename
type_nickname "Workshop Sam Offline"
verify_memory "Workshop Sam"
click_sidebar_word Save
wait_memory "Workshop Sam Offline" || { cp "$memory" "$out/memory-at-failure.json"; exit 1; }
import -window root "$out/renamed-offline.png"
stage=wrong-serial
printf other > "$tmp/present"
sleep 3
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 1
! grep -q ' --selected-usb-serial rynk:fixture-other ' "$tmp/argv.log"
stage=replug-exact
printf on > "$tmp/present"
for i in $(seq 1 30); do
  if [[ "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 2 ]]; then break; fi
  sleep .3
done
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 2
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --layout$' "$tmp/argv.log")" = 2
sleep 1
import -window root "$out/reconnected-read-only.png"
verify_memory "Workshop Sam Offline"
cp "$memory" "$out/synthetic-remembered.json"
# Reopen the real GUI while disconnected: local nickname must persist
stage=reopen-memory
# without a fresh read or any selection/claim.
printf off > "$tmp/present"
sleep 2
kill "$pid"; wait "$pid" 2>/dev/null || true; pid=
"$bin" --backend "$tmp/rmk-status" >>"$out/native.log" 2>&1 & pid=$!
for i in $(seq 1 20); do snapshot; if grep -qi 'Workshop Sam' "$out/current.txt"; then break; fi; sleep .5; done
grep -qi 'Workshop Sam' "$out/current.txt"
verify_memory "Workshop Sam Offline"
import -window root "$out/renamed-after-reopen.png"
click_sidebar_word Forget
verify_memory "Workshop Sam Offline"
click_sidebar_word locally
for i in $(seq 1 20); do
  if python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory" 2>/dev/null; then break; fi
  sleep .2
done
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory"
cp "$memory" "$out/synthetic-forgotten.json"
kill "$pid"; wait "$pid" 2>/dev/null || true; pid=
"$bin" --backend "$tmp/rmk-status" >>"$out/native.log" 2>&1 & pid=$!
sleep 2
snapshot
! grep -qi 'Workshop Sam' "$out/current.txt"
printf on > "$tmp/present"
for i in $(seq 1 20); do snapshot; if grep -qi 'autoscan' "$out/current.txt"; then break; fi; sleep .5; done
grep -qi 'autoscan' "$out/current.txt"
! grep -qi 'Workshop Sam' "$out/current.txt"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["boards"]==[]' "$memory"
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 2
import -window root "$out/forgotten-after-reopen.png"
cp "$tmp/argv.log" "$out/argv.log"
grep -q '^status --list --transport usb$' "$out/argv.log"
grep -q '^status --list --transport ble$' "$out/argv.log"
! grep -Ev '^(owner list|owner inspect-serial-lease --device autoscan-sam --serial rynk:fixture-one|status --list( --transport (usb|ble))?|status --transport usb --device autoscan-sam --exact-device --selected-usb-serial rynk:fixture-one --(layout|watch))$' "$out/argv.log"
! grep -Ei 'panicked|Application Not Responding' "$out/native.log"
printf '%s\n' 'Actual native passive rows + exact read-only replug, explicit local nickname save/cancel online and offline, persisted after process reopen, forget persists and passive discovery does not recreate; no non-read-only device action.' > "$out/result.txt"
