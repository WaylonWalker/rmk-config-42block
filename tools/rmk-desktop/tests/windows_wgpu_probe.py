"""Actual DX12 native startup, frame and idle comparison; no device sessions."""
import ctypes as C,ctypes.wintypes as W,hashlib,io,json,os,pathlib,statistics,struct,subprocess,sys,time,zipfile
root=pathlib.Path.cwd(); out=root/"wgpu-proof";out.mkdir(); native=root/"wgpu-native";native.mkdir()
source="ebf947c7ea996f0a628a402a3e5f3526bd1ec902";sha=lambda b:hashlib.sha256(b).hexdigest()
base="repos/"+os.environ["GITHUB_REPOSITORY"]
run=json.loads(subprocess.check_output(["gh","api",base+"/actions/runs/53183436801"]))
assert run["head_sha"]==source and run["conclusion"]=="success"
archive=subprocess.check_output(["gh","api",base+"/actions/artifacts/18417879764/zip"])
assert sha(archive)=="582bf7e9aa135101b1b31ca18f1ea48c4a7353fc50bca0678cafc97147706e90"
z=zipfile.ZipFile(io.BytesIO(archive));assert z.read("SOURCE-COMMIT").decode().strip()==source
for original,target,expect in [
 ("rmk-status.exe","rmk-status.exe","9b7c9cadc17c3817f359bb739041046dddfcb493fb90c8a27ea27adbc272d188"),
 ("rmk-desktop.exe","baseline-glow.exe","668b62793849a87ec5d8fcafbbcb6e8037fa4a1daecdd155ab832edb168f6de1")]:
 data=z.read(original);assert sha(data)==expect;(native/target).write_bytes(data)
candidate=pathlib.Path("tools/rmk-desktop/target/x86_64-pc-windows-msvc/release/rmk-desktop.exe")
(native/"candidate-wgpu.exe").write_bytes(candidate.read_bytes())
# Same runner, same dependency graph, original WGPU renderer source rebuilt by CI.
(native/"baseline-wgpu.exe").write_bytes((candidate.parent/"baseline-wgpu.exe").read_bytes())
K=C.WinDLL("kernel32",use_last_error=True);P=C.WinDLL("psapi",use_last_error=True);U=C.WinDLL("user32",use_last_error=True);HP=C.c_void_p
def bind(lib,name,args,ret):
 f=getattr(lib,name);f.argtypes=args;f.restype=ret;return f
OpenProcess=bind(K,"OpenProcess",[W.DWORD,W.BOOL,W.DWORD],HP)
CloseHandle=bind(K,"CloseHandle",[HP],W.BOOL)
GetProcessTimes=bind(K,"GetProcessTimes",[HP,*([C.POINTER(W.FILETIME)]*4)],W.BOOL)
class Memory(C.Structure):
 _fields_=[("cb",W.DWORD),("faults",W.DWORD)]+[(n,C.c_size_t) for n in ["peak_ws","ws","peak_paged","paged","peak_nonpaged","nonpaged","pagefile","peak_pagefile","private"]]
GetProcessMemoryInfo=bind(P,"GetProcessMemoryInfo",[HP,C.POINTER(Memory),W.DWORD],W.BOOL)
GetWindowThreadProcessId=bind(U,"GetWindowThreadProcessId",[HP,C.POINTER(W.DWORD)],W.DWORD)
GetWindowTextW=bind(U,"GetWindowTextW",[HP,W.LPWSTR,C.c_int],C.c_int)
IsWindowVisible=bind(U,"IsWindowVisible",[HP],W.BOOL)
PostMessageW=bind(U,"PostMessageW",[HP,W.UINT,W.WPARAM,W.LPARAM],W.BOOL)
def windows(pid):
 results=[];typ=C.WINFUNCTYPE(W.BOOL,HP,W.LPARAM)
 @typ
 def cb(hwnd,_):
  owner=W.DWORD();GetWindowThreadProcessId(hwnd,C.byref(owner))
  if owner.value==pid and IsWindowVisible(hwnd):
   t=C.create_unicode_buffer(256);GetWindowTextW(hwnd,t,256)
   if t.value=="TMK · Device Workbench":results.append(hwnd)
  return True
 bind(U,"EnumWindows",[typ,W.LPARAM],W.BOOL)(cb,0);return results
def sample(handle):
 ts=[W.FILETIME() for _ in range(4)];assert GetProcessTimes(handle,*[C.byref(x) for x in ts])
 sec=sum((t.dwHighDateTime<<32)+t.dwLowDateTime for t in ts[2:])/10_000_000
 mem=Memory();mem.cb=C.sizeof(mem);assert GetProcessMemoryInfo(handle,C.byref(mem),mem.cb)
 return time.monotonic(),sec,mem.ws,mem.private
def measure(pid):
 h=OpenProcess(0x410,False,pid);assert h
 try:
  samples=[sample(h)]
  for _ in range(10):time.sleep(1);samples.append(sample(h))
  a,b=samples[0],samples[-1]
  return {"seconds":b[0]-a[0],"sample_count":len(samples),"cpu_percent_one_core":100*(b[1]-a[1])/(b[0]-a[0]),"median_working_set_bytes":statistics.median(s[2] for s in samples),"median_private_bytes":statistics.median(s[3] for s in samples),"scope":"actual passive GUI process only; driver/shared memory/other processes excluded"}
 finally:CloseHandle(h)
