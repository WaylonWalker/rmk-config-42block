"""Offline firmware/wiring source reference, not a device passport.

The approved catalog and guide inputs are immutable bytes. No device, service,
network, storage mutation, model inference or transfer capability is present.
"""
import hashlib
import json
import os
import stat

PINS = (
    (11101, "6c200d0d8a101879060fba386b21c6f0c66cad4b8b48048f562d960dd334c733"),
    (9865, "ba162c9468a9086109c55dad77367e47594d75634903a6aef81bf2e333322d5f"),
    (12354, "1a40724ed2654d97bf8d3821f55ed5a4b9c126bb7d72346ea6f85a8a2e82487c"),
    (11873, "f8c31e0557eee142f33e6c8993106992933286041bc6d0f112ad26fc814f9164"),
)
GATES = {
    "shortblock": ("42-key", "source_matched_physical_unverified"),
    "portajohn": ("42-key", "source_matched_physical_unverified"),
    "ironhorse": (None, "no_reviewed_model_specific_guide"),
    "wyatt-macro15": ("wyatt-macro15", "source_matched_physical_unverified"),
    "tmk-sam": ("tmk-sam-rev1", "hold_population_mismatch"),
    "experimental": (None, "no_reviewed_model_specific_guide"),
}


def need(ok, reason):
    if not ok:
        raise ValueError(reason)


def read_exact(path, size):
    """Read a bounded regular file once, refusing symlinks and special files."""
    need(hasattr(os, "O_NOFOLLOW") and hasattr(os, "O_NONBLOCK"),
         "safe_local_read_unavailable")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(stream.fileno())
        need(stat.S_ISREG(before.st_mode) and before.st_size == size,
             "reference_file_shape")
        raw = stream.read(size + 1)
        after = os.fstat(stream.fileno())
        need(len(raw) == size and
             (before.st_dev, before.st_ino, before.st_size,
              before.st_mtime_ns, before.st_ctime_ns) ==
             (after.st_dev, after.st_ino, after.st_size,
              after.st_mtime_ns, after.st_ctime_ns),
             "reference_changed_during_read")
        return raw


def selected(rows, key):
    found = [row for row in rows if row["id"] == key]
    need(len(found) == 1, "reference_selection_mismatch")
    return found[0]


def _projection(model, catalog, guide, matrix, published):
    # Internal pure projection; reference() first verifies every input byte.
    need(type(model) is str and model in GATES, "explicit_model_required")
    need(guide["schema"] == "tmk-first-setup-guide-proposal-v1" and
         matrix["schema"] == "tmk-rmk-matrix-reference-v1" and
         catalog["schema_version"] == published["schema_version"] == 1 and
         guide["catalog"]["source"] == catalog["source_sha"] == published["source_sha"] and
         guide["catalog"]["release"] == catalog["release_version"] == published["release_version"] and
         guide["matrix"]["source"] == matrix["source_commit"],
         "reference_revision_mismatch")
    for rows in (guide["boards"], catalog["entries"], published["entries"]):
        need(len(rows) == 6 and {row["id"] for row in rows} == set(GATES),
             "reference_identity_set_mismatch")
    need(len(matrix["boards"]) == 3 and
         {row["id"] for row in matrix["boards"]} ==
         {key for key, status in GATES.values() if key is not None},
         "matrix_identity_set_mismatch")

    item = selected(guide["boards"], model)
    entry = selected(catalog["entries"], model)
    public = selected(published["entries"], model)
    # Site copy adds publication URLs. Never treat a URL or its presence as
    # proof of model, actual installation or a reusable flash authorization.
    need({k: v for k, v in entry.items() if k != "download_url"} ==
         {k: v for k, v in public.items() if k != "download_url"} and
         item["firmware_entry"] == model and
         item["intended_positions"] == entry["layout"]["intended_positions"] and
         item["physical_compatibility"] == "unverified" and item["flash_action"] == "none" and
         entry["test_status"]["qualified_for_production"] is False,
         "reference_disagreement")
    wire_id, status = GATES[model]
    need((item["wiring_reference_id"], item["wiring_status"]) == (wire_id, status),
         "wiring_gate_mismatch")
    wire = selected(matrix["boards"], wire_id) if wire_id is not None else None
    if wire is not None:
        need(wire["source_blob"] == item["source_blob"] and
             len(wire["positions"]) == item["intended_positions"] and
             wire["matrix_rows"] == entry["layout"]["rows"] and
             wire["matrix_columns"] == entry["layout"]["columns"],
             "matrix_reference_mismatch")
    else:
        need(item["source_blob"] is None, "unexpected_wiring_source")
    return {
        "schema": "tmk.hardware.reference.v1",
        "requested_firmware_model": model,
        "physical_model_selection": "explicit-user-required",
        "physical_model_id": None,
        "physical_model_verified": False,
        "assembly_part_number": None,
        "assembly_revision": None,
        "bom_id": None,
        "installed_firmware_revision": None,
        "expected_firmware": {
            "product": entry["product"],
            "source_revision": catalog["source_sha"],
            "release_tag": catalog["proposed_release_tag"],
            "workflow_run_id": catalog["workflow_run_id"],
            "uf2_sha256": entry["uf2"]["sha256"],
            "intended_positions": entry["layout"]["intended_positions"],
        },
        "wiring": {
            "status": status,
            "reference_id": wire_id,
            "source_revision": matrix["source_commit"] if wire is not None else None,
            "source_blob": wire["source_blob"] if wire is not None else None,
            "intended_positions": len(wire["positions"]) if wire is not None else None,
        },
        "physical_compatibility": "unverified",
        "flash_authorized": False,
    }


def reference(model, catalog, guide, matrix, published):
    """Explicit source bytes, in the PINS order; no input path or identity output."""
    need(type(model) is str and model in GATES, "explicit_model_required")
    blobs = (catalog, guide, matrix, published)
    for raw, (size, digest) in zip(blobs, PINS):
        need(type(raw) is bytes and len(raw) == size and
             hashlib.sha256(raw).hexdigest() == digest,
             "exact_reference_source_mismatch")
    return _projection(model, *(json.loads(raw) for raw in blobs))


def reference_from_files(model, catalog_path, guide_path, matrix_path, published_path):
    """Explicit local references only. Does not discover files or hardware."""
    need(type(model) is str and model in GATES, "explicit_model_required")
    paths = (catalog_path, guide_path, matrix_path, published_path)
    return reference(model, *(read_exact(path, size)
                              for path, (size, _) in zip(paths, PINS)))
