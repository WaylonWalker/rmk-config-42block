#!/usr/bin/env bash
# Run in an isolated Xvfb display. Prove the installed launcher opens a real
# visible native window, then capture the actual matching framebuffer region.
set -euo pipefail
mkdir -p release-proof
"$1" >release-proof/installed-viewer.log 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
win=""
for i in $(seq 1 50); do
  kill -0 "$app"
  while read -r candidate; do
    [[ -n "$candidate" ]] || continue
    info=$(xwininfo -id "$candidate" 2>/dev/null) || continue
    grep -q 'Map State: IsViewable' <<<"$info" || continue
    pid=$(xprop -id "$candidate" _NET_WM_PID 2>/dev/null || true)
    # A fresh Xvfb has no other app, but match the PID when advertised.
    if [[ "$pid" =~ =[[:space:]]*([0-9]+)$ ]] && [[ "${BASH_REMATCH[1]}" != "$app" ]]; then
      continue
    fi
    win=$candidate
    break
  done < <(xwininfo -root -tree | awk '/TMK · Device Workbench/ {print $1}')
  [[ -z "$win" ]] || break
  sleep .2
done
kill -0 "$app"
test -n "$win"
# Window may have been mapped just before its first painted frame. Capture
# root instead of XGetImage on the transient GL child; crop to the named
# viewable window bounds. Bounded retries are for framebuffer readiness only.
for i in $(seq 1 10); do
  kill -0 "$app"
  info=$(xwininfo -id "$win") || { sleep .2; continue; }
  grep -q 'Map State: IsViewable' <<<"$info" || { sleep .2; continue; }
  x=$(awk '/Absolute upper-left X:/ {print $NF}' <<<"$info")
  y=$(awk '/Absolute upper-left Y:/ {print $NF}' <<<"$info")
  w=$(awk '/Width:/ {print $NF; exit}' <<<"$info")
  h=$(awk '/Height:/ {print $NF; exit}' <<<"$info")
  # Screen is pinned to 1280x900. Require actual visible app-sized region.
  [[ "$x" =~ ^[0-9]+$ && "$y" =~ ^[0-9]+$ && "$w" =~ ^[0-9]+$ && "$h" =~ ^[0-9]+$ ]] || exit 1
  ((w >= 400 && h >= 300 && x+w <= 1280 && y+h <= 900)) || exit 1
  if import -window root release-proof/framebuffer.png &&
     convert release-proof/framebuffer.png -crop "${w}x${h}+${x}+${y}" +repage release-proof/installed-viewer.png &&
     test "$(identify -format '%k' release-proof/installed-viewer.png)" -gt 100; then
    printf 'Visible TMK window %s, PID %s, region %sx%s+%s+%s\n' "$win" "$app" "$w" "$h" "$x" "$y" | tee release-proof/window.txt
    printf '%s\n' "$info" >>release-proof/window.txt
    kill -0 "$app"
    exit 0
  fi
  sleep .5
done
echo 'Native viewer did not render a nonblank framebuffer region within bounded wait' >&2
exit 1
