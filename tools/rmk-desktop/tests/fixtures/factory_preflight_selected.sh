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
mkdir -m700 "$tmp/home" "$tmp/data" "$tmp/cache"
# Missing tools are deliberate. No rustup, network, compiler or hardware command.
! env PATH=/usr/bin:/bin sh -c 'command -v rustup'
env HOME="$tmp/home" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" PATH=/usr/bin:/bin TMK_REDUCE_MOTION=1 "$bin" --backend "$tmp/rmk-status" >"$out/native.log" 2>&1 &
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
stage=open-factory-source
# The selected synthetic board is already open read-only. A source project
# must show the captured model context only and never open another board.
before=$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")
python3 "$(dirname "$0")/click_fixture_text.py" "$window" "$out/factory-entry.png" "Build firmware source"
for i in $(seq 1 30); do
  import -window root "$out/factory-source.png"
  tesseract "$out/factory-source.png" stdout --psm 11 2>/dev/null > "$out/factory-source.txt"
  if grep -qi 'Build firmware source' "$out/factory-source.txt" && grep -qi 'autoscan.sam' "$out/factory-source.txt"; then break; fi
  sleep .5
done
grep -qi 'Build firmware source' "$out/factory-source.txt"
grep -qi 'autoscan.sam' "$out/factory-source.txt"
grep -qi 'local context only' "$out/factory-source.txt"
grep -qi 'No keyboard connection or flashing' "$out/factory-source.txt"
stage=check-build-tools
python3 "$(dirname "$0")/click_fixture_text.py" "$window" "$out/check-tools-entry.png" "Check build tools"
for i in $(seq 1 30); do
  xdotool mousemove 100 100
  import -window root "$out/check-tools-result.png"
  tesseract "$out/check-tools-result.png" stdout --psm 11 2>/dev/null > "$out/check-tools-result.txt"
  if grep -qi 'Build tools:' "$out/check-tools-result.txt" && grep -qi 'rustup' "$out/check-tools-result.txt"; then break; fi
  sleep .5
done
grep -qi 'Build tools:' "$out/check-tools-result.txt"
grep -qi 'rustup' "$out/check-tools-result.txt"
stage=narrow-preflight
xdotool windowsize --sync "$window" 800 650
for i in $(seq 1 20); do
  xdotool mousemove 100 80
  import -window "$window" "$out/narrow-preflight.png"
  read -r width height <<< "$(identify -format '%w %h' "$out/narrow-preflight.png")"
  convert "$out/narrow-preflight.png" -crop "${width}x210+0+0" +repage -resize 160% "$out/narrow-header.png"
  tesseract "$out/narrow-header.png" stdout --psm 11 2>/dev/null > "$out/narrow-header.txt"
  if [[ "$width" -le 880 && "$height" -le 700 ]] && grep -qi 'rustup' "$out/narrow-header.txt"; then break; fi
  sleep .5
done
test "$width" -le 880
test "$height" -le 700
grep -qi 'rustup' "$out/narrow-header.txt"
grep -qi 'Build tools:' "$out/narrow-header.txt"
printf '%sx%s\n' "$width" "$height" > "$out/narrow-size.txt"
! find "$tmp/cache" "$tmp/data" -iname '*recipe*' -o -iname '*.elf' -o -iname '*.uf2' | grep .
test "$before" = "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")"
! grep -E -- '(^owner (enroll|edit|claim|write|forget)| --(flash|unlock|apply|write))' "$tmp/argv.log"
! find "$tmp" -name '*.uf2' -print -quit | grep .
echo '{"actual_native_host":true,"selected_context_only":true,"hardware_writes":false,"second_watch":false,"source_route":true,"actual_missing_tools_guidance":true,"reduced_motion":true,"no_build_or_install":true,"visible_narrow_header":true}'
