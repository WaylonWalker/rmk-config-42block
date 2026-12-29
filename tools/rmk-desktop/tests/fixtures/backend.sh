#!/bin/sh
# Immutable test-only backend. Symlink names select a scenario; per-test
# sidecar logs are isolated. Never create writable executable fixtures.
case "${0##*/}" in
  direct.sh)
    if [ "$#" = 1 ] && [ "$1" = "--list" ]; then
      printf '%s\n' '{"devices":[{"name":"fixture","transport":"usb"}],"errors":[]}'
      exit 0
    fi
    [ "$1" = "--transport" ] && [ "$2" = "usb" ] && [ "$3" = "--device" ] && [ "$4" = "fixture" ] && [ "$5" = "--exact-device" ] || exit 12
    if [ "$#" = 8 ]; then
      [ "$6" = "--direct-usb-serial" ] && [ "$7" = "rynk:fixture" ] || exit 12
      mode=$8
    elif [ "$#" = 6 ]; then
      mode=$6
    else
      exit 12
    fi
    case "$mode" in
      --layout) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","direct_identity":"rynk:fixture","direct_serial":"rynk:fixture"}';;
      --watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","direct_identity":"rynk:fixture","direct_serial":"rynk:fixture","profile":0}'; exec sleep 30;;
      *) exit 13;;
    esac;;
  direct-ble.sh)
    [ "$1" = "--transport" ] && [ "$2" = "ble" ] && [ "$3" = "--device" ] && [ "$4" = "fixture_2" ] && [ "$5" = "--exact-device" ] && [ "$6" = "--direct-ble-id" ] && [ "$7" = "fixture-os-id" ] || exit 12
    printf '%s\n' "$*" >> "$0.log"
    if [ "$#" = 8 ] && [ "$8" = "--layout" ]; then
      printf '%s\n' '{"connected":true,"device":"fixture","transport":"ble","direct_identity":"fixture-os-id","direct_serial":"rynk:actual"}'
    elif [ "$#" = 12 ] && [ "$8" = "--direct-expected-serial" ] && [ "$9" = "rynk:actual" ] && [ "${10}" = "--direct-expected-product" ] && [ "${11}" = "fixture" ] && [ "${12}" = "--watch" ]; then
      printf '%s\n' '{"connected":true,"device":"fixture","transport":"ble","direct_identity":"fixture-os-id","direct_serial":"rynk:actual","profile":0}'; exec sleep 30
    else exit 13; fi;;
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
