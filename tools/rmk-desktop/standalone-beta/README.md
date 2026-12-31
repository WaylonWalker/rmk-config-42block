# Standalone SAM Rynk 0.4 guarded USB editor beta
This bundle is for temporary USB inspection and explicitly authorized ordinary-key
editing on your already-flashed SAM, on a Linux desktop with existing TMK owner
unit installed. It ships unit templates only as identity reference bytes; no
service installation, update, start, enable, or enrollment. Other owners stay in place.
Extract into a new folder and run:

    chmod +x start-workbench.sh rmk-desktop rmk-status tmk-rmk-owner owner-inspect-source
    ./start-workbench.sh

Select **Already flashed · USB inspection**, the exact detected SAM identity,
and **Inspect USB · Read-only**. Choose **Edit access**, then **Start guarded edit
session**. Fresh layout/status is verified before editing becomes available.
Select an ordinary key, **Edit this key**, choose replacement, **Check change**,
review the exact change, then confirm and hold only the physical unlock challenge
highlighted on your actual layout. No unlock or write is attempted on connection,
and no write is attempted without explicit preview/confirmation + firmware challenge.
The owner verifies the device identity, keymap capture, current action, write
readback and relock. Some protected or combo-dependent keys remain unavailable.
Disconnect ends the temporary edit session; no automatic reconnect or owner
takeover. If a write was interrupted, inspect the current keymap rather than retrying.

The launcher verifies checksums and uses absolute matching status/backend paths.
The packaged registry helper only permits read-only list/status/inspect-stale;
all service mutations are refused. The default native build does not enable
experimental first-flash transfer. This is not a production installer.
SAM firmware is physically connected under 0.4; this editing path is software
fixture-tested only and requires physical qualification. See SAM-GUARDED-USB-EDIT-BETA.md.
