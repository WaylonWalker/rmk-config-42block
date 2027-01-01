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
mkdir -p "$XDG_CONFIG_HOME/ticklemykeys"; printf 'graphite\n' > "$XDG_CONFIG_HOME/ticklemykeys/workbench-theme"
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
snapshot(){ import -window root "$out/current.png"; convert "$out/current.png" -crop 204x500+0+110 +repage -resize 300% -colorspace Gray -negate "$out/sidebar-ocr.png"; tesseract "$out/sidebar-ocr.png" stdout --psm 6 2>/dev/null >"$out/current.txt"; }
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
python3 "$(dirname "$0")/click_legacy_fixture_text.py" "$window" "$out/add-board.png" "Add another board" --left-rail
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
# Sidebar action locator; require an actual rendered unique word. Alternate
# OCR pass handles normal/dark text on controls without guessing coordinates.
sidebar_ocr(){
  local evidence="$1" mode="${2:-6}" invert="${3:-yes}" crop="204x850+0+45" scale=300 origin=45 contrast=5
  import -window root "$out/$evidence.png"
  local -a adjustment=()
  case "$invert" in
    yes) adjustment=(-negate) ;;
    short) adjustment=(-negate); crop="204x430+0+45" ;;
    tileplain*) origin=${invert#tileplain}; crop="204x240+0+$origin"; scale=500; contrast=3 ;;
    tile*) adjustment=(-negate); origin=${invert#tile}; crop="204x240+0+$origin"; scale=500 ;;
  esac
  convert "$out/$evidence.png" -crop "$crop" +repage -resize "${scale}%" -colorspace Gray "${adjustment[@]}" -contrast-stretch "${contrast}%x${contrast}%" "$out/sidebar-action-ocr.png"
  OMP_THREAD_LIMIT=1 tesseract "$out/sidebar-action-ocr.png" stdout --psm "$mode" tsv 2>/dev/null > "$out/sidebar-action-raw.tsv"
  # Normalize every cropped OCR bbox to the existing 3x/45px origin
  # convention. Click/field geometry continues to use the actual full PNG.
  python3 - "$out/sidebar-action-raw.tsv" "$out/sidebar-action.tsv" "$scale" "$origin" <<'PY'
import csv,sys
source,dest,scale,origin=sys.argv[1:]; factor=300/int(scale); dy=3*(int(origin)-45)
with open(source) as s,open(dest,'w') as d:
    r=csv.DictReader(s,delimiter='\t');w=csv.DictWriter(d,fieldnames=r.fieldnames,delimiter='\t');w.writeheader()
    for row in r:
        for name in ('left','top','width','height'):
            row[name]=round(int(row[name])*factor+(dy if name=='top' else 0))
        w.writerow(row)
PY
}
sidebar_check(){
  python3 - "$out/sidebar-action.tsv" "$@" <<'PY'
import csv,sys
rows=[r for r in csv.DictReader(open(sys.argv[1]),delimiter='\t') if r.get('level')=='5' and r.get('text','').strip()]
words=[r['text'].strip().casefold() for r in rows]
for required in sys.argv[2:]:
    wanted=required.casefold().split()
    if not any(words[i:i+len(wanted)]==wanted for i in range(len(words)-len(wanted)+1)):sys.exit(1)
PY
}
wait_sidebar(){
  local evidence="$1" mode invert; shift
  for i in $(seq 1 "${SIDEBAR_WAIT_TRIES:-12}"); do
    for variant in '11 tileplain370' '11 tileplain350' '11 tile370' '6 yes' '6 short' '6 tile185' '6 tile245' '11 no' '11 yes' '6 tile345' '6 tile385' '11 tile385' '11 tileplain385' '11 tileplain245' '11 tileplain185' '11 tileplain125' '6 tile445' '6 tile545' '6 tile645'; do
      read -r mode invert <<< "$variant"
      sidebar_ocr "$evidence" "$mode" "$invert"
      if sidebar_check "$@"; then cp "$out/sidebar-action.tsv" "$out/$evidence.tsv"; return 0; fi
    done
    sleep .2
  done
  echo "Required rendered sidebar controls/text missing: $*" >&2
  return 1
}
# Exact one rendered control; never choose among multiple candidates.
sidebar_coords(){
  python3 - "$1" "$out/sidebar-action.tsv" <<'PY'
import csv,sys
rows=[r for r in csv.DictReader(open(sys.argv[2]),delimiter='\t') if r.get('level')=='5' and r.get('text','').strip().casefold()==sys.argv[1].casefold()]
if len(rows)==1:
    r=rows[0]; print((int(r['left'])+int(r['width'])//2)//3,45+(int(r['top'])+int(r['height'])//2)//3)
PY
}
click_sidebar_word(){
  local word="$1" mode invert coords x y hover_coords
  for i in $(seq 1 12); do
    for variant in '11 tileplain370' '11 tileplain350' '11 tile370' '6 yes' '6 short' '6 tile185' '6 tile245' '11 no' '11 yes' '6 tile345' '6 tile385' '11 tile385' '11 tileplain385' '11 tileplain245' '11 tileplain185' '11 tileplain125' '6 tile445' '6 tile545' '6 tile645'; do
      read -r mode invert <<< "$variant"
      sidebar_ocr "$stage-click-$word" "$mode" "$invert"
      coords=$(sidebar_coords "$word")
      if [[ -n "$coords" ]]; then
        read -r x y <<< "$coords"
        printf '%s: click rendered %s at %s,%s\n' "$stage" "$word" "$x" "$y"
        xdotool windowfocus --sync "$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)"
        xdotool mousemove "$x" "$y"; sleep .18
        if [[ "$word" == Save ]]; then
          # The old failure had a screenshot before pointer move but no
          # actual post-click evidence. Confirm the same unique Save in a
          # new hovered frame; if discovery moved the row, re-observe before
          # any press. Once an actual Save click happens it is never retried.
          sidebar_ocr "$stage-save-hover" "$mode" "$invert"
          # Hover changes the fill/contrast, which defeats broad sidebar OCR.
          # The exact source screenshot proves both controls at the same row.
          # Independently re-read tight label crops relative to the current
          # observed anchor; never use coordinates from a historical image.
          local save_label cancel_label
          save_label=$(convert "$out/$stage-save-hover.png" -crop "46x22+$((x-23))+$((y-11))" +repage -resize 600% -colorspace gray -negate png:- | tesseract stdin stdout --psm 7 2>/dev/null | xargs)
          cancel_label=$(convert "$out/$stage-save-hover.png" -crop "68x22+$((x+33))+$((y-11))" +repage -resize 600% -colorspace gray -negate png:- | tesseract stdin stdout --psm 7 2>/dev/null | xargs)
          if [[ "$save_label" != Save || "$cancel_label" != Cancel ]]; then
            echo "$stage: rendered Save changed before press; re-observe without clicking" >&2
            continue
          fi
          printf '%s: revalidated hovered Save at %s,%s\n' "$stage" "$x" "$y"
          xdotool mousedown 1; sleep .16; xdotool mouseup 1; sleep .25
          import -window root "$out/$stage-save-after-click.png"
        else
          xdotool mousedown 1; sleep .08; xdotool mouseup 1; sleep .25
        fi
        return 0
      fi
    done
    sleep .2
  done
  echo "Could not locate unique rendered sidebar control $word" >&2
  return 1
}
begin_rename(){
  local old="$1"
  # Auto-discovery can reorder the sidebar between OCR and click. Retry only
  # if a fresh screenshot still proves the inactive Rename/Forget state.
  for attempt in 1 2 3; do
    click_sidebar_word Rename
    if SIDEBAR_WAIT_TRIES=3 wait_sidebar "$stage-draft-open" Save Cancel; then return 0; fi
    SIDEBAR_WAIT_TRIES=3 wait_sidebar "$stage-still-inactive" Rename Forget || return 1
    if [[ "$old" == autoscan-sam ]]; then verify_memory; else verify_memory "$old"; fi
    echo "$stage: visible inactive controls and exact unchanged memory verified; retry opening draft only"
  done
  return 1
}
# Locate the current text field from the *rendered* rectangle immediately
# above the unique Save/Cancel row. Screenshots show the text field does not
# reliably receive injected key events merely from egui's request_focus().
# Do not use the stale prior Rename coordinate. Crop OCR checks actual field
# content independently rather than trusting the old label elsewhere.
locate_draft(){
  python3 - "$out/$1.png" "$out/sidebar-action.tsv" <<'PY'
import csv,subprocess,sys
image,tsv=sys.argv[1:]
rows=[r for r in csv.DictReader(open(tsv),delimiter='\t') if r.get('level')=='5']
save=[r for r in rows if r.get('text','').strip().casefold()=='save']
cancel=[r for r in rows if r.get('text','').strip().casefold()=='cancel']
if len(save)!=1 or len(cancel)!=1:sys.exit(1)
def cy(r):return 45+(int(r['top'])+int(r['height'])//2)//3
sy=cy(save[0])
if abs(sy-cy(cancel[0]))>8:sys.exit(1)
raw=subprocess.check_output(['convert',image,'-crop','204x850+0+45','+repage','-depth','8','rgb:-'])
assert len(raw)==204*850*3
edges=[]
for y in range(max(46,sy-55),min(895,sy-9)):
    row=raw[(y-45)*204*3:(y-44)*204*3]; start=None
    for x in range(7,198):
        p=tuple(row[3*x:3*x+3]); bright=min(p)>=80 and max(p)>=120
        if bright and start is None:start=x
        if ((not bright) or x==197) and start is not None:
            end=x-1 if not bright else x
            if end-start+1>=110:
                m=(start+end)//2; edges.append((y,start,end,tuple(row[3*m:3*m+3])))
            start=None
pairs=[]
for a in edges:
    for b in edges:
        if 15<=b[0]-a[0]<=30 and abs(a[1]-b[1])<=4 and abs(a[2]-b[2])<=4 and max(abs(i-j) for i,j in zip(a[3],b[3]))<=20:
            pairs.append((a[1]+2,a[0]+1,a[2]-a[1]-3,b[0]-a[0]-2))
# Adjacent antialias rows may produce duplicate nearby candidates.
if not pairs:sys.exit(1)
if max(p[1] for p in pairs)-min(p[1] for p in pairs)>3:sys.exit(1)
x,y,w,h=min(pairs,key=lambda p:-p[2]*p[3])
print(x,y,w,h)
PY
}
field_matches_once(){
  local evidence="$1" expected="$2" coords x y w h seen
  wait_sidebar "$evidence" Save Cancel || return 1
  coords=$(locate_draft "$evidence") || { echo "Rendered active draft rectangle not found" >&2; return 1; }
  read -r x y w h <<< "$coords"
  convert "$out/$evidence.png" -crop "${w}x${h}+${x}+${y}" +repage -resize 500% -colorspace Gray -negate -contrast-stretch 5%x5% "$out/$evidence-field.png" || return 1
  seen=$(OMP_THREAD_LIMIT=1 tesseract "$out/$evidence-field.png" stdout --psm 7 2>/dev/null | tr -d '\r' | xargs) || return 1
  printf '%s: rendered draft (%s,%s %sx%s): %s\n' "$stage" "$x" "$y" "$w" "$h" "$seen"
  [[ "$seen" == "$expected" ]] || return 1
  draft_left=$x; draft_top=$y; draft_width=$w; draft_height=$h
  draft_x=$((x+w/2)); draft_y=$((y+h/2))
}
# Capture through the blinking insertion caret. Its visible vertical line
# can attach to the last glyph (e.g. OCR "San]" for actual "Sam"). Do not
# accept approximate text: wait for an exact crop OCR with no typing/retry.
field_matches(){
  local evidence="$1" expected="$2" delay
  for delay in 0 .17 .43 .29 .67 .11; do
    sleep "$delay"
    if field_matches_once "$evidence" "$expected"; then return 0; fi
  done
  echo "Exact text field OCR never matched after caret blink: $expected" >&2
  return 1
}
# Recheck a new frame's same rectangle border immediately before the click.
# A changed row position invalidates the prior OCR coordinates.
current_draft_rect(){
  import -window root "$out/$stage-field-current.png"
  python3 - "$out/$stage-field-current.png" "$draft_left" "$draft_top" "$draft_width" "$draft_height" <<'PY'
import subprocess,sys
p,x,y,w,h=sys.argv[1:];x,y,w,h=map(int,(x,y,w,h))
raw=subprocess.check_output(['convert',p,'-crop',f'{w}x{h+3}+{x}+{y-1}','+repage','-depth','8','rgb:-'])
assert len(raw)==w*(h+3)*3
def rowgood(j):
    row=raw[j*w*3:(j+1)*w*3]
    return sum(min(row[i:i+3])>=80 and max(row[i:i+3])>=120 for i in range(0,len(row),3)) >= w*.8
assert rowgood(0) and rowgood(h+2)
PY
}
type_nickname(){
  local replacement="$1" old="$2" window attempt
  window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)
  xdotool windowfocus --sync "$window"
  test "$(xdotool getwindowfocus)" = "$window"
  xdotool getwindowfocus getwindowname > "$out/focus.txt"
  for attempt in 1 2 3; do
    field_matches "$stage-field-before" "$old" || return 1
    # If auto-discovery moved the field, recapture without injecting keys.
    if ! current_draft_rect; then
      echo "$stage: draft moved before click; re-observe" >&2
      continue
    fi
    xdotool mousemove "$draft_x" "$draft_y" click 1
    sleep .15
    xdotool key --clearmodifiers ctrl+a
    xdotool type --clearmodifiers --delay 20 "$replacement"
    sleep .2
    if field_matches "$stage-field-after" "$replacement"; then return 0; fi
    # A second observation of the intended replacement is not another edit.
    # The previous exact offline screenshot showed the target with the caret
    # touching its last glyph; the following fresh OCR read the full target.
    if field_matches "$stage-field-after-recheck" "$replacement"; then return 0; fi
    # Never repeat a partially applied draft or any Save/device action.
    # Only retry focus/text when an exact fresh crop proves the draft
    # stayed entirely unchanged.
    field_matches "$stage-no-input" "$old" || return 1
    echo "$stage: local draft unchanged after input; retry focus only" >&2
  done
  return 1
}
for i in $(seq 1 20); do if [[ -f "$memory" ]]; then break; fi; sleep .2; done
verify_memory
# Live remembered row: explicit draft/cancel must not persist anything.
stage=open-device-rail
snapshot
# Wide rail is persistent by default. Verify an actual visible rail label
# (or the row's Rename action) rather than searching for a removed toggle.
grep -Eqi '^BOARDS|Rename' "$out/current.txt"
sleep .4
stage=rename-cancel
begin_rename "autoscan-sam"
type_nickname "Draft only" "autoscan-sam"
verify_memory
click_sidebar_word Cancel
wait_sidebar "$stage-cancelled" Rename Forget
verify_memory
# Save the nickname through the actual UI, not by editing the file.
stage=rename-save-live
begin_rename "autoscan-sam"
type_nickname "Workshop Sam" "autoscan-sam"
verify_memory
click_sidebar_word Save
wait_memory "Workshop Sam" || { cp "$memory" "$out/memory-at-failure.json"; import -window root "$out/$stage-save-failed.png"; exit 1; }
import -window root "$out/renamed-online.png"
stage=disconnect-read-only
printf off > "$tmp/present"
sleep 3
import -window root "$out/waiting-replug.png"
# Offline record offers exactly the same explicit local editor.
stage=rename-offline
begin_rename "Workshop Sam"
type_nickname "Workshop Sam Offline" "Workshop Sam"
verify_memory "Workshop Sam"
click_sidebar_word Save
wait_memory "Workshop Sam Offline" || { cp "$memory" "$out/memory-at-failure.json"; import -window root "$out/$stage-save-failed.png"; exit 1; }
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
wait_sidebar "$stage-visible" 'Workshop Sam Offline'
verify_memory "Workshop Sam Offline"
import -window root "$out/renamed-after-reopen.png"
click_sidebar_word Forget
verify_memory "Workshop Sam Offline"
window=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' | head -1)
python3 "$(dirname "$0")/rail_exact_click.py" "$window" "$out/forget-confirm.png" 'Forget locally'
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
