#!/usr/bin/env python3
"""Source-scoped third-party notices for the standalone headless review binary.

The binary imports std, serde/serde_json/libc through its CLI and first_flash
module, not the desktop/owner UI. Inventory all selected non-dev transitive
dependencies of those direct roots (including proc macros and build deps).
The qualification workflow separately verifies the actual linked Cargo
archive members are a subset of this inventory.
"""
import importlib.util
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
COLLECTOR = HERE.parent / "rmk-install" / "make-notices.py"
spec = importlib.util.spec_from_file_location("native_notices", COLLECTOR)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

DIRECT = {"serde", "serde_json", "libc"}


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def active_deps(node):
    return [edge for edge in node["deps"]
            if any(kind["kind"] != "dev" for kind in edge["dep_kinds"])]


def main():
    require(len(sys.argv) == 4, "Usage: make-firmware-review-notices.py OUTPUT RECEIPT LINK_MAP")
    data = module.metadata("tools/rmk-desktop")
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    packages = {package["id"]: package for package in data["packages"]}
    root = nodes[data["resolve"]["root"]]
    direct = {edge["name"]: edge["pkg"] for edge in active_deps(root)
              if edge["name"] in DIRECT}
    require(set(direct) == DIRECT, "Expected exact headless direct dependency roots")
    selected = set()
    pending = list(direct.values())
    while pending:
        current = pending.pop()
        if current in selected:
            continue
        selected.add(current)
        pending.extend(edge["pkg"] for edge in active_deps(nodes[current]))
    scoped = [packages[pid] for pid in selected if packages[pid].get("source")]
    require(len(scoped) == len(selected), "Unexpected local transitive dependency")
    names = {p["name"].replace("-", "_") for p in scoped}
    # Require actual selected archive object members, not just a linker LOAD
    # directive for a library that contributed no code. Standard-library
    # archives live outside Cargo target/deps and are not these crates.
    link_map = Path(sys.argv[3]).read_text(errors="replace")
    # Cargo's ordinary deps directory and the observed isolated build/out
    # cache both contain selected rlib object members. Unknown target archive
    # layouts are a qualification failure, never silently excluded.
    archive_members = re.findall(r"/target/x86_64-unknown-linux-gnu/release/([^\s()]+\.rlib)\(", link_map)
    require(bool(archive_members), "Could not find linked Cargo archive members")
    linked = set()
    for member in archive_members:
        ordinary = re.fullmatch(r"deps/lib([A-Za-z0-9_]+)-[0-9a-f]+\.rlib", member)
        cached = re.fullmatch(r"build/([A-Za-z0-9_-]+)/[0-9a-f]+/out/lib([A-Za-z0-9_]+)-[0-9a-f]+\.rlib", member)
        require(ordinary or cached, f"Unexpected linked Cargo archive path: {member}")
        if ordinary:
            linked.add(ordinary.group(1))
        else:
            require(cached.group(1).replace("-", "_") == cached.group(2), "Cached crate/member mismatch")
            linked.add(cached.group(2))
    require(linked <= names, f"Linked crates not covered by headless source scope: {linked - names}")
    texts = {}
    inventory = []
    lines = ["TMK standalone headless firmware review — locked third-party notices",
             "Scope: serde, serde_json and libc direct roots; selected normal/build transitive dependencies.",
             "Actual linked Cargo archive members verified against this source inventory.",
             "No project license assigned here.", ""]
    for package in sorted(scoped, key=lambda p:(p["name"],p["version"],p["source"])):
        notice = module.source_texts(package) + module.upstream_texts(package)
        require(bool(notice), f"Missing source license/notice: {package['name']} {package['version']}")
        row = {"name":package["name"], "version":package["version"],
               "source":package["source"], "license":package.get("license"),
               "repository":package.get("repository"), "text_sha256":[]}
        lines.extend([f'{row["name"]} {row["version"]}', f'  source: {row["source"]}',
                      f'  license expression: {row["license"]}', f'  repository: {row["repository"]}'])
        for name,digest,body in notice:
            texts[digest] = body
            row["text_sha256"].append(digest)
            lines.append(f"  {name}: SHA-256 {digest}")
        row["text_sha256"]=sorted(set(row["text_sha256"]))
        inventory.append(row)
        lines.append("")
    for digest,body in sorted(texts.items()):
        lines.extend([f"----- LICENSE/NOTICE TEXT sha256:{digest} -----",body,""])
    Path(sys.argv[1]).write_text("\n".join(lines),encoding="utf-8")
    receipt={"schema":"tmk.firmware-review.notices.v1","direct_roots":sorted(DIRECT),
             "linked_archive_crates":sorted(linked),"dependency_packages":inventory,
             "unique_notice_texts":len(texts),"missing":[]}
    Path(sys.argv[2]).write_text(json.dumps(receipt,indent=2,sort_keys=True)+"\n")
    print(f"Scoped notices: {len(scoped)} crates, {len(texts)} texts, {len(linked)} linked Cargo crates, zero gaps")
    print("Linked Cargo crates:",", ".join(sorted(linked)))


if __name__ == "__main__":
    main()
