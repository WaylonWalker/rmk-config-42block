#!/usr/bin/env python3
"""Build an isolated deterministic optional archive, never publish."""
import gzip, hashlib, io, os, re, shutil, subprocess, sys, tarfile
from pathlib import Path
here=Path(__file__).resolve().parent
binary,notices,out=map(Path,sys.argv[1:4])
source=sys.argv[4]
if not re.fullmatch(r"[0-9a-f]{40}",source):raise SystemExit("Exact source commit required")
if not binary.is_file() or not notices.is_file():raise SystemExit("Built executable and notices required")
data={"tmk-tray-sni":binary.read_bytes(),"install-tray":(here/"install-tray").read_bytes(),
      "README.md":(here/"README.md").read_bytes(),"THIRD-PARTY-NOTICES.txt":notices.read_bytes(),
      "SOURCE-COMMIT":(source+"\n").encode()}
if not data["tmk-tray-sni"].startswith(b"\x7fELF") or "MISSING SOURCE LICENSE TEXT" in notices.read_text():
    # Resolved build-only missing entries are reported separately by collector;
    # optional public bundle holds if any inventory text remains missing.
    raise SystemExit("Not a native ELF or license inventory incomplete")
data["SHA256SUMS"]="".join(f"{hashlib.sha256(data[n]).hexdigest()}  {n}\n" for n in sorted(data)).encode()
out.mkdir(parents=True,exist_ok=True)
archive=out/f"tmk-tray-sni-{source[:12]}-linux-x86_64.tar.gz"
with archive.open("xb") as raw:
    with gzip.GzipFile(filename="",mode="wb",fileobj=raw,mtime=0) as gz:
        with tarfile.open(fileobj=gz,mode="w",format=tarfile.USTAR_FORMAT) as tf:
            for name,content in sorted(data.items()):
                entry=tarfile.TarInfo(name);entry.mode=0o755 if name in ("tmk-tray-sni","install-tray") else 0o644
                entry.size=len(content);entry.mtime=0;entry.uid=entry.gid=0;entry.uname=entry.gname=""
                tf.addfile(entry,io.BytesIO(content))
digest=hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_suffix(archive.suffix+".sha256").write_text(f"{digest}  {archive.name}\n")
print(archive, digest, archive.stat().st_size)
