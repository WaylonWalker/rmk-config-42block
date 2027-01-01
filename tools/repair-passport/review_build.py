"""Reviewed offline build plan and artifact verification. Corrected build admission is HOLD."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import repair_passport as rp

TREE="84b1e87743c702a7718fd11cc467b8c9f2343109"
BUILD_INPUTS={
    ".cargo/config.toml":"7a5a445554d6781392c13ecdbd4b2137000bd4d7",
    "build.rs":"0b00ecfbe51fef9450d80084362c2562c9121254",
    "docs/RYNK04-SAM-BETA.md":"7eb2ca8e52f5d8f4fae75026e496c50942e0fcc2",
    "memory.x":"c503f9ea6420e0ff156ed881320407ba4a326e75",
    "scripts/build.sh":"dfbeca6e08613a683875cb0a0b1c2ad197f9c0ca",
    "scripts/uf2.py":"4717157494a78b71e4b2e9b25c4e0bb18b84c8e5",
    "scripts/validate.py":"9bbbd8640feaa2a6709c64643f947c1646f23aa2",
    "scripts/validate_tmk_sam.py":"c0fdfb74e033b4212051abc703c388ece77b7de0",
    "scripts/verify_rynk04_sam_beta.py":"9b13eb1da3269aef085fe56c368895ed033e06a3",
    "scripts/verify_tmk_sam_compiled_layout.py":"6fe882e6b51035e79dfc462cdcef2c781f4804aa",
    "source/tmk-sam-port-audit.json":"6b23331108ba8cd8881b289e852744f550bac778",
    "source/tmk-sam.conf":"c78d2f3c3893db1cd796d107bccb6038b045bbc8",
    "source/tmk-sam.json":"893d1ab4cc57ee9134d7c0552182ce943e406593",
    "source/tmk-sam.keymap":"f438a101fc6f42598378cc640ce8e569443459c7",
    "source/tmk-sam.overlay":"b726c643f8d80f5674d26ce7d715315097af0d5a",
    "src/main.rs":"15f9fdfd97e8b7eecced38ec63ca9ebbfd0fb020",
}
ROLLBACK={
    "edb9d36a75b4b80d28f3e17a2f5c0cae4af62007d9736f35228c08cfba64192a":
        {"model":"tmk-sam","protocol":"0.4","bytes":790528,"source":rp.BASE,"run":53046211304},
    "ef0d350655736d2add74cd1e5346119729d784398bd256ca9f145f479f136068":
        {"model":"tmk-sam","protocol":"0.3","bytes":None,"source":None,"run":None},
}
BLOCKER="original_overlay_validator_rejects_corrected_pin_map"
BINARY_LIMIT=0xA0000-0x1000
UF2_LIMIT=2*((BINARY_LIMIT+255)//256)*256

def command(args, cwd, timeout):
    # Fixed executable and fixed caller-authored arguments only. Never invoke
    # cargo, build.sh, a shell, or any command from the passport.
    p=subprocess.run(args,cwd=cwd,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                     timeout=timeout,check=False,env={"PATH":os.defpath,"LC_ALL":"C","GIT_CONFIG_NOSYSTEM":"1",
                     "GIT_CONFIG_GLOBAL":os.devnull,"GIT_OPTIONAL_LOCKS":"0","GIT_TERMINAL_PROMPT":"0"})
    rp.require(p.returncode==0,"pinned_read_only_check_failed")
    return p.stdout.decode("utf-8")

def check_source(root, runner=command):
    root=root.resolve()
    git=shutil.which("git",path=os.defpath)
    rp.require(git is not None,"git_unavailable")
    base=[git,"-c","core.fsmonitor=false","-c","core.untrackedCache=false"]
    rp.require(runner(base+["rev-parse","HEAD^{commit}"],root,10).strip()==rp.BASE,"base_commit_mismatch")
    rp.require(runner(base+["rev-parse","HEAD^{tree}"],root,10).strip()==TREE,"base_tree_mismatch")
    rp.require(runner(base+["status","--porcelain=v1","--untracked-files=all","--ignored=matching"],root,20)=="",
               "source_checkout_not_clean")
    hashes={}
    for path, expected in BUILD_INPUTS.items():
        raw=rp.read_regular(root/path,2*1024*1024)
        rp.require(rp.git_blob(raw)==expected,"pinned_build_input_mismatch")
        hashes[path]=hashlib.sha256(raw).hexdigest()
    # Actual pinned default overlay validator on UNMODIFIED baseline only. Its
    # original physical-source equality is not relaxed or monkeypatched.
    _,base_hashes=rp.verified_base(root)
    out=runner([sys.executable,"-I","-B",str(root/"scripts/validate_tmk_sam.py"),
                str(root/"variants/tmk-sam.toml")],root,30)
    rp.require(out.startswith("PASS: source-pinned SAM"),"baseline_validator_missing_evidence")
    return {**hashes,**base_hashes}

def _rollback(raw,packet):
    sha=hashlib.sha256(raw).hexdigest()
    rp.require(sha==packet["body"]["rollback"]["firmware_sha256"],"rollback_firmware_digest_mismatch")
    known=ROLLBACK.get(sha)
    rp.require(known is not None,"unknown_sam_rollback_identity")
    rp.require(known["bytes"] is None or known["bytes"]==len(raw),"rollback_size_mismatch")
    return {"sha256":sha,**known,"settings_restore_verified":False}

def review(packet,root,rollback_path,runner=command):
    hashes=check_source(root,runner)
    rp.verify(packet,root)
    rollback=_rollback(rp.read_regular(rollback_path,16*1024*1024),packet)
    staged=rp.stage(packet,root,rollback_path)
    # The portable digest excludes ephemeral absolute paths and is the same
    # for equivalent review inputs. It is integrity, not identity/signature.
    s=staged["receipt"]
    rp.require(s["rollback_uf2_sha256"]==rollback["sha256"],"rollback_changed_during_review")
    plan={"schema":"tmk.repair.build-review.v1","source_commit":rp.BASE,"source_tree":TREE,
          "source_sha256":hashes,"passport_sha256":s["passport_sha256"],
          "config_sha256":s["config_sha256"],"correction":s["correction"],"rollback":rollback,
          "original_baseline_validation":"PASS","build_entrypoint":"scripts/build.sh tmk-sam",
          "corrected_build_admission":"HOLD","blocker":BLOCKER,
          "future_offline_args":["cargo","build","--offline","--locked","--release",
                                 "--target","thumbv7em-none-eabihf","--target-dir","<private-stage>/target"],
          "future_offline_env":{"CARGO_NET_OFFLINE":"true","KEYBOARD_TOML_PATH":"<private-stage>/keyboard.toml"},
          "execution":"NOT_EXECUTED","flash_authorized":False}
    result={"plan":plan,"review_sha256":rp.digest(plan),"stage_dir":staged["stage_dir"]}
    (Path(staged["stage_dir"])/"build-review.json").write_bytes(rp.canonical(result)+b"\n")
    return result

def verify_candidate(packet, root, rollback_path, review_sha, config_path, binary_path, uf2_path, runner=command):
    # The independently supplied candidate can be checked for layout,
    # containment/identity and internal byte consistency. It does not prove
    # which exact pin declarations cargo built into it.
    rp.sha256(review_sha)
    info=review(packet,root,rollback_path,runner)
    try:
        rp.require(review_sha==info["review_sha256"],"review_digest_mismatch")
        config=rp.read_regular(config_path, rp.MAX)
        expected=rp.read_regular(Path(info["stage_dir"])/"keyboard.toml",rp.MAX)
        rp.require(config==expected,"candidate_config_mismatch")
        binary=rp.read_regular(binary_path,BINARY_LIMIT)
        uf2=rp.read_regular(uf2_path,UF2_LIMIT)
        rp.require(b"tmk-sam" in binary and b"42block-RMK" not in binary,"candidate_product_identity_mismatch")
        # Use exact pinned baseline verifier scripts on copies of the exact
        # reviewed bytes. Neither candidate binary nor UF2 is executed.
        with tempfile.TemporaryDirectory(prefix="tmk-verify-repair-") as tmp:
            p=Path(tmp)
            (p/"candidate.bin").write_bytes(binary)
            (p/"candidate.uf2").write_bytes(uf2)
            layout=runner([sys.executable,"-I","-B",str(root.resolve()/"scripts/verify_tmk_sam_compiled_layout.py"),
                           str(p/"candidate.bin")],root.resolve(),60)
            rp.require(layout.startswith("PASS: decoded exact compiled Rynk layout"),"compiled_layout_evidence_missing")
            out=runner([sys.executable,"-I","-B",str(root.resolve()/"scripts/verify_rynk04_sam_beta.py"),
                        str(p/"candidate.uf2"),str(p/"candidate.bin")],root.resolve(),30)
            contain=json.loads(out)
            rp.require(contain["sha256"]==hashlib.sha256(uf2).hexdigest()
                       and contain["application_bytes"]==len(binary) and contain["bytes"]==len(uf2)
                       and contain["hardware_qualification"]=="HOLD","containment_receipt_mismatch")
        return {"schema":"tmk.repair.artifact-verification.v1","review_sha256":review_sha,
                "config_sha256":hashlib.sha256(config).hexdigest(),
                "binary_sha256":hashlib.sha256(binary).hexdigest(),"uf2_sha256":hashlib.sha256(uf2).hexdigest(),
                "compiled_layout":"PASS","containment":contain,"source_to_binary_provenance":"UNPROVEN",
                "compiled_gpio_map":"UNPROVEN","physical_qualification":"HOLD",
                "build_executed":False,"release_authorized":False,"flash_authorized":False}
    finally:
        shutil.rmtree(info["stage_dir"])

def main():
    a=argparse.ArgumentParser(description=__doc__)
    a.add_argument("--source-root",type=Path,required=True)
    commands=a.add_subparsers(dest="action",required=True)
    for name in ("review","verify"):
        b=commands.add_parser(name)
        b.add_argument("passport",type=Path)
        b.add_argument("--rollback-uf2",type=Path,required=True)
        if name=="verify":
            b.add_argument("--review-sha256",required=True)
            b.add_argument("--config",type=Path,required=True)
            b.add_argument("--binary",type=Path,required=True)
            b.add_argument("--uf2",type=Path,required=True)
    # No build action: the production guard rejects repaired pin maps. No
    # command or confirmation token from an untrusted JSON can unlock it.
    args=a.parse_args()
    try:
        packet=rp.parse(rp.read_regular(args.passport,rp.MAX))
        if args.action=="review":
            output=review(packet,args.source_root,args.rollback_uf2)
        else:
            output=verify_candidate(packet,args.source_root,args.rollback_uf2,args.review_sha256,
                                    args.config,args.binary,args.uf2)
        print(rp.canonical(output).decode())
        return 0
    except (rp.Invalid,ValueError,TypeError,KeyError,OSError,subprocess.TimeoutExpired) as e:
        print(rp.canonical({"valid":False,"error":str(e) if isinstance(e,rp.Invalid) else "review_or_verification_failed",
                            "flash_authorized":False,"build_executed":False}).decode())
        return 2

if __name__=="__main__":
    sys.exit(main())
