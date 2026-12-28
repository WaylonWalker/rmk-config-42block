#!/usr/bin/env python3
"""Inventory resolved Linux Rust dependencies and preserve shipped license texts.

This is conservative attribution evidence, not an assertion that every resolved
crate is linked or that collecting metadata alone establishes legal compliance.
"""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

TARGET = "x86_64-unknown-linux-gnu"
ROOT = Path(__file__).resolve().parents[2]
NOTICE_NAME = re.compile(r"^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)(?:$|[._-].*)", re.I)
MAX_TEXT = 1024 * 1024


def metadata(crate):
    cmd = ["cargo", "+stable", "metadata", "--locked", "--format-version", "1",
           "--filter-platform", TARGET, "--manifest-path", str(ROOT / crate / "Cargo.toml")]
    return json.loads(subprocess.check_output(cmd, text=True))


def boundary(package):
    base = Path(package["manifest_path"]).resolve().parent
    # A git workspace can declare its license at checkout root; never walk
    # above that repository or search unrelated Cargo/home directories.
    if (package.get("source") or "").startswith("git+"):
        for parent in [base, *list(base.parents)[:8]]:
            if (parent / ".git").exists():
                return base, parent
    return base, base


def source_texts(package):
    base, end = boundary(package)
    candidates = {}
    declared = package.get("license_file")
    if declared:
        p = (base / declared).resolve()
        if p.is_relative_to(end):
            candidates[p] = str(p.relative_to(end))
    for directory in [base, *base.parents]:
        if not directory.is_relative_to(end):
            break
        for p in directory.iterdir():
            if p.is_file() and NOTICE_NAME.fullmatch(p.name):
                resolved = p.resolve()
                if resolved.is_relative_to(end):
                    candidates[resolved] = str(resolved.relative_to(end))
        if directory == end:
            break
    texts = []
    for path, name in sorted(candidates.items(), key=lambda item: item[1]):
        try:
            data = path.read_bytes()
            if len(data) > MAX_TEXT:
                continue
            text = data.decode("utf-8")
        except (OSError, UnicodeError):
            continue
        if text.strip():
            texts.append((name, hashlib.sha256(data).hexdigest(), text))
    return texts


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: make-notices.py OUTPUT")
    packages = {}
    for crate in ("tools/rmk-status", "tools/rmk-desktop"):
        data = metadata(crate)
        selected = {node["id"] for node in data["resolve"]["nodes"]}
        for package in data["packages"]:
            if package["id"] in selected and package.get("source"):
                packages[package["id"]] = package
    texts = {}
    lines = ["TMK native tools — resolved third-party dependency notices",
             "Target: " + TARGET,
             "Source: locked Cargo metadata and the license/notice files actually shipped",
             "with each resolved dependency. Includes build/dev dependencies conservatively.",
             "No project license is assigned here. Missing texts are explicitly identified.",
             ""]
    missing = []
    for package in sorted(packages.values(), key=lambda p: (p["name"], p["version"], p["source"])):
        license_id = package.get("license") or "(not declared in Cargo metadata)"
        lines.extend([f'{package["name"]} {package["version"]}',
                      f"  source: {package['source']}",
                      f"  license expression: {license_id}"])
        found = source_texts(package)
        if not found:
            missing.append(f'{package["name"]} {package["version"]}: {license_id}')
            lines.append("  NO SHIPPED LICENSE/NOTICE TEXT FOUND BY THIS INVENTORY")
        for name, digest, body in found:
            texts[digest] = body
            lines.append(f"  text: {name} sha256:{digest}")
        lines.append("")
    lines.append(f"Packages inventoried: {len(packages)}; unique shipped texts: {len(texts)}")
    lines.append(f"Packages without located license/notice text: {len(missing)}")
    lines.extend("  " + item for item in missing)
    lines.append("")
    for digest, body in sorted(texts.items()):
        lines.extend([f"----- LICENSE/NOTICE TEXT sha256:{digest} -----", body, ""])
    Path(sys.argv[1]).write_text("\n".join(lines), encoding="utf-8")
    print(f"Third-party inventory: {len(packages)} packages, {len(texts)} license/notice texts, {len(missing)} not located")
    for item in missing:
        print("License text review:", item)


if __name__ == "__main__":
    main()
