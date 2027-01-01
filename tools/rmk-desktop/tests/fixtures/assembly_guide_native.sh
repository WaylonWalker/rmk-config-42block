#!/usr/bin/env bash
# Manual/CI native fixture. No devices, owner sockets, flash or writes.
set -euo pipefail
bin=$(realpath "$1")
out=$(mkdir -p "$2"; realpath "$2")
locator=$(realpath "$(dirname "$0")/click_fixture_text.py")
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
mkdir -p "$temp/bin" "$temp/home" "$temp/runtime"
chmod 700 "$temp/runtime"
cat > "$temp/bin/rmk-status" <<'SH'
#!/bin/sh
if [ "$*" = "--list" ]; then printf '%s\n' '{"devices":[],"errors":[]}'; exit 0; fi
exit 2
SH
chmod 755 "$temp/bin/rmk-status"
env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 HOME="$temp/home" XDG_RUNTIME_DIR="$temp/runtime" \
  xvfb-run -a -s "-screen 0 1280x900x24" bash -ec '
    "$1" --backend "$2/bin/rmk-status" >"$3/assembly-guide-native.log" 2>&1 &
    app=$!
    trap "kill $app 2>/dev/null || true; wait $app 2>/dev/null || true" EXIT
    sleep 5; kill -0 "$app"
    win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk "{print \$1; exit}")
    test -n "$win"
    click(){ python3 "$4" "$win" "$3/assembly-guide-locator.png" "$1"; sleep .7; }
    click "wiring guide"
    click "Choose the physical model"
    click "PortaJohn"
    xdotool windowfocus --sync "$win"
    xdotool key Right Right; sleep 1
    import -window "$win" "$3/assembly-guide-mechanical-native.png"
    tesseract "$3/assembly-guide-mechanical-native.png" stdout --psm 11 2>/dev/null >"$3/assembly-guide-mechanical-ocr.txt"
    grep -qi "CAD assembly sequence not yet approved" "$3/assembly-guide-mechanical-ocr.txt"
    xdotool key Right; sleep 1
    import -window "$win" "$3/assembly-guide-wire-native.png"
    tesseract "$3/assembly-guide-wire-native.png" stdout --psm 11 2>/dev/null >"$3/assembly-guide-wire-ocr.txt"
    grep -qi "Electrical matrix" "$3/assembly-guide-wire-ocr.txt"
    click "Full electrical schematic"
    import -window "$win" "$3/assembly-guide-schematic-native.png"
    test "$(identify -format "%k" "$3/assembly-guide-schematic-native.png")" -gt 100
    xdotool key Escape; sleep .5; kill -0 "$app"
  ' _ "$bin" "$temp" "$out" "$locator"
