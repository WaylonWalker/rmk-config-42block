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
        win=""
        while read -r candidate; do
            if xwininfo -id "$candidate" | grep -q 'Map State: IsViewable'; then
                win=$candidate
                break
            fi
        done < <(xdotool search --onlyvisible --name 'TMK.*Device Workbench' 2>/dev/null || true)
        if [[ -n "$win" ]]; then break; fi
        sleep .25
    done
    if [[ -z "$win" ]]; then
        import -window root "$out/assembly-guide-unlocated-native.png" || true
        cat "$out/assembly-guide-window-tree.txt"
        echo "Native app window never became visible" >&2; exit 1
    fi
    echo "Native review window: $win"
    xwininfo -id "$win" >"$out/assembly-guide-window-info.txt"
    xdotool windowfocus --sync "$win"
    test "$(xdotool getwindowfocus)" = "$win"
    sleep 1
    # Actual Xvfb root pixels, with a fixed screen size. Avoid window-specific
    # ImageMagick import, which failed on the previous CI runner.
    cat >"$temp/capture-screen" <<'CAPTURE'
#!/usr/bin/env bash
set -euo pipefail
dest=$1
for _ in 1 2 3; do
    rm -f "$dest"
    if command -v ffmpeg >/dev/null && timeout 10s ffmpeg -hide_banner -loglevel error -y \
          -f x11grab -video_size 1280x900 -framerate 1 -i "${DISPLAY}+0,0" \
          -frames:v 1 -threads 1 -update 1 "$dest" && test -s "$dest"; then
        exit 0
    fi
    rm -f "$dest"
    if timeout 10s import -window root "png:$dest" && test -s "$dest"; then exit 0; fi
    sleep .5
done
exit 1
CAPTURE
    chmod +x "$temp/capture-screen"
    capture(){ "$temp/capture-screen" "$1"; identify "$1"; }
    # Reuse exact OCR implementation but use genuine root pixels and absolute
    # X coordinates, not the unavailable window-capture import.
    python3 - "$locator" "$temp/root-locator.py" "$temp/capture-screen" <<'PYLOC'
import pathlib, sys
src=pathlib.Path(sys.argv[1]).read_text()
old='subprocess.run(["import","-window",window,image],check=True)'
target='"xdotool","mousemove","--window",window,'
assert src.count(old)==1 and src.count(target)==1
src=src.replace(old,'subprocess.run(['+repr(sys.argv[3])+',image],check=True)')
src=src.replace(target,'"xdotool","mousemove",')
pathlib.Path(sys.argv[2]).write_text(src)
PYLOC
    capture "$out/assembly-guide-initial-native.png"
    click(){ python3 "$temp/root-locator.py" "$win" "$out/assembly-guide-locator.png" "$1"; sleep .7; }
    click "wiring guide"
    click "Choose the physical model"
    click "PortaJohn"
    xdotool key Right; sleep .7
    xdotool key Right; sleep .7
    capture "$out/assembly-guide-mechanical-native.png"
    tesseract "$out/assembly-guide-mechanical-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-mechanical-ocr.txt"
    grep -qi "CAD assembly sequence" "$out/assembly-guide-mechanical-ocr.txt"
    xdotool key Right; sleep .7
    capture "$out/assembly-guide-wire-native.png"
    tesseract "$out/assembly-guide-wire-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-wire-ocr.txt"
    grep -qi "CAD reference" "$out/assembly-guide-wire-ocr.txt"
    grep -qi "Registered centers / yaw" "$out/assembly-guide-wire-ocr.txt"
    grep -qi "PortaJohn" "$out/assembly-guide-wire-ocr.txt"
    # Fixed 1280x900 Xvfb fixture; actual previous capture measured R0/C0
    # visible at (73,345). Test native click and inspect only the resulting UI.
    xdotool mousemove 73 345 click 1
    sleep .7
    capture "$out/assembly-guide-selected-native.png"
    tesseract "$out/assembly-guide-selected-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-selected-ocr.txt"
    grep -qi "Selected R" "$out/assembly-guide-selected-ocr.txt"
    grep -qi "on this net" "$out/assembly-guide-selected-ocr.txt"
    click "Underside"
    capture "$out/assembly-guide-mirrored-native.png"
    tesseract "$out/assembly-guide-mirrored-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-mirrored-ocr.txt"
    grep -qi "CAD reference" "$out/assembly-guide-mirrored-ocr.txt"
    click "Matrix"
    capture "$out/assembly-guide-matrix-native.png"
    tesseract "$out/assembly-guide-matrix-native.png" stdout --psm 11 2>/dev/null >"$out/assembly-guide-matrix-ocr.txt"
    grep -qi "Electrical matrix" "$out/assembly-guide-matrix-ocr.txt"
    click "Schematic"
    capture "$out/assembly-guide-schematic-native.png"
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
