#!/usr/bin/env bash
# Isolated wrapper shape test. Uses an inert sibling helper, no service/device.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
install -m755 "$here/tmk-rmk-owner" "$tmp/tmk-rmk-owner"
cat > "$tmp/owner-inspect-source" <<'MOCK'
#!/bin/bash
printf '%s\n' "$@" > "$LOG"
MOCK
chmod 755 "$tmp/owner-inspect-source"
export LOG="$tmp/args"
check(){ rm -f "$LOG"; "$tmp/tmk-rmk-owner" "$@"; printf '%s\n' "$@" | cmp - "$LOG"; }
deny(){ rm -f "$LOG"; if "$tmp/tmk-rmk-owner" "$@" > "$tmp/error.json"; then echo "Unexpected route: $*" >&2; exit 1; fi; test ! -e "$LOG"; python3 -c 'import json,sys; assert "no configuration or service change" in json.load(open(sys.argv[1]))["error"]' "$tmp/error.json"; }
args=(--profile board-aaaaaaaaaaaa --expected-device tmk-sam --expected-serial rynk:fixture --expected-socket /tmp/runtime/tmk-rmk/board-aaaaaaaaaaaa.sock --expected-generation 7)
tail=(--expected-owner-token 4:1:7:200:7 --edit-socket /tmp/runtime/tmk-rmk/gui-edit-42-ab.sock)
check list
check status --profile default
check inspect-serial-lease --device tmk-sam --serial rynk:fixture
check archive-serial-lease --device tmk-sam --serial rynk:fixture --expected-inode 1:2:3
check inspect-take-control "${args[@]}"
check take-control "${args[@]}" "${tail[@]}"
deny inspect-take-control "${args[@]}" "${tail[@]}"
deny take-control "${args[@]}"
deny take-control "${args[@]}" --expected-owner-token 'bad' --edit-socket /tmp/gui-edit-1-a.sock
deny take-control "${args[@]}" --expected-owner-token 1:2:3:4:5 --edit-socket /tmp/status.sock
deny inspect-take-control --profile ../foreign "${args[@]:2}"
deny inspect-take-control "${args[@]:0:9}" 0
deny start
deny stop --profile board-aaaaaaaaaaaa
deny restart
deny enroll
deny pin
deny recover-stale
deny service-stop
deny run
printf '%s\n' 'Portable wrapper allows only exact handoff argument shapes; all generic owner mutation verbs refused.'
