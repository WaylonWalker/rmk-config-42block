#!/usr/bin/env python3
"""Locked optional SNI dependency notices, using the reviewed native collector."""
import hashlib, importlib.util, json, sys
from pathlib import Path
collector=Path(__file__).resolve().parents[1]/"rmk-install/make-notices.py"
spec=importlib.util.spec_from_file_location("tmk_native_notices",collector)
module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
data=module.metadata("tools/tmk-tray-sni")
normal=module.normal_closure(data)
selected={node["id"] for node in data["resolve"]["nodes"]}
texts={};missing=[];normal_missing=[]
lines=["TMK optional SNI tray — locked Linux x64 third-party notices",
       "Exact Cargo metadata and shipped source licenses; no project license assigned here.",
       "Normal dependency closure identified separately from resolved build/dev only.", ""]
for p in sorted((p for p in data["packages"] if p["id"] in selected and p.get("source")),key=lambda p:(p["name"],p["version"],p["source"])):
    scope="normal" if p["id"] in normal else "build/dev"
    lines.extend([f'{p["name"]} {p["version"]} ({scope})',
        f'  source: {p["source"]}', f'  license expression: {p.get("license") or "(not declared)"}',
        f'  repository: {p.get("repository") or "(not declared)"}'])
    vcs=module.vcs_detail(p)
    if vcs:lines.append("  "+vcs)
    notice=module.source_texts(p)+module.upstream_texts(p)
    if p["name"]=="ksni" and p["version"]=="0.3.9":
        # The license filename UNLICENSE wasn't recognized by the existing
        # collector. Exact official v0.3.9 Git-tag source is pinned here.
        pinned=Path(__file__).resolve().parent/"licenses/ksni-0.3.9-UNLICENSE"
        content=pinned.read_bytes()
        # Use literal NUL in Git object header.
        gitblob=hashlib.sha1(f"blob {len(content)}".encode()+b"\x00"+content).hexdigest()
        if gitblob!="68a49daad8ff7e35068f2b7a97d643aab440eaec":raise SystemExit("Pinned ksni upstream license mismatch")
        notice.append(("pinned https://github.com/iovxw/ksni/blob/v0.3.9/UNLICENSE (Git blob "+gitblob+")",hashlib.sha256(content).hexdigest(),content.decode("utf-8")))
    if not notice:
        missing.append((p["name"],p["version"],scope))
        if scope=="normal":normal_missing.append((p["name"],p["version"]))
        lines.append("  MISSING SOURCE LICENSE TEXT")
    for name,digest,text in notice:
        texts[digest]=text;lines.append(f"  {name}: SHA-256 {digest}")
    lines.append("")
lines.append("DEDUPLICATED LICENSE/NOTICE TEXTS")
for digest,text in sorted(texts.items()):lines.extend(["",f"=== SHA-256 {digest} ===",text])
Path(sys.argv[1]).write_text("\n".join(lines),encoding="utf-8")
receipt={"normal_packages":sum(p["id"] in normal and bool(p.get("source")) for p in data["packages"]),
         "resolved_packages":sum(p["id"] in selected and bool(p.get("source")) for p in data["packages"]),
         "deduplicated_texts":len(texts),"missing":missing,"normal_missing":normal_missing}
print(json.dumps(receipt,sort_keys=True))
if normal_missing:sys.exit("Normal dependency missing its source license text")
