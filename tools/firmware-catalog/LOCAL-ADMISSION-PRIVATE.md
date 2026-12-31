# Local customer first-board evidence validator — private proposal

Exact source base PR70 6aa6e88baa1f60bc035d8df7c76bda2849c6d3bf. This pure
source-only fixture is not packaged, a public CLI, an allowlist, a live
bootloader adapter or a transfer authorization. The existing Rust native
sink and empty approved-spare gate remain unchanged.

The source-pinned wiring checks require exact explicit model, complete
user-attested populated coordinates and checked wire net/GPIO/terminal set,
diode direction, passive isolated checks and battery disconnected.
Shortblock/PortaJohn/Wyatt Macro15 only have eligible guide references, not
physical qualifications. SAM, Ironhorse, legacy experimental, unknown hold.

Future reviewed policy must identify exact manufacturer/model/PCB revision,
bootloader raw metadata, USB profile and application partition/UF2 family.
The compile-time production profile set is EMPTY. Synthetic test profiles
are not real hardware facts. No user JSON is admitted as supported policy.
No runtime controller identity infers keyboard model. Existing bounds admit
only strict contiguous application-only UF2 with current pinned nRF range;
other actual valid formats/maps may conservatively refuse until reviewed.

Recovery is either previous working local firmware (actual same-board prior
working/user recovery-access attestation) or a separately reviewed exact
recovery application pin for that model/profile. Verify explicit regular
local file exact size/SHA and strict UF2 structure, not a proved backup,
restore, prior installed binary or recovery access. No recovery transfer.

Internal private observation supplied by a future trusted native adapter,
never accepted from an exported JSON file or arbitrary agent. Fixture
flattens private identity as immutable tuple; production adapter must use
the actual native Volume full private identity and fresh selection. Record,
path, recovery bytes, public selected row and private identity bound in
process, 120-second local freshness; changes require another review.
Public receipt is redacted, no path/raw serial, no transfer authority/token,
not ready for confirmation and beta not admitted. Runtime admission still
requires independently qualified real profile/spare and explicit user local
one-shot confirmation. Do not connect this module directly to writer.

Source fixture command in isolated checkout with files beside existing
test_preflight.py and first_flash_plan.py:
```sh
python3 -B tools/firmware-catalog/test_local_admission.py
```
The guide verifier itself is pinned by SHA256 and exact byte length, read as
bounded regular bytes and compiled directly from that verified buffer; no
path import or .pyc is used. Private observation and review object reprs
intentionally omit all fields; use the redacted receipt for reporting.
Tests use pinned real guide assets and verifier, current preflight/UF2
sources with synthetic raw UF2 and the fake scanner. No live hardware,
real recovery file or published capability.
