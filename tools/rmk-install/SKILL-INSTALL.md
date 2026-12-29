# TMK agent skill install (source-only integration)

The existing `tmk skill show` prints a packaged read-only skill. The pure module implements a safe local installation primitive; the unified CLI exposes it only when the exact current managed package and helper checksums are verified. No import side effects, no automatic settings or MCP.

## Explicit CLI usage

```sh
# Choose an existing personally-owned skill parent and exact child directory.
tmk skill install --dest "$HOME/.config/opencode/skills/tmk-agent" --plan
# Only after the user reviews the exact destination and content hash:
tmk skill install --dest "$HOME/.config/opencode/skills/tmk-agent" --confirm EXACT_DIGEST_FROM_PLAN
```

These commands are source-only integration and not in the public v0.3.1 package; verify the runtime schema first. The parent directory must already exist; only the final `tmk-agent` subdirectory and its regular UTF-8 `SKILL.md` may be created. Choose the directory yourself: [OpenCode's documented global skills](https://opencode.ai/docs/skills) use `$HOME/.config/opencode/skills/tmk-agent`; [Codex's personal skill example](https://developers.openai.com/cookbook/examples/codex/workflow_review/readme) uses `$HOME/.agents/skills/tmk-agent`. Neither is automatically selected. Existing identical bytes are already installed, no mutation; differing file or nonempty unrelated directory is refused, no replacement flag. Print friendly errors; no silent settings change, shell installation, auto-enrollment, agent autostart, remote downloads, or touching any device. Retain the installed skill on app uninstall unless the user separately requests removing it.

## Caller contract

`skill_install.install_skill(home=..., destination=..., content=..., source_version=..., source_cli_sha256=..., confirm=None|digest)` takes source bytes and exact checksum **from its independently verified current managed package**, not a user-supplied arbitrary file. The module has no standalone command or path that chooses the content itself. The CLI must:

1. Confirm a current owned managed package with the expected version/current lease, existing local installer verification (or factor its validation without weakening it), plus the exact `tmk` file's installed SHA256SUMS entry and regular-file owner/permissions. Reject stale/copied/tampered package. Use the actual embedded `AGENT_SKILL.encode("utf-8")`, exact version and verified CLI SHA; do not fetch or execute anything remotely. The local checksum is integrity, not a signature.
2. Pass the ordinary current user's `Path.home()`, never a caller-selected home. Require absolute explicit destination ending in `tmk-agent` inside that home. The user reviews the exact resulting SKILL.md path and content SHA, then authorizes the exact digest. Confirmation is a plan binding, not cryptographic user authorization by itself.
3. No implicit confirm flag on plan or arbitrary file replacement. Runtime schema must advertise `skill.install.plan` and `skill.install.confirm` only from the checksum-verified packaged module, not merely because its source exists. Keep `skill show` read-only / source-visible and do not claim install support in older versions.
4. Package this module as an exact checksum-covered regular file with immutable legacy archive schemas; tests should exercise installed CLI, source/tamper rejection, plan/confirm, idempotency and conflict refusal before any release. The unified router/installer integration landed in source PR57.

## Safety properties

- Uses owned directory file descriptors and O_NOFOLLOW from root through home and existing parent, rejecting path traversal, symlink directories/file, special files, unsafe group/world-writable directories, root/setuid and paths outside owned home.
- Plan never creates a directory or file. Confirmation digest covers exact managed CLI hash/version, exact skill SHA-256, exact destination, home/parent inode and target state. Reopens and revalidates before publishing. Changed package or inode requires fresh confirmation.
- Publication uses a private regular temporary file and an exclusive hard link from the still-open source descriptor (/proc/self/fd) to publish the complete file atomically without overwriting. Pre/post inode/content checks and fsync; if anything is uncertain after publishing, report indeterminate and inspect locally, never falsely claim no write.
- No security claim against arbitrary concurrent code running as the same local UID; no unrelated files read or modified; no automatic rollback or cleanup of unknown files. Filesystems without same-directory exclusive hard-link support or a usable /proc/self/fd source fail closed; no copy/overwrite fallback. Linux ext4 and tmpfs were actually tested. Btrfs, XFS, network or FUSE filesystems have not been tested here; an unsupported link is explicitly tested as a refusal, and inability to verify directory sync after publication is indeterminate. A failed publication may leave a new empty directory, safely re-reviewable.
- Content is the packaged non-executable skill Markdown only, not a script or arbitrary supplied document.

## Tests

Run `python3 -B tools/rmk-install/test_skill_install.py -v`. All 13 local tests passed with isolated temporary homes (including one with spaces); actual testing used both Linux ext4 and tmpfs. Coverage: dry plan no writes, exact confirm/idempotency, empty directory, differing file and unrelated content, wrong token/source change, replaced parent/target, outside/traversal, symlinks, FIFO/special file, permissions, missing parent, concurrent file conflict, unsupported hard link (no fallback), late sync indeterminate, invalid embedded skill/checksum. No actual installed skill/agent configuration or live device was touched. Native package CI for PR57 passed; no public release yet.
