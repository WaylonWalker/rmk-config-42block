# Exact native visual QA pair (test-only)

A fixture that fails because a real window moved, a text label wraps or an OCR
crop is too broad must not cost another Rust build. It also must not turn a
failed runtime assertion into a pass.

Use this recipe for isolated **ordinary native Linux x86-64** UI qualification.
The release package gate remains separately authoritative. No firmware, source
mutation, installer, service, USB, BLE, or device permission is included.

## Build once, against the actual source tree

Pin the source commit and its tree, and make the QA child the checkout with the
source as its **first parent**. The QA child may contain workflows/fixture
repairs. Build in a detached worktree of the *source*, not the QA child, so even
an accidentally referenced fixture file cannot alter production bytes. Keep
target directories in the normal cache locations if desired.

```bash
set -euo pipefail
test "$(git rev-parse HEAD^1)" = "$SOURCE_COMMIT"
test "$(git rev-parse HEAD^1^{tree})" = "$SOURCE_TREE"
QA_COMMIT=$(git rev-parse HEAD)
source_dir="$RUNNER_TEMP/native-source"
git worktree add --detach "$source_dir" "$SOURCE_COMMIT"
test "$(git -C "$source_dir" rev-parse HEAD^{tree})" = "$SOURCE_TREE"
gui_target="$GITHUB_WORKSPACE/tools/rmk-desktop/target"
status_target="$GITHUB_WORKSPACE/tools/rmk-status/target"
(cd "$source_dir/tools/rmk-desktop"; CARGO_TARGET_DIR="$gui_target" cargo +stable test --locked --release --target x86_64-unknown-linux-gnu; CARGO_TARGET_DIR="$gui_target" cargo +stable build --locked --release --target x86_64-unknown-linux-gnu --bin rmk-desktop)
(cd "$source_dir/tools/rmk-status"; CARGO_TARGET_DIR="$status_target" cargo +stable test --locked --release --target x86_64-unknown-linux-gnu; CARGO_TARGET_DIR="$status_target" cargo +stable build --locked --release --target x86_64-unknown-linux-gnu)
gui="$gui_target/x86_64-unknown-linux-gnu/release/rmk-desktop"
status="$status_target/x86_64-unknown-linux-gnu/release/rmk-status"
pair="$RUNNER_TEMP/native-qa-pair"
mkdir "$pair"
python3 -B tools/rmk-desktop/tests/fixtures/native_qa_pair.py seal \
  --source "$SOURCE_COMMIT" --tree "$SOURCE_TREE" \
  --qa "$QA_COMMIT" --run "$GITHUB_RUN_ID" \
  --source-checkout "$source_dir" --qa-checkout "$GITHUB_WORKSPACE" \
  --desktop "$gui" --status "$status" --archive "$pair/native-qa-pair.zip" \
  > "$pair/RECEIPT-OUTER.json"
cat "$pair/RECEIPT-OUTER.json"
sha256sum "$gui" "$status" > "$RUNNER_TEMP/product.sha256"
```

Use the configured native prerequisites and pinned toolchain/cache before this
step. The helper checks both source and QA checkout provenance and tracked
cleanliness. The command invocation is the build provenance: archive validation
checks bounded Linux x86-64 ELF identities and exact hashes, not the semantics of
arbitrary compiled executables. Only a reviewed build job may create a pair.

Upload the two-file directory independently of the fixture result. Do not add
this artifact to a release or package it with firmware:

```yaml
- name: Seal exact ordinary native QA pair
  id: seal_pair
  run: |
    # Exact source-worktree build and seal commands above.
- uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02
  if: always() && steps.seal_pair.outcome == 'success'
  with:
    name: exact-native-qa-pair
    path: ${{ runner.temp }}/native-qa-pair/
    if-no-files-found: error
- name: Actual fixture
  run: |
    # Each synthetic fixture gets its own HOME/XDG_RUNTIME_DIR, Xvfb and mock owner.
    # Run the exact built GUI and status pair, record all actual images/events.
    # Verify the original binary hashes after all fixtures, even if one fails.
```

There must still be a separate always-run screenshot/event seal, even on an
actual fixture failure. Test units, production build and every required actual
fixture retain independent status. The pair contains just the two executables
and canonical internal receipt; the outer JSON records the pair bytes/SHA.

## Retest only the failed fixture on the same exact binaries

First inspect the sealed failed PNG, logs and owner events. Classify a measured
locator/setup mismatch separately from a production defect. A runtime defect
requires a changed source commit, new build and requalification. Never retry a
potentially irreversible owner setter to make a test pass.

