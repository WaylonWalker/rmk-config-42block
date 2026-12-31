#!/usr/bin/env python3
"""Inventory resolved Linux Rust dependencies and preserve license texts.

Conservative attribution evidence, not an assertion every resolved crate is
linked or that collecting metadata alone establishes legal compliance.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

TARGET = "x86_64-unknown-linux-gnu"
ROOT = Path(__file__).resolve().parents[2]
NOTICE_NAME = re.compile(r"(^|[._-])(LICEN[CS]E|COPYING|NOTICE|COPYRIGHT|OFL|UFL|FONTLOG)(?:$|[._-])", re.I)
MAX_TEXT = 1024 * 1024


def metadata(crate):
    cmd = ["cargo", "+stable", "metadata", "--locked", "--format-version", "1",
           "--filter-platform", TARGET, "--manifest-path", str(ROOT / crate / "Cargo.toml")]
    return json.loads(subprocess.check_output(cmd, text=True))


def boundary(package):
    base = Path(package["manifest_path"]).resolve().parent
    # Git workspace root may carry licenses. Never walk above that checkout.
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
            if p.is_file() and NOTICE_NAME.search(p.name):
                resolved = p.resolve()
                if resolved.is_relative_to(end):
                    candidates[resolved] = str(resolved.relative_to(end))
        if directory == end:
            break
    # Fonts and vendored components may ship licenses in subdirectories.
    for directory, dirs, files in os.walk(base, followlinks=False):
        rel = Path(directory).relative_to(base)
        dirs[:] = [d for d in dirs if d not in (".git", "target") and len(rel.parts) < 5]
        for name in files:
            if NOTICE_NAME.search(name) or ("fonts" in rel.parts and name == "Hack-Regular.txt"):
                p = (Path(directory) / name).resolve()
                if p.is_relative_to(end) and p.is_file():
                    candidates[p] = str(p.relative_to(end))
    texts = []
    for path, name in sorted(candidates.items(), key=lambda item: item[1]):
        try:
            if path.stat().st_size > MAX_TEXT:
                continue
            data = path.read_bytes()
            text = data.decode("utf-8")
        except (OSError, UnicodeError):
            continue
        if text.strip():
            texts.append((name, hashlib.sha256(data).hexdigest(), text))
    return texts


def upstream_texts(package, kind="license"):
    here = Path(__file__).resolve().parent
    entries = json.loads((here / "upstream-notices.json").read_text())
    texts = []
    for entry in entries:
        if package["version"] != entry["version"] or package["name"] not in entry["packages"] or entry.get("kind", "license") != kind:
            continue
        path = (here / entry["path"]).resolve()
        if not path.is_relative_to(here / "licenses"):
            raise ValueError("Invalid pinned license path")
        data = path.read_bytes()
        gitblob = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        if gitblob != entry["git_blob_sha1"]:
            raise ValueError(f"Pinned upstream license blob mismatch: {entry['source']}")
        texts.append((f"pinned upstream {entry['source']} (Git blob {gitblob})",
                      hashlib.sha256(data).hexdigest(), data.decode("utf-8")))
    return texts


def normal_closure(data):
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    root = data["resolve"]["root"]
    if root is None:
        raise ValueError("Cannot identify root package for normal dependency closure")
    pending = [root]
    seen = set()
    while pending:
        node = pending.pop()
        if node in seen or node not in nodes:
            continue
        seen.add(node)
        pending.extend(dep["pkg"] for dep in nodes[node]["deps"]
                       if any(kind["kind"] is None for kind in dep["dep_kinds"]))
    return seen


def vcs_detail(package):
    p = Path(package["manifest_path"]).parent / ".cargo_vcs_info.json"
    try:
        data = json.loads(p.read_text())
        sha = data.get("git", {}).get("sha1", "")
        path = data.get("path_in_vcs", "")
        return f"upstream Git commit: {sha}; package path: {path}" if re.fullmatch(r"[0-9a-f]{40}", sha) else ""
    except (OSError, ValueError, TypeError):
        return ""


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: make-notices.py OUTPUT")
    packages = {}
    normal = set()
    for crate in ("tools/rmk-status", "tools/rmk-desktop"):
        data = metadata(crate)
        selected = {node["id"] for node in data["resolve"]["nodes"]}
        normal.update(normal_closure(data))
        for package in data["packages"]:
            if package["id"] in selected and package.get("source"):
                packages[package["id"]] = package
    texts = {}
    declaration_texts = {}
    lines = ["TMK native tools — resolved third-party dependency notices",
             "Target: " + TARGET,
             "Source: locked Cargo metadata and license/notice files shipped with",
             "resolved dependencies, plus explicitly pinned upstream source texts.",
             "Normal dependency closure distinguished from conservative build/dev-only inventory.",
             "No project license assigned here. Missing texts explicitly identified.", ""]
    missing = []
    normal_missing = []
    for package in sorted(packages.values(), key=lambda p: (p["name"], p["version"], p["source"])):
        license_id = package.get("license") or "(not declared in Cargo metadata)"
        scope = "normal dependency closure" if package["id"] in normal else "resolved build/dev only"
        vcs = vcs_detail(package)
        lines.extend([f'{package["name"]} {package["version"]}', f"  scope: {scope}",
                      f"  source: {package['source']}",
                      f"  repository: {package.get('repository') or 'not declared'}",
                      f"  license expression: {license_id}"])
        if vcs:
            lines.append("  " + vcs)
        found = source_texts(package) + upstream_texts(package)
        for name, digest, body in upstream_texts(package, "declaration"):
            declaration_texts[digest] = body
            lines.append(f"  DECLARATION ONLY (not a standalone license text): {name} sha256:{digest}")
            if "Apache-2.0" in license_id:
                lines.append("  Canonical terms reference: https://www.apache.org/licenses/LICENSE-2.0")
            if "MIT" in license_id:
                lines.append("  Canonical terms reference: https://spdx.org/licenses/MIT.html (template, not upstream copyright)")
            if "CC0-1.0" in license_id:
                lines.append("  Canonical terms reference: https://creativecommons.org/publicdomain/zero/1.0/legalcode")
        if not found:
            item = f'{package["name"]} {package["version"]} ({scope}): {license_id}; {package.get("repository") or "repository not declared"}; {vcs}'
            missing.append(item)
            if package["id"] in normal:
                normal_missing.append(item)
            lines.append("  NO LICENSE/NOTICE TEXT FOUND BY THIS INVENTORY")
        for name, digest, body in found:
            texts[digest] = body
            lines.append(f"  text: {name} sha256:{digest}")
        lines.append("")
    font_notice = ROOT / "tools/rmk-desktop/assets/fonts/LICENSE.md"
    if font_notice.is_file():
        lines.extend(["----- EMBEDDED DESKTOP FONT LICENSE -----",
                      font_notice.read_text(encoding="utf-8"), ""])
    wiring_notice = ROOT / "tools/rmk-desktop/assets/wiring/LICENSE"
    if wiring_notice.is_file():
        lines.extend(["----- EMBEDDED TMK WEBSITE WIRING DATA LICENSE -----",
                      wiring_notice.read_text(encoding="utf-8"), ""])
    lines.append(f"Packages inventoried: {len(packages)}; unique texts: {len(texts)}")
    lines.append(f"Packages without located license/notice text: {len(missing)} (normal dependency closure: {len(normal_missing)})")
    lines.extend("  " + item for item in missing)
    lines.append("")
    for digest, body in sorted(texts.items()):
        lines.extend([f"----- LICENSE/NOTICE TEXT sha256:{digest} -----", body, ""])
    for digest, body in sorted(declaration_texts.items()):
        lines.extend([f"----- UPSTREAM PACKAGE MANIFEST DECLARATION ONLY sha256:{digest} -----", body, ""])
    Path(sys.argv[1]).write_text("\n".join(lines), encoding="utf-8")
    print(f"Third-party inventory: {len(packages)} packages, {len(texts)} license/notice texts, {len(missing)} not located ({len(normal_missing)} normal dependency closure)")
    for item in missing:
        print("License text review:", item)


if __name__ == "__main__":
    main()
