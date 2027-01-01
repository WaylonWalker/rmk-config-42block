# Windows selected read-only session laboratory

Source-only prototype based on the passive non-Linux discovery boundary. The real CLI and GUI do not import this module. No USB driver, HID device, firmware command, configuration write, owner service, or release is invoked by it. Linux owner behavior is unchanged.

The Windows account-token SID is the current user, not a user-supplied name. Impersonation and non-account SIDs are refused. Global mutex names are native SHA256 over length-framed fields, with a protected owner-only ACL. The handle must be new and non-inheritable. An existing object cannot be adopted, waited on or force-released; closing the final handle releases the reservation, including after process exit. Mutex thread ownership is deliberately not used.

For the sealed fake transport, both the exact protocol serial and exact endpoint must be reserved before claiming. Failure of either reservation releases any prior one. The selected identity must match the synthetic passive evidence before and after claim. The synthetic session drops before the locks, including on postclaim mismatch. No mutation interface is exposed.

Native runner tests cover SHA256, exact selected identity, protocol and endpoint reservation conflicts, claim failures, postclaim mismatch, repeated session release, and separate-process contention and crash release. They do not establish hardware correctness, cross-user ACL resistance or interoperability with other applications.

Production blockers: obtain an authoritative Windows physical-device/container identity and canonical endpoint mapping across interfaces, verify device protocol identity without opening an uncontrolled second session, design the actual per-user named-pipe owner protocol with peer/SID checks and compatible ownership semantics, address same-user alternate process clients and other users, implement cancellation/reconnect lifecycle, then qualify real USB and Bluetooth explicitly. Until then the CLI/GUI retain passive USB discovery only. This lab is not to be linked by default and must not imply full Windows support. macOS native runner was unavailable; no result expected or claimed.

Reference API documentation: https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createmutexw and https://learn.microsoft.com/en-us/windows/win32/api/bcrypt/nf-bcrypt-bcrypthash .
