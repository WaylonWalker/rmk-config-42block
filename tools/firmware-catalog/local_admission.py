"""Private local first-board evidence validator, not a transfer gate.

No CLI, hardware discovery, mounting, writes, network, credential, public
token, or existing admission change. Production supported profiles remain
EMPTY pending independent real-controller qualification. The private
adapter/fixture may supply an in-process observation, never a public file
as proof of live identity.
"""
from dataclasses import dataclass
from pathlib import Path
from hashlib import sha256
from types import ModuleType
import json
import re
import time

import preflight as p
from firmware_evidence import START,END,FAMILY,validate,digest
import first_flash_plan as flash

GUIDE_ROOT=Path(__file__).resolve().parent.parent/"rmk-desktop"/"assets"/"wiring"
GUIDE_VERIFIER=Path(__file__).resolve().parent.parent/"rmk-desktop"/"tests"/"verify_wiring_sources.py"
GUIDE_VERIFIER_SHA256="13301b509bb6cbcd01f3824ff1b2302049211b2dcf41aed80dd163da048d0298"
GUIDE_VERIFIER_SIZE=4438
MAX_AGE_SECONDS=120
GUIDED=frozenset(("shortblock","portajohn","wyatt-macro15"))
# Independently qualified immutable controller/bootloader policy records.
# No real profile is approved by this prototype. Never load user JSON into
# this tuple. The current Rust APPROVED_SPARES table remains unchanged.
REVIEWED_PROFILES=()

class Refused(ValueError):
    def __init__(self,code):super().__init__(code);self.code=code

def need(ok,code):
    if not ok:raise Refused(code)

def exact_sha(value,n=64):
    return type(value) is str and re.fullmatch("[0-9a-f]{"+str(n)+"}",value) is not None

def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False).encode()

def guide_bundle():
    # Reuse existing independently pinned source verifier and fixed paths.
    # This source-only module is not packaged or a new runtime entry point.
    try:
        raw=p.read_regular(GUIDE_VERIFIER,GUIDE_VERIFIER_SIZE,GUIDE_VERIFIER_SIZE)
        need(type(raw) is bytes and len(raw)==GUIDE_VERIFIER_SIZE
             and sha256(raw).hexdigest()==GUIDE_VERIFIER_SHA256,"wiring_reference_unavailable")
        # Compile only the pinned bytes already read; do not import by path,
        # consult a cached .pyc, or reopen the verifier between check and use.
        verifier=ModuleType("tmk_exact_wiring_source")
        verifier.__file__=str(GUIDE_VERIFIER)
        exec(compile(raw,str(GUIDE_VERIFIER),"exec",dont_inherit=True),verifier.__dict__)
        bundle={name:p.read_regular(GUIDE_ROOT/name,65536) for name in verifier.PINS}
        verifier.verify(bundle)
    except (OSError,ValueError,KeyError,ImportError,TypeError,SyntaxError):raise Refused("wiring_reference_unavailable") from None
    return (json.loads(bundle["setup-guide-proposal-v1.json"]),
            json.loads(bundle["matrix-reference.json"]),
            verifier.PINS)

@dataclass(frozen=True)
class RecoveryPin:
    model_id:str
    sha256:str
    size_bytes:int

@dataclass(frozen=True)
class Profile:
    id:str
    manufacturer:str
    controller_model:str
    pcb_revision:str
    board_id:str
    bootloader:str
    boot_model:str|None
    softdevice:str|None
    vid:str
    pid:str
    family:int
    application_start:int
    application_end:int
    models:tuple[str,...]
    docs_source_sha256:str
    qualification_sha256:str
    recovery_apps:tuple[RecoveryPin,...]=()

@dataclass(frozen=True, repr=False)
class PrivateObservation:
    # In native integration this is the exact private Volume observation from
    # trusted host code, not externally provided JSON. Fixture uses a tuple.
    public_snapshot:dict
    identity:tuple
    raw_bootloader:str
    raw_boot_model:str|None
    raw_softdevice:str|None

def profile_for(id,profiles,model):
    found=[x for x in profiles if isinstance(x,Profile) and x.id==id]
    need(len(found)==1,"controller_profile_unsupported")
    q=found[0]
    need(type(q.id) is str and 0<len(q.id)<=80
         and all(type(x) is str and 0<len(x)<=160 for x in (q.manufacturer,q.controller_model,q.pcb_revision,q.board_id,q.bootloader,q.vid,q.pid))
         and q.board_id==p.BOARD_ID and q.vid=="239a" and q.pid=="00b3"
         and type(q.family) is int and q.family==FAMILY and type(q.application_start) is int and q.application_start==START
         and type(q.application_end) is int and q.application_end==END
         and type(q.models) is tuple and len(q.models)==len(set(q.models)) and model in q.models and set(q.models)<=GUIDED
         and exact_sha(q.docs_source_sha256) and exact_sha(q.qualification_sha256)
         and type(q.recovery_apps) is tuple and all(isinstance(r,RecoveryPin) and r.model_id in q.models
             and exact_sha(r.sha256) and type(r.size_bytes) is int and 0<r.size_bytes<=2*(END-START) and r.size_bytes%512==0 for r in q.recovery_apps),
         "controller_profile_unsupported")
    return q

