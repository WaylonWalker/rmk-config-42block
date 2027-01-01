"""Source-only native lease lab; no HID, USB, BLE, sockets or firmware commands.

Windows uses exclusive creation of a per-SID named kernel object and
retains its non-inheritable handle. Existence is the reservation; an
existing name is never adopted, waited on, reset or forcibly removed.
POSIX lab uses an owner-private directory FD and flock on a regular
owner-only single-link file. No stale lock deletion. Production code
must choose and validate a native user-runtime root; the explicit root
parameter in this lab is for synthetic isolated fixtures only.
"""
import ctypes
import hashlib
import json
import os
import pathlib
import re
import stat
import sys
from dataclasses import dataclass

class Refused(RuntimeError):
    pass

def digest(*values):
    return hashlib.sha256(json.dumps(values,ensure_ascii=False,separators=(",",":")).encode("utf-8")).hexdigest()

def valid_text(value):
    return isinstance(value,str) and 0<len(value.encode("utf-8"))<=128 and value.isprintable()

def lease_key(kind,*values):
    if kind not in ("endpoint","protocol") or not values or not all(valid_text(v) for v in values):
        raise Refused("Invalid exact local identity")
    return digest("tmk-native-lease-v1",kind,*values)

class PosixLease:
    def __init__(self, root, key):
        import fcntl
        self.root=pathlib.Path(root)
        self.directory=None;self.lock=None
        if not self.root.is_absolute() or not re.fullmatch(r"[a-f0-9]{64}",key):
            raise Refused("Invalid local reservation")
        self.name="lease-"+key
        try:
            self.directory=os.open(self.root,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW|os.O_CLOEXEC)
            self._directory_ok()
            self.lock=os.open(self.name,os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW|os.O_CLOEXEC|os.O_NONBLOCK,0o600,dir_fd=self.directory)
            self._file_ok()
            fcntl.flock(self.lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            self.fence()
        except (OSError,Refused):
            self.close()
            raise Refused("Reservation unavailable or unsafe") from None
    def _directory_ok(self):
        actual=os.fstat(self.directory); named=os.stat(self.root,follow_symlinks=False)
        if (not stat.S_ISDIR(actual.st_mode) or actual.st_uid!=os.getuid()
            or stat.S_IMODE(actual.st_mode)!=0o700
            or (actual.st_dev,actual.st_ino)!=(named.st_dev,named.st_ino)):
            raise Refused("Runtime directory identity changed or is not private")
    def _file_ok(self):
        actual=os.fstat(self.lock); named=os.stat(self.name,dir_fd=self.directory,follow_symlinks=False)
        if (not stat.S_ISREG(actual.st_mode) or actual.st_uid!=os.getuid()
            or actual.st_nlink!=1 or stat.S_IMODE(actual.st_mode)!=0o600
            or (actual.st_dev,actual.st_ino)!=(named.st_dev,named.st_ino)):
            raise Refused("Lock file invalid or replaced")
    def fence(self):
        if self.directory is None or self.lock is None: raise Refused("Reservation closed")
        self._directory_ok();self._file_ok()
    def close(self):
        if self.lock is not None:
            os.close(self.lock);self.lock=None
        if self.directory is not None:
            os.close(self.directory);self.directory=None
        # Deliberately leave the lock file. Unlink could split inode locks.
    def __enter__(self):return self
    def __exit__(self,*_):self.close()

if sys.platform=="win32":
    from ctypes import wintypes as W
    K=ctypes.WinDLL("kernel32",use_last_error=True)
    A=ctypes.WinDLL("advapi32",use_last_error=True)
    def signature(dll,name,argtypes,restype):
        fn=getattr(dll,name);fn.argtypes=argtypes;fn.restype=restype;return fn
    process=signature(K,"GetCurrentProcess",[],W.HANDLE)
    thread=signature(K,"GetCurrentThread",[],W.HANDLE)
    close_handle=signature(K,"CloseHandle",[W.HANDLE],W.BOOL)
    local_free=signature(K,"LocalFree",[ctypes.c_void_p],ctypes.c_void_p)
    open_process_token=signature(A,"OpenProcessToken",[W.HANDLE,W.DWORD,ctypes.POINTER(W.HANDLE)],W.BOOL)
    open_thread_token=signature(A,"OpenThreadToken",[W.HANDLE,W.DWORD,W.BOOL,ctypes.POINTER(W.HANDLE)],W.BOOL)
    get_token_info=signature(A,"GetTokenInformation",[W.HANDLE,ctypes.c_int,ctypes.c_void_p,W.DWORD,ctypes.POINTER(W.DWORD)],W.BOOL)
    sid_to_string=signature(A,"ConvertSidToStringSidW",[ctypes.c_void_p,ctypes.POINTER(ctypes.c_void_p)],W.BOOL)
    security_from_sddl=signature(A,"ConvertStringSecurityDescriptorToSecurityDescriptorW",[W.LPCWSTR,W.DWORD,ctypes.POINTER(ctypes.c_void_p),ctypes.POINTER(W.DWORD)],W.BOOL)
    class SECURITY_ATTRIBUTES(ctypes.Structure):
        _fields_=[("nLength",W.DWORD),("lpSecurityDescriptor",ctypes.c_void_p),("bInheritHandle",W.BOOL)]
    create_mutex=signature(K,"CreateMutexW",[ctypes.POINTER(SECURITY_ATTRIBUTES),W.BOOL,W.LPCWSTR],W.HANDLE)
    get_flags=signature(K,"GetHandleInformation",[W.HANDLE,ctypes.POINTER(W.DWORD)],W.BOOL)

    def current_sid():
        # A service/impersonating thread is not the desktop user's owner.
        token=W.HANDLE()
        if open_thread_token(thread(),0x0008,True,ctypes.byref(token)):
            close_handle(token);raise Refused("Impersonation is unsupported")
        if ctypes.get_last_error()!=1008: raise Refused("Cannot establish thread identity")
        if not open_process_token(process(),0x0008,ctypes.byref(token)):raise Refused("Cannot establish user identity")
        try:
            size=W.DWORD()
            if get_token_info(token,1,None,0,ctypes.byref(size)) or ctypes.get_last_error()!=122 or not 0<size.value<=65536:
                raise Refused("Invalid token user identity")
            buffer=ctypes.create_string_buffer(size.value)
            if not get_token_info(token,1,buffer,size.value,ctypes.byref(size)):
                raise Refused("Cannot read token SID")
            sid=ctypes.cast(buffer,ctypes.POINTER(ctypes.c_void_p))[0]
            out=ctypes.c_void_p()
            if not sid_to_string(sid,ctypes.byref(out)):raise Refused("Cannot format token SID")
            try: rendered=ctypes.wstring_at(out)
            finally: local_free(out)
            if not re.fullmatch(r"S-[0-9]+(?:-[0-9]+)+",rendered):raise Refused("Invalid SID syntax")
            # Reject well-known service identities in this desktop-only lab.
            if rendered in ("S-1-5-18","S-1-5-19","S-1-5-20"):raise Refused("Service token not supported")
            return rendered
        finally: close_handle(token)

    class WindowsLease:
        def __init__(self,key):
            self.handle=None
            if not re.fullmatch(r"[a-f0-9]{64}",key):raise Refused("Invalid local reservation")
            sid=current_sid()
            # Same user across desktop sessions; SID scoped and never logged.
            name="Global\\TMK.NativeLease.v1."+digest(sid,key)
            sd=ctypes.c_void_p()
            if not security_from_sddl(f"O:{sid}D:P(A;;GA;;;{sid})",1,ctypes.byref(sd),None):
                raise Refused("Cannot create private security descriptor")
            try:
                sa=SECURITY_ATTRIBUTES(ctypes.sizeof(SECURITY_ATTRIBUTES),sd,False)
                ctypes.set_last_error(0)
                handle=create_mutex(ctypes.byref(sa),False,name)
                err=ctypes.get_last_error()
                if not handle:raise Refused("Private reservation unavailable")
                self.handle=handle
                if err==183:
                    self.close();raise Refused("Reservation already exists")
                if err!=0:
                    self.close();raise Refused("Uncertain reservation creation")
                try:self.fence()
                except Refused:self.close();raise
            finally:local_free(sd)
        def fence(self):
            flags=W.DWORD()
            if not self.handle or not get_flags(self.handle,ctypes.byref(flags)) or flags.value&1:
                raise Refused("Reservation closed, invalid or inheritable")
        def close(self):
            if self.handle:
                # No wait or ownership is taken: the newly created object's
                # lifetime, not thread scheduling, is the reservation.
                close_handle(self.handle);self.handle=None
        def __enter__(self):return self
        def __exit__(self,*_):self.close()

def reserve(root,key):
    if sys.platform=="win32": return WindowsLease(key)
    if sys.platform in ("darwin","linux"): return PosixLease(root,key)
    raise Refused("Platform unqualified")

@dataclass(frozen=True)
class Evidence:
    product:str
    serial:str
    endpoint:str
    vendor:int
    product_id:int
    transport:str

def verify_identity(expected,observed):
    """Exact comparison only, not proof of globally unique physical identity."""
    if (expected!=observed or not all(valid_text(s) for s in (observed.product,observed.serial,observed.endpoint))
        or observed.transport not in ("usb","ble") or (observed.vendor,observed.product_id)!=(0x4c4b,0x4643)
        or not observed.serial.startswith("rynk:") or observed.serial.casefold()=="rynk:rmk"):
        raise Refused("Selected device identity not verified")

def cli():
    # Synthetic test-only process. No real device names, no command dispatch.
    if len(sys.argv)!=4 or sys.argv[1] not in ("hold","probe"):
        raise SystemExit(2)
    try:
        with reserve(sys.argv[2],sys.argv[3]) as r:
            r.fence()
            if sys.argv[1]=="hold":
                print("READY",flush=True);sys.stdin.readline()
    except Refused:raise SystemExit(3) from None

if __name__=="__main__":cli()