def exercise(name,exe,warp=None):
 image=out/(name+".png");env=os.environ.copy()
 env.pop("TMK_WGPU_LAB_SCREENSHOT",None);env.pop("TMK_WGPU_LAB_WARP_ONLY",None)
 if warp is not None:
  env["TMK_WGPU_LAB_SCREENSHOT"]=str(image.resolve());env["TMK_WGPU_LAB_WARP_ONLY"]="1" if warp else "0"
 start=time.monotonic();r={"image":None,"idle":None,"window_visible":False,"mode":name}
 with (out/(name+".stderr.txt")).open("wb") as err:
  proc=subprocess.Popen([str((native/exe).resolve()),"--backend",str((native/"rmk-status.exe").resolve())],cwd=native,env=env,stdout=subprocess.DEVNULL,stderr=err)
  try:
   while time.monotonic()<start+35 and proc.poll() is None:
    if windows(proc.pid):
     if not r["window_visible"]:r["first_window_ms"]=1000*(time.monotonic()-start)
     r["window_visible"]=True
    if warp is None and r["window_visible"]:break
    if warp is not None and r["window_visible"] and image.is_file() and image.stat().st_size>1000:
     b=image.read_bytes()
     if b.startswith(b"\x89PNG\r\n\x1a\n") and b[-12:]==b"\0\0\0\0IEND\xaeB\x60\x82":
      w,h=struct.unpack_from(">II",b,16);r["image"]={"width":w,"height":h,"sha256":sha(b),"size":len(b),"scope":"actual egui WGPU renderer frame"};break
    time.sleep(.2)
   if r["window_visible"] and proc.poll() is None and (warp is None or r["image"]):
    time.sleep(3)
    try:r["idle"]=measure(proc.pid)
    except (OSError,AssertionError):r["idle_error"]="metrics unavailable"
   if proc.poll() is not None:r["exit_before_close"]=proc.returncode
  finally:
   r["graceful_close"]=False;visible=windows(proc.pid) if proc.poll() is None else []
   if len(visible)==1:
    PostMessageW(visible[0],0x10,0,0)
    try:proc.wait(timeout=8);r["graceful_close"]=True
    except subprocess.TimeoutExpired:pass
   if proc.poll() is None:proc.kill();proc.wait(timeout=5)
   r["exit_code"]=proc.returncode
 stderr=(out/(name+".stderr.txt")).read_text(errors="replace")
 r["renderer_selected"]=[l for l in stderr.splitlines() if "TMK WGPU lab selected:" in l];print(name,stderr[:1800]);return r
baseline=exercise("baseline-glow","baseline-glow.exe")
baseline_wgpu=exercise("baseline-wgpu-warp","baseline-wgpu.exe",True)
auto=exercise("candidate-wgpu-auto","candidate-wgpu.exe",False)
warp=exercise("candidate-wgpu-warp","candidate-wgpu.exe",True)
sizes={n:{"size_bytes":(native/n).stat().st_size,"sha256":sha((native/n).read_bytes())} for n in ["baseline-glow.exe","baseline-wgpu.exe","candidate-wgpu.exe"]}
receipt={"source":os.environ["GITHUB_SHA"],"baseline_source":source,"binaries":sizes,"binary_size_delta_bytes":sizes["candidate-wgpu.exe"]["size_bytes"]-sizes["baseline-glow.exe"]["size_bytes"],"runs":[baseline,baseline_wgpu,auto,warp],"hardware":"not qualified; no keyboard sessions"}
receipt["same_runner_original_wgpu_source"]="c6c1a750ef2c515670ad72ea37090c2a6b672efe"
if baseline_wgpu["idle"] and warp["idle"]:
 before=baseline_wgpu["idle"];after=warp["idle"]
 receipt["same_runner_warp_idle_delta"]={"cpu_percent_before":before["cpu_percent_one_core"],"cpu_percent_after":after["cpu_percent_one_core"],"cpu_percentage_point_change":after["cpu_percent_one_core"]-before["cpu_percent_one_core"],"working_set_byte_change":after["median_working_set_bytes"]-before["median_working_set_bytes"],"private_byte_change":after["median_private_bytes"]-before["median_private_bytes"]}
else:receipt["same_runner_warp_idle_delta"]=None
(out/"RENDERER-PROOF.json").write_text(json.dumps(receipt,indent=2)+"\n");print(json.dumps(receipt,indent=2))
if not any(r["window_visible"] and r["image"] and r["renderer_selected"] for r in [auto,warp]):
 print("WGPU GUI HOLD: no qualified adapter/window/frame");sys.exit(3)
if not receipt["same_runner_warp_idle_delta"] or warp["idle"]["cpu_percent_one_core"]>=5.0:
 print("WARP idle HOLD: expected <5% one CPU core and valid same-run baseline");sys.exit(4)
