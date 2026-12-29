#!/bin/sh
# CI-only read-only synthetic backend. Exact argv required; no physical I/O.
if [ "$#" = 3 ] && [ "$1" = "--list" ] && [ "$2" = "--transport" ] && [ "$3" = "usb" ]; then
  printf '%s\n' '{"devices":[{"name":"wyatt-macro15","transport":"usb","usb_serial":"rynk:fixture"},{"name":"wyatt-macro15","transport":"usb","usb_serial":"rynk:second"}],"errors":[]}'
  exit 0
fi
[ "$#" = 8 ] && [ "$1" = "--transport" ] && [ "$2" = "usb" ] && [ "$3" = "--exact-device" ] && [ "$4" = "--device" ] && [ "$5" = "wyatt-macro15" ] && [ "$6" = "--inspect-usb-serial" ] && [ "$7" = "rynk:fixture" ] && [ "$8" = "--layout" ] || exit 12
cat -- "$(dirname -- "$0")/reply.json"
