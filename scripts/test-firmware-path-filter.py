#!/usr/bin/env python3
"""Conservative path-ignore contract for firmware CI; no GitHub API simulation."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
FILE = ROOT / ".github/workflows/build.yml"
APP_DIRS = {"tools/rmk-status/**", "tools/rmk-desktop/**", "tools/rmk-install/**", "tools/tmk-tray-sni/**"}
APP_WORKFLOWS = {
    ".github/workflows/native-release.yml",
    ".github/workflows/desktop.yml",
    ".github/workflows/status.yml",
    ".github/workflows/desktop-panel-package.yml",
    ".github/workflows/desktop-panel-qt.yml",
    ".github/workflows/desktop-panel.yml",
    ".github/workflows/editor-integration.yml",
    ".github/workflows/mobile-probe.yml",
    ".github/workflows/panel-setup-qualification.yml",
    ".github/workflows/public-stable-cli-update.yml",
    ".github/workflows/stable-hotplug-fixture.yml",
    ".github/workflows/theme-resolver.yml",
    ".github/workflows/tmk-sni.yml",
    ".github/workflows/workbench-web.yml",
}


def filters():
    source = FILE.read_text()
    # Restrict parsing to the existing simple YAML event block. Reject new
    # constructs rather than silently assuming a different glob language.
    events = source.split("\non:\n", 1)[1].split("\npermissions:", 1)[0]
    push = events.split("  push:\n", 1)[1].split("  pull_request:\n", 1)[0]
    pull = events.split("  pull_request:\n", 1)[1].split("  workflow_dispatch:", 1)[0]
    if "    branches: [main]" not in push or not re.search(r"(?m)^  workflow_dispatch:\s*$", events):
        raise AssertionError("Firmware main/explicit dispatch changed")
    result = []
    for event in (push, pull):
        values = event.split("    paths-ignore:\n", 1)[1].splitlines()
        items = []
        for row in values:
            if not row.strip() or row.lstrip().startswith("#"):
                continue
            found = re.fullmatch(r"      - '([^']+)'", row)
            if not found:
                raise AssertionError("Unexpected path-ignore policy: " + row)
            items.append(found.group(1))
        if len(items) != len(set(items)):
            raise AssertionError("Duplicate ignore patterns")
        result.append(set(items))
    return result


def ignored(path, patterns):
    return any(path.startswith(p[:-2]) if p.endswith("/**") else path == p for p in patterns)


def trigger(paths, patterns):
    # GitHub paths-ignore filters a push/PR only when ALL changed paths are
    # covered. Empty/unknown change sets are unqualified by this model.
    return not paths or any(not ignored(path, patterns) for path in paths)


class FirmwarePathPolicy(unittest.TestCase):
    def test_events_include_only_reviewed_app_paths(self):
        self.assertEqual(filters(), [APP_DIRS | APP_WORKFLOWS] * 2)

    def test_app_only_skips(self):
        app = ["tools/rmk-desktop/src/main.rs", "tools/rmk-status/src/main.rs",
               "tools/rmk-install/verify-public-cli-update.sh", "tools/tmk-tray-sni/src/main.rs",
               "tools/tmk-tray-sni/Cargo.lock", *APP_WORKFLOWS]
        for policy in filters():
            for path in app:
                self.assertFalse(trigger([path], policy), path)
            self.assertFalse(trigger(app, policy))

    def test_firmware_and_mixed_changes_trigger(self):
        firmware = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml",
                    "keyboard.toml", "variants/tmk-sam.toml", "src/main.rs", "build.rs",
                    "memory.x", "scripts/build.sh", "scripts/validate.py",
                    ".github/workflows/build.yml", ".github/workflows/firmware-catalog.yml",
                    ".github/workflows/firmware-publish.yml", ".github/workflows/new-unknown.yml",
                    "unknown/new-build-input", "tools/tmk-tray-sni-other/Cargo.toml"]

        app = ["tools/rmk-install/package-release.sh", ".github/workflows/stable-hotplug-fixture.yml",
               "tools/tmk-tray-sni/install-tray", ".github/workflows/tmk-sni.yml"]
        for policy in filters():
            for path in firmware:
                self.assertTrue(trigger([path], policy), path)
                self.assertTrue(trigger([*app, path], policy), path)
            self.assertTrue(trigger([], policy))


if __name__ == "__main__":
    unittest.main()
