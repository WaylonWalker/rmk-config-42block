#!/usr/bin/env python3
"""Assemble optional source-only factory archive from exact reviewed code.
No installation, publication, device access, firmware image, or stable paths.
"""
import argparse,gzip,hashlib,io,json,os,pathlib,re,shutil,stat,subprocess,tarfile
BASE="e154f33935f35d63500293ee8d9d25aa06f1c1d7"
BASE_TREE="3d2c4caa4862b2057c4352e9e288f56c5903a925"
HELPERS=["tmk_factory.py","tmk_factory_build.py","tmk_factory_cli.py","SKILL.md"]
TEMPLATE=["Cargo.toml","Cargo.lock","src/main.rs","build.rs","rust-toolchain.toml",".cargo/config.toml","memory.x"]
README="""# Optional TMK Factory source preview

Linux x86_64, built against glibc 2.35 or older. Python 3.11+ and a graphical
runtime are required. This separate archive is not the normal Workbench or
stable installer. It contains only the local source builder, reviewed public
template and source-only CLI. No rmk-status, owner service, USB/Bluetooth
claim, firmware transfer, UF2, automatic tool install or background compiler.

Extract into a new private folder, verify the delivered archive checksum
before extraction if supplied, then verify the individual files:

    cd tmk-factory-source-preview
    sha256sum -c SHA256SUMS
    ./tmk --version-json
    ./tmk schema --json
    ./tmk factory doctor
    ./tmk gui

Use the explicit ./tmk path in this folder. Do not replace the global tmk,
stable current release, beta launcher, services or app menu. Nothing is
installed automatically; deleting this extracted folder removes the tool
but does not delete any separately saved drafts, recipes or cache.

The GUI starts idle, creates its private ticklemykeys-factory XDG paths only
on explicit Save or Build, and asks for actual wiring/physical metadata.
It never reads or interacts with a keyboard. If you already saved a local
recovery recipe, select it with:

    ./tmk gui --recipe /absolute/path/to/recipe.json

This preselects a path only. Click Open recovery recipe and re-confirm the
actual physical wiring before Validate and Build. First build may download
locked public dependencies into the private Cargo home; use Offline mode
when you have a compatible populated cache. No toolchain installs happen
automatically. Check doctor and install missing prerequisites yourself.

The CLI supports source-only recipes and the matching local build process:

    ./tmk factory template
    TMK="$PWD/tmk"
    mkdir -p "$HOME/tmk-factory-projects"
    cd "$HOME/tmk-factory-projects"
    "$TMK" factory new my-draft.json
    "$TMK" factory seal reviewed-body.json sealed-recipe.json
    "$TMK" factory validate sealed-recipe.json --complete
    "$TMK" factory prepare sealed-recipe.json --output new-source --cache private-cache
    "$TMK" factory build new-source --cache private-cache --offline

Keep all drafts, recipes, source and cache outside the extracted tool folder.

Use actual reviewed hardware data; never assume wiring from a model name.
Private recovery recipe includes keymap and optional local geometry data,
not controller serial, private Bluetooth bonds or permission to flash.

A successful build is a local, unqualified ARM ELF receipt. It is not safe
to transfer to any keyboard, cannot authorize flash and is not a released
firmware artifact. The normal app and public installer are unchanged.
"""
def need(v,m):
    if not v:raise ValueError(m)
def sha(raw):return hashlib.sha256(raw).hexdigest()
def git(root,*args):return subprocess.check_output(["git","-C",str(root),*args])
def raw_exact(root,rel):
    p=root/rel;need(p.is_file() and not p.is_symlink() and p.resolve()==p,"Unsafe source file")
    raw=p.read_bytes();need(raw==git(root,"show",BASE+":"+rel),"Factory implementation differs from exact qualified source: "+rel);return raw
def put(root,rel,raw,mode=0o644):
    p=root/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(raw);p.chmod(mode);return p
