#!/usr/bin/env bash
set -euo pipefail
bin="$(realpath "$1")";fixture="$(realpath "$2")";output="$(realpath -m "$3")"
mkdir -p "$output";chmod +x "$fixture"
workhome="$(mktemp -d)";trap 'rm -rf "$workhome"' EXIT
export TMK_NO_UPDATE_CHECK=1 TMK_REDUCE_MOTION=1
export HOME="$workhome" XDG_CONFIG_HOME="$workhome/.config" LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11
"$bin" --theme-pref set graphite > "$output/initial.json"
export BIN="$bin" FIXTURE="$fixture" OUT="$output"
xvfb-run -a -s "-screen 0 1280x900x24" bash -euc '
 "$BIN" --backend "$FIXTURE" --socket /tmp/tmk-search-ci-fixture.sock >"$OUT/app.log" 2>&1 &
 app=$!;trap "kill $app 2>/dev/null || true" EXIT
 sleep 4;kill -0 "$app"
 win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk "{print \$1; exit}")
 test -n "$win"
 import -window "$win" "$OUT/graphite.png"
 "$BIN" --theme-pref set miasma >"$OUT/miasma.json";sleep 3;kill -0 "$app"
 import -window "$win" "$OUT/miasma.png"
 "$BIN" --theme-pref set default-light >"$OUT/light.json";sleep 3;kill -0 "$app"
 import -window "$win" "$OUT/light.png"
'
for e in graphite:141619 miasma:222222 light:f9fafb; do
 name=${e%:*};hex=${e#*:}
 convert "$output/$name.png" -format %c histogram:info:- >"$output/$name.hist"
 grep -qi "#$hex" "$output/$name.hist"
done
(cd "$output" && sha256sum ./*.png > SHA256SUMS)
git rev-parse HEAD > "$output/SOURCE-COMMIT"
