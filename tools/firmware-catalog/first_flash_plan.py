#!/usr/bin/env python3
"""Read-only first-flash review. No transfer, device claim, reset or writes."""
import argparse
import importlib.machinery
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
PACKAGED = Path(__file__).name == "tmk-first-flash-plan"


def load_source_module(name, path):
    # Both installed siblings are extensionless Python source files. Load
    # the fixed reviewed path, never a module from arbitrary PATH or cwd.
    loader = importlib.machinery.SourceFileLoader(name, str(path))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    if spec is None or spec.loader is None:
        raise ImportError("Reviewed sibling unavailable")
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    loader.exec_module(module)
    return module


if PACKAGED:
    # Normal entry is the managed router, which checks this file and all
    # firmware/scanner siblings against the installed checksum manifest.
    preflight = load_source_module("tmk_plan_preflight", HERE / "tmk-firmware")
else:
    import preflight

MAX_SNAPSHOT = 128 * 1024


def unique_object(pairs):
    value = {}
    for key, item in pairs:
        preflight.need(key not in value, "Duplicate JSON key")
        value[key] = item
    return value


def reject_constant(_value):
    raise ValueError("Invalid JSON constant")


def read_snapshot(path):
    return json.loads(preflight.read_regular(path, MAX_SNAPSHOT),
                      object_pairs_hook=unique_object, parse_constant=reject_constant)


def selected_row(snapshot, candidate_id):
    # This binds the user's reviewed public discovery row, not a physical
    # serial or transfer lease. The existing scanner owns the actual USB,
    # mount, INFO and ambiguity validation.
    preflight.need(isinstance(snapshot, dict)
                   and type(snapshot.get("schema")) is int and snapshot["schema"] == 1
                   and snapshot.get("operation") == "bootloaders"
                   and snapshot.get("status") != "refused"
                   and snapshot.get("read_only") is True
                   and snapshot.get("device_writes") is False
                   and snapshot.get("network_used") is False,
                   "Not a successful read-only discovery snapshot")
    rows = snapshot.get("candidates")
    preflight.need(isinstance(rows, list) and len(rows) <= 64
                   and all(isinstance(row, dict) for row in rows),
                   "Invalid discovery rows")
    matches = [row for row in rows if row.get("candidate_id") == candidate_id]
    preflight.need(len(matches) == 1, "Select exactly one observed candidate")
    row = matches[0]
    preflight.need(row.get("mount_identity_verified") is True
                   and row.get("usb_identity_verified") is True
                   and row.get("untrusted_metadata_redacted") is True
                   and "physical_keyboard_model" in row
                   and row["physical_keyboard_model"] is None
                   and row.get("physical_compatibility") == "unverified"
                   and row.get("flash_authorized") is False
                   and type(row.get("mount_writable")) is bool,
                   "Discovery row is not reviewable")
    # Canonical bytes avoid Python's True == 1 or 1 == 1.0 comparisons.
    # Extra/missing private or unknown fields fail comparison against the
    # freshly generated scanner row and are never echoed.
    return row, json.dumps(row, sort_keys=True, separators=(",", ":"), allow_nan=False)


