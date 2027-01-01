"""Bounded actual Windows GUI launch and own-window PrintWindow capture. No interaction with other processes."""
import ctypes as C, ctypes.wintypes as W, json, os, pathlib, struct, subprocess, sys, time, zlib
ROOT=pathlib.Path.cwd()
U=C.WinDLL("user32",use_last_error=True)
G=C.WinDLL("gdi32",use_last_error=True)
def bind(lib,name,args,ret):
    f=getattr(lib,name);f.argtypes=args;f.restype=ret;return f
HP=C.c_void_p
GetWindowThreadProcessId=bind(U,"GetWindowThreadProcessId",[HP,C.POINTER(W.DWORD)],W.DWORD)
GetWindowTextW=bind(U,"GetWindowTextW",[HP,W.LPWSTR,C.c_int],C.c_int)
IsWindowVisible=bind(U,"IsWindowVisible",[HP],W.BOOL)
IsWindow=bind(U,"IsWindow",[HP],W.BOOL)
GetWindowRect=bind(U,"GetWindowRect",[HP,C.POINTER(W.RECT)],W.BOOL)
GetDC=bind(U,"GetDC",[HP],HP)
ReleaseDC=bind(U,"ReleaseDC",[HP,HP],C.c_int)
PostMessageW=bind(U,"PostMessageW",[HP,W.UINT,W.WPARAM,W.LPARAM],W.BOOL)
PrintWindow=bind(U,"PrintWindow",[HP,HP,W.UINT],W.BOOL)
CreateCompatibleDC=bind(G,"CreateCompatibleDC",[HP],HP)
CreateCompatibleBitmap=bind(G,"CreateCompatibleBitmap",[HP,C.c_int,C.c_int],HP)
SelectObject=bind(G,"SelectObject",[HP,HP],HP)
DeleteObject=bind(G,"DeleteObject",[HP],W.BOOL)
DeleteDC=bind(G,"DeleteDC",[HP],W.BOOL)
class BitmapInfoHeader(C.Structure):
    _fields_=[("size",W.DWORD),("width",W.LONG),("height",W.LONG),("planes",W.WORD),("bitcount",W.WORD),("compression",W.DWORD),("image_size",W.DWORD),("xppm",W.LONG),("yppm",W.LONG),("colors_used",W.DWORD),("colors_important",W.DWORD)]
GetDIBits=bind(G,"GetDIBits",[HP,HP,W.UINT,W.UINT,HP,C.POINTER(BitmapInfoHeader),W.UINT],C.c_int)

def enumerate_own(pid):
    found=[]
    callback_type=C.WINFUNCTYPE(W.BOOL,HP,W.LPARAM)
    @callback_type
    def callback(hwnd,_):
        owner=W.DWORD()
        GetWindowThreadProcessId(hwnd,C.byref(owner))
        if owner.value==pid and IsWindowVisible(hwnd):
            title=C.create_unicode_buffer(256)
            GetWindowTextW(hwnd,title,256)
            if title.value=="TMK · Device Workbench":found.append(hwnd)
        return True
    bind(U,"EnumWindows",[callback_type,W.LPARAM],W.BOOL)(callback,0)
    return found

