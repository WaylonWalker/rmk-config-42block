# Optional standalone Workbench beta (Rynk 0.4, Linux x86_64)
Extract into a new folder, verify SHA256SUMS, then run:

    sha256sum -c SHA256SUMS
    chmod +x start-workbench.sh rmk-desktop rmk-status tmk-rmk-owner owner-inspect-source
    ./start-workbench.sh

The exact package helper and status executable are siblings. This separate
folder does not install or replace the stable app, alter enrollment, enable
services, or flash firmware. Reference unit templates are never installed.

Read only and Edit are explicit actions for the selected physical keyboard.
When a selected managed read-only USB owner is verified as ours, the app can
offer cooperative Take control. It is not a force claim. The scoped wrapper
allows only exact inspect/take-control argument shapes delegated to the
matching helper; generic start, stop, restart, enroll, pin, or default
recovery remain unavailable. The helper verifies the original managed PID,
socket, USB identity, generation and token and asks only that owner to
yield gracefully. The temporary backend uses the matching packaged Rynk 0.4
binary; it must match the live firmware protocol and exact product/serial
before any guarded Edit can open. A mismatched firmware cannot be edited.
The original managed read-only service is restored only on verified clean
closure (its existing installed executable/configuration, not the beta
runtime); uncertainty requires explicit recheck, never force or retry.
If an older stable owner cannot provide the required fresh status, close
that keyboard's configurator yourself or use a compatible verified owner.
No blanket process termination and no other board owner is affected.

Every change still requires explicit preview, physical challenge, one
verified write and readback/relock. Only supported edits are offered. No
automatic write after disconnect. Stale selected reservation archiving still
requires explicit review. All hardware operations remain beta qualification.
See TAKE-CONTROL.md and DIRECT-EDIT-TEARDOWN.md in the archive.