def plan(model, candidate_id, file, observed_snapshot, discover, *, artifact_zip=False):
    """Use exactly the existing offline verifier and read-only live scanner.

    discover is an internal callable supplied by the source CLI (or fixture).
    No caller-supplied program, arbitrary device path or transport is used.
    """
    preflight.need(isinstance(model, str) and 0 < len(model) <= 80
                   and isinstance(candidate_id, str) and 0 < len(candidate_id) <= 96,
                   "Explicit model and candidate required")
    catalog = preflight.source_catalog()
    entry = preflight.model_for(catalog, model)
    _, observed = selected_row(observed_snapshot, candidate_id)
    _, before = selected_row(discover(), candidate_id)
    preflight.need(before == observed, "Reviewed candidate snapshot changed")
    preflight.need(type(artifact_zip) is bool, "Explicit file format required")
    verified = (preflight.local_verify_artifact(catalog, model, file) if artifact_zip
                else preflight.local_verify(catalog, model, file))
    preflight.need(verified.get("model_id") == entry["id"]
                   and verified.get("uf2_sha256") == entry["uf2"]["sha256"]
                   and verified.get("uf2_bytes") == entry["uf2"]["size_bytes"]
                   and verified.get("exact_asset_verified") is True
                   and verified.get("structure_verified") is True
                   and verified.get("flash_authorized") is False
                   and verified.get("physical_compatibility") == "unverified",
                   "Exact local asset review failed")
    archive_fields = {}
    if artifact_zip:
        preflight.need(type(verified.get("zip_bytes")) is int
                       and verified["zip_bytes"] == entry["artifact"]["zip_size_bytes"]
                       and verified.get("zip_sha256") == entry["artifact"]["zip_sha256"]
                       and all(verified.get(k) is True for k in ("exact_archive_verified","cargo_lock_verified","checksum_sidecar_verified"))
                       and all(verified.get(k) is False for k in ("extraction_performed","release_publication_verified"))
                       and verified.get("physical_model_selection") == "manual-required"
                       and verified.get("sam_flash_hold") is (model == "tmk-sam"),
                       "Exact local archive review failed")
        archive_fields = {"artifact_format":"ci-zip", "zip_sha256":verified["zip_sha256"],
                          "zip_bytes":verified["zip_bytes"], "exact_archive_verified":True,
                          "cargo_lock_verified":True, "checksum_sidecar_verified":True,
                          "extraction_performed":False,"release_publication_verified":False,
                          "sam_flash_hold":model=="tmk-sam"}
    fresh, after = selected_row(discover(), candidate_id)
    preflight.need(after == before, "Candidate snapshot changed during UF2 verification")
    return {
        **archive_fields,
        "schema": 1, "operation": "first-flash-plan",
        "status": "reviewed-read-only", "read_only": True,
        "device_writes": False, "network_used": False,
        "model_selection": "explicit-user-required",
        "model_id": entry["id"], "expected_product": entry["product"],
        "release_tag": preflight.PINNED_TAG,
        "source_revision": preflight.PINNED_REVISION,
        "uf2_sha256": verified["uf2_sha256"], "uf2_bytes": verified["uf2_bytes"],
        "exact_local_asset_verified": True, "structure_verified": True,
        "candidate_id": fresh["candidate_id"], "mount_writable": fresh["mount_writable"],
        "reviewed_bootloader_profile": "239a:00b3 / nRF52840-nicenano / FAT USB MSC",
        "selected_public_snapshot_equal": True,
        "physical_keyboard_model": None, "physical_compatibility": "unverified",
        "continuous_physical_identity_proven": False,
        "bootloader_to_runtime_identity_verified": False,
        "runtime_wiring_verified": False, "recovery_verified": False,
        "flash_authorized": False, "transfer_attempted": False,
        "reusable_authorization": False,
        "recovery_route": "Keep known-good firmware for the exact physical board. For genuine nice!nano, manufacturer recovery begins with the physical double-reset bootloader procedure; independently confirm that procedure on the actual controller or clone. No reset or transfer is performed, and no backup or restore is proved.",
        "note": "Only a transient comparison of redacted observations and exact local bytes. USB/mount identifiers may be reused; this does not select a model automatically, prove continuity or authorize any transfer.",
    }


def discovery_module():
    # In both layouts use only the fixed existing scanner source. No
    # arbitrary helper or separate USB implementation.
    path = HERE / "tmk-bootloaders" if PACKAGED else HERE.parent / "rmk-install" / "bootloader-discovery.py"
    return load_source_module("tmk_first_flash_discovery", path)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("model")
    p.add_argument("file", type=Path)
    p.add_argument("--artifact-zip", action="store_true", help="Review exact local CI ZIP in memory; no extraction or flash")
    p.add_argument("--candidate", required=True)
    p.add_argument("--observed-snapshot", required=True, type=Path)
    a = p.parse_args(argv)
    try:
        preflight.need(sys.platform.startswith("linux"), "Linux-only mounted bootloader review")
        observed = read_snapshot(a.observed_snapshot)
        scanner = discovery_module()
        result = plan(a.model, a.candidate, a.file, observed,
                      lambda: scanner.scan(scanner.LinuxProbe()), artifact_zip=a.artifact_zip)
        print(json.dumps(result, separators=(",", ":"), allow_nan=False))
        return 0
    except (OSError, ValueError, KeyError, TypeError, ImportError, RecursionError):
        print(json.dumps({"schema": 1, "operation": "first-flash-plan",
                          "status": "refused", "read_only": True,
                          "reason": "Exact local asset or reviewed candidate changed or could not be verified; no changes made",
                          "device_writes": False, "network_used": False,
                          "flash_authorized": False, "transfer_attempted": False,
                          "reusable_authorization": False}, separators=(",", ":")))
        return 1


if __name__ == "__main__":
    sys.exit(main())
