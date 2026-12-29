"""Local, opt-in installation of the checksum-reviewed TMK agent skill.

This module performs no work on import and has no standalone CLI. The future
tmk router must obtain the embedded skill bytes and source SHA from its exact
current, checksum-verified managed release before calling install_skill.
No network, agent-settings, services, hooks, executable payloads or MCP setup.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import stat

MAX_SKILL_BYTES = 65536
_DIR_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
_FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC


class SkillInstallError(ValueError):
    def __init__(self, code: str, detail: str):
        super().__init__(detail)
        self.code = code


def _need(condition: bool, code: str, detail: str) -> None:
    if not condition:
        raise SkillInstallError(code, detail)


def _identity(info: os.stat_result) -> dict[str, int]:
    return {"dev": info.st_dev, "ino": info.st_ino, "uid": info.st_uid,
            "mode": stat.S_IMODE(info.st_mode)}


def _owned_directory(fd: int) -> os.stat_result:
    info = os.fstat(fd)
    _need(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
          and not info.st_mode & 0o022,
          "UNSAFE_DIRECTORY", "Use a user-owned directory not writable by other users.")
    return info


def _path_parts(home: str | Path, destination: str | Path) -> tuple[Path, Path, tuple[str, ...]]:
    home, dest = Path(home), Path(destination)
    _need(home.is_absolute() and home.parts[0] == "/" and len(home.parts) > 1
          and ".." not in home.parts,
          "UNSAFE_HOME", "The installer needs the current user's absolute home directory.")
    _need(dest.is_absolute() and dest.parts[0] == "/" and ".." not in dest.parts,
          "INVALID_DESTINATION", "Choose an absolute path inside your home; do not use parent traversal.")
    try:
        relative = dest.relative_to(home)
    except ValueError as exc:
        raise SkillInstallError("OUTSIDE_HOME", "Choose a destination inside your owned home.") from exc
    _need(relative.parts and relative.name == "tmk-agent",
          "INVALID_DESTINATION", "Choose the exact new tmk-agent skill directory, ending in /tmk-agent.")
    return home, dest, relative.parts


def _open_parent(home: Path, relative: tuple[str, ...]) -> tuple[int, dict[str, int], dict[str, int]]:
    # Walk directory file descriptors from /, not resolve() or symlink-following
    # traversal. Ownership/permissions are required for home and every existing
    # directory beneath it. Ancestors outside home may be owned by the OS.
    fd = os.open("/", _DIR_FLAGS)
    try:
        for name in home.parts[1:]:
            other = os.open(name, _DIR_FLAGS, dir_fd=fd)
            os.close(fd)
            fd = other
        home_identity = _identity(_owned_directory(fd))
        for name in relative[:-1]:
            other = os.open(name, _DIR_FLAGS, dir_fd=fd)
            os.close(fd)
            fd = other
            _owned_directory(fd)
        return fd, home_identity, _identity(_owned_directory(fd))
    except BaseException:
        os.close(fd)
        raise


def _same_entry(parent_fd: int, name: str, target_fd: int) -> bool:
    try:
        entry = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
        return _identity(entry) == _identity(os.fstat(target_fd))
    except OSError:
        return False


def _read_existing_skill(target_fd: int) -> bytes | None:
    try:
        fd = os.open("SKILL.md", _FILE_FLAGS, dir_fd=target_fd)
    except FileNotFoundError:
        return None
    # A symlink, FIFO, device or special file is never an existing skill.
    with os.fdopen(fd, "rb") as file:
        first = os.fstat(file.fileno())
        _need(stat.S_ISREG(first.st_mode) and first.st_uid == os.getuid()
              and not first.st_mode & 0o022 and first.st_size <= MAX_SKILL_BYTES,
              "UNSAFE_EXISTING_SKILL", "Existing SKILL.md is not a safe owned regular file.")
        content = file.read(MAX_SKILL_BYTES + 1)
        last = os.fstat(file.fileno())
        _need(len(content) <= MAX_SKILL_BYTES and _identity(first) == _identity(last)
              and first.st_size == last.st_size == len(content) and first.st_mtime_ns == last.st_mtime_ns,
              "DESTINATION_CHANGED", "Existing SKILL.md changed while it was checked.")
        entry = os.stat("SKILL.md", dir_fd=target_fd, follow_symlinks=False)
        _need(_identity(entry) == _identity(last), "DESTINATION_CHANGED", "Existing SKILL.md was replaced while checked.")
        return content


def _inspect_target(parent_fd: int, name: str, content: bytes) -> tuple[int | None, str, dict[str, int] | None]:
    try:
        target_fd = os.open(name, _DIR_FLAGS, dir_fd=parent_fd)
    except FileNotFoundError:
        return None, "create_directory_and_skill", None
    try:
        identity = _identity(_owned_directory(target_fd))
        _need(_same_entry(parent_fd, name, target_fd),
              "DESTINATION_CHANGED", "The destination directory changed while checked.")
        prior = _read_existing_skill(target_fd)
        if prior is not None:
            _need(prior == content, "SKILL_CONFLICT",
                  "A different SKILL.md already exists; it will not be replaced.")
            return target_fd, "already_installed", identity
        _need(not os.listdir(target_fd), "DIRECTORY_NOT_EMPTY",
              "The skill directory already contains other files; choose a new empty directory.")
        return target_fd, "write_skill_to_empty_directory", identity
    except BaseException:
        os.close(target_fd)
        raise


def _hash_json(value: dict) -> str:
    encoded = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii")
    return hashlib.sha256(encoded).hexdigest()


def _verify_parent(home: Path, relative: tuple[str, ...], current_fd: int, home_identity: dict) -> None:
    # Re-open the exact path immediately before publishing, including the
    # parent inode and home identity. A retained fd never follows replacement
    # symlinks. This is not intended as a security boundary against arbitrary
    # concurrent programs running as the same UID.
    fd, observed_home, observed_parent = _open_parent(home, relative)
    try:
        _need(observed_home == home_identity and observed_parent == _identity(os.fstat(current_fd)),
              "DESTINATION_CHANGED", "The confirmed home or parent directory changed.")
    finally:
        os.close(fd)


def _publish(target_fd: int, parent_fd: int, name: str, content: bytes) -> None:
    _need(_same_entry(parent_fd, name, target_fd) and not os.listdir(target_fd),
          "DESTINATION_CHANGED", "The destination stopped being the reviewed empty directory.")
    # Publish a complete file atomically with an exclusive hard link. The
    # temporary file is in the same owned directory; existing SKILL.md is
    # never replaced. Filesystems without hard-link support fail closed.
    tmp = ".tmk-skill-" + secrets.token_hex(16)
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                 0o600, dir_fd=target_fd)
    own = _identity(os.fstat(fd))
    published = False
    try:
        with os.fdopen(fd, "wb") as file:
            file.write(content)
            file.flush()
            os.fsync(file.fileno())
            entry = os.stat(tmp, dir_fd=target_fd, follow_symlinks=False)
            _need(_identity(entry) == own and _same_entry(parent_fd, name, target_fd)
                  and os.listdir(target_fd) == [tmp],
                  "DESTINATION_CHANGED", "The temporary file or destination changed before publishing.")
            # Linux linkat follows only our own still-open fd via /proc,
            # never the mutable temp filename. Exclusive destination linking
            # cannot replace a file or symlink already at SKILL.md.
            source_fd_path = f"/proc/self/fd/{file.fileno()}"
            _need(_identity(os.stat(source_fd_path)) == own,
                  "DESTINATION_CHANGED", "The temporary file descriptor identity changed.")
            os.link(source_fd_path, "SKILL.md", dst_dir_fd=target_fd, follow_symlinks=True)
            published = True
            entry = os.stat("SKILL.md", dir_fd=target_fd, follow_symlinks=False)
            _need(_identity(entry) == own and _read_existing_skill(target_fd) == content
                  and _same_entry(parent_fd, name, target_fd),
                  "INSTALL_INDETERMINATE", "A file was published but its final destination changed; inspect locally.")
    except SkillInstallError as exc:
        if published and exc.code != "INSTALL_INDETERMINATE":
            raise SkillInstallError("INSTALL_INDETERMINATE", "A skill file was linked before its final verification failed; inspect locally.") from exc
        raise
    except OSError as exc:
        # Only the new file could be affected; never remove or replace an
        # existing skill. A late failure must not be reported as no write.
        raise SkillInstallError("INSTALL_INDETERMINATE" if published else "INSTALL_REFUSED",
                                "Could not publish the skill without replacing an existing file; inspect the destination.") from exc
    finally:
        try:
            entry = os.stat(tmp, dir_fd=target_fd, follow_symlinks=False)
            if _identity(entry) == own:
                os.unlink(tmp, dir_fd=target_fd)
        except FileNotFoundError:
            pass
        except OSError:
            # A failure to remove our known temporary file is not silently a
            # clean install; caller should inspect the destination.
            raise SkillInstallError("INSTALL_INDETERMINATE", "Review the skill directory for a temporary file.")
    try:
        os.fsync(target_fd)
    except OSError as exc:
        raise SkillInstallError("INSTALL_INDETERMINATE", "The skill file was linked but directory sync was not verified.") from exc


def install_skill(*, home: str | Path, destination: str | Path, content: bytes,
                  source_version: str, source_cli_sha256: str, confirm: str | None = None) -> dict:
    """Inspect or publish only the embedded skill.

    The caller supplies bytes from its checksum-verified exact managed TMK
    package and the verified CLI hash. A SHA-256 confirmation digest binds
    that source, content and destination state. It is not human permission
    by itself: the caller must ask the user to approve the displayed exact
    plan before using confirm. No standalone execution is provided.
    """
    _need(os.getuid() == os.geteuid() and os.getuid() != 0,
          "UNSAFE_USER", "Run as the ordinary desktop user, not root or a setuid program.")
    _need(isinstance(content, bytes) and 0 < len(content) <= MAX_SKILL_BYTES
          and content.startswith(b"---\nname: tmk-agent\n"),
          "INVALID_SKILL", "The verified TMK skill is missing or invalid.")
    try:
        content.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise SkillInstallError("INVALID_SKILL", "The skill must be UTF-8 Markdown.") from exc
    _need(isinstance(source_version, str) and re.fullmatch(r"v(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)", source_version) is not None
          and isinstance(source_cli_sha256, str) and re.fullmatch(r"[0-9a-f]{64}", source_cli_sha256) is not None,
          "INVALID_SOURCE", "A verified managed package version and CLI checksum are required.")
    _need(confirm is None or (isinstance(confirm, str) and re.fullmatch(r"[0-9a-f]{64}", confirm) is not None),
          "INVALID_CONFIRMATION", "Use the exact displayed confirmation digest.")
    home_path, dest, relative = _path_parts(home, destination)
    parent_fd = None
    target_fd = None
    published = False
    try:
        parent_fd, home_identity, parent_identity = _open_parent(home_path, relative)
        target_fd, action, target_identity = _inspect_target(parent_fd, relative[-1], content)
        result = {"schema": "tmk.skill.install.v1", "destination": str(dest / "SKILL.md"),
                  "source_version": source_version, "source_cli_sha256": source_cli_sha256,
                  "content_sha256": hashlib.sha256(content).hexdigest(), "action": action}
        if action == "already_installed":
            # Identical bytes are a no-op, even if the user repeats a plan.
            return {**result, "status": "already_installed", "changed": False}
        digest = _hash_json({**result, "home": home_identity, "parent": parent_identity,
                             "target": target_identity})
        if confirm is None:
            return {**result, "status": "planned", "changed": False, "confirm_digest": digest}
        _need(secrets.compare_digest(confirm, digest), "STALE_PLAN",
              "The source, destination or directory changed; create a fresh plan and review it.")
        _verify_parent(home_path, relative, parent_fd, home_identity)
        if target_fd is None:
            # mkdir must succeed exclusively; a race to create this directory
            # is a refusal, never permission to use an unrelated target.
            os.mkdir(relative[-1], mode=0o700, dir_fd=parent_fd)
            target_fd = os.open(relative[-1], _DIR_FLAGS, dir_fd=parent_fd)
            _owned_directory(target_fd)
        _publish(target_fd, parent_fd, relative[-1], content)
        published = True
        try:
            _verify_parent(home_path, relative, parent_fd, home_identity)
        except (OSError, SkillInstallError) as exc:
            raise SkillInstallError("INSTALL_INDETERMINATE", "The skill was published but its confirmed parent changed; inspect locally.") from exc
        _need(_same_entry(parent_fd, relative[-1], target_fd), "INSTALL_INDETERMINATE",
              "The skill was published but the confirmed destination changed; inspect locally.")
        os.fsync(parent_fd)
        return {**result, "status": "installed", "changed": True}
    except OSError as exc:
        raise SkillInstallError("INSTALL_INDETERMINATE" if published else "UNSAFE_DESTINATION",
                                "The reviewed path is missing, changed, unsafe, or could not be used.") from exc
    finally:
        if target_fd is not None:
            os.close(target_fd)
        if parent_fd is not None:
            os.close(parent_fd)
