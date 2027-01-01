#!/usr/bin/env bash
# Actual native Workbench with only synthetic descriptors. Run inside Xvfb.
set -euo pipefail
bin=$(realpath "$1")
out=$(realpath -m "$2")
mkdir -p "$out"
tmp=$(mktemp -d)
pid=
cleanup(){ if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$tmp"; }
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
xdotool mousemove 80 160 click 1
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
for group in lines.values():
 text=' '.join(r['text'] for r in group)
 if re.search(sys.argv[1], text,re.I):
  l=min(int(r['left']) for r in group);r=max(int(x['left'])+int(x['width']) for x in group)
  top=min(int(x['top']) for x in group);bot=max(int(x['top'])+int(x['height']) for x in group)
  print(210+(l+r)//6,60+(top+bot)//6);break
PY
)
    if [[ -n "$coords" ]]; then read -r x y <<< "$coords"; xdotool mousemove "$x" "$y" click 1; return 0; fi
    sleep .5
  done
  return 1
}
click_text 'autoscan.?sam.*fixture.one'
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
  python3 - "$memory" <<'PY'
import json,sys
v=json.load(open(sys.argv[1]))
assert v['schema_version']==1 and len(v['boards'])==1
r=v['boards'][0];assert r['identity']['product']=='autoscan-sam' and r['identity']['link']=={'transport':'usb','serial':'rynk:fixture-one'}
PY
}
for i in $(seq 1 20); do if [[ -f "$memory" ]]; then break; fi; sleep .2; done
verify_memory
printf off > "$tmp/present"
sleep 3
import -window root "$out/waiting-replug.png"
printf other > "$tmp/present"
sleep 3
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 1
! grep -q ' --selected-usb-serial rynk:fixture-other ' "$tmp/argv.log"
printf on > "$tmp/present"
for i in $(seq 1 30); do
  if [[ "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 2 ]]; then break; fi
  sleep .3
done
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --watch$' "$tmp/argv.log")" = 2
test "$(grep -c ' --selected-usb-serial rynk:fixture-one --layout$' "$tmp/argv.log")" = 2
sleep 1
import -window root "$out/reconnected-read-only.png"
verify_memory
cp "$memory" "$out/synthetic-remembered.json"
cp "$tmp/argv.log" "$out/argv.log"
grep -q '^status --list --transport usb$' "$out/argv.log"
grep -q '^status --list --transport ble$' "$out/argv.log"
! grep -Ev '^(owner list|owner inspect-serial-lease --device autoscan-sam --serial rynk:fixture-one|status --list( --transport (usb|ble))?|status --transport usb --device autoscan-sam --exact-device --selected-usb-serial rynk:fixture-one --(layout|watch))$' "$out/argv.log"
! grep -Ei 'panicked|Application Not Responding' "$out/native.log"
printf '%s\n' 'Actual native passive rows + explicit read-only open, unplug, wrong same-name serial refused, exact serial replug reopened read-only; no non-read-only action.' > "$out/result.txt"