def stage(repo,binary,output,package_commit):
    repo=pathlib.Path(repo).resolve(strict=True);binary=pathlib.Path(binary).resolve(strict=True)
    output=pathlib.Path(output);need(not output.exists() and not output.is_symlink(),"New output only");output=output.resolve()
    need(re.fullmatch(r"[0-9a-f]{40}",package_commit),"Exact package source commit required")
    head=git(repo,"rev-parse","HEAD").decode().strip()
    need(git(repo,"rev-parse",BASE+"^{tree}").decode().strip()==BASE_TREE,"Qualified factory source tree mismatch")
    if head!=package_commit:
        need(git(repo,"rev-parse","HEAD^").decode().strip()==package_commit and git(repo,"diff","--name-only",package_commit,head).decode().strip()==".github/workflows/dot-factory-standalone-package.yml","Packaging run must use exact reviewed source or workflow-only child")
    # The actual factory implementation, fonts and host Cargo lock are
    # byte-exact to qualified e154. Only isolated entrypoint/wrapper added.
    for rel in ["tools/rmk-desktop/src/factory_ui.rs","tools/rmk-desktop/src/bench.rs","tools/rmk-desktop/Cargo.lock"]:
        raw_exact(repo,rel)
    for rel in ["tools/rmk-desktop/assets/fonts/iAWriterMonoS-Regular.ttf","tools/rmk-desktop/assets/fonts/iAWriterMonoS-Bold.ttf","tools/rmk-desktop/assets/fonts/iAWriterQuattroS-Regular.ttf","tools/rmk-desktop/assets/fonts/iAWriterQuattroS-Bold.ttf"]:
        raw_exact(repo,rel)
    need(binary.is_file() and binary.stat().st_size<128*1024*1024,"Missing bounded native binary")
    b=binary.read_bytes();need(b.startswith(b"\x7fELF\x02\x01") and int.from_bytes(b[18:20],"little")==62,"Expected Linux x86_64 ELF")
    req=subprocess.check_output(["readelf","--version-info",str(binary)],text=True)
    versions=[tuple(map(int,v.split("."))) for v in re.findall(r"GLIBC_([0-9]+(?:\.[0-9]+)+)",req)]
    need(versions and max(versions)<=(2,35),"Native binary exceeds glibc 2.35 floor")
    glibc=".".join(map(str,max(versions)))
    output.mkdir(mode=0o700);pkg=output/"tmk-factory-source-preview";pkg.mkdir(mode=0o700)
    put(pkg,"tmk-factory-tool",b,0o755)
    put(pkg,"README.md",README.encode())
    for name in HELPERS:put(pkg,"factory/"+name,raw_exact(repo,"tools/tmk-factory/"+name))
    for name in TEMPLATE:put(pkg,"factory/template/"+name,raw_exact(repo,"tools/tmk-factory/template/"+name))
    files={}
    for p in sorted(pkg.rglob("*")):
        if p.is_file():
            data=p.read_bytes();files[str(p.relative_to(pkg))]={"sha256":sha(data),"bytes":len(data)}
    value={"schema":"tmk.factory-source-preview-package.v1","factory_source_commit":BASE,"factory_source_tree":BASE_TREE,
        "package_source_commit":package_commit,"package_source_tree":git(repo,"rev-parse",package_commit+"^{tree}").decode().strip(),
        "platform":"linux-x86_64","max_required_glibc":glibc,"python_minimum":"3.11",
        "flash_authority":False,"device_access":False,"stable_install_changes":False,"files":files}
    manifest=(json.dumps(value,sort_keys=True,separators=(",",":"))+"\n").encode();put(pkg,"manifest.json",manifest)
    wrapper_path="tools/tmk-factory/optional-package/factory_tmk.py"
    wrapper_raw=(repo/wrapper_path).read_bytes()
    need(wrapper_raw==git(repo,"show",package_commit+":"+wrapper_path),"Packaging launcher differs from exact reviewed source")
    wrapper=wrapper_raw.decode("utf-8")
    need(wrapper.count("__TMK_FACTORY_MANIFEST_SHA256__")==1,"Launcher manifest placeholder mismatch")
    put(pkg,"tmk",wrapper.replace("__TMK_FACTORY_MANIFEST_SHA256__",sha(manifest)).encode(),0o755)
    sums="".join(sha(p.read_bytes())+"  "+str(p.relative_to(pkg))+"\n" for p in sorted(pkg.rglob("*")) if p.is_file())
    put(pkg,"SHA256SUMS",sums.encode())
    need(len([p for p in pkg.rglob("*") if p.is_file()])==16,"Unexpected package file count")
    archive=output/"tmk-factory-source-preview.tar.gz"
    with archive.open("xb") as handle:
        with gzip.GzipFile(filename="",mode="wb",fileobj=handle,mtime=0) as compressed:
            with tarfile.open(fileobj=compressed,mode="w") as tar:
                for p in sorted(pkg.rglob("*")):
                    if not p.is_file():continue
                    data=p.read_bytes();info=tarfile.TarInfo(pkg.name+"/"+str(p.relative_to(pkg)))
                    info.size=len(data);info.mode=stat.S_IMODE(p.stat().st_mode);info.mtime=0;info.uid=0;info.gid=0
                    tar.addfile(info,io.BytesIO(data))
    digest=sha(archive.read_bytes());put(output,"ARCHIVE-SHA256",(digest+"  "+archive.name+"\n").encode())
    receipt={**value,"archive_sha256":digest,"archive_bytes":archive.stat().st_size,"package_manifest_sha256":sha(manifest),
             "package_file_count":16,"published":False}
    put(output,"package-receipt.json",(json.dumps(receipt,indent=2,sort_keys=True)+"\n").encode());print(json.dumps(receipt,sort_keys=True))
if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("--repo",required=True);p.add_argument("--binary",required=True);p.add_argument("--output",required=True);p.add_argument("--package-source",required=True)
    a=p.parse_args();stage(a.repo,a.binary,a.output,a.package_source)
