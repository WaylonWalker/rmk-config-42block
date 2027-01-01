#!/usr/bin/env bash
# Hosted, disposable HOME only; no physical keyboard or live service access.
set -euo pipefail
(( $# == 2 )) || { echo 'Usage: verify-public-cli-update.sh OLD_VERSION NEW_VERSION' >&2; exit 2; }
prior=$1; version=$2
here=$(cd "$(dirname "$0")" && pwd)
python3 "$here/public-release-locks.py" pair "$prior" "$version"
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
mkdir "$temp/current"
python3 "$here/public-release-locks.py" download "$version" "$temp/current"
bash "$here/verify-v02-upgrade.sh" "$temp/current" "$version" "$temp/fixture" "$prior" --public-cli-update
