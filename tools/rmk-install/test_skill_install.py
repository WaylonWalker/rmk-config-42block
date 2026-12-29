"""Isolated fixture tests for the local skill installer. No actual agent settings."""
import hashlib
import errno
import os
import stat
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import skill_install as skill

CONTENT = b"---\nname: tmk-agent\ndescription: Fixture only\n---\nRead-only test skill.\n"
VERSION = "v0.3.2"
SOURCE_SHA = "ab" * 32


@unittest.skipIf(os.getuid() == 0, "installer intentionally refuses root")
class SkillInstallTests(unittest.TestCase):
    def setUp(self):
        self.work = tempfile.TemporaryDirectory()
        self.addCleanup(self.work.cleanup)
        root = Path(self.work.name)
        self.home = root / "home with spaces"
        self.home.mkdir(mode=0o700)
        self.parent = self.home / ".config" / "agent" / "skills"
        self.parent.mkdir(parents=True, mode=0o700)
        self.dest = self.parent / "tmk-agent"
        self.outside = root / "outside"
        self.outside.mkdir(mode=0o700)

    def run_install(self, **overrides):
        args = {"home": self.home, "destination": self.dest, "content": CONTENT,
                "source_version": VERSION, "source_cli_sha256": SOURCE_SHA}
        return skill.install_skill(**(args | overrides))

    def assert_code(self, code, **overrides):
        with self.assertRaises(skill.SkillInstallError) as raised:
            self.run_install(**overrides)
        self.assertEqual(raised.exception.code, code, raised.exception)

    def test_plan_only_then_confirm_exact_and_idempotent(self):
        before = sorted(self.parent.iterdir())
        plan = self.run_install()
        self.assertEqual(plan["status"], "planned")
        self.assertEqual(plan["action"], "create_directory_and_skill")
        self.assertEqual(plan["content_sha256"], hashlib.sha256(CONTENT).hexdigest())
        self.assertFalse(plan["changed"])
        self.assertEqual(sorted(self.parent.iterdir()), before)
        self.assertFalse(self.dest.exists())
        self.assertEqual(self.run_install()["confirm_digest"], plan["confirm_digest"])
        confirmed = self.run_install(confirm=plan["confirm_digest"])
        self.assertTrue(confirmed["changed"])
        self.assertEqual(confirmed["status"], "installed")
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), CONTENT)
        self.assertEqual({p.name for p in self.dest.iterdir()}, {"SKILL.md"})
        self.assertFalse((self.dest / "SKILL.md").stat().st_mode & 0o111)
        again = self.run_install()
        self.assertEqual(again["status"], "already_installed")
        self.assertFalse(again["changed"])
        self.assertNotIn("confirm_digest", again)
        self.assertEqual(self.run_install(confirm="0" * 64)["status"], "already_installed")

    def test_existing_empty_directory_only(self):
        self.dest.mkdir(mode=0o700)
        plan = self.run_install()
        self.assertEqual(plan["action"], "write_skill_to_empty_directory")
        self.assertEqual(list(self.dest.iterdir()), [])
        self.assertEqual(self.run_install(confirm=plan["confirm_digest"])["status"], "installed")
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), CONTENT)

    def test_conflicting_file_or_unrelated_directory_refused(self):
        self.dest.mkdir(mode=0o700)
        other = self.dest / "notes.md"
        other.write_bytes(b"unrelated")
        self.assert_code("DIRECTORY_NOT_EMPTY")
        self.assertEqual(other.read_bytes(), b"unrelated")
        self.assertFalse((self.dest / "SKILL.md").exists())
        (self.dest / "SKILL.md").write_bytes(b"different user skill")
        self.assert_code("SKILL_CONFLICT")
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), b"different user skill")
        (self.dest / "SKILL.md").write_bytes(CONTENT)
        self.assertEqual(self.run_install()["status"], "already_installed")
        self.assertEqual(other.read_bytes(), b"unrelated")

    def test_wrong_confirmation_and_changed_source(self):
        plan = self.run_install()
        self.assert_code("INVALID_CONFIRMATION", confirm="not-a-digest")
        self.assert_code("STALE_PLAN", confirm="0" * 64)
        self.assert_code("STALE_PLAN", confirm=plan["confirm_digest"], content=CONTENT+b"new\n")
        self.assert_code("STALE_PLAN", confirm=plan["confirm_digest"], source_version="v0.3.3")
        self.assert_code("STALE_PLAN", confirm=plan["confirm_digest"], source_cli_sha256="de" * 32)
        self.assertFalse(self.dest.exists())

    def test_parent_or_target_replaced_after_review(self):
        plan = self.run_install()
        old = self.parent.with_name("skills-old")
        self.parent.rename(old)
        self.parent.mkdir(mode=0o700)
        self.assert_code("STALE_PLAN", confirm=plan["confirm_digest"])
        self.assertFalse(self.dest.exists())
        self.assertFalse((old / "tmk-agent").exists())
        next_plan = self.run_install()
        self.dest.mkdir(mode=0o700)
        self.assert_code("STALE_PLAN", confirm=next_plan["confirm_digest"])
        self.assertEqual(list(self.dest.iterdir()), [])

    def test_path_outside_home_and_traversal_refused(self):
        self.assert_code("OUTSIDE_HOME", destination=self.outside / "tmk-agent")
        self.assert_code("INVALID_DESTINATION", destination=self.home / ".." / "outside" / "tmk-agent")
        self.assert_code("INVALID_DESTINATION", destination=Path("relative/tmk-agent"))
        self.assert_code("INVALID_DESTINATION", destination=self.parent / "different-name")
        self.assertEqual(list(self.outside.iterdir()), [])

    def test_symlink_parent_target_and_file_refused(self):
        link = self.home / "linked"
        link.symlink_to(self.outside, target_is_directory=True)
        self.assert_code("UNSAFE_DESTINATION", destination=link / "tmk-agent")
        self.dest.symlink_to(self.outside, target_is_directory=True)
        self.assert_code("UNSAFE_DESTINATION")
        self.dest.unlink()
        self.dest.mkdir(mode=0o700)
        outside_file = self.outside / "SKILL.md"
        outside_file.write_bytes(CONTENT)
        (self.dest / "SKILL.md").symlink_to(outside_file)
        self.assert_code("UNSAFE_DESTINATION")
        self.assertEqual(outside_file.read_bytes(), CONTENT)
        self.assertTrue((self.dest / "SKILL.md").is_symlink())

    def test_world_writable_directory_and_unsafe_skill_refused(self):
        self.parent.chmod(0o777)
        self.assert_code("UNSAFE_DIRECTORY")
        self.parent.chmod(0o700)
        self.dest.mkdir(mode=0o700)
        (self.dest / "SKILL.md").write_bytes(CONTENT)
        (self.dest / "SKILL.md").chmod(0o666)
        self.assert_code("UNSAFE_EXISTING_SKILL")
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), CONTENT)

    def test_existing_new_file_race_never_overwrites(self):
        plan = self.run_install()
        actual_link = os.link
        def race(source, destination, **kwargs):
            fd = os.open("SKILL.md", os.O_WRONLY | os.O_CREAT | os.O_EXCL,
                         0o600, dir_fd=kwargs["dst_dir_fd"])
            with os.fdopen(fd, "wb") as file:
                file.write(b"new user file")
            return actual_link(source, destination, **kwargs)
        with mock.patch.object(skill.os, "link", side_effect=race):
            self.assert_code("INSTALL_REFUSED", confirm=plan["confirm_digest"])
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), b"new user file")
        self.assertEqual({p.name for p in self.dest.iterdir()}, {"SKILL.md"})

    def test_nonregular_file_missing_parent_and_symlink_home_refused(self):
        missing = self.parent / "missing" / "tmk-agent"
        self.assert_code("UNSAFE_DESTINATION", destination=missing)
        self.assertFalse(missing.parent.exists())
        link = self.home.parent / "home link"
        link.symlink_to(self.home, target_is_directory=True)
        self.assert_code("UNSAFE_DESTINATION", home=link, destination=link / ".config" / "agent" / "skills" / "tmk-agent")
        self.dest.mkdir(mode=0o700)
        os.mkfifo(self.dest / "SKILL.md", mode=0o600)
        self.assert_code("UNSAFE_EXISTING_SKILL")
        self.assertTrue(stat.S_ISFIFO((self.dest / "SKILL.md").lstat().st_mode))

    def test_late_sync_failure_is_indeterminate_not_no_write(self):
        plan = self.run_install()
        fsync = os.fsync
        def fail_directory(fd):
            if stat.S_ISDIR(os.fstat(fd).st_mode):
                raise OSError("fixture directory sync failure")
            return fsync(fd)
        with mock.patch.object(skill.os, "fsync", side_effect=fail_directory):
            self.assert_code("INSTALL_INDETERMINATE", confirm=plan["confirm_digest"])
        self.assertEqual((self.dest / "SKILL.md").read_bytes(), CONTENT)
        self.assertEqual({p.name for p in self.dest.iterdir()}, {"SKILL.md"})
        self.assertEqual(self.run_install()["status"], "already_installed")

    def test_unsupported_hard_link_fails_closed_without_fallback(self):
        plan = self.run_install()
        with mock.patch.object(skill.os, "link", side_effect=OSError(errno.EOPNOTSUPP, "fixture filesystem lacks links")):
            self.assert_code("INSTALL_REFUSED", confirm=plan["confirm_digest"])
        self.assertFalse((self.dest / "SKILL.md").exists())
        self.assertEqual(list(self.dest.iterdir()), [])

    def test_invalid_embedded_content_or_package_proof(self):
        self.assert_code("INVALID_SKILL", content=b"not the TMK skill")
        self.assert_code("INVALID_SKILL", content=CONTENT+b"\xff")
        self.assert_code("INVALID_SOURCE", source_cli_sha256="unknown")
        self.assert_code("INVALID_SOURCE", source_version="latest")
        self.assertFalse(self.dest.exists())


if __name__ == "__main__":
    unittest.main()