def model_reference(record,catalog,bundle):
    model=record.get("model_id")
    need(model in GUIDED,"model_hold_or_unsupported")
    entry=p.model_for(catalog,model)
    g,m,pins=bundle
    choices=[b for b in g["boards"] if b["id"]==model]
    need(len(choices)==1,"wiring_reference_unavailable")
    guide=choices[0]
    need(guide["wiring_status"]=="source_matched_physical_unverified" and guide["physical_compatibility"]=="unverified"
         and guide["flash_action"]=="none" and guide["firmware_entry"]==model,"wiring_reference_unavailable")
    rows=[b for b in m["boards"] if b["id"]==guide["wiring_reference_id"]]
    need(len(rows)==1,"wiring_reference_unavailable")
    board=rows[0]
    need(record.get("guide_sha256")==pins["setup-guide-proposal-v1.json"] and record.get("matrix_sha256")==pins["matrix-reference.json"]
         and record.get("wiring_source_blob")==guide["source_blob"]==board["source_blob"],"wiring_reference_unavailable")
    count=guide["intended_positions"]
    need(type(record.get("populated_positions")) is int and record["populated_positions"]==count==entry["layout"]["intended_positions"]==len(board["positions"]),
         "model_population_mismatch")
    cells=record.get("observed_cells")
    need(type(cells) is list and len(cells)==count and all(type(c) is dict and set(c)=={"row","col"}
         and type(c["row"]) is int and type(c["col"]) is int for c in cells),"model_population_mismatch")
    actual={(c["row"],c["col"]) for c in cells}
    expected={(c["row"],c["col"]) for c in board["positions"]}
    need(len(actual)==count and actual==expected,"model_population_mismatch")
    nets=record.get("checked_wire_nets")
    need(type(nets) is list and len(nets)==len(board["wire_order"]) and all(type(x) is dict and set(x)=={"net","gpio","terminal"}
         and all(type(x[k]) is str for k in x) for x in nets),"wiring_check_mismatch")
    actual={(x["net"],x["gpio"],x["terminal"]) for x in nets}
    expected={(x["net"],x["gpio"],x["terminal"]) for x in board["wire_order"]}
    need(len(actual)==len(expected) and actual==expected and record.get("manual_model_confirmed") is True
         and record.get("diode_direction_checked") is True and record.get("passive_checks_isolated") is True
         and record.get("battery_disconnected") is True,"wiring_check_mismatch")
    return entry,guide

def observation(observe,candidate,profile):
    o=observe(candidate)
    need(isinstance(o,PrivateObservation) and type(o.identity) is tuple and len(o.identity)>0
         and all(type(x) in (str,int,type(None)) for x in o.identity),"candidate_ambiguous")
    try:row,public=flash.selected_row(o.public_snapshot,candidate)
    except (ValueError,TypeError,KeyError):raise Refused("candidate_ambiguous") from None
    need(row["mount_writable"] is True and row.get("board_id")==profile.board_id
         and row.get("usb_vid")==profile.vid and row.get("usb_pid")==profile.pid
         and o.raw_bootloader==profile.bootloader and o.raw_boot_model==profile.boot_model and o.raw_softdevice==profile.softdevice,
         "controller_profile_unsupported")
    return public,o.identity

