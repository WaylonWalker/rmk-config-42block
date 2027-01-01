"""Build-only packaging from exact native CI artifact. No publish or installer."""
import hashlib, io, json, os, pathlib, re, struct, subprocess, sys, zipfile
ROOT = pathlib.Path.cwd()
SOURCE = "6ecce1c16d7d35252b040dc2979f22c8b454ca93"
STATUS_SOURCE = "ebf947c7ea996f0a628a402a3e5f3526bd1ec902"
RUN = 53183436801
ARTIFACT = "tmk-workbench-b7-windows-x86_64-probe-only"
PACKAGE = f"tmk-workbench-wgpu-passive-preview-windows-x86_64-{SOURCE[:12]}"
SHA = lambda b: hashlib.sha256(b).hexdigest()
def api(path):
    return subprocess.check_output(["gh","api",f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"])
def api_json(path): return json.loads(api(path))

def prepare():
    # Exact prior research run and receipt are verified; the actual GUI binary
    # is rebuilt from unchanged qualified source and re-tested on this runner.
    gate=api_json("actions/runs/53186952664")
    assert gate["head_sha"]==SOURCE and gate["conclusion"]=="success"
    proof=api("actions/artifacts/18420896638/zip")
    assert SHA(proof)=="858d337a70bf55c03a28e5ce50710626e69b46e7df687eeebf5a0934ab2f4073"
    zp=zipfile.ZipFile(io.BytesIO(proof))
    receipt_names=[n for n in zp.namelist() if n.endswith("/RENDERER-PROOF.json")]
    assert len(receipt_names)==1
    prior=json.loads(zp.read(receipt_names[0]))
    assert prior["source"]==SOURCE and prior["same_runner_warp_idle_delta"]["cpu_percent_after"]<5
    run=api_json(f"actions/runs/{RUN}")
    assert run["head_sha"]==STATUS_SOURCE and run["conclusion"]=="success"
    data=api("actions/artifacts/18417879764/zip")
    assert SHA(data)=="582bf7e9aa135101b1b31ca18f1ea48c4a7353fc50bca0678cafc97147706e90"
    z=zipfile.ZipFile(io.BytesIO(data))
    assert z.read("SOURCE-COMMIT").decode().strip()==STATUS_SOURCE
    status=z.read("rmk-status.exe")
    assert SHA(status)=="9b7c9cadc17c3817f359bb739041046dddfcb493fb90c8a27ea27adbc272d188"
    gui=(ROOT/"tools/rmk-desktop/target/x86_64-pc-windows-msvc/release/rmk-desktop.exe").read_bytes()
    out=ROOT/"portable-preview";out.mkdir()
    (out/"rmk-status.exe").write_bytes(status)
    (out/"rmk-desktop.exe").write_bytes(gui)
    (out/"SOURCE-COMMIT").write_text(SOURCE+"\n")
    (out/"PRIOR-RENDERER-PROOF.json").write_text(json.dumps(prior,indent=2)+"\n")
    (out/"ORIGINAL-BUILD.json").write_text(json.dumps({"gui_source":SOURCE,"status_source":STATUS_SOURCE,"status_run":RUN,"status_artifact":18417879764,"status_artifact_sha256":SHA(data),"prior_renderer_run":53186952664,"prior_renderer_artifact":18420896638,"prior_renderer_artifact_sha256":SHA(proof),"rebuilt_gui_sha256":SHA(gui),"status_exe_sha256":SHA(status)},indent=2)+"\n")

def imports(path):
    b=path.read_bytes()
    def u16(o):return struct.unpack_from("<H",b,o)[0]
    def u32(o):return struct.unpack_from("<I",b,o)[0]
    assert b[:2]==b"MZ"
    pe=u32(0x3c); assert b[pe:pe+4]==b"PE\0\0"
    coff=pe+4;assert u16(coff)==0x8664
    sections=u16(coff+2);opt_size=u16(coff+16);opt=coff+20
    assert u16(opt)==0x20b and opt_size>=224 and 0<sections<100
    headers=u32(opt+60)
    dirs=u32(opt+108);assert dirs>=14
    table=opt+opt_size
    spans=[]
    for i in range(sections):
        p=table+i*40
        virtual_size,virtual_address,raw_size,raw_offset=struct.unpack_from("<IIII",b,p+8)
        spans.append((virtual_address,max(virtual_size,raw_size),raw_offset,raw_size))
    def offset(rva,count=1):
        if rva<headers and rva+count<=min(headers,len(b)):return rva
        for va,size,raw,raw_size in spans:
            if va<=rva<va+size and rva-va+count<=raw_size and raw+rva-va+count<=len(b):
                return raw+rva-va
        raise ValueError(f"Unmapped PE RVA 0x{rva:x}")
    def dll(rva):
        start=offset(rva);tail=b.find(b"\0",start,min(start+260,len(b)))
        assert tail>start
        name=b[start:tail].decode("ascii").lower()
        assert re.fullmatch(r"[a-z0-9_.-]+\.dll",name),name
        return name
    def names(index,descriptor_size,name_field):
        rva,size=struct.unpack_from("<II",b,opt+112+index*8)
        if not rva:
            assert not size;return []
        assert descriptor_size<=size<=16*1024*1024
        result=[]
        for i in range(size//descriptor_size):
            p=offset(rva+i*descriptor_size,descriptor_size)
            values=struct.unpack_from("<"+"I"*(descriptor_size//4),b,p)
            if not any(values):break
            if index==13: assert values[0]&1,"VA-based delay import not qualified"
            result.append(dll(values[name_field]))
        else: raise ValueError("Missing terminating PE import descriptor")
        return sorted(set(result))
    return {"machine":"AMD64","image_sha256":SHA(b),"size_bytes":len(b),"imports":names(1,20,3),"delay_imports":names(13,32,1)}

def audit():
    import ctypes
    out=ROOT/"portable-preview"
    system=pathlib.Path(os.environ["SystemRoot"])/"System32"
    kernel=ctypes.WinDLL("kernel32",use_last_error=True)
    kernel.LoadLibraryExW.argtypes=[ctypes.c_wchar_p,ctypes.c_void_p,ctypes.c_uint32]
    kernel.LoadLibraryExW.restype=ctypes.c_void_p
    kernel.FreeLibrary.argtypes=[ctypes.c_void_p];kernel.FreeLibrary.restype=ctypes.c_int
    reports={p.name:imports(p) for p in sorted(out.glob("*.exe"))}
    all_dlls=sorted({d for r in reports.values() for d in r["imports"]+r["delay_imports"]})
    classification={}
    for name in all_dlls:
        vc=bool(re.search(r"^(vcruntime|msvcp|concrt|vcomp)\d",name))
        api_set=name.startswith(("api-ms-win-","ext-ms-win-"))
        present=(system/name).is_file()
        handle=kernel.LoadLibraryExW(name,None,0x800) # LOAD_LIBRARY_SEARCH_SYSTEM32 only
        loaded=bool(handle)
        if handle: kernel.FreeLibrary(handle)
        classification[name]={"category":"Microsoft VC runtime prerequisite" if vc else "Windows API-set contract" if api_set else "Windows system DLL" if present else "unresolved/non-system", "System32_file":present,"System32_loader_resolved":loaded}
    bad=[n for n,v in classification.items() if v["category"]=="unresolved/non-system" or (not v["System32_loader_resolved"] and not v["category"]=="Windows API-set contract")]
    receipt={"architectures":"x86_64 Windows only","source":SOURCE,"binaries":reports,"dependencies":classification,"unresolved":bad,"scope":"direct PE import and delay-import tables; system loader resolution on this Windows CI image, not a recursive/dynamic runtime DLL proof","bundled_dlls":[]}
    (out/"DEPENDENCIES.json").write_text(json.dumps(receipt,indent=2)+"\n")
    print(json.dumps(receipt,indent=2))
    assert not bad,"Unexpected or unresolved native dependency"

def smoke():
    out=(ROOT/"portable-preview").resolve()
    def run(exe,*args):
        return subprocess.run([str(out/exe),*args],cwd=ROOT,text=True,capture_output=True,timeout=30)
    help=run("rmk-status.exe","--help")
    assert help.returncode==0 and "rmk-status" in help.stdout
    d=run("rmk-status.exe","--transport","usb","--list")
    assert d.returncode==0 and isinstance(json.loads(d.stdout)["devices"],list)
    count=len(json.loads(d.stdout)["devices"])
    for args in [[],["--watch"],["--transport","ble","--list"],["--transport","usb","--device","fixture","--exact-device","--layout"]]:
        denied=run("rmk-status.exe",*args)
        assert denied.returncode==2 and "Discovery-only platform preview" in denied.stderr
    denied=run("rmk-desktop.exe","--profile","default")
    assert denied.returncode==2 and "Discovery-only platform preview" in denied.stderr
    (out/"SMOKE.json").write_text(json.dumps({"source":SOURCE,"status_help":"passed","usb_list_json":"passed","reported_compatible_endpoint_count":count,"status_sessions_and_ble":"refused","desktop_owner_launch":"refused","hardware":"not qualified"},indent=2)+"\n")

def finish():
    out=ROOT/"portable-preview"
    deps=json.loads((out/"DEPENDENCIES.json").read_text())
    gui=json.loads((ROOT/"gui-proof"/"GUI-QUALIFICATION.json").read_text())
    (out/"GUI-QUALIFICATION.json").write_text(json.dumps(gui,indent=2)+"\n")
    vc=any(v["category"]=="Microsoft VC runtime prerequisite" for v in deps["dependencies"].values())
    readme=f"""TMK Windows x86_64 discovery preview — build-only research package

Source: {SOURCE}
Native GUI gate: 53186952664 (rebuilt exact source and retested for this package)
Status backend source: {STATUS_SOURCE}, native gate {RUN}
Not a release, installer, or configurator. Windows ARM, macOS, Bluetooth,
owner service, tray, editing and flashing are NOT supported/qualified here.
The two native EXEs are unsigned and no DLLs are bundled.
THIRD-PARTY-NOTICES.txt inventories locked Windows dependency closure;
missing normal dependency notice texts fail the package gate. This research
artifact is not a distribution clearance.
Windows system DLLs and API-set contracts are provided by Windows.
{'A Microsoft Visual C++ x64 Redistributable runtime appears in the PE dependency audit; an installed compatible runtime may be required. Obtain it only from Microsoft.' if vc else 'No separate Microsoft VC++ runtime DLL appeared in the direct import tables; a clean Windows installation was not tested.'}
Microsoft runtime documentation:
https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist

Unzip to a user-controlled directory, verify the SHA256SUMS, and launch
launch-tmk-preview.cmd which explicitly selects its sibling backend.
Or PowerShell in that directory:
  .\\rmk-status.exe --help
  .\\rmk-status.exe --transport usb --list
  .\\rmk-desktop.exe --backend "$PWD\\rmk-status.exe"
No services, registry edits, driver installation, device/saved settings or
user configuration changes are performed by this archive launcher.
Do not disable Windows security protections to run an unsigned preview.
Actual physical USB keyboard discovery and all sessions remain unqualified.
GUI runner receipt: {gui.get("status","unknown")}. See GUI-QUALIFICATION.json.
On a Windows CI VM, the renderer uses Direct3D12 software (WARP). Actual
GPU driver and physical keyboard sessions remain unqualified.
DEPENDENCIES.json is direct static/delay import and runner loader evidence,
not a full recursive/runtime dynamically loaded dependency audit.
Remove the folder to remove the preview.
"""
    (out/"README.txt").write_text(readme,encoding="utf-8")
    (out/"launch-tmk-preview.cmd").write_bytes(b'@echo off\r\nsetlocal\r\n"%~dp0rmk-desktop.exe" --backend "%~dp0rmk-status.exe"\r\nexit /b %errorlevel%\r\n')
    files={p.name:p.read_bytes() for p in out.iterdir() if p.is_file()}
    files["SHA256SUMS"]="".join(SHA(b)+"  "+n+"\n" for n,b in sorted(files.items())).encode()
    dist=ROOT/"windows-dist";dist.mkdir()
    archive=dist/(PACKAGE+".zip")
    with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
        for n,b in sorted(files.items()):
            info=zipfile.ZipInfo(PACKAGE+"/"+n,date_time=(1980,1,1,0,0,0))
            info.compress_type=zipfile.ZIP_DEFLATED
            info.external_attr=0o100644<<16
            z.writestr(info,b,compresslevel=9)
    (dist/(archive.name+".sha256")).write_text(SHA(archive.read_bytes())+"  "+archive.name+"\n")
    print("Portable archive",archive.name,archive.stat().st_size,SHA(archive.read_bytes()))
if __name__=="__main__":
    {"prepare":prepare,"audit":audit,"smoke":smoke,"finish":finish}[sys.argv[1]]()
