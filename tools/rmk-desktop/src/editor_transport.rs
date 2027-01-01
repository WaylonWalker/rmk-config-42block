//! Linux-only client for the local identity-bound owner. No device I/O.
use crate::editor_state::{ApplyRequest,BoundReply,PreviewRequest,Session};
use serde::Serialize;
use std::{fs,io::{self,Read,Write},mem,os::fd::{AsRawFd,FromRawFd,OwnedFd},
    os::unix::{ffi::OsStrExt,fs::{FileTypeExt,MetadataExt},net::UnixStream},
    path::Path,time::{Duration,Instant}};

const MAX_REQUEST:usize=4096;
const MAX_REPLY:usize=16*1024;
const IO_TIMEOUT:Duration=Duration::from_secs(3);
const EDIT_TIMEOUT:Duration=Duration::from_secs(94);
#[derive(Debug,Clone,Serialize)]
#[serde(tag="op",content="data",rename_all="snake_case")]
pub enum Request{Preview(PreviewRequest),Apply(ApplyRequest)}
impl Request{
    pub fn request_id(&self)->u64 {self.binding().2}
    fn binding(&self)->(&Session,u64,u64){match self{
        Self::Preview(r)=>(&r.session,r.capture_id,r.request_id),
        Self::Apply(r)=>(&r.session,r.capture_id,r.request_id),
    }}
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
struct SocketStamp{uid:u32,dev:u64,ino:u64}
fn inspect(runtime:&Path,path:&Path)->Result<SocketStamp,String>{
    let uid=fs::metadata("/proc/self").map_err(|e|e.to_string())?.uid();
    let parent=runtime.join("tmk-rmk");
    if !runtime.is_absolute()||path.parent()!=Some(parent.as_path())||path.file_name().is_none(){
        return Err("Expected socket directly under private XDG_RUNTIME_DIR/tmk-rmk".into())
    }
    for dir in [runtime,parent.as_path()]{
        let m=fs::symlink_metadata(dir).map_err(|e|e.to_string())?;
        if !m.is_dir()||m.uid()!=uid||m.mode()&0o077!=0{return Err("Private owner directory changed".into())}
    }
    let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !m.file_type().is_socket()||m.uid()!=uid||m.mode()&0o777!=0o600{
        return Err("Owner socket is not a private 0600 Unix socket".into())
    }
    Ok(SocketStamp{uid,dev:m.dev(),ino:m.ino()})
}
fn peer_uid(stream:&UnixStream)->Result<u32,String>{
    let mut cred=libc::ucred{pid:0,uid:0,gid:0};
    let mut len=mem::size_of::<libc::ucred>() as libc::socklen_t;
    // Kernel returns the peer credentials on this exact connected AF_UNIX fd.
    let rc=unsafe{libc::getsockopt(stream.as_raw_fd(),libc::SOL_SOCKET,libc::SO_PEERCRED,
        (&mut cred as *mut libc::ucred).cast(),&mut len)};
    if rc!=0||len as usize!=mem::size_of::<libc::ucred>()||cred.pid<=0{
        return Err("Cannot verify Unix peer credentials".into())
    }
    Ok(cred.uid)
}
fn wait_fd(fd:libc::c_int,event:libc::c_short,deadline:Instant,cancelled:&impl Fn()->bool)->Result<(),String>{
    loop{
        if cancelled(){return Err("Owner request cancelled; no retry".into())}
        let left=deadline.checked_duration_since(Instant::now()).ok_or("Owner request timed out")?;
        if left.is_zero(){return Err("Owner request timed out".into())}
        let mut p=libc::pollfd{fd,events:event,revents:0};
        let ms=left.as_millis().clamp(1,100) as libc::c_int;
        let rc=unsafe{libc::poll(&mut p,1,ms)};
        if rc<0{
            let e=io::Error::last_os_error();if e.kind()==io::ErrorKind::Interrupted{continue}
            return Err(e.to_string())
        }
        if rc>0{
            if p.revents&libc::POLLNVAL!=0{return Err("Owner socket invalid".into())}
            return Ok(())
        }
    }
}
fn connect(path:&Path,cancelled:&impl Fn()->bool)->Result<UnixStream,String>{
    let bytes=path.as_os_str().as_bytes();
    let mut addr:libc::sockaddr_un=unsafe{mem::zeroed()};
    if bytes.is_empty()||bytes.contains(&0)||bytes.len()>=addr.sun_path.len(){return Err("Unix socket path too long or invalid".into())}
    addr.sun_family=libc::AF_UNIX as _;
    for (dst,b) in addr.sun_path.iter_mut().zip(bytes){*dst=*b as libc::c_char;}
    let len=(mem::offset_of!(libc::sockaddr_un,sun_path)+bytes.len()+1) as libc::socklen_t;
    let fd=unsafe{libc::socket(libc::AF_UNIX,libc::SOCK_STREAM|libc::SOCK_CLOEXEC|libc::SOCK_NONBLOCK,0)};
    if fd<0{return Err(io::Error::last_os_error().to_string())}
    let fd=unsafe{OwnedFd::from_raw_fd(fd)};
    if cancelled(){return Err("Owner request cancelled".into())}
    let rc=unsafe{libc::connect(fd.as_raw_fd(),(&addr as *const libc::sockaddr_un).cast(),len)};
    if rc!=0{
        let e=io::Error::last_os_error();
        // AF_UNIX EAGAIN means backlog full, not an admitted connection.
        // Do not loop or retry connecting.
        if e.raw_os_error()!=Some(libc::EINPROGRESS){return Err(format!("Owner connect: {e}"))}
        wait_fd(fd.as_raw_fd(),libc::POLLOUT,Instant::now()+IO_TIMEOUT,cancelled)?;
        let mut error:libc::c_int=0;let mut n=mem::size_of::<libc::c_int>() as libc::socklen_t;
        let rc=unsafe{libc::getsockopt(fd.as_raw_fd(),libc::SOL_SOCKET,libc::SO_ERROR,(&mut error as *mut libc::c_int).cast(),&mut n)};
        if rc!=0||error!=0||n as usize!=mem::size_of::<libc::c_int>(){return Err("Owner connect did not complete".into())}
    }
    Ok(UnixStream::from(fd))
}
#[derive(Serialize)]
struct Wire<'a,T>{version:u8,request:&'a T}
pub fn exchange(path:&Path,request:&Request,cancelled:impl Fn()->bool)->Result<BoundReply,String>{
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR missing")?;
    exchange_at(Path::new(&runtime),path,request,cancelled,EDIT_TIMEOUT)
}
fn exchange_at(runtime:&Path,path:&Path,request:&Request,cancelled:impl Fn()->bool,timeout:Duration)->Result<BoundReply,String>{
    let (session,capture,id)=request.binding();
    exchange_versioned(runtime,path,session,capture,id,&Wire{version:1,request},cancelled,timeout,MAX_REPLY)
}
pub(crate) fn exchange_behavior(path:&Path,request:&crate::combo_editor::Request,cancelled:impl Fn()->bool)->Result<BoundReply,String>{
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR missing")?;
    let (session,capture,id)=request.binding();
    exchange_versioned(Path::new(&runtime),path,session,capture,id,&Wire{version:2,request},cancelled,Duration::from_secs(145),128*1024)
}
fn exchange_versioned<T:Serialize>(runtime:&Path,path:&Path,session:&Session,capture:u64,id:u64,wire:&Wire<'_,T>,
    cancelled:impl Fn()->bool,timeout:Duration,max_reply:usize)->Result<BoundReply,String>{
    if path.to_str()!=Some(session.socket.as_str())||!session.valid()||capture==0||id==0{
        return Err("Invalid selected owner request binding".into())
    }
    let stamp=inspect(runtime,path)?;
    let mut line=serde_json::to_vec(wire).map_err(|e|e.to_string())?;
    line.push(b'\n');
    if line.len()>MAX_REQUEST{return Err("Owner request exceeds versioned frame bound".into())}
    let mut stream=connect(path,&cancelled)?;
    if peer_uid(&stream)?!=stamp.uid||inspect(runtime,path)?!=stamp{
        return Err("Owner path or peer changed before request".into())
    }
    let write_deadline=Instant::now()+IO_TIMEOUT;
    // Transmit one frame only. Partial socket I/O writes the remaining bytes
    // of this same frame; never resend or re-open following any error.
    let mut offset=0;
    while offset<line.len(){
        wait_fd(stream.as_raw_fd(),libc::POLLOUT,write_deadline,&cancelled)?;
        if cancelled(){return Err("Owner request cancelled; no retry".into())}
        match stream.write(&line[offset..]){
            Ok(0)=>return Err("Owner disconnected while sending request".into()),
            Ok(n)=>offset+=n,
            Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::Interrupted)=>continue,
            Err(e)=>return Err(e.to_string()),
        }
    }
    let deadline=Instant::now()+timeout;
    let mut reply=Vec::new();let mut buf=[0u8;1024];
    loop{
        wait_fd(stream.as_raw_fd(),libc::POLLIN,deadline,&cancelled)?;
        match stream.read(&mut buf){
            Ok(0)=>return Err("Owner closed before a complete response".into()),
            Ok(n)=>{
                if reply.len()+n>max_reply{return Err("Owner reply exceeds bound".into())}
                reply.extend_from_slice(&buf[..n]);
                if let Some(i)=reply.iter().position(|&b|b==b'\n'){
                    if i+1!=reply.len(){return Err("Unexpected extra bytes in owner response".into())}
                    break
                }
            }
            Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::Interrupted)=>continue,
            Err(e)=>return Err(e.to_string()),
        }
    }
    if cancelled()||peer_uid(&stream)?!=stamp.uid||inspect(runtime,path)?!=stamp{
        return Err("Owner changed or request cancelled before receipt".into())
    }
    let receipt:BoundReply=serde_json::from_slice(&reply).map_err(|_|"Owner did not return a strict bound receipt".to_owned())?;
    if !receipt.matches(session,capture,id){return Err("Owner response identity/capture/request mismatch".into())}
    Ok(receipt)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::editor_state::{Position,hid};
    use serde_json::{json,Value};
    use std::{os::unix::{fs::PermissionsExt,net::UnixListener},sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering}},thread};
    static NEXT:AtomicU64=AtomicU64::new(1);
    struct Fixture{runtime:std::path::PathBuf,path:std::path::PathBuf,listener:Option<UnixListener>}
    impl Fixture{
        fn new()->Self{
            let runtime=std::env::temp_dir().join(format!("tmk-edit-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&runtime).unwrap();fs::set_permissions(&runtime,fs::Permissions::from_mode(0o700)).unwrap();
            let parent=runtime.join("tmk-rmk");fs::create_dir(&parent).unwrap();fs::set_permissions(&parent,fs::Permissions::from_mode(0o700)).unwrap();
            let path=parent.join("owner.sock");let listener=UnixListener::bind(&path).unwrap();
            fs::set_permissions(&path,fs::Permissions::from_mode(0o600)).unwrap();
            Self{runtime,path,listener:Some(listener)}
        }
        fn request(&self)->Request{
            Request::Preview(PreviewRequest{session:Session{socket:self.path.to_str().unwrap().into(),product:"fixture".into(),
                serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,instance:"12".repeat(16),generation:1},
                capture_id:2,request_id:3,position:Position{layer:1,row:1,col:1},expected_old:hid("A").unwrap(),candidate_name:"B".into()})
        }
        fn run(&mut self,serve:impl FnOnce(UnixStream,Value)+Send+'static)->thread::JoinHandle<()>{
            let listener=self.listener.take().unwrap();
            thread::spawn(move||{
                let (mut stream,_)=listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut line=String::new();
                std::io::BufRead::read_line(&mut std::io::BufReader::new(&mut stream),&mut line).unwrap();
                let v=serde_json::from_str(&line).unwrap();
                serve(stream,v);
            })
        }
    }
    impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.runtime);}}
    fn response(v:&Value)->Value{
        let d=&v["request"]["data"];
        json!({"session":d["session"],"capture_id":d["capture_id"],"request_id":d["request_id"],
            "result":{"ok":false,"error":"fixture only","write_attempted":false}})
    }
    #[test]
    fn actual_unix_socket_transmits_one_versioned_request_and_verifies_reply(){
        let mut f=Fixture::new();let r=f.request();
        let thread=f.run(|mut stream,v|{
            assert_eq!(v["version"],1);assert_eq!(v["request"]["op"],"preview");
            assert_eq!(v["request"]["data"]["candidate_name"],"B");
            stream.write_all(format!("{}\n",response(&v)).as_bytes()).unwrap();
            let mut tail=[0];assert_eq!(stream.read(&mut tail).unwrap(),0);
        });
        let answer=exchange_at(&f.runtime,&f.path,&r,||false,Duration::from_secs(3)).unwrap();
        let (s,c,id)=r.binding();assert!(answer.matches(s,c,id));thread.join().unwrap();
    }
    #[test]
    fn wrong_capture_serial_or_nonce_and_unbound_rejection_never_become_receipt(){
        for field in ["capture_id","serial","instance","request_id","raw"]{
            let mut f=Fixture::new();let r=f.request();let worker=f.run(move|mut stream,v|{
                let mut result=response(&v);
                match field{"capture_id"=>result["capture_id"]=json!(99),"serial"=>result["session"]["serial"]=json!("rynk:other"),
                    "instance"=>result["session"]["instance"]=json!("33".repeat(16)),"request_id"=>result["request_id"]=json!(99),
                    _=>result=json!({"ok":false,"error":"raw","write_attempted":false})}
                stream.write_all(format!("{result}\n").as_bytes()).unwrap();
            });
            assert!(exchange_at(&f.runtime,&f.path,&r,||false,Duration::from_secs(3)).is_err());worker.join().unwrap();
        }
    }
    #[test]
    fn replacing_socket_path_during_exchange_invalidates_receipt(){
        let mut f=Fixture::new();let r=f.request();let path=f.path.clone();
        let worker=f.run(move|mut stream,v|{
            fs::remove_file(&path).unwrap();
            let replacement=UnixListener::bind(&path).unwrap();fs::set_permissions(&path,fs::Permissions::from_mode(0o600)).unwrap();
            stream.write_all(format!("{}\n",response(&v)).as_bytes()).unwrap();
            let mut b=[0];assert_eq!(stream.read(&mut b).unwrap(),0);
            drop(replacement);
        });
        assert!(exchange_at(&f.runtime,&f.path,&r,||false,Duration::from_secs(3)).is_err());worker.join().unwrap();
    }
    #[test]
    fn invalid_socket_permissions_refused_without_connect(){
        let f=Fixture::new();let r=f.request();fs::set_permissions(&f.path,fs::Permissions::from_mode(0o666)).unwrap();
        assert!(exchange_at(&f.runtime,&f.path,&r,||false,Duration::from_secs(1)).is_err());
    }
    #[test]
    fn truncated_response_and_cancelled_inflight_request_fail_closed(){
        let mut f=Fixture::new();let r=f.request();let worker=f.run(|mut stream,_|{stream.write_all(b"{").unwrap();});
        assert!(exchange_at(&f.runtime,&f.path,&r,||false,Duration::from_secs(1)).is_err());worker.join().unwrap();
        let mut f=Fixture::new();let r=f.request();let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();
        let worker=f.run(move|mut stream,_|{c.store(true,Ordering::Release);let mut b=[0];assert_eq!(stream.read(&mut b).unwrap(),0);});
        assert!(exchange_at(&f.runtime,&f.path,&r,||cancel.load(Ordering::Acquire),Duration::from_secs(2)).is_err());worker.join().unwrap();
    }
}
