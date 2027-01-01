#!/usr/bin/env python3
"""Scheduler contract with synthetic fixture scripts; actual package gates unchanged."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
RUNNER = "verify-historical-upgrades.sh"
IDS = {"v0.1.0", "v0.2.0", "v0.3.0", "v0.3.1", "v0.3.2"}

# Test-only replacement siblings in a disposable directory. The real runner
# always invokes its fixed reviewed sibling scripts, never environment paths.
STUB = r'''#!/usr/bin/env bash
set -euo pipefail
prior=${4:-v0.1.0}
job=$3
printf '%s\n' "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" > "$job/paths"
if [[ ${FIXTURE_BARRIER:-0} == 1 && ( "$prior" == v0.3.2 || "$prior" == v0.1.0 ) ]]; then
    # This deliberate test-only barrier proves the two first jobs overlap,
    # without relying on execution timing or weakening actual native tests.
    touch "$FIXTURE_MARKERS/$prior"
    for ((i=0; i<100; i++)); do
        if [[ -e "$FIXTURE_MARKERS/v0.3.2" && -e "$FIXTURE_MARKERS/v0.1.0" ]]; then break; fi
        sleep .02
    done
    [[ -e "$FIXTURE_MARKERS/v0.3.2" && -e "$FIXTURE_MARKERS/v0.1.0" ]]
fi
if [[ "${FIXTURE_FAIL:-}" == "$prior" ]]; then exit 7; fi
echo "$prior verified synthetic scheduler fixture"
'''


class HistoricalWorkers(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.scripts = self.root / "scripts"
        self.scripts.mkdir()
        for name in (RUNNER, "public-release-locks.py", "public-stable-release-locks.json"):
            shutil.copyfile(HERE / name, self.scripts / name)
        for name in ("verify-legacy-upgrade.sh", "verify-v02-upgrade.sh"):
            (self.scripts / name).write_text(STUB)
        for name in ("candidate", "work", "markers"):
            (self.root / name).mkdir()

    def execute(self, version, workers, **settings):
        env = dict(os.environ, FIXTURE_MARKERS=str(self.root/"markers"),
                   FIXTURE_BARRIER="0", FIXTURE_FAIL="", **{})
        env.update(settings)
        return subprocess.run(
            ["bash", str(self.scripts / RUNNER), str(self.root/"candidate"), version,
             str(self.root/"work"), str(workers)], cwd=self.root, env=env,
            capture_output=True, text=True, timeout=20,
        )

    def assert_isolated(self, wanted):
        rows = list((self.root/"work").glob("historical.*/*/paths"))
        self.assertEqual({r.parent.name for r in rows}, wanted)
        paths = [Path(line) for r in rows for line in r.read_text().splitlines()]
        self.assertEqual(len(paths), 5 * len(wanted))
        self.assertEqual(len(set(paths)), len(paths))
        for r in rows:
            self.assertTrue(all(Path(line).is_relative_to(r.parent)
                                for line in r.read_text().splitlines()))

    def test_same_version_runs_every_historical_and_skips_prior(self):
        result = self.execute("v0.3.3", 1)
        self.assertEqual(result.returncode, 0, result.stdout+result.stderr)
        self.assert_isolated(IDS)
        self.assertIn("Previous public v0.3.3 gate awaits a strictly newer candidate", result.stdout)

    def test_two_workers_wait_all_even_on_child_failure_and_newer_runs_prior(self):
        result = self.execute("v0.3.4", 2, FIXTURE_BARRIER="1", FIXTURE_FAIL="v0.1.0")
        self.assertNotEqual(result.returncode, 0)
        self.assert_isolated(IDS | {"v0.3.3"})
        self.assertIn("Historical fixture v0.1.0 (exit 7)", result.stdout)
        self.assertIn("Historical fixture v0.3.2 (exit 0)", result.stdout)
        self.assertIn("Historical fixture v0.3.3 (exit 0)", result.stdout)
        self.assertNotIn("awaits a strictly newer candidate", result.stdout)

    def test_existing_proof_or_unbounded_workers_refused_before_any_fixture(self):
        self.assertNotEqual(self.execute("v0.3.3", 3).returncode, 0)
        (self.root/"release-proof"/"legacy-upgrade").mkdir(parents=True)
        result = self.execute("v0.3.3", 2)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Existing proof directory", result.stderr)
        self.assert_isolated(set())


if __name__ == "__main__":
    unittest.main()
