#!/usr/bin/env bash
# Actual app, synthetic exact managed read-only owner only.
set -euo pipefail
bin=$(realpath "$1");out=$(realpath -m "$2")
mkdir -p "$out";tmp=$(mktemp -d);pid=
cleanup(){ if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$tmp"; }
trap cleanup EXIT
export RECOVERY_FIXTURE="$tmp" XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config"
mkdir -m700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"
cat > "$tmp/tmk-rmk-owner" <<'EOF'
#!/bin/sh
printf 'owner %s\n' "$*" >> "$RECOVERY_FIXTURE/argv"
profile='{"configured":true,"profile_id":"default","alias":"Fixture keyboard","device":"shortblock","owner_identity":"rynk:fixture","service_available":true,"active":true,"enabled":true,"socket":"/tmp/tmk-rmk/status.sock"}'
case "$*" in
  list) if [ ! -f "$RECOVERY_FIXTURE/list-first" ]; then touch "$RECOVERY_FIXTURE/list-first"; printf 'SYNTHETIC_LIST_TRANSIENT\n' >&2; exit 16; fi
    printf '%s\n' '{"profiles":['"$profile"'],"service_available":true,"default_profile":"default","pinned_profile":"default"}';;
  'status --profile default') if [ ! -f "$RECOVERY_FIXTURE/profile-first" ]; then touch "$RECOVERY_FIXTURE/profile-first"; printf 'SYNTHETIC_PROFILE_TRANSIENT\n' >&2; exit 16; fi
    printf '%s\n' "$profile";;
  *) exit 12;;
esac
EOF
cat > "$tmp/rmk-status" <<'EOF'
#!/bin/sh
printf 'status %s\n' "$*" >> "$RECOVERY_FIXTURE/argv"
case "$*" in
  '--list --transport usb'|'--list --transport ble'|'--list') printf '%s\n' '{"devices":[],"errors":[]}';;
  '--socket /tmp/tmk-rmk/status.sock --watch')
    for i in $(seq 1 70); do printf 'SYNTHETIC_DIAGNOSTIC_%s\n' "$i" >&2; done
    printf '%s\n' '{"connected":true,"device":"shortblock","transport":"usb","owner_identity":"rynk:fixture","session_generation":1,"guarded_single_hid_enabled":false,"layer":0}'
    exec sleep 60;;
  '--socket /tmp/tmk-rmk/status.sock --layout')
    n=$(cat "$RECOVERY_FIXTURE/layout-count" 2>/dev/null || printf 0)
    n=$((n+1));printf '%s' "$n" > "$RECOVERY_FIXTURE/layout-count"
    if [ "$n" -lt 3 ]; then printf 'SYNTHETIC_LAYOUT_TRANSIENT_%s\n' "$n" >&2; exit 16; fi
    printf '%s\n' '{"connected":true,"device":"shortblock","transport":"usb","owner_identity":"rynk:fixture","session_generation":1,"guarded_single_hid_enabled":false,"layout":{"default_variant":0,"variants":[{"name":"Fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},"keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}],"layer_names":["Base"]}}';;
  *) exit 13;;
esac
EOF
chmod 755 "$tmp/rmk-status" "$tmp/tmk-rmk-owner"
"$bin" --backend "$tmp/rmk-status" >"$out/native.log" 2>&1 & pid=$!
for i in $(seq 1 60); do
  kill -0 "$pid"
  n=$(cat "$tmp/layout-count" 2>/dev/null || printf 0)
  if [ "$n" = 3 ]; then break; fi
  sleep .25
done
test "$(cat "$tmp/layout-count")" = 3
sleep 1
import -window root "$out/recovered.png"
convert "$out/recovered.png" -crop 1120x520+0+0 +repage -resize 200% -colorspace Gray -negate -level 10%,90% -threshold 65% "$out/recovered-ocr.png"
tesseract "$out/recovered-ocr.png" stdout --psm 6 2>/dev/null >"$out/recovered.txt"
grep -qi 'Find a key' "$out/recovered.txt"
! grep -qi 'No live layout' "$out/recovered.txt"
! grep -qi 'synthetic.diagnostic\|synthetic.layout.transient\|synthetic.list.transient\|synthetic.profile.transient' "$out/recovered.txt"
sleep 2
test "$(cat "$tmp/layout-count")" = 3
cp "$tmp/argv" "$out/argv.log"
test "$(grep -c '^status --socket /tmp/tmk-rmk/status.sock --layout$' "$out/argv.log")" = 3
test "$(grep -c '^status --socket /tmp/tmk-rmk/status.sock --watch
! grep -Ev '^(owner list|owner status --profile default|status --list( --transport (usb|ble))?|status --socket /tmp/tmk-rmk/status.sock --(layout|watch))$' "$out/argv.log"
! grep -qi panicked "$out/native.log"
printf '%s\n' 'Native read-only helper: List and exact ProfileStatus each fail once and recover once; layout GET fails twice then succeeds, no raw error on normal surface, no owner mutation or additional transport open.' > "$out/result.txt"
 "$out/argv.log")" = 1
test "$(grep -c '^owner list
! grep -Ev '^(owner list|owner status --profile default|status --list( --transport (usb|ble))?|status --socket /tmp/tmk-rmk/status.sock --(layout|watch))$' "$out/argv.log"
! grep -qi panicked "$out/native.log"
printf '%s\n' 'Native read-only owner: two failed GETs, one successful automatic retry, no raw error on normal surface, no owner mutation or additional transport open.' > "$out/result.txt"
 "$out/argv.log")" = 2
test "$(grep -c '^owner status --profile default
! grep -Ev '^(owner list|owner status --profile default|status --list( --transport (usb|ble))?|status --socket /tmp/tmk-rmk/status.sock --(layout|watch))$' "$out/argv.log"
! grep -qi panicked "$out/native.log"
printf '%s\n' 'Native read-only owner: two failed GETs, one successful automatic retry, no raw error on normal surface, no owner mutation or additional transport open.' > "$out/result.txt"
 "$out/argv.log")" = 2
! grep -Ev '^(owner list|owner status --profile default|status --list( --transport (usb|ble))?|status --socket /tmp/tmk-rmk/status.sock --(layout|watch))$' "$out/argv.log"
! grep -qi panicked "$out/native.log"
printf '%s\n' 'Native read-only owner: two failed GETs, one successful automatic retry, no raw error on normal surface, no owner mutation or additional transport open.' > "$out/result.txt"