def recovery(record,path,entry,profile):
    kind=record.get("recovery_kind")
    need(kind in ("previous-working-local","reviewed-recovery-app") and record.get("recovery_entry_confirmed") is True
         and record.get("actual_controller_recovery_confirmed") is True,"recovery_missing")
    n=record.get("recovery_size_bytes");want=record.get("recovery_sha256")
    need(type(n) is int and 0<n<=2*(END-START) and n%512==0 and exact_sha(want)
         and isinstance(path,Path) and path.is_absolute() and ".." not in path.parts,"recovery_missing")
    if kind=="previous-working-local":
        # This is a USER attestation about the exact same physical keyboard,
        # never a claim the app proved which binary ran or that restore works.
        need(record.get("same_board_previously_worked") is True,"recovery_missing")
    else:
        need(record.get("same_board_previously_worked") is False
             and any(r.model_id==entry["id"] and r.sha256==want and r.size_bytes==n for r in profile.recovery_apps),
             "recovery_unknown")
    try:raw=p.read_regular(path,n,n)
    except (OSError,ValueError,TypeError):raise Refused("recovery_missing") from None
    need(type(raw) is bytes and len(raw)==n and digest(raw)==want,"file_mismatch")
    # Reuse the existing strict contiguous application-only UF2 parser. This
    # deliberately refuses other formats/maps rather than substituting a
    # permissive 'known-good' parser. Digest is the bytes user just reviewed,
    # not a claim of model-specific binary identity for previous firmware.
    shape={"uf2":{"sha256":want,"size_bytes":n,"blocks":n//512,
                  "start_address":START,"allowed_end_exclusive":END,
                  "end_exclusive":START+(n//512)*256}}
    try:validate(raw,shape)
    except (ValueError,TypeError,KeyError):raise Refused("recovery_unknown") from None
    return raw

FIELDS=frozenset(("schema","model_id","populated_positions","guide_sha256","matrix_sha256","wiring_source_blob",
    "observed_cells","checked_wire_nets","manual_model_confirmed","diode_direction_checked","passive_checks_isolated",
    "battery_disconnected","profile_id","manufacturer","controller_model","pcb_revision",
    "recovery_kind","recovery_size_bytes","recovery_sha256","recovery_entry_confirmed","actual_controller_recovery_confirmed",
    "same_board_previously_worked"))

@dataclass(frozen=True, repr=False)
class EvidenceReview:
    # Internal in-process only. No exported receipt can recreate this private
    # observation, and this object grants NO authority to call a writer.
    _record_bytes:bytes
    _candidate:str
    _public_row:str
    _identity:tuple
    _recovery_path:Path
    _recovery_bytes:bytes
    _profile:Profile
    _created:float
    _receipt_bytes:bytes
    def receipt(self):
        return json.loads(self._receipt_bytes)
    def still_current(self,record,path,observe,clock=time.monotonic):
        try:
            delta=clock()-self._created
            if not 0<=delta<=MAX_AGE_SECONDS or path!=self._recovery_path or canonical(record)!=self._record_bytes:
                return False
            before,identity=observation(observe,self._candidate,self._profile)
            if before!=self._public_row or identity!=self._identity:return False
            # Byte check only. No reopening by a future transfer based on this
            # review; that operation must independently verify fresh bytes.
            raw=p.read_regular(path,len(self._recovery_bytes),len(self._recovery_bytes))
            after,new_identity=observation(observe,self._candidate,self._profile)
            return type(raw) is bytes and raw==self._recovery_bytes and after==before and new_identity==identity and 0<=clock()-self._created<=MAX_AGE_SECONDS
        except Exception:return False

def _review(record,path,candidate,observed_snapshot,observe,profiles,clock=time.monotonic):
    # Internal test seam. No public entry point accepts profiles or observe.
    need(type(record) is dict and set(record)==FIELDS and record.get("schema")=="tmk-local-first-board-evidence.v1","invalid_record")
    need(type(candidate) is str and 0<len(candidate)<=96,"candidate_ambiguous")
    need(type(record.get("model_id")) is str and record["model_id"] in GUIDED,"model_hold_or_unsupported")
    start=clock()
    # Freeze before any callback; all attestations attributed to the user.
    need(type(record.get("observed_cells")) is list and len(record["observed_cells"])<=54 and type(record.get("checked_wire_nets")) is list and len(record["checked_wire_nets"])<=32,"invalid_record")
    try:record_bytes=canonical(record)
    except (ValueError,TypeError,RecursionError):raise Refused("invalid_record") from None
    need(len(record_bytes)<=32768,"invalid_record")
    frozen=json.loads(record_bytes)
    catalog=p.source_catalog()
    entry,guide=model_reference(frozen,catalog,guide_bundle())
    profile=profile_for(frozen.get("profile_id"),profiles,entry["id"])
    need((frozen.get("manufacturer"),frozen.get("controller_model"),frozen.get("pcb_revision"))==
         (profile.manufacturer,profile.controller_model,profile.pcb_revision),"controller_profile_unsupported")
    try:_,reviewed=flash.selected_row(observed_snapshot,candidate)
    except (ValueError,TypeError,KeyError):raise Refused("candidate_ambiguous") from None
    before,identity=observation(observe,candidate,profile)
    need(before==reviewed,"review_stale")
    raw=recovery(frozen,path,entry,profile)
    after,new_identity=observation(observe,candidate,profile)
    need(after==before and new_identity==identity and canonical(record)==record_bytes and 0<=clock()-start<=MAX_AGE_SECONDS,"review_stale")
    receipt={"schema":"tmk-local-first-board-review.v1","status":"evidence-reviewed-not-transfer-admission",
             "model_id":entry["id"],"populated_positions_user_attested":frozen["populated_positions"],
             "guide_sha256":frozen["guide_sha256"],"matrix_sha256":frozen["matrix_sha256"],"wiring_source_blob":guide["source_blob"],
             "controller_profile_id":profile.id,"controller_policy_source_sha256":profile.docs_source_sha256,
             "controller_qualification_sha256":profile.qualification_sha256,
             "candidate_id":candidate,"recovery_kind":frozen["recovery_kind"],"recovery_sha256":digest(raw),"recovery_bytes":len(raw),
             "user_attestations_only":True,"recovery_structure_verified":True,
             "actual_recovery_proven":False,"physical_wiring_verified":False,"physical_identity_continuity_proven":False,
             "transfer_authorized":False,"ready_for_confirmation":False,"beta_admitted":False,"device_writes":False,
             "reusable_authorization":False,"sam_flash_hold":True}
    return EvidenceReview(record_bytes,candidate,before,identity,path,raw,profile,start,canonical(receipt))

def validate_local_record(record,path,candidate,observed_snapshot,observe):
    """Trusted *future* native adapter only; no real controller policy yet."""
    return _review(record,path,candidate,observed_snapshot,observe,REVIEWED_PROFILES)
