# Quick key drafts (guarded USB beta)

## Use the editor

1. Connect the intended keyboard by USB. Enter the app's explicit Edit session.
2. Select **Edit keys**. Click an ordinary key on the base layer.
3. Press the new binding and then Enter to add it to the local draft. Escape cancels the current binding capture. Repeat for other keys; the rendered keyboard and draft list change immediately, but the device has not been written.
4. Select **Review changes** once. Workbench reads the current complete keymap and shortcut table from the exact owner. Where supported it defaults to preserving the same physical shortcut positions. If keeping the original key values has a meaningful different effect, the alternate review is shown. If preservation is unavailable, there is no silent fallback.
5. Review the physical before/after diagram and shortcut effects. Select **Apply all changes**, then hold the indicated physical unlock keys. Keep the keyboard connected until the readback/relock receipt.
6. A verified receipt means each reviewed step and the complete resulting map/shortcut table matched and lock was restored in the current session. Firmware reboot persistence is not yet physically qualified.

## Scope and stop conditions

- 1–8 ordinary base-layer HID assignments, up to four affected shortcut definitions. This is not arbitrary modified chords, opaque actions, runtime layer creation, or cross-layer batch editing. Existing individually guarded layer/transparent operations are separate and have their own restrictions.
- USB exact identity-bound owner only. No read-only mutation, automatic enrollment or global key recording. Capture is only active while explicitly editing a selected key.
- Existing physical positions and original values are not interchangeable in RMK's action-based shortcut definitions. The owner checks both options against exact full-table evidence; duplicate or otherwise ambiguous triggers, unsupported indirect behavior, a protected shortcut change, new overlap, foreign capture or invalid challenge refuse the review. Even an unchanged reachable shortcut wholly contained in the unlock challenge is refused before unlock/any setter.
- Ordered writes are not atomic. The owner reads back each exact prefix and stops on an error or mismatch. The final locked readback classifies the observed prefix if possible. No automatic retry or rollback; reconnect the same keyboard and inspect before deciding on another change.
- Macros remain read-only. Pinned firmware simulation demonstrated lost release and volatile/durable divergence; host writer remains HOLD. No macro content is dumped through this flow.

## Evidence

- Exact initial qualified native quick source `fb202235d5b4df33189563c8520468661fa36ca3`, synthetic actual native + backend run [53195796862](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53195796862). Four physical clicks, four binding+Enter captures, zero previews or writes before final review; one preview and one apply per scenario (same-position overlapping shortcuts and explicit original values with newly reachable chord). 183 backend, 208 default native, 203 beta + two ignored.
- Safety fence `a57a6d6cfe71c03468b9b4fb14c4ad906139361f` exact full backend run [53197266913](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53197266913), 185 tests; full challenge-contained existing shortcut refused without unlock or setter.
- Actual synthetic native empty fork slot creation and cancel/reopen/apply/fresh readback, run [53197725448](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53197725448). Current qualified fork/sticky/Morse scope remains bounded to existing typed owner policies; no physical reboot claim.

Do not advertise the later draft restoration/practice or upper-layer routing improvements as released until their exact integrated package is verified.
