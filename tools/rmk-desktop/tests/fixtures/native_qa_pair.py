#!/usr/bin/env python3
"""Build-only native QA pair, never an installer or a firmware package.

Seal exact ordinary Linux binaries from a clean source worktree. A fixture
retry must supply independently recorded archive and binary pins plus the
original source/tree/QA/run receipt. Extraction is limited to a fresh scratch
directory and exactly the two regular executables.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import zipfile

SCHEMA = "tmk.native-qa-pair.v1"
TARGET = "x86_64-unknown-linux-gnu"
FILES = ("rmk-desktop", "rmk-status")
RECEIPT = "RECEIPT.json"
MAX_BINARY = 32 * 1024 * 1024
MAX_ARCHIVE = 2 * MAX_BINARY + 64 * 1024
MAX_RECEIPT = 8192


def need(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def hex_pin(value, length, label):
    need(isinstance(value, str) and re.fullmatch("[0-9a-f]{%d}" % length, value) is not None,
         f"invalid {label} pin")
    return value


def context(source, tree, qa, run):
    hex_pin(source, 40, "source")
    hex_pin(tree, 40, "tree")
    hex_pin(qa, 40, "original QA")
    need(isinstance(run, str) and re.fullmatch("[1-9][0-9]{0,19}", run) is not None, "invalid original run ID")
    return {"schema": SCHEMA, "target": TARGET, "source_commit": source,
            "source_tree": tree, "qa_commit": qa, "run_id": run}


def read_regular(path: Path, limit: int):
    # No symbolic-link inputs or special files; bound allocation before read.
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        need(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= limit, f"invalid regular file: {path.name}")
        with os.fdopen(fd, "rb", closefd=False) as stream:
            data = stream.read(limit + 1)
        need(len(data) == info.st_size <= limit, f"changed file size: {path.name}")
        return data
    finally:
        os.close(fd)


def check_binary(data):
    need(64 <= len(data) <= MAX_BINARY and data[:6] == b"\x7fELF\x02\x01" and
         data[18:20] == b"\x3e\x00", "not a bounded Linux x86-64 ELF")


def receipt_for(ctx, data):
    need(set(data) == set(FILES), "unexpected product file names")
    for value in data.values():
        check_binary(value)
    return {**ctx, "files": {name: {"bytes": len(data[name]), "sha256": sha(data[name])} for name in FILES}}


def encode_receipt(receipt):
    return (json.dumps(receipt, sort_keys=True, separators=(",", ":")) + "\n").encode()


def seal_bytes(ctx, data):
    receipt = receipt_for(ctx, data)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as out:
        for name in (*FILES, RECEIPT):
            value = data[name] if name in data else encode_receipt(receipt)
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | (0o755 if name in FILES else 0o644)) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, value)
    archive = buf.getvalue()
    need(len(archive) <= MAX_ARCHIVE, "pair archive too large")
    return archive, receipt


def verify_bytes(archive, ctx, archive_sha, archive_bytes, binary_pins):
    hex_pin(archive_sha, 64, "archive SHA256")
    need(0 < archive_bytes <= MAX_ARCHIVE and len(archive) == archive_bytes and
         sha(archive) == archive_sha, "native pair archive hash or size mismatch")
    need(set(binary_pins) == set(FILES), "missing independent executable pins")
    for pin in binary_pins.values():
        hex_pin(pin, 64, "binary SHA256")
    with zipfile.ZipFile(io.BytesIO(archive)) as stream:
        infos = stream.infolist()
        need(len(infos) == len(FILES) + 1 and {item.filename for item in infos} == {*FILES, RECEIPT},
             "unexpected, missing or duplicate archive members")
        for info in infos:
            limit = MAX_RECEIPT if info.filename == RECEIPT else MAX_BINARY
            mode = (info.external_attr >> 16) & 0xffff
            expected = stat.S_IFREG | (0o644 if info.filename == RECEIPT else 0o755)
            need(info.create_system == 3 and mode == expected and not info.flag_bits & 1 and
                 not info.is_dir() and 0 < info.file_size <= limit, "unsafe archive member")
        values = {name: stream.read(name) for name in FILES}
        receipt_raw = stream.read(RECEIPT)
    expected_receipt = receipt_for(ctx, values)
    # Canonical receipt bytes prevent extra/duplicate fields and hidden content.
    need(receipt_raw == encode_receipt(expected_receipt), "native pair provenance or inventory mismatch")
    need(all(sha(values[name]) == binary_pins[name] for name in FILES), "independent executable hash mismatch")
    return values, receipt_raw


def git(path, *args):
    return subprocess.check_output(["git", "-C", str(path), *args], text=True).strip()


def check_checkout(path, commit, tree):
    need(git(path, "rev-parse", "HEAD") == commit and git(path, "rev-parse", "HEAD^{tree}") == tree,
         "source worktree does not match exact commit/tree")
    need(not git(path, "status", "--porcelain", "--untracked-files=no"), "source worktree has tracked changes")


def check_qa_parent(path, source, tree, qa):
    need(git(path, "rev-parse", "HEAD") == qa and git(path, "rev-parse", "HEAD^1") == source and
         git(path, "rev-parse", "HEAD^1^{tree}") == tree, "QA checkout first parent is not exact source")
    need(not git(path, "status", "--porcelain", "--untracked-files=no"), "QA checkout has tracked changes")


def write_new(path, data, mode=0o644):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    os.chmod(path, mode)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for command in ("seal", "verify"):
        p = sub.add_parser(command)
        for field in ("source", "tree", "qa", "run"):
            p.add_argument("--" + field, required=True)
        p.add_argument("--archive", required=True, type=Path)
        p.add_argument("--qa-checkout", required=True, type=Path)
    seal = sub.choices["seal"]
    seal.add_argument("--source-checkout", required=True, type=Path)
    seal.add_argument("--desktop", required=True, type=Path)
    seal.add_argument("--status", required=True, type=Path)
    verify = sub.choices["verify"]
    verify.add_argument("--retry-qa", required=True)
    verify.add_argument("--archive-sha", required=True)
    verify.add_argument("--archive-bytes", type=int, required=True)
    verify.add_argument("--desktop-sha", required=True)
    verify.add_argument("--status-sha", required=True)
    verify.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        ctx = context(args.source, args.tree, args.qa, args.run)
        if args.command == "seal":
            check_checkout(args.source_checkout, args.source, args.tree)
            check_qa_parent(args.qa_checkout, args.source, args.tree, args.qa)
            data = {"rmk-desktop": read_regular(args.desktop, MAX_BINARY),
                    "rmk-status": read_regular(args.status, MAX_BINARY)}
            archive, receipt = seal_bytes(ctx, data)
            write_new(args.archive, archive)
            print(json.dumps({**receipt, "archive_bytes": len(archive), "archive_sha256": sha(archive)}, sort_keys=True))
        else:
            hex_pin(args.retry_qa, 40, "retry QA")
            check_qa_parent(args.qa_checkout, args.source, args.tree, args.retry_qa)
            archive = read_regular(args.archive, MAX_ARCHIVE)
            values, receipt_raw = verify_bytes(archive, ctx, args.archive_sha, args.archive_bytes,
                {"rmk-desktop": args.desktop_sha, "rmk-status": args.status_sha})
            args.out.mkdir(mode=0o700, exist_ok=False)
            for name, value in values.items():
                write_new(args.out / name, value, 0o755)
            write_new(args.out / RECEIPT, receipt_raw, 0o644)
            print("Exact native QA pair verified into fresh scratch directory; no install or firmware.")
    except (ValueError, OSError, subprocess.SubprocessError, zipfile.BadZipFile, RuntimeError, NotImplementedError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
