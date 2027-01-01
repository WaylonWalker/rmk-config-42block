#!/usr/bin/env python3
"""Verify and fetch only reviewed immutable public Linux stable packages for CI."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent
REPO = "WaylonWalker/rmk-config-42block"
BASE = "https://github.com/" + REPO + "/releases/download/"
API = "https://api.github.com/repos/" + REPO + "/"
VERSION = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
SHA = re.compile(r"[a-f0-9]{64}")
MAX_ASSET_BYTES = 64 * 1024 * 1024


def require(condition, message):
    if not condition:
        raise ValueError(message)


def version_tuple(version):
    found = VERSION.fullmatch(version)
    require(found is not None, "Expected exact stable version vMAJOR.MINOR.PATCH")
    return tuple(map(int, found.groups()))


def names(version):
    archive = f"rmk-tools-{version}-linux-x86_64.tar.gz"
    return ("install.sh", archive, archive + ".sha256", f"manifest-{version}-linux-x86_64.json")


def receipt(version):
    require(version_tuple(version) >= (0, 3, 2), "Canonical CLI requires v0.3.2 or newer")
    document = json.loads((ROOT / "public-stable-release-locks.json").read_text())
    require(document["schema"] == 1 and version in document["releases"], "Unknown immutable version receipt")
    row = document["releases"][version]
    require(type(row["release_id"]) is int and row["release_id"] > 0, "Invalid release ID")
    require(re.fullmatch("[a-f0-9]{40}", row["source_revision"]), "Invalid source SHA")
    require(set(row["assets"]) == set(names(version)), "Unexpected release assets")
    ids = set()
    for asset in row["assets"].values():
        require(set(asset) == {"id", "bytes", "sha256"}, "Unexpected asset fields")
        require(type(asset["id"]) is int and asset["id"] > 0 and asset["id"] not in ids, "Invalid asset ID")
        ids.add(asset["id"])
        require(type(asset["bytes"]) is int and 0 < asset["bytes"] <= MAX_ASSET_BYTES, "Invalid asset size")
        require(SHA.fullmatch(asset["sha256"]), "Invalid asset digest")
    return row


def get(url, max_bytes, output=None):
    # URL always assembled locally from fixed repository, validated versions,
    # numeric IDs and the fixed asset allowlist; never taken from a receipt.
    options = ["curl", "--fail", "--location", "--silent", "--show-error",
               "--proto", "=https", "--proto-redir", "=https", "--retry", "2",
               "--connect-timeout", "10", "--max-time", "90",
               "--max-filesize", str(max_bytes)]
    if output is not None:
        subprocess.run([*options, url, "-o", str(output)], check=True)
        return None
    data = subprocess.check_output([*options, url])
    require(len(data) <= max_bytes, "API response too large")
    return json.loads(data)


def verify_public_metadata(version, row):
    tag = "tmk-tools-" + version
    public = get(API + "releases/" + str(row["release_id"]), 1024 * 1024)
    require(public["id"] == row["release_id"] and public["tag_name"] == tag
            and not public["draft"] and not public["prerelease"], "Release identity changed")
    actual = {a["name"]: (a["id"], a["size"], a["digest"], a["state"]) for a in public["assets"]}
    expected = {n: (a["id"], a["bytes"], "sha256:" + a["sha256"], "uploaded")
                for n, a in row["assets"].items()}
    require(len(actual) == len(public["assets"]) and actual == expected, "Public assets changed")
    tagref = get(API + "git/ref/tags/" + tag, 64 * 1024)
    require(tagref["ref"] == "refs/tags/" + tag and tagref["object"]["type"] == "commit"
            and tagref["object"]["sha"] == row["source_revision"], "Public tag changed")


def check(version, directory):
    row = receipt(version)
    chunks = {}
    for name, locked in row["assets"].items():
        p = directory / name
        require(p.is_file() and not p.is_symlink() and p.stat().st_size == locked["bytes"], "Unexpected asset file")
        chunks[name] = p.read_bytes()
        require(hashlib.sha256(chunks[name]).hexdigest() == locked["sha256"], "Asset digest changed: " + name)
    install, archive, sidecar, manifest = names(version)
    require(chunks[sidecar] == (row["assets"][archive]["sha256"] + "  " + archive + "\n").encode(), "Invalid archive sidecar")
    metadata = json.loads(chunks[manifest])
    require(metadata["manifest_schema"] == 1 and metadata["hook_schema"] == 1 and metadata["version"] == version
            and metadata["source_revision"] == row["source_revision"]
            and metadata["release_tag"] == "tmk-tools-" + version and metadata["platform"] == "linux-x86_64"
            and metadata["archive"] == archive and metadata["archive_sha256"] == row["assets"][archive]["sha256"],
            "Invalid package manifest")
    require(("VERSION_DEFAULT=" + version + "\n").encode() in chunks[install], "Installer default mismatch")


def download(version, directory):
    row = receipt(version)
    verify_public_metadata(version, row)
    require(directory.is_dir() and not directory.is_symlink() and not any(directory.iterdir()), "Use a fresh empty directory")
    for name, locked in row["assets"].items():
        get(BASE + "tmk-tools-" + version + "/" + name, locked["bytes"], directory / name)
    check(version, directory)
    print(f"Verified actual immutable public {version}, release {row['release_id']}, all four named assets")


def main(argv):
    require(len(argv) in (3, 4), "Usage: public-release-locks.py pair OLD NEW | candidate-gate PRIOR CANDIDATE | fields VERSION | download VERSION DIR | check VERSION DIR")
    operation, version = argv[1:3]
    if operation == "candidate-gate":
        # The previous public version must have exact immutable reviewed
        # identity. The future local candidate need not be published.
        require(len(argv) == 4, "Expected one candidate version")
        receipt(version)
        print("run" if version_tuple(argv[3]) > version_tuple(version) else "skip")
        return
    if operation == "pair":
        require(len(argv) == 4 and version_tuple(version) < version_tuple(argv[3]), "Expected strictly newer target")
        receipt(version)
        receipt(argv[3])
        return
    row = receipt(version)
    install, archive, sidecar, manifest = names(version)
    if operation == "fields":
        require(len(argv) == 3, "Unexpected argument")
        print(*(row["assets"][n]["sha256"] for n in (install, archive, sidecar, manifest)), row["source_revision"])
    elif operation in ("check", "download"):
        require(len(argv) == 4, "Expected an asset directory")
        (download if operation == "download" else check)(version, Path(argv[3]))
    else:
        raise ValueError("Unknown operation")


if __name__ == "__main__":
    try:
        main(sys.argv)
    except (ValueError, OSError, KeyError, TypeError, subprocess.CalledProcessError) as exc:
        sys.exit("Public release qualification refused: " + str(exc))
