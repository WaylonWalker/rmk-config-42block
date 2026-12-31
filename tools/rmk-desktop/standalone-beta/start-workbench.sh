#!/usr/bin/env bash
set -euo pipefail
dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
cd "$dir"
sha256sum -c SHA256SUMS
exec "$dir/rmk-desktop" --backend "$dir/rmk-status"
