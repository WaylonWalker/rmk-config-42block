"""Native packaged EXE renderer receipt; no sessions or device controls."""
import ctypes as C,ctypes.wintypes as W,hashlib,json,os,pathlib,statistics,struct,subprocess,time
root=pathlib.Path.cwd(); out=root/"gui-proof";out.mkdir(); native=root/"portable-preview"
sha=lambda b:hashlib.sha256(b).hexdigest()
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
auto=exercise("packaged-auto","rmk-desktop.exe",False)
warp=exercise("packaged-warp","rmk-desktop.exe",True)
runs=[auto,warp]
ok=all(r["window_visible"] and r["image"] and r["renderer_selected"] and r["graceful_close"] and r.get("exit_code")==0 and r.get("idle",{}).get("sample_count",0)==11 and r["idle"]["cpu_percent_one_core"]<5 for r in runs)
receipt={"status":"passed" if ok else "hold","source":"6ecce1c16d7d35252b040dc2979f22c8b454ca93","desktop_sha256":sha((native/"rmk-desktop.exe").read_bytes()),"status_sha256":sha((native/"rmk-status.exe").read_bytes()),"runs":runs,"hardware":"not qualified; no keyboard sessions"}
(out/"GUI-QUALIFICATION.json").write_text(json.dumps(receipt,indent=2)+"\n")
print(json.dumps(receipt,indent=2))
assert ok,"Packaged native GUI launch/idle gate failed"
