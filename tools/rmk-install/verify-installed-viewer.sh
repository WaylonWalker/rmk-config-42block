#!/usr/bin/env bash
# Run in an isolated Xvfb display. Prove the installed launcher opens a real
# visible native window, then capture the actual matching framebuffer region.
set -euo pipefail
proof=${TMK_PROOF_DIR:-release-proof}
mkdir -p "$proof"
"$@" >"$proof/installed-viewer.log" 2>&1 &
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
# Explicit CI fixtures signal only after their synthetic status/layout or
# discovery response was emitted. Wait on that bounded signal before capture.
if [[ -n ${TMK_PROOF_READY_FILE:-} ]]; then
  for i in $(seq 1 50); do
    kill -0 "$app"
    [[ -f $TMK_PROOF_READY_FILE ]] && break
    sleep .2
  done
  test -f "$TMK_PROOF_READY_FILE"
  sleep .8
fi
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
  if import -window root "$proof/framebuffer.png" &&
     convert "$proof/framebuffer.png" -crop "${w}x${h}+${x}+${y}" +repage "$proof/installed-viewer.png" &&
     test "$(identify -format '%k' "$proof/installed-viewer.png")" -gt 100; then
    printf 'Visible TMK window %s, PID %s, region %sx%s+%s+%s\n' "$win" "$app" "$w" "$h" "$x" "$y" | tee "$proof/window.txt"
    printf '%s\n' "$info" >>"$proof/window.txt"
    kill -0 "$app"
    exit 0
  fi
  sleep .5
done
echo 'Native viewer did not render a nonblank framebuffer region within bounded wait' >&2
exit 1
