# Post-release exact local nickname recovery failure fixture (not executed yet)

Source candidate 0877c7170c443bbb3f24c0831f2610ab58ffb20d passed 17 focused and
220 default native tests in run 53210231552. This companion test is separate
from the frozen current release. It qualifies the actual unmodified worker
against a disposable local registry lock, not injected production storage
or fabricated worker replies. It has not yet run; do not use it as a release
receipt before exact qualification.

Build the exact source, then run in a clean Linux test environment (Xvfb,
xdotool, ImageMagick, Tesseract, Python3/Pillow):

```sh
(cd tools/rmk-desktop && cargo +stable build --locked --release --target x86_64-unknown-linux-gnu --bin rmk-desktop)
env LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11 xvfb-run -a -s '-screen 0 1440x1000x24' \
  python3 -B tools/rmk-desktop/tests/fixtures/rename_failure_native.py \
    tools/rmk-desktop/target/x86_64-unknown-linux-gnu/release/rmk-desktop /tmp/rename-failure-proof
```

The fixture creates its own HOME, XDG config/data/cache/runtime, exact test
record, and synthetic list-only status/owner helpers. It holds the actual
private registry lock to cause the bounded worker failure. It verifies the
failed draft is visible and storage unchanged, releases the lock, confirms
there is no automatic retry, clicks the actual Retry and verifies exact
persisted record, repeats failure and clicks Cancel. It retains actual
screenshots, synthetic argv and a receipt only after all assertions pass.
No claim, service mutation, firmware operation or production configuration.
