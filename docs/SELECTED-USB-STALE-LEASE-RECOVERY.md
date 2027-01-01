# Selected USB reservation recovery — source fixture candidate
A physical SAM user's exact serial lease was stale after a previous session
closed abnormally. This is not a USB permission issue and not another board's
owner. The backend's normal lease guard removes its exact inode on normal exit;
abrupt termination can leave the socket file.
On selected USB onboarding, click **Inspect USB reservation**. No files change.
If state is stale, the app displays the exact selected product/serial and
reviewed stale condition. Explicit **Archive reviewed stale reservation** is
available only for that selection, never automatically. A second inspection
is necessary if state/token changes. After archive, scan/inspect again.
The helper validates exact single USB descriptor product/serial, refuses enrolled
serials or duplicates, derives only its hex serial lease name, holds the
existing enrollment registry lock for archive, uses private directory fd/no
symlink, mode0600/current UID socket and inode token rechecks, all kernel Unix
socket records (including non-listeners and aliases), refused connect,
RENAME_NOREPLACE and post-archive identity/kernel checks. On race restores only
if original name free; otherwise retains archive and refuses. Never delete
socket or stop/start service, never touch another serial or default status.sock.
Existing owner state/helper commands remain unchanged. Standalone helper wrapper
allows only read-only owner queries and these exact selected-lease commands.
No actual owner/device work performed by CI. Physical qualification pending.
