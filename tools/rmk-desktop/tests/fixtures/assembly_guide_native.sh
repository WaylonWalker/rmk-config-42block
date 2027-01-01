#!/usr/bin/env bash
# Native review only: Xvfb, sealed no-device backend; no owner, device, flash.
set -euo pipefail
if [[ "${1-}" == "--inside" ]]; then
    shift
    bin=$1; temp=$2; out=$3; locator=$4
    "$bin" --backend "$temp/bin/rmk-status" >"$out/assembly-guide-native.log" 2>&1 &
    app=$!
    trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
    win=""
    for _ in $(seq 1 80); do
        kill -0 "$app"
        xwininfo -root -tree >"$out/assembly-guide-window-tree.txt"
        win=$(awk '/TMK.*Device Workbench/{print $1; exit}' "$out/assembly-guide-window-tree.txt")
        if [[ -z "$win" ]]; then
            win=$(xdotool search --onlyvisible --name 'TMK.*Device Workbench' 2>/dev/null | head -n1 || true)
        fi
        if [[ -n "$win" ]]; then break; fi
        sleep .25
    done
    if [[ -z "$win" ]]; then
        import -window root "$out/assembly-guide-unlocated-native.png" || true
        cat "$out/assembly-guide-window-tree.txt"
        echo "Native app window never became visible" >&2; exit 1
    fi
    echo "Native review window: $win"
    import -window "$win" "$out/assembly-guide-initial-native.png"
    click(){ python3 "$locator" "$win" "$out/assembly-guide-locator.png" "$1"; sleep .7; }
    click "wiring guide"
    click "Choose the physical model"
    click "PortaJohn"
    click "Next"
    click "Next"
    import -window "$win" "$out/assembly-guide-mechanical-native.png"
    tesseract "$out/assembly-guide-mechanical-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-mechanical-ocr.txt"
    grep -qi "CAD assembly sequence" "$out/assembly-guide-mechanical-ocr.txt"
    click "Next"
    import -window "$win" "$out/assembly-guide-wire-native.png"
    tesseract "$out/assembly-guide-wire-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-wire-ocr.txt"
    grep -qi "Electrical matrix" "$out/assembly-guide-wire-ocr.txt"
    click "Full electrical schematic"
    import -window "$win" "$out/assembly-guide-schematic-native.png"
    test "$(identify -format "%k" "$out/assembly-guide-schematic-native.png")" -gt 100
    xdotool key Escape
    sleep .5; kill -0 "$app"
    exit 0
fi
bin=$(realpath "$1")
out=$(mkdir -p "$2"; realpath "$2")
self=$(realpath "$0")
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
    CARGO_TERM_COLOR=never xvfb-run -a -s "-screen 0 1280x900x24" bash "$self" --inside "$bin" "$temp" "$out" "$locator"
