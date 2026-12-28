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
      --layout) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","direct_identity":"rynk:fixture"}';;
      --watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","direct_identity":"rynk:fixture","profile":0}'; exec sleep 30;;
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
