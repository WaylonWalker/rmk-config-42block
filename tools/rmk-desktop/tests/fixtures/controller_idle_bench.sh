#!/usr/bin/env bash
set -euo pipefail
base="$1";enabled="$2";backend="$3";socket="$4";proof="$5"
echo 'variant,round,cpu_one_core_percent,rss_start_kib,rss_end_kib' >"$proof/idle.csv"
sample(){ python3 - "$1" <<'PY'
import os,sys,time
p=sys.argv[1]
with open('/proc/'+p+'/stat') as f:t=f.read().rsplit(')',1)[1].split()
ticks=int(t[11])+int(t[12])
rss=int(next(l.split()[1] for l in open('/proc/'+p+'/status') if l.startswith('VmRSS:')))
print(ticks,rss,time.monotonic(),os.sysconf('SC_CLK_TCK'))
PY
}
for round in 1 2 3;do
  for variant in base enabled;do
    binary="$base";[ "$variant" = enabled ]&&binary="$enabled"
    "$binary" --backend "$backend" --socket "$socket" >"$proof/idle-$variant-$round.log" 2>&1 & app=$!
    trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
    sleep 5
    win=$(xwininfo -root -tree|grep "TMK · Device Workbench"|awk '{print $1;exit}');test -n "$win"
    xdotool windowfocus --sync "$win"
    read -r ticks0 rss0 t0 hz <<<"$(sample "$app")"
    sleep 8
    read -r ticks1 rss1 t1 hz1 <<<"$(sample "$app")"
    python3 - "$variant" "$round" "$ticks0" "$rss0" "$t0" "$ticks1" "$rss1" "$t1" "$hz" <<'PY' >>"$proof/idle.csv"
import sys
label,round_,ticks0,rss0,t0,ticks1,rss1,t1,hz=sys.argv[1:]
cpu=(int(ticks1)-int(ticks0))/int(hz)/(float(t1)-float(t0))*100
print(f"{label},{round_},{cpu:.3f},{rss0},{rss1}")
PY
    kill "$app" 2>/dev/null || true;wait "$app" 2>/dev/null || true
    trap - EXIT
  done
done
# Feature-on plus saved opt-in, but no command-list focus. Check actual process
# open syscalls for gamepad character nodes. This is separate from CPU samples.
set +e
timeout --signal=TERM --kill-after=2s 8s strace -f -qq -e trace=openat,openat2 -o "$proof/inactive-open.trace" "$enabled" --backend "$backend" --socket "$socket" >"$proof/trace-native.log" 2>&1
rc=$?
set -e
test "$rc" = 124 || test "$rc" = 143
test -s "$proof/inactive-open.trace"
if grep -Eq '"/dev/input/(event|js)[0-9]+' "$proof/inactive-open.trace"; then
  grep -E '"/dev/input/(event|js)[0-9]+' "$proof/inactive-open.trace";exit 1
fi
echo "No gamepad event/joystick node opens while controller-enabled Workbench sits outside navigation focus." >"$proof/inactive-open-result.txt"
cat "$proof/idle.csv" "$proof/inactive-open-result.txt"