def png(path,width,height,pixels):
    def chunk(tag,data):return struct.pack(">I",len(data))+tag+data+struct.pack(">I",zlib.crc32(tag+data)&0xffffffff)
    data=b"".join(b"\0"+pixels[y*width*3:(y+1)*width*3] for y in range(height))
    path.write_bytes(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",width,height,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(data,6))+chunk(b"IEND",b""))

def capture(hwnd,pid,path):
    assert hwnd in enumerate_own(pid),"Window disappeared or belongs to different process"
    rect=W.RECT(); assert GetWindowRect(hwnd,C.byref(rect))
    width=rect.right-rect.left;height=rect.bottom-rect.top
    assert 300<=width<=4096 and 250<=height<=4096,"Unexpected actual window bounds"
    screen=GetDC(hwnd);assert screen
    memory=CreateCompatibleDC(screen);bitmap=CreateCompatibleBitmap(screen,width,height)
    assert memory and bitmap
    selected=SelectObject(memory,bitmap);assert selected
    try:
        assert PrintWindow(hwnd,memory,2),"PrintWindow unavailable for native window"
        SelectObject(memory,selected)
        buf=C.create_string_buffer(width*height*4)
        header=BitmapInfoHeader(C.sizeof(BitmapInfoHeader),width,-height,1,32,0,0,0,0,0,0)
        assert GetDIBits(memory,bitmap,0,height,buf,C.byref(header),0)==height
        data=buf.raw
        # Require variation in interior (not merely a titlebar above black GL
        # content). This is provisional; a human still reviews actual pixels.
        distinct=set()
        for y in range(height//8,height-height//8,8):
            for x in range(width//8,width-width//8,8):
                i=(y*width+x)*4;distinct.add(data[i:i+3])
        assert len(distinct)>=20,f"Unqualified blank/uniform GUI interior ({len(distinct)} sampled colors)"
        rgb=bytearray(width*height*3)
        rgb[0::3]=data[2::4];rgb[1::3]=data[1::4];rgb[2::3]=data[0::4]
        png(path,width,height,rgb)
        print(json.dumps({"window_title":"TMK · Device Workbench","width":width,"height":height,"sampled_interior_distinct_colors":len(distinct),"mode":"Win32 PrintWindow own process window"}))
    finally:
        SelectObject(memory,selected);DeleteObject(bitmap);DeleteDC(memory);ReleaseDC(hwnd,screen)

def loaded_modules(pid,folder):
    # Enumerate the exact child only. No other process memory or module data.
    kernel=C.WinDLL("kernel32",use_last_error=True); psapi=C.WinDLL("psapi",use_last_error=True)
    open_process=bind(kernel,"OpenProcess",[W.DWORD,W.BOOL,W.DWORD],HP)
    close_handle=bind(kernel,"CloseHandle",[HP],W.BOOL)
    enum=bind(psapi,"EnumProcessModulesEx",[HP,C.POINTER(HP),W.DWORD,C.POINTER(W.DWORD),W.DWORD],W.BOOL)
    name=bind(psapi,"GetModuleFileNameExW",[HP,HP,W.LPWSTR,W.DWORD],W.DWORD)
    handle=open_process(0x410,False,pid) # QUERY_INFORMATION | VM_READ
    if not handle:return {"status":"module inventory unavailable"}
    try:
        modules=(HP*1024)();needed=W.DWORD()
        if not enum(handle,modules,C.sizeof(modules),C.byref(needed),3) or needed.value>C.sizeof(modules):
            return {"status":"module inventory unavailable or overflow"}
        rows=[]
        windows=pathlib.Path(os.environ["SystemRoot"])
        for module in modules[:needed.value//C.sizeof(HP)]:
            buffer=C.create_unicode_buffer(32768)
            length=name(handle,module,buffer,len(buffer))
            if not length or length>=len(buffer)-1:
                return {"status":"module path unavailable"}
            path=pathlib.Path(buffer.value)
            category="Windows system" if path.is_relative_to(windows) else "preview folder" if path.is_relative_to(folder) else "other host runtime"
            rows.append({"module":path.name,"category":category})
        return {"status":"observed on this runner after startup only","modules":sorted(rows,key=lambda r:(r["category"],r["module"].lower()))}
    finally:close_handle(handle)

def launch():
    out=ROOT/"gui-proof";out.mkdir()
    folder=(ROOT/"portable-preview").resolve()
    receipt={"status":"launch unqualified","physical_usb":"not qualified","interaction":"no manual scan/key/device interaction","screenshot":"not captured","graceful_close":False}
    # Native actual packaged GUI. Explicit sibling backend, no PATH or saved state.
    with (out/"stdout.txt").open("wb") as stdout,(out/"stderr.txt").open("wb") as stderr:
        process=subprocess.Popen([str(folder/"rmk-desktop.exe"),"--backend",str(folder/"rmk-status.exe")],cwd=folder,stdout=stdout,stderr=stderr)
        hwnd=None
        try:
            deadline=time.monotonic()+20
            while time.monotonic()<deadline and process.poll() is None:
                matches=enumerate_own(process.pid)
                if len(matches)==1:
                    hwnd=matches[0];break
                time.sleep(.25)
            if hwnd:
                receipt["status"]="native window visible"
                time.sleep(2)
                receipt["loaded_modules"]=loaded_modules(process.pid,folder)
                try:
                    image=out/"windows-native-discovery-preview.png"
                    result=subprocess.run([sys.executable,__file__,"capture",str(hwnd),str(process.pid),str(image)],capture_output=True,text=True,timeout=10)
                    if result.returncode==0 and image.is_file():
                        receipt["screenshot"]="captured; requires visual review"
                        receipt["image"]=json.loads(result.stdout)
                    else:
                        receipt["capture_failure"]="PrintWindow or interior-color gate failed"
                        image.unlink(missing_ok=True)
                except subprocess.TimeoutExpired:
                    receipt["capture_failure"]="PrintWindow exceeded ten-second bound"
            elif process.poll() is None:
                receipt["status"]="process running but no visible own native window; hosted runner display unqualified"
            else:
                receipt["status"]="native GUI exited before a visible window"
                receipt["exit_before_window"]=process.returncode
        finally:
            if process.poll() is None and hwnd and hwnd in enumerate_own(process.pid):
                PostMessageW(hwnd,0x10,0,0) # WM_CLOSE exact own window
                try:
                    process.wait(timeout=8);receipt["graceful_close"]=True
                except subprocess.TimeoutExpired:pass
            if process.poll() is None:process.kill();process.wait(timeout=5)
            receipt["exit_code"]=process.returncode
    (out/"GUI-QUALIFICATION.json").write_text(json.dumps(receipt,indent=2)+"\n")
    print(json.dumps(receipt,indent=2))
if __name__=="__main__":
    if len(sys.argv)>1: capture(int(sys.argv[2]),int(sys.argv[3]),pathlib.Path(sys.argv[4]))
    else: launch()
