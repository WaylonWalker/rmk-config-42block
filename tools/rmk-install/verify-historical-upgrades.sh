#!/usr/bin/env bash
# Qualification-only bounded runner: preserve each historical fixture and proof.
set -euo pipefail
(( $# == 4 )) || { echo 'Usage: verify-historical-upgrades.sh CANDIDATE VERSION WORK_ROOT 1|2' >&2; exit 2; }
candidate=$(realpath "$1"); version=$2; work=$(realpath "$3"); workers=$4
[[ $workers == 1 || $workers == 2 ]] || { echo 'Workers must be 1 or 2' >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
[[ -d "$work" && -d "$candidate" ]] || exit 2
gate=$(python3 "$here/public-release-locks.py" candidate-gate v0.3.3 "$version")
case "$gate" in run|skip) ;; *) exit 2;; esac
# Each proof path is fixed by its reviewed underlying fixture. Refuse stale
# evidence, do not silently accept an earlier run's screenshot or receipt.
for proof in legacy-upgrade v02-upgrade v03-upgrade v031-upgrade v032-upgrade-rollback v033-upgrade-rollback; do
    [[ ! -e release-proof/$proof && ! -L release-proof/$proof ]] || { echo "Existing proof directory: $proof" >&2; exit 2; }
done
mkdir -p release-proof
run_root=$(mktemp -d "$work/historical.XXXXXXXX")
# The longest rollback fixture runs beside the smallest legacy fixture.
# Every job receives a distinct HOME/runtime/config/state/cache root and
# own xvfb-run -a/auth file via the unchanged underlying scripts.
ids=(v0.3.2 v0.1.0 v0.2.0 v0.3.0 v0.3.1)
if [[ $gate == run ]]; then ids+=(v0.3.3); fi
run_fixture() (
    set -euo pipefail
    prior=$1; job="$run_root/$prior"
    mkdir "$job"
    export HOME="$job/home" XDG_DATA_HOME="$job/data" XDG_CONFIG_HOME="$job/config" XDG_RUNTIME_DIR="$job/runtime"
    export XDG_STATE_HOME="$job/state" XDG_CACHE_HOME="$job/cache"
    mkdir "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
    if [[ $prior == v0.1.0 ]]; then
        bash "$here/verify-legacy-upgrade.sh" "$candidate" "$version" "$job"
    else
        bash "$here/verify-v02-upgrade.sh" "$candidate" "$version" "$job" "$prior"
    fi
)
failed=0
for ((start=0; start<${#ids[@]}; start+=workers)); do
    pids=(); current=()
    for ((i=start; i<start+workers && i<${#ids[@]}; i++)); do
        prior=${ids[i]}
        run_fixture "$prior" >"$run_root/$prior.log" 2>&1 &
        pids+=("$!"); current+=("$prior")
    done
    for ((i=0; i<${#pids[@]}; i++)); do
        prior=${current[i]}
        status=0
        wait "${pids[i]}" || status=$?
        echo "::group::Historical fixture $prior (exit $status)"
        cat "$run_root/$prior.log"
        echo "::endgroup::"
        if (( status != 0 )); then failed=1; fi
    done
done
if [[ $gate == skip ]]; then
    printf 'Previous public v0.3.3 gate awaits a strictly newer candidate (current %s).\n' "$version"
fi
(( failed == 0 ))
