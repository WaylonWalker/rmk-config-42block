#!/bin/sh
# Immutable test-only backend. Symlink names select a scenario; per-test
# sidecar logs are isolated. Never create writable executable fixtures.
case "${0##*/}" in
  handoff-review.sh)
    printf '%s\n' "$*" >> "$0.log"
    [ "$*" = "inspect-take-control --profile board-aaaaaaaaaaaa --expected-device tmk-sam --expected-serial rynk:sam-fixture --expected-socket /tmp/tmk-rmk/board-aaaaaaaaaaaa.sock --expected-generation 7" ] || exit 13
    printf '%s\n' '{"schema":1,"state":"ready","profile_id":"board-aaaaaaaaaaaa","product":"tmk-sam","serial":"rynk:sam-fixture","socket":"/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock","generation":7,"reason":"fixture","owner_token":"1:2:3:4:7"}';;

  handoff-helper.sh|handoff-helper-mismatch.sh|handoff-helper-leftover.sh)
    printf '%s\n' "$*" >> "$0.log"
    [ "$#" = 15 ] && [ "$1" = "take-control" ] && [ "$2" = "--profile" ] && [ "$3" = "board-aaaaaaaaaaaa" ] &&
      [ "$4" = "--expected-device" ] && [ "$5" = "tmk-sam" ] && [ "$6" = "--expected-serial" ] && [ "$7" = "rynk:sam-fixture" ] &&
      [ "$8" = "--expected-socket" ] && [ "${10}" = "--expected-generation" ] && [ "${11}" = "4" ] &&
      [ "${12}" = "--expected-owner-token" ] && [ "${13}" = "1:2:3:4:5" ] && [ "${14}" = "--edit-socket" ] || exit 12
    path="${15}"; test ! -e "$path" || exit 13
    : > "$path"; if [ "${0##*/}" = handoff-helper-leftover.sh ]; then trap 'printf "%s\n" closed > "$0.closed"' EXIT; else trap 'rm -f "$path"; printf "%s\n" closed > "$0.closed"' EXIT; fi
    serial=rynk:sam-fixture; [ "${0##*/}" != handoff-helper-mismatch.sh ] || serial=rynk:wrong
    printf '%s\n' '{"schema":1,"state":"acquired","profile_id":"board-aaaaaaaaaaaa","product":"tmk-sam","serial":"rynk:sam-fixture","edit_socket":"'"$path"'","child_pid":123,"session":{"socket":"'"$path"'","product":"tmk-sam","serial":"'"$serial"'","vendor_id":19531,"product_id":17987,"instance":"12121212121212121212121212121212","generation":1}}'
    cat >/dev/null;;
  handoff-status.sh|handoff-status-mismatch.sh)
    printf '%s\n' "$*" >> "$0.log"
    [ "$1" = "--socket" ] && [ -f "$2" ] || exit 12
    gen=1; [ "${0##*/}" != handoff-status-mismatch.sh ] || gen=2
    printf '%s\n' '{"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"rynk:sam-fixture","session_generation":'"$gen"',"guarded_single_hid_enabled":true,"edit_session":{"socket":"'"$2"'","product":"tmk-sam","serial":"rynk:sam-fixture","vendor_id":19531,"product_id":17987,"instance":"12121212121212121212121212121212","generation":'"$gen"'}}'
    if [ "${3:-}" = "--watch" ]; then exec sleep 30; fi;;

  usb-readiness.sh)
    printf '%s\n' "$*" >> "$0.log"
    [ "$*" = "inspect-serial-lease --device tmk-sam --serial rynk:sam-fixture" ] || exit 13
    printf '%s\n' '{"product":"tmk-sam","serial":"rynk:sam-fixture","state":"absent","reason":"fixture"}';;

  direct.sh)
    if [ "$#" = 1 ] && [ "$1" = "--list" ]; then
      printf '%s\n' '{"devices":[{"name":"fixture","transport":"usb"}],"errors":[]}'
      exit 0
    fi
    [ "$#" = 6 ] && [ "$1" = "--transport" ] && [ "$2" = "usb" ] && [ "$3" = "--device" ] && [ "$4" = "fixture" ] && [ "$5" = "--exact-device" ] || exit 12
    case "$6" in
      --layout) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}';;
      --watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","profile":0}'; exec sleep 30;;
      *) exit 13;;
    esac;;
  stale.sh)
    if [ "$*" = "list" ]; then printf '%s\n' '{"profiles":[{"configured":true,"service_available":true,"active":true,"enabled":true}],"service_available":true}'; exit 0; fi
    if [ "$*" = "status" ]; then printf '%s\n' '{"configured":true,"service_available":true,"active":true,"enabled":true}'; exit 0; fi
    exit 12;;
  paired.sh)
    if [ "$*" = "list" ]; then printf '%s\n' '{"profiles":[],"service_available":true}'; exit 0; fi
    if [ "$*" = "status" ]; then printf '%s\n' '{"configured":false,"service_available":true,"active":false,"enabled":false}'; exit 0; fi
    [ "$1" = "--transport" ] && [ "$2" = "ble" ] && [ "$3" = "--device" ] && [ "$4" = "fixture_2" ] && [ "$5" = "--exact-device" ] && [ "$6" = "--paired-ble-id" ] && [ "$7" = "os-id" ] || exit 12
    if [ "$#" = 8 ] && [ "$8" = "--layout" ]; then
      printf '%s\n' '{"connected":true,"device":"fixture","transport":"ble","direct_serial":"rynk:fixture"}'
    elif [ "$#" = 12 ] && [ "$8" = "--expected-serial" ] && [ "$9" = "rynk:fixture" ] && [ "${10}" = "--expected-product" ] && [ "${11}" = "fixture" ] && [ "${12}" = "--watch" ]; then
      printf '%s\n' '{"connected":true,"device":"fixture","transport":"ble","direct_serial":"rynk:fixture"}'; cat >/dev/null
    else exit 13; fi;;
  temp-edit.sh|temp-edit-mismatch.sh|temp-edit-delayed.sh|temp-edit-leftover.sh|temp-edit-exitfail.sh)
    printf '%s\n' "$*" >> "$0.log"
    if [ "$#" = 12 ] && [ "$1" = "--serve" ] && [ "$2" = "--socket" ] && [ "$4" = "--allow-key-edits" ] && [ "$5" = "--exact-device" ] && [ "$6" = "--transport" ] && [ "$7" = "usb" ] && [ "$8" = "--device" ] && [ "$9" = "tmk-sam" ] && [ "${10}" = "--bound-edit-serial" ] && [ "${11}" = "rynk:sam-fixture" ] && [ "${12}" = "--temporary-bound-edit" ]; then
      : > "$3"
      if [ "${0##*/}" = temp-edit-leftover.sh ]; then trap 'printf "%s\n" closed > "$0.closed"' EXIT; else trap 'rm -f "$3"; printf "%s\n" closed > "$0.closed"' EXIT; fi
      cat >/dev/null
      if [ "${0##*/}" = temp-edit-delayed.sh ]; then printf "%s\n" waiting > "$0.waiting"; n=0; while [ ! -e "$0.release" ] && [ "$n" -lt 400 ]; do sleep .025; n=$((n+1)); done; fi
      [ "${0##*/}" != temp-edit-exitfail.sh ] || exit 9
      exit 0
    fi
    [ "$1" = "--socket" ] && [ -f "$2" ] || exit 12
    serial=rynk:sam-fixture; [ "${0##*/}" != temp-edit-mismatch.sh ] || serial=rynk:wrong
    printf '%s\n' '{"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"'"$serial"'","session_generation":1,"guarded_single_hid_enabled":true,"edit_session":{"socket":"'"$2"'","product":"tmk-sam","serial":"'"$serial"'","vendor_id":19531,"product_id":17987,"instance":"12121212121212121212121212121212","generation":1}}'
    if [ "${3:-}" = "--watch" ]; then exec sleep 30; fi;;
  selected-usb.sh|usb-mismatch.sh|usb-owned.sh)
    if [ "$*" = "list" ]; then
      serial=rynk:other; [ "${0##*/}" != usb-owned.sh ] || serial=rynk:sam-fixture
      printf '%s\n' '{"profiles":[{"configured":true,"profile_id":"board-aaaaaaaaaaaa","device":"fixture-owner","owner_identity":"'"$serial"'","service_available":true,"active":true,"enabled":true,"socket":"/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock"}],"service_available":true}'
      exit 0
    fi
    [ "$#" = 8 ] && [ "$1" = "--transport" ] && [ "$2" = "usb" ] && [ "$3" = "--device" ] && [ "$4" = "tmk-sam" ] && [ "$5" = "--exact-device" ] && [ "$6" = "--selected-usb-serial" ] && [ "$7" = "rynk:sam-fixture" ] || exit 12
    printf '%s\n' "$*" >> "$0.log"
    case "$8" in
      --layout)
        if [ "${0##*/}" = usb-mismatch.sh ]; then printf '%s\n' '{"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:wrong"}'; else printf '%s\n' '{"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:sam-fixture"}'; fi;;
      --watch) printf '%s\n' '{"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:sam-fixture"}'; cat >/dev/null;;
      *) exit 13;;
    esac;;
  shared.sh|invalid.sh|eof.sh)
    [ "$#" = 3 ] && [ "$1" = "--socket" ] && [ "$2" = "/tmp/test-owner.sock" ] || exit 12
    printf '%s\n' "$*" >> "$0.log"
    case "${0##*/}:$3" in
      shared.sh:--layout) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}';;
      shared.sh:--watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","profile":0}'; exec sleep 30;;
      invalid.sh:--watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}'; printf '\377\n'; exec sleep 30;;
      eof.sh:--watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}'; exec 1>&-; exec sleep 30;;
      *) exit 13;;
    esac;;
  *) exit 14;;
esac
