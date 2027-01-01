//! Windows-only synthetic session gate. NOT imported into rmk-status or the Workbench.
//! No HID access, no firmware operations, no real device identities.
#![cfg(windows)]
use std::{ffi::c_void, io, mem, ptr};
type Handle = *mut c_void;
type Result<T> = std::result::Result<T, String>;
const TOKEN_QUERY: u32 = 8;
const ERROR_NO_TOKEN: u32 = 1008;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
#[repr(C)]
struct SecurityAttributes { length: u32, descriptor: *mut c_void, inherit: i32 }
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentThread() -> Handle;
    fn GetLastError() -> u32;
    fn SetLastError(value: u32);
    fn CloseHandle(handle: Handle) -> i32;
    fn LocalFree(memory: Handle) -> Handle;
    fn CreateMutexW(attrs: *const SecurityAttributes, initial_owner: i32, name: *const u16) -> Handle;
    fn GetHandleInformation(handle: Handle, flags: *mut u32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn OpenThreadToken(thread: Handle, access: u32, open_as_self: i32, token: *mut Handle) -> i32;
    fn GetTokenInformation(token: Handle, class: u32, info: *mut c_void, length: u32, written: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: Handle, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut Handle, length: *mut u32) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(out: *mut Handle, id: *const u16, implementation: *const u16, flags: u32) -> i32;
    fn BCryptHash(algorithm: Handle, secret: *const u8, secret_len: u32, data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: Handle, flags: u32) -> i32;
}
fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() }
fn winerr(context: &str) -> String { format!("{context}: {}", io::Error::last_os_error()) }
struct Owned(Handle);
impl Drop for Owned { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
struct Local(Handle);
impl Drop for Local { fn drop(&mut self) { unsafe { LocalFree(self.0); } } }
struct Algorithm(Handle);
impl Drop for Algorithm { fn drop(&mut self) { unsafe { BCryptCloseAlgorithmProvider(self.0, 0); } } }
fn digest(data: &[u8]) -> Result<String> {
    let n = u32::try_from(data.len()).map_err(|_| "digest input too large")?;
    let mut handle = ptr::null_mut();
    if unsafe { BCryptOpenAlgorithmProvider(&mut handle, wide("SHA256").as_ptr(), ptr::null(), 0) } != 0 || handle.is_null() {
        return Err("SHA256 provider unavailable".into());
    }
    let algorithm = Algorithm(handle);
    let mut output = [0u8; 32];
    if unsafe { BCryptHash(algorithm.0, ptr::null(), 0, data.as_ptr(), n, output.as_mut_ptr(), 32) } != 0 {
        return Err("SHA256 failed".into());
    }
    Ok(output.iter().map(|value| format!("{value:02x}")).collect::<Vec<_>>().join(""))
}
fn current_sid() -> Result<String> {
    let mut token = ptr::null_mut();
    if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) } != 0 {
        drop(Owned(token));
        return Err("impersonating thread refused".into());
    }
    if unsafe { GetLastError() } != ERROR_NO_TOKEN { return Err(winerr("thread token uncertain")); }
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 { return Err(winerr("process token")); }
    let token = Owned(token);
    let mut size = 0;
    let success = unsafe { GetTokenInformation(token.0, 1, ptr::null_mut(), 0, &mut size) };
    if success != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || size < mem::size_of::<usize>() as u32 || size > 65536 {
        return Err("token size uncertain".into());
    }
    let mut buffer = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
    if unsafe { GetTokenInformation(token.0, 1, buffer.as_mut_ptr().cast(), size, &mut size) } == 0 {
        return Err(winerr("token information"));
    }
    let sid = buffer[0] as Handle;
    if sid.is_null() { return Err("null token SID".into()); }
    let mut raw = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 || raw.is_null() { return Err(winerr("SID conversion")); }
    let _allocation = Local(raw.cast());
    let mut values = Vec::new();
    for i in 0..256 {
        let unit = unsafe { *raw.add(i) };
        if unit == 0 { break; }
        values.push(unit);
    }
    if values.len() == 256 { return Err("SID too long".into()); }
    let sid = String::from_utf16(&values).map_err(|_| "invalid SID")?;
    // Restrict lab to real account SIDs. No service/SYSTEM/app-container identities.
    if !sid.starts_with("S-1-5-21-") || !sid[2..].bytes().all(|v| v.is_ascii_digit() || v == b'-') {
        return Err("non-account SID refused".into());
    }
    Ok(sid)
}
fn framed(parts: &[&str]) -> Vec<u8> {
    let mut payload = Vec::new();
    for part in parts {
        payload.extend_from_slice(&(part.len() as u64).to_le_bytes());
        payload.extend_from_slice(part.as_bytes());
    }
    payload
}
pub(crate) struct Lease { _handle: Owned }
impl Lease {
    pub(crate) fn acquire(key: &[&str]) -> Result<Self> {
        let sid = current_sid()?;
        let mut parts = vec![sid.as_str()];
        parts.extend_from_slice(key);
        let name = wide(&format!("Global\\TMK.NativeLeaseLab.v3.{}", digest(&framed(&parts))?));
        let mut descriptor = ptr::null_mut();
        let sddl = wide(&format!("O:{sid}D:P(A;;GA;;;{sid})"));
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, ptr::null_mut()) } == 0 {
            return Err(winerr("private descriptor"));
        }
        let descriptor = Local(descriptor);
        let attrs = SecurityAttributes { length: mem::size_of::<SecurityAttributes>() as u32, descriptor: descriptor.0, inherit: 0 };
        unsafe { SetLastError(0); }
        let handle = unsafe { CreateMutexW(&attrs, 0, name.as_ptr()) };
        let error = unsafe { GetLastError() };
        if handle.is_null() { return Err(format!("exact reservation refused ({error})")); }
        let handle = Owned(handle);
        // Never adopt or wait on an existing mutex, even if unowned.
        if error != 0 { return Err(format!("exact reservation ambiguous or held ({error})")); }
        let mut flags = 0;
        if unsafe { GetHandleInformation(handle.0, &mut flags) } == 0 || flags & 1 != 0 {
            return Err("reservation not demonstrably non-inheritable".into());
        }
        Ok(Self { _handle: handle })
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Identity { vid: u16, pid: u16, product: String, serial: String, endpoint: String }
impl Identity {
    fn valid(&self) -> bool {
        fn field(value: &str) -> bool { !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control) }
        self.vid == 0x4c4b && self.pid == 0x4643 && field(&self.product) && field(&self.serial)
            && self.serial.starts_with("rynk:") && self.serial.len() > 5 && self.serial != "rynk:RMK" && field(&self.endpoint)
    }
}
// Test-only synthetic transport. It deliberately exposes no command/write API.
#[cfg(test)]
mod selected {
    use super::*;
    pub(super) struct Session { pub(super) observed: Identity, pub(super) drops: std::rc::Rc<std::cell::Cell<usize>> }
    impl Drop for Session { fn drop(&mut self) { self.drops.set(self.drops.get() + 1); } }
    pub(super) struct Fake { pub(super) before: Identity, pub(super) after: Identity, pub(super) after_lease: Option<Identity>, pub(super) opened: usize, pub(super) drops: std::rc::Rc<std::cell::Cell<usize>>, pub(super) fail: bool }
    impl Fake {
        fn claim_readonly(&mut self) -> Result<Session> {
            self.opened += 1;
            if self.fail { return Err("synthetic read-only claim failed".into()); }
            Ok(Session { observed: self.after.clone(), drops: self.drops.clone() })
        }
    }
    pub(super) fn inspect(expected: &Identity, transport: &mut Fake) -> Result<Identity> {
        if !expected.valid() || *expected != transport.before { return Err("exact passive identity absent".into()); }
        // Same enrolled identity or the same endpoint must never be open twice.
        // Endpoint is an exact fixture ID; real OS normalization is unqualified.
        let _protocol = Lease::acquire(&["protocol", &expected.serial])?;
        let _endpoint = Lease::acquire(&["endpoint", &expected.endpoint])?;
        if transport.after_lease.as_ref().unwrap_or(&transport.before) != expected { return Err("identity changed before claim".into()); }
        let session = transport.claim_readonly()?;
        if session.observed != *expected { return Err("identity changed after claim".into()); }
        Ok(session.observed.clone())
        // Session is dropped before endpoint and protocol handles. All error paths do likewise.
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use super::selected::*;
    use std::{cell::Cell, rc::Rc, io::{BufRead, BufReader, Write}, process::{Command, Stdio}, time::{SystemTime, UNIX_EPOCH}};
    fn nonce() -> String { format!("{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()) }
    fn fixture() -> (Identity, Fake) {
        let tag = nonce();
        let id = Identity { vid: 0x4c4b, pid: 0x4643, product: "synthetic-sam".into(), serial: format!("rynk:{tag}"), endpoint: format!("fixture:{tag}") };
        let fake = Fake { before: id.clone(), after: id.clone(), after_lease: None, opened: 0, drops: Rc::new(Cell::new(0)), fail: false };
        (id, fake)
    }
    #[test] fn sha256_native() { assert_eq!(digest(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"); }
    #[test] fn claim_exact_then_release() {
        let (id, mut fake) = fixture();
        assert_eq!(inspect(&id, &mut fake).unwrap(), id);
        assert_eq!(fake.drops.get(), 1);
        assert_eq!(inspect(&id, &mut fake).unwrap(), id);
        assert_eq!(fake.opened, 2);
        assert_eq!(fake.drops.get(), 2);
    }
    #[test] fn mismatch_and_missing_never_claim() {
        let (mut id, mut fake) = fixture();
        id.product.push('x');
        assert!(inspect(&id, &mut fake).is_err());
        id.product = fake.before.product.clone(); id.serial.clear();
        assert!(inspect(&id, &mut fake).is_err());
        id.serial = "rynk:RMK".into(); fake.before.serial = id.serial.clone();
        assert!(inspect(&id, &mut fake).is_err());
        assert_eq!(fake.opened, 0);
    }
    #[test] fn identity_swap_during_reservation_refuses_before_claim() {
        let (id, mut fake) = fixture();
        let mut changed = id.clone(); changed.endpoint.push('x');
        fake.after_lease = Some(changed);
        assert!(inspect(&id, &mut fake).is_err());
        assert_eq!(fake.opened, 0);
        fake.after_lease = None;
        assert!(inspect(&id, &mut fake).is_ok());
    }
    #[test] fn existing_protocol_or_endpoint_denies_claim() {
        let (id, mut fake) = fixture();
        let protocol = Lease::acquire(&["protocol", &id.serial]).unwrap();
        assert!(inspect(&id, &mut fake).is_err());
        drop(protocol);
        let endpoint = Lease::acquire(&["endpoint", &id.endpoint]).unwrap();
        assert!(inspect(&id, &mut fake).is_err());
        assert_eq!(fake.opened, 0);
        // First lock was rolled back after endpoint conflict.
        assert!(Lease::acquire(&["protocol", &id.serial]).is_ok());
        drop(endpoint);
        assert!(inspect(&id, &mut fake).is_ok());
    }
    #[test] fn failure_and_postclaim_identity_mismatch_release() {
        let (id, mut fake) = fixture();
        fake.fail = true;
        assert!(inspect(&id, &mut fake).is_err());
        fake.fail = false; fake.after.serial.push('x');
        assert!(inspect(&id, &mut fake).is_err());
        assert_eq!(fake.drops.get(), 1);
        fake.after = id.clone();
        assert!(inspect(&id, &mut fake).is_ok());
    }
    #[test] fn child_hold() {
        let Ok(key) = std::env::var("TMK_SYNTHETIC_CHILD_LEASE") else { return; };
        let _lease = Lease::acquire(&["protocol", &key]).unwrap();
        println!("TMK_CHILD_READY"); io::stdout().flush().unwrap();
        let mut line = String::new(); io::stdin().read_line(&mut line).unwrap();
    }
    #[test] fn actual_process_contention_and_crash_release() {
        let (id, mut fake) = fixture();
        let key = id.serial.clone();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("{}::child_hold", module_path!().split_once("::").unwrap().1), "--nocapture"])
            .env("TMK_SYNTHETIC_CHILD_LEASE", &key).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = lines.map_while(std::result::Result::ok).any(|line| line.contains("TMK_CHILD_READY"));
        assert!(ready);
        assert!(inspect(&id, &mut fake).is_err());
        assert_eq!(fake.opened, 0);
        assert!(Lease::acquire(&["process-other", &key]).is_ok());
        child.kill().unwrap(); child.wait().unwrap();
        assert!(inspect(&id, &mut fake).is_ok());
    }
}
