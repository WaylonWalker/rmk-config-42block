#!/usr/bin/env python3
"""Offline native-friendly firmware evidence. No device claims, writes, downloads, or transfer.

The repository-local catalog and exact one-shot request are reviewed source.
A separately supplied public manifest is verified byte-for-byte; its presence
does not establish current availability or any physical keyboard identity.
"""
import argparse
import json
import os
from pathlib import Path
import stat
import sys

sys.dont_write_bytecode = True
from firmware_evidence import ROOT, digest, need, read_manifest, validate

MARKER = ROOT / "release-requests/tmk-firmware-2026.12.28.1.json"
if not MARKER.exists() and not MARKER.is_symlink():
    MARKER = ROOT / "firmware-release-request.json"
PINNED_TAG = "tmk-firmware-2026.12.28.1"
PINNED_REVISION = "9ca386e2621d68d08f4c95d253207379e59290c4"
PINNED_RUN = 52408585852
PINNED_SOURCE_HASH = "6c200d0d8a101879060fba386b21c6f0c66cad4b8b48048f562d960dd334c733"
PINNED_MANIFEST_HASH = "f8c31e0557eee142f33e6c8993106992933286041bc6d0f112ad26fc814f9164"
PINNED_SUMS_HASH = "a7a19f956723c30c43ab1e6022b9939684c8c5923d0594c3ea1187189b841c0e"
BOARD_ID = "nRF52840-nicenano"


