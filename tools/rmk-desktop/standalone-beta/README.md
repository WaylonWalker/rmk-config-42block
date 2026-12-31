# Standalone SAM Rynk 0.4 Workbench beta
This bundle is for temporary read-only inspection of an already-flashed SAM, on
a Linux desktop with the existing TMK owner unit installed. It ships the two existing unit templates only as read-only identity reference bytes;
it does not install, update, start, or enable services. Existing owner state stays in place.
Extract into a new folder, read this file, and run:

    chmod +x start-workbench.sh rmk-desktop rmk-status tmk-rmk-owner owner-inspect-source
    ./start-workbench.sh

Use **Already flashed · USB inspection**, select the exact detected SAM USB
device, and choose **Inspect USB · Read-only**. Close any separate configurator
using the same SAM before retrying. A selected serial already enrolled cannot be
taken over by the temporary inspector. Other board owners are left alone.
Do not select another keyboard or attempt enrollment through this beta.

The launcher verifies checksums and passes the absolute packaged status binary
path so an older installed binary is not accidentally used. The owner helper is
the matching source behind a wrapper allowing strictly read-only list/status/
inspect-stale commands only. Owner mutations are intentionally unavailable in
this bundle. The default native build does not enable experimental first-flash
transfer. It is not a production install package. No physical qualification yet.
The existing 0.3 firmware and native app remain rollback options; firmware
rollback does not restore stored settings. See RYNK04-SAM-BETA.md.
