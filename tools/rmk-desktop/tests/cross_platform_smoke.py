#!/usr/bin/env python3
"""Build proof for direct native Windows/macOS candidates, not public installers."""
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
TARGETS = {
    "x86_64-pc-windows-msvc": ("Windows", {"AMD64", "x86_64"}, "windows-x86_64"),
    "aarch64-apple-darwin": ("Darwin", {"arm64", "aarch64"}, "macos-arm64"),
    "x86_64-apple-darwin": ("Darwin", {"x86_64"}, "macos-x86_64"),
}


def run(args, *, timeout=45, check=True):
    result = subprocess.run([str(a) for a in args], cwd=ROOT, text=True,
                            encoding="utf-8", errors="replace",
                            capture_output=True, timeout=timeout)
    if check and result.returncode:
        raise RuntimeError(f"{args[0]} returned {result.returncode}: {result.stderr or result.stdout}")
    return result


def json_output(args):
    result = run(args)
    return json.loads(result.stdout)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_list_and_offline(status):
    # Actual native USB enumeration, never open an arbitrary device.
    listing = json_output([status, "--transport", "usb", "--list"])
    assert isinstance(listing["devices"], list) and listing["errors"] == [], listing
    for device in listing["devices"]:
        assert isinstance(device["name"], str) and device["transport"] == "usb"
        assert device.get("usb_serial") is None or isinstance(device["usb_serial"], str)
    print("Native USB discovery response:", len(listing["devices"]), "devices, no enumeration errors")
    name_only = [status, "--transport", "usb", "--device", "__ci_nonexistent_tmk__", "--exact-device"]
    # Name-only watch is intentionally not allowed to reattach later.
    offline = json_output(name_only + ["--watch"])
    assert offline["connected"] is False and offline["error"] is None
    selector = name_only + ["--direct-usb-serial", "rynk:__ci_nonexistent_tmk__"]
    offline = json_output(selector)
    assert offline["connected"] is False and offline["error"] is None
    layout = json_output(selector + ["--layout"])
    assert layout["connected"] is False and layout["error"] is None and layout["keymap"] is None and layout["layout"] is None
    # A bounded real watch stream; kill only the child this test started.
    child = subprocess.Popen([str(a) for a in selector + ["--watch"]], cwd=ROOT,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                             encoding="utf-8", errors="replace")
    try:
        out, err = child.communicate(timeout=7)
        raise RuntimeError(f"Watch exited prematurely: {err or out}")
    except subprocess.TimeoutExpired:
        child.terminate()
        out, err = child.communicate(timeout=5)
    frames = [json.loads(line) for line in out.splitlines() if line]
    assert frames and all(x["connected"] is False and x["error"] is None for x in frames), frames
    print("Native direct offline status, layout and watch PASS")
    refused = run([status, "--socket", "/tmp/not-supported.sock", "--watch"], check=False)
    assert refused.returncode and "Linux-only" in refused.stderr
    refused = run([status, "--watch", "--waybar"], check=False)
    assert refused.returncode and "Linux-only" in refused.stderr
    print("Linux-only owner and Waybar modes refused without fallback")


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in TARGETS:
        raise SystemExit("Usage: cross_platform_smoke.py TARGET")
    target = sys.argv[1]
    system, architectures, platform_name = TARGETS[target]
    assert platform.system() == system and platform.machine() in architectures
    revision = run(["git", "rev-parse", "HEAD"]).stdout.strip()
    dist = ROOT / "cross-dist"
    dist.mkdir(exist_ok=False)
    stage = dist / "stage"
    stage.mkdir()
    suffix = ".exe" if system == "Windows" else ""
    if system == "Darwin":
        app = stage / "TMK RMK Workbench.app"
        contents = app / "Contents"
        bin_dir = contents / "MacOS"
        bin_dir.mkdir(parents=True)
        plist = {
            "CFBundleExecutable": "rmk-desktop",
            "CFBundleIdentifier": "com.ticklemykeys.rmk.direct",
            "CFBundleName": "TMK RMK Workbench",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": "0.2.0",
            "CFBundleVersion": "0.2.0",
            "NSBluetoothAlwaysUsageDescription": "Read status and layout from an already-connected keyboard. No pairing or keymap writes.",
            "NSBluetoothPeripheralUsageDescription": "Read keyboard configuration and status.",
            "NSHighResolutionCapable": True,
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
    else:
        bin_dir = stage
    status = bin_dir / ("rmk-status" + suffix)
    desktop = bin_dir / ("rmk-desktop" + suffix)
    for crate, dest in (("rmk-status", status), ("rmk-desktop", desktop)):
        source = ROOT / "tools" / crate / "target" / target / "release" / dest.name
        shutil.copy2(source, dest)
        if system == "Darwin":
            dest.chmod(0o755)
    if system == "Darwin":
        # Local ad-hoc signature only; no distribution identity/notarization.
        run(["codesign", "--force", "--deep", "--sign", "-", app])
        run(["codesign", "--verify", "--deep", "--strict", app])
    shutil.copy2(ROOT / "tools/rmk-desktop/CROSS_PLATFORM.md", stage / "README.md")
    notice_env = {**os.environ, "TMK_NOTICES_TARGET": target}
    subprocess.run([sys.executable, str(ROOT / "tools/rmk-install/make-notices.py"),
                    str(stage / "THIRD_PARTY_NOTICES.txt")], cwd=ROOT,
                   env=notice_env, check=True, timeout=120)
    verify_list_and_offline(status)
    # Explicit real app smoke opens a window then exits only after it has
    # rendered and received a parsed discovery response. No real device opened.
    gui = run([desktop, "--smoke-test"], timeout=45)
    print(gui.stdout, gui.stderr)
    assert "Native direct viewer frame + backend discovery PASS" in gui.stdout
    refused = run([desktop, "--profile", "default"], check=False)
    assert refused.returncode and "Linux-only" in refused.stderr
    manifest = {
        "source_revision": revision,
        "target": target,
        "candidate": True,
        "read_only": True,
        "hardware_tested": False,
        "native_gui_and_discovery_smoke": True,
        "files": {p.relative_to(stage).as_posix(): sha(p)
                  for p in sorted(stage.rglob("*")) if p.is_file()},
    }
    (stage / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    archive = dist / f"tmk-direct-preview-{platform_name}-{revision[:8]}.zip"
    # ZIP preserves executable Unix mode metadata; app bundle is not notarized.
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for p in sorted(stage.rglob("*")):
            if p.is_file():
                z.write(p, p.relative_to(stage))
    (dist / (archive.name + ".sha256")).write_text(f"{sha(archive)}  {archive.name}\n")
    shutil.copy2(stage / "manifest.json", dist / "manifest.json")
    print("Packaged verified native candidate", archive.name, sha(archive))


if __name__ == "__main__":
    main()