def read_regular(path, maximum, exact_size=None):
    """One read of exact local regular bytes; reject final symlinks/FIFOs."""
    fd = os.open(path, os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as f:
        info = os.fstat(f.fileno())
        need(stat.S_ISREG(info.st_mode), "Input must be a regular local file")
        need(info.st_size <= maximum, "Input exceeds reviewed size")
        if exact_size is not None:
            need(info.st_size == exact_size, "Input does not have exact reviewed size")
        data = f.read(maximum + 1)
        after = os.fstat(f.fileno())
        need(len(data) <= maximum and len(data) == info.st_size
             and (info.st_size, info.st_mtime_ns, info.st_ctime_ns)
             == (after.st_size, after.st_mtime_ns, after.st_ctime_ns),
             "Input changed during read")
        return data


def source_catalog():
    raw = read_regular(ROOT / "catalog-source.json", 65536)
    marker = json.loads(read_regular(MARKER, 4096))
    need(digest(raw) == PINNED_SOURCE_HASH and marker == {
        "schema": 1, "release_tag": PINNED_TAG,
        "approved_main_revision": "4f18bceaebf10ffed9a5d22086ba05aedf393213",
        "firmware_source_revision": PINNED_REVISION, "workflow_run_id": PINNED_RUN,
        "catalog_source_sha256": PINNED_SOURCE_HASH,
        "release_manifest_sha256": PINNED_MANIFEST_HASH,
        "sha256sums_sha256": PINNED_SUMS_HASH,
    }, "Exact reviewed source/request pin mismatch")
    # Reuse existing manifest validator, but verify the actual bytes used after
    # its read too: mutation or an unreviewed catalog cannot choose firmware.
    catalog = read_manifest()
    need(catalog == json.loads(raw) and catalog["source_sha"] == PINNED_REVISION
         and catalog["workflow_run_id"] == PINNED_RUN
         and catalog["proposed_release_tag"] == PINNED_TAG, "Invalid catalog source")
    return catalog


def expected_release(catalog):
    base = f"https://github.com/{catalog['source_repository']}/releases/download/{PINNED_TAG}"
    manifest = dict(catalog, publication_status="published-experimental", release_asset_base=base)
    manifest["entries"] = [dict(e, download_url=base + "/" + e["uf2"]["asset"]) for e in catalog["entries"]]
    raw = (json.dumps(manifest, indent=2) + "\n").encode()
    hashes = {e["uf2"]["asset"]: e["uf2"]["sha256"] for e in catalog["entries"]}
    hashes["manifest.json"] = digest(raw)
    sums = "".join(f"{sha}  {name}\n" for name, sha in sorted(hashes.items())).encode()
    need(digest(raw) == PINNED_MANIFEST_HASH and digest(sums) == PINNED_SUMS_HASH,
         "Published manifest/checksum pin mismatch")
    return manifest, raw, sums


def verify_release_files(catalog, manifest_path, sums_path):
    _, raw, sums = expected_release(catalog)
    need(read_regular(manifest_path, 65536, len(raw)) == raw, "Exact release manifest mismatch")
    need(read_regular(sums_path, 4096, len(sums)) == sums, "Exact release checksum file mismatch")
    return {"manifest_sha256": PINNED_MANIFEST_HASH, "checksum_file_sha256": PINNED_SUMS_HASH,
            "exact_local_release_metadata_verified": True, "current_remote_availability_verified": False}


def model_for(catalog, model):
    matches = [entry for entry in catalog["entries"] if entry["id"] == model]
    need(len(matches) == 1, "Select an exact catalog model ID; physical identity is not inferred")
    return matches[0]


def model_summary(catalog, entry):
    manifest, _, _ = expected_release(catalog)
    release_entry = model_for(manifest, entry["id"])
    return {**entry, "download_url": None, "expected_release_url": release_entry["download_url"],
            "physical_qualification": "unverified", "physical_model_selection": "manual-required"}


def local_verify(catalog, model, file):
    entry = model_for(catalog, model)
    uf2 = entry["uf2"]
    data = read_regular(file, uf2["size_bytes"], uf2["size_bytes"])
    validate(data, entry)
    return {"model_id": entry["id"], "expected_product": entry["product"],
            "expected_layout": entry["layout"], "uf2_sha256": uf2["sha256"],
            "uf2_bytes": len(data), "exact_asset_verified": True,
            "structure_verified": True, "physical_compatibility": "unverified",
            "flash_authorized": False}


def boot_info(raw):
    # Pinned nice!nano bootloader metadata parser follows first-flash PR30.
    # Text alone is not proof of a mounted controller, USB ID or wiring.
    values = {}
    prefixes = {"UF2 Bootloader ": "bootloader", "Board-ID:": "board_id",
                "Model:": "boot_model", "SoftDevice:": "softdevice"}
    for line in raw.decode("utf-8", errors="strict").split("\n"):
        for prefix, key in prefixes.items():
            if line.startswith(prefix):
                value = line[len(prefix):].strip()
                need(key not in values and 0 < len(value) <= 160 and value.isprintable(),
                     "Invalid or duplicate INFO_UF2 field")
                values[key] = value
    need(values.get("board_id") == BOARD_ID and bool(values.get("bootloader")),
         "Unrecognized or incomplete bootloader metadata")
    return {**values, "matches_reviewed_info_profile": True,
            "usb_identity_verified": False, "live_mount_verified": False,
            "physical_keyboard_model": None, "physical_compatibility": "unverified",
            "flash_authorized": False}


def preflight(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="command", required=True)
    sub.add_parser("catalog", help="Print the six exact reviewed firmware model records")
    model = sub.add_parser("model", help="Print one exact manually selected model")
    model.add_argument("model")
    verify = sub.add_parser("verify", help="Verify one explicitly selected local UF2")
    verify.add_argument("model")
    verify.add_argument("file", type=Path)
    release = sub.add_parser("verify-release", help="Verify exact local public manifest/checksums")
    release.add_argument("manifest", type=Path)
    release.add_argument("checksums", type=Path)
    boot = sub.add_parser("boot-info", help="Review explicit INFO_UF2.TXT metadata; not live discovery")
    boot.add_argument("file", type=Path)
    a = p.parse_args(argv)
    try:
        catalog = source_catalog()
        base = {"schema": 1, "release_tag": PINNED_TAG, "source_revision": PINNED_REVISION,
                "workflow_run_id": PINNED_RUN, "operation": a.command,
                "device_writes": False, "network_used": False}
        if a.command == "catalog":
            result = {"entries": [model_summary(catalog, e) for e in catalog["entries"]],
                      "remote_availability_verified": False}
        elif a.command == "model":
            result = model_summary(catalog, model_for(catalog, a.model))
        elif a.command == "verify":
            result = local_verify(catalog, a.model, a.file)
        elif a.command == "verify-release":
            result = verify_release_files(catalog, a.manifest, a.checksums)
        else:
            need(a.file.name == "INFO_UF2.TXT", "Select an explicit INFO_UF2.TXT file")
            result = boot_info(read_regular(a.file, 4096))
        print(json.dumps({**base, "result": result}, separators=(",", ":"), allow_nan=False))
        return 0
    except (ValueError, OSError, KeyError, TypeError) as e:
        # Do not echo local paths, arbitrary controller metadata or IDs.
        print(json.dumps({"schema": 1, "operation": a.command, "status": "refused",
                          "reason": "Local read or exact reviewed verification failed; no changes made",
                          "device_writes": False, "network_used": False}, separators=(",", ":")))
        return 1


if __name__ == "__main__":
    sys.exit(preflight())
