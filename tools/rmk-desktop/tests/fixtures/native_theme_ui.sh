#!/usr/bin/env bash
# Real native synthetic fixture, isolated HOME; no hardware or user prefs.
set -euo pipefail
bin="$(realpath "$1")"
fixture="$(realpath "$2")"
output="$(realpath -m "$3")"
chmod +x "$fixture"
mkdir -p "$output"
export TMK_THEME_PROOF="$output"
export TMK_THEME_BIN="$bin" TMK_THEME_BACKEND="$fixture"
export TMK_THEME_CLICK="$(realpath tools/rmk-desktop/tests/fixtures/click_fixture_text.py)" TMK_NO_UPDATE_CHECK=1 TMK_REDUCE_MOTION=1
export LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=Hyprland
unset XDG_CONFIG_HOME
workhome="$(mktemp -d)"
trap 'rm -rf "$workhome"' EXIT
export HOME="$workhome"
mkdir -p "$HOME/.config/ticklemykeys" "$HOME/.local/state/omarchy/current/theme"
pref="$HOME/.config/ticklemykeys/workbench-theme"
state="$HOME/.local/state/omarchy/current"
cat > "$state/theme/colors.toml" <<'EOF'
mode = "dark"
background = "#1a1b26"
foreground = "#a9b1d6"
accent = "#7aa2f7"
cyan = "#449dab"
red = "#f7768e"
EOF
xvfb-run -a -s "-screen 0 1280x900x24" bash -euc '
  capture() { sleep 2; import -window "$win" "$TMK_THEME_PROOF/$1.png"; test "$(identify -format "%k" "$TMK_THEME_PROOF/$1.png")" -gt 100; }
  launch() {
    "$TMK_THEME_BIN" --backend "$TMK_THEME_BACKEND" --socket /tmp/tmk-search-ci-fixture.sock >"$TMK_THEME_PROOF/$1.log" 2>&1 &
    app=$!; sleep 4; kill -0 "$app"
    win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk "{print \$1; exit}")
    test -n "$win"
  }
  finish() { kill "$app"; wait "$app" || true; }
  trap "if test -n \"\${app:-}\"; then kill \"\$app\" 2>/dev/null || true; fi" EXIT
  pref="$HOME/.config/ticklemykeys/workbench-theme"
  state="$HOME/.local/state/omarchy/current"
  echo graphite > "$pref"; launch graphite; capture graphite
  xdotool windowfocus --sync "$win"
  python3 "$TMK_THEME_CLICK" "$win" "$TMK_THEME_PROOF/menu-before.png" "TMK Graphite"
  capture theme-picker
  { convert "$TMK_THEME_PROOF/theme-picker.png" -resize 250% -colorspace Gray png:- | tesseract stdin stdout --psm 11 2>/dev/null; convert "$TMK_THEME_PROOF/theme-picker.png" -resize 250% -colorspace Gray -negate png:- | tesseract stdin stdout --psm 11 2>/dev/null; } > "$TMK_THEME_PROOF/theme-picker-ocr.txt"
  grep -i "Default" "$TMK_THEME_PROOF/theme-picker-ocr.txt"
  python3 "$TMK_THEME_CLICK" "$win" "$TMK_THEME_PROOF/menu-choice.png" "Default Light"
  sleep 1; test "$(cat "$pref")" = default-light
  capture default-light-manual; finish
  echo paper > "$pref"; launch paper; capture paper; finish
  for theme in miasma 2bit-demichrome inkpink rose-pine-dawn; do
    echo "$theme" > "$pref"; launch "$theme"; capture "$theme"; finish
  done
  echo system > "$pref"; launch omarchy; capture omarchy-tokyo
  mkdir "$state/next-theme"
  printf "mode = \"light\"\nbackground = \"#eff1f5\"\nforeground = \"#4c4f69\"\naccent = \"#1e66f5\"\ncyan = \"#179299\"\nred = \"#d20f39\"\n" > "$state/next-theme/colors.toml"
  mv "$state/theme" "$state/previous-theme"; mv "$state/next-theme" "$state/theme"
  capture omarchy-latte-live; kill -0 "$app"; finish
  trap - EXIT
'
for entry in graphite:141619 paper:f5f5ef miasma:222222 2bit-demichrome:211e20 inkpink:260d34 rose-pine-dawn:faf4ed omarchy-tokyo:1a1b26 omarchy-latte-live:eff1f5 default-light-manual:f9fafb; do
  name=${entry%:*}; hex=${entry#*:}
  convert "$output/$name.png" -format %c histogram:info:- > "$output/$name.histogram"
  grep -qi "#${hex}" "$output/$name.histogram"
done
(cd "$output" && sha256sum ./*.png > SHA256SUMS)
git rev-parse HEAD > "$output/SOURCE-COMMIT"