A fixture-only QA child must have the same original production source as its
first parent; retain the original failed logs. Set exact independent pins from
the verified original build and Actions artifact metadata, not from the new
test's output:

- original run ID, QA commit, source commit, source tree;
- exact numeric GitHub artifact ID, outer ZIP digest, outer ZIP size;
- inner `native-qa-pair.zip` byte count and SHA, individual GUI/status SHA;
- exact required original/supplemental fixture names.

Use a read-only repository token (`permissions: contents: read, actions: read`).
Verify original artifact metadata before downloading, and verify the entire
outer ZIP against those prior pins. The example uses the runner's authenticated
GitHub CLI; it must never print its access token or signed download URLs.

```bash
set -euo pipefail
test "$(git rev-parse HEAD^1)" = "$SOURCE_COMMIT"
test "$(git rev-parse HEAD^1^{tree})" = "$SOURCE_TREE"
retry_qa=$(git rev-parse HEAD)
gh api "/repos/$GITHUB_REPOSITORY/actions/artifacts/$PAIR_ARTIFACT_ID" |
  jq -e --arg name exact-native-qa-pair --argjson id "$PAIR_ARTIFACT_ID" --argjson run "$ORIGINAL_RUN" \
    --arg head "$ORIGINAL_QA" --arg digest "sha256:$OUTER_SHA" \
    --argjson bytes "$OUTER_BYTES" \
    '.id==$id and .name==$name and .workflow_run.id==$run and .workflow_run.head_sha==$head and .digest==$digest and .size_in_bytes==$bytes and .expired==false'
gh api "/repos/$GITHUB_REPOSITORY/actions/artifacts/$PAIR_ARTIFACT_ID/zip" > "$RUNNER_TEMP/native-pair-outer.zip"
test "$(wc -c < "$RUNNER_TEMP/native-pair-outer.zip")" = "$OUTER_BYTES"
printf '%s  %s\n' "$OUTER_SHA" "$RUNNER_TEMP/native-pair-outer.zip" | sha256sum -c -
python3 - "$RUNNER_TEMP/native-pair-outer.zip" "$RUNNER_TEMP/native-qa-pair.zip" <<'PY'
import pathlib,sys,zipfile
source,dest=map(pathlib.Path,sys.argv[1:])
with zipfile.ZipFile(source) as archive:
    names=archive.namelist()
    assert len(names)==2 and set(names)=={"native-qa-pair.zip","RECEIPT-OUTER.json"}
    entry=archive.getinfo("native-qa-pair.zip")
    assert not entry.is_dir() and 0<entry.file_size<=64*1024*1024+64*1024
    with dest.open("xb") as out: out.write(archive.read(entry))
PY
python3 -B tools/rmk-desktop/tests/fixtures/native_qa_pair.py verify \
  --source "$SOURCE_COMMIT" --tree "$SOURCE_TREE" \
  --qa "$ORIGINAL_QA" --run "$ORIGINAL_RUN" --retry-qa "$retry_qa" \
  --qa-checkout "$GITHUB_WORKSPACE" \
  --archive "$RUNNER_TEMP/native-qa-pair.zip" \
  --archive-sha "$PAIR_SHA" --archive-bytes "$PAIR_BYTES" \
  --desktop-sha "$DESKTOP_SHA" --status-sha "$STATUS_SHA" \
  --out "$RUNNER_TEMP/verified-native-pair"
```

Run only the exact previously failed fixture using the verified paths, but keep
all of its original assertions. For example, a measured screenshot crop may
replace an OCR region, but not skip a positive user action, owner trace,
focus-loss assertion, or no-write guarantee. Reconfirm the two binary hashes
after the retry, including on failure, and seal a new durable proof containing
both original and retry QA/run IDs, original archive and executable hashes,
the screenshot/event evidence, and exact fixture name. Record the relationship
to the original failed scope; all other passed source-specific scopes remain
unchanged. Do not run a retry artifact through a public publisher.

## Unit tests

```sh
cd tools/rmk-desktop/tests/fixtures
python3 -B -m unittest -v test_native_qa_pair
```

The pure byte-level tests cover deterministic archives and reject changed
source pins, archive size/digest, changed executables even with an internally
consistent receipt, extra/duplicate/missing/traversal/symlink entries, bad ELF
or truncated ZIP. The CI integration must additionally exercise seal and verify
with actual ordinary binaries and real clean Git checkouts. This recipe does not
claim a measured speedup until that paired CI comparison runs.
