//! Opt-in, local-only read-only shared session. Exactly one owner opens the
//! chosen USB/BLE link. Clients only send a small fixed vocabulary over AF_UNIX.
use super::*;
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Semaphore, mpsc, oneshot, watch},
};

const IO_TIMEOUT: Duration = Duration::from_secs(3);
const LAYOUT_REPLY_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
const MAX_PEERS: usize = 16;
type LayoutRequest = oneshot::Sender<Value>;

fn safe_path_in(runtime: &Path, path: &Path, create: bool) -> Result<u32,String> {
    // Linux-only application: /proc/self is owned by this process's UID.
    let uid=fs::metadata("/proc/self").map_err(|e|e.to_string())?.uid();
    let meta=fs::symlink_metadata(runtime).map_err(|e|format!("XDG_RUNTIME_DIR: {e}"))?;
    if !runtime.is_absolute() || !meta.is_dir() || meta.uid()!=uid || meta.mode() & 0o077 != 0 {
        return Err("XDG_RUNTIME_DIR must be an absolute private directory owned by this user".into());
    }
    let dir=runtime.join("tmk-rmk");
    if path.parent()!=Some(dir.as_path()) || path.file_name().is_none() {
        return Err(format!("Socket must be directly inside {}",dir.display()));
    }
    if create {
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {},
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists => {},
            Err(e) => return Err(format!("Create socket directory: {e}")),
        }
    }
    let meta=fs::symlink_metadata(&dir).map_err(|e|format!("Socket directory: {e}"))?;
    if !meta.is_dir() || meta.uid()!=uid || meta.mode() & 0o077 != 0 {
        return Err("Socket directory must be private, owner-owned, and not a symlink".into());
    }
    Ok(uid)
}

fn safe_path(path: &Path, create:bool) -> Result<u32,String> {
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    safe_path_in(Path::new(&runtime),path,create)
}

struct SocketGuard { path:PathBuf, dev:u64, ino:u64 }
impl Drop for SocketGuard {
    fn drop(&mut self) {
        // Remove only this listener's original socket, never another file.
        if let Ok(meta)=fs::symlink_metadata(&self.path) {
            if meta.file_type().is_socket() && meta.dev()==self.dev && meta.ino()==self.ino {
                let _=fs::remove_file(&self.path);
            }
        }
    }
}

fn bind(path: &Path) -> Result<(UnixListener,SocketGuard),String> {
    // Never unlink stale/foreign paths automatically.
    let listener=UnixListener::bind(path).map_err(|e|format!("Bind socket {}: {e}; inspect any existing owner/socket before restarting",path.display()))?;
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    let guard=SocketGuard{path:path.to_owned(),dev:meta.dev(),ino:meta.ino()};
    fs::set_permissions(path,fs::Permissions::from_mode(0o600)).map_err(|e|e.to_string())?;
    Ok((listener,guard))
}

fn layout_error(device:Option<String>,reason:String)->Value {
    json!({"connected":false,"device":device,"transport":null,"error":reason,
        "layout":null,"keymap":null,"lock":null,"device_info":null,"capabilities":null})
}
fn encoded(status:&Status, for_waybar:bool)->Value {
    if for_waybar { waybar(status) } else { serde_json::to_value(status).expect("status serializes") }
}
fn publish(state:&watch::Sender<Status>, next:Status) {
    state.send_if_modified(|old| {
        if *old==next { false } else { *old=next; true }
    });
}
async fn write_json(stream:&mut UnixStream,value:Value)->Result<(),String> {
    let mut data=serde_json::to_vec(&value).map_err(|e|e.to_string())?;
    data.push(b'\n');
    if data.len() as u64>MAX_RESPONSE { return Err("Response exceeds size limit".into()) }
    tokio::time::timeout(IO_TIMEOUT,stream.write_all(&data)).await
        .map_err(|_| "Socket client write timed out".to_string())?
        .map_err(|e|e.to_string())
}

async fn read_request(stream:&mut UnixStream)->Result<String,String> {
    // Read exactly one bounded ASCII command, terminated by newline.
    tokio::time::timeout(IO_TIMEOUT,async {
        let mut line=Vec::with_capacity(32);
        for _ in 0..64 {
            let byte=stream.read_u8().await.map_err(|e|e.to_string())?;
            if byte==b'\n' {
                return String::from_utf8(line).map_err(|_|"Invalid request".to_string())
            }
            line.push(byte);
        }
        Err("Request exceeds size limit".into())
    }).await.map_err(|_|"Socket request timed out".to_string())?
}

async fn serve_peer(mut stream:UnixStream, mut state:watch::Receiver<Status>,
    layouts:mpsc::Sender<LayoutRequest>, stop:mpsc::Sender<()>) -> Result<(),String> {
    let command=read_request(&mut stream).await?;
    match command.as_str() {
        "status"|"waybar" => {
            let value=encoded(&state.borrow(),command=="waybar");
            write_json(&mut stream,value).await
        }
        "watch"|"watch-waybar" => {
            let wb=command=="watch-waybar";
            loop {
                let value=encoded(&state.borrow_and_update(),wb);
                write_json(&mut stream,value).await?;
                let mut byte=[0u8;1];
                tokio::select! {
                    changed=state.changed()=>if changed.is_err(){return Ok(())},
                    // Detect a disconnected or misbehaving subscriber even if the status is idle.
                    _=stream.read(&mut byte)=>return Ok(())
                }
            }
        }
        "layout" => {
            let snapshot=state.borrow().clone();
            let answer=if !snapshot.connected {
                layout_error(snapshot.device,snapshot.error.unwrap_or_else(||"Keyboard disconnected".into()))
            } else {
                let (tx,rx)=oneshot::channel();
                if layouts.try_send(tx).is_err() {
                    layout_error(snapshot.device,"Layout request queue is busy".into())
                } else {
                    match tokio::time::timeout(LAYOUT_REPLY_TIMEOUT,rx).await {
                        Ok(Ok(v))=>v,
                        _=>layout_error(snapshot.device,"Shared layout request interrupted or timed out".into())
                    }
                }
            };
            write_json(&mut stream,answer).await
        }
        "stop" => {
            write_json(&mut stream,json!({"stopped":true})).await?;
            let _=stop.try_send(());
            Ok(())
        }
        _=>write_json(&mut stream,json!({"error":"Unsupported read-only socket command"})).await
    }
}

async fn accept_loop(listener:UnixListener, uid:u32, state:watch::Receiver<Status>,
    layouts:mpsc::Sender<LayoutRequest>, stop:mpsc::Sender<()>) -> Result<(),String> {
    let permits=Arc::new(Semaphore::new(MAX_PEERS));
    loop {
        let (stream,_)=listener.accept().await.map_err(|e|e.to_string())?;
        if stream.peer_cred().map(|cred|cred.uid()!=uid).unwrap_or(true) { continue }
        let Ok(permit)=permits.clone().try_acquire_owned() else { continue };
        let (state,layouts,stop)=(state.clone(),layouts.clone(),stop.clone());
        tokio::spawn(async move {
            let _permit=permit;
            let _=serve_peer(stream,state,layouts,stop).await;
        });
    }
}

// Same upstream Rynk driver, discovery and refresh helpers as direct mode.
// While a layout is read, the driver keeps pumping protocol traffic, and the
// single consumer resumes status topics immediately afterwards.
async fn broker_session<D:RynkDevice>(device:D,transport:&'static str,labels:&[String],
    state:&watch::Sender<Status>, layouts:&mut mpsc::Receiver<LayoutRequest>)->Result<(),String> {
    let label=device.label();
    let (client,mut driver)=tokio::time::timeout(HANDSHAKE_TIMEOUT,device.connect()).await
        .map_err(|_|format!("{label}: Rynk handshake timed out"))?
        .map_err(|e|format!("{label}: {e}"))?;
    let work=async {
        let info=required(client.get_device_info()).await?;
        let mut status=Status{connected:true,device:Some(info.product_name.to_string()),
            transport:Some(transport),..Status::default()};
        refresh(&client,&mut status,labels).await?;
        publish(state,status.clone());
        let mut tick=tokio::time::interval(RESYNC);
        tick.tick().await;
        loop {
            tokio::select! {
                topic=client.next_topic()=>{status.topic(topic,labels);publish(state,status.clone());},
                _=tick.tick()=>{refresh(&client,&mut status,labels).await?;publish(state,status.clone());},
                req=layouts.recv()=>{
                    if let Some(req)=req {
                        if !req.is_closed() {
                            let answer=inspect_layout(&client,transport,labels).await
                                .unwrap_or_else(|e|layout_error(status.device.clone(),e));
                            let _=req.send(answer);
                        }
                    } else {return Ok(())}
                }
            }
        }
    };
    tokio::select! {
        err=driver.run(&client)=>Err(format!("{label}: {err}")),
        result=work=>result
    }
}

async fn owner_loop(opt:&Options,state:watch::Sender<Status>,mut layouts:mpsc::Receiver<LayoutRequest>) {
    let labels=layer_names();
    loop {
        let result=match discover_one(opt).await {
            Ok(Some(Device::Usb(d)))=>broker_session(d,"usb",&labels,&state,&mut layouts).await,
            Ok(Some(Device::Ble(d)))=>broker_session(d,"ble",&labels,&state,&mut layouts).await,
            Ok(None)=>Ok(()),
            Err(e)=>Err(e)
        };
        let error=result.err();
        publish(&state,Status::disconnected(opt,error.clone()));
        // Finish any request queued just before the link disconnected, rather
        // than accidentally handling it against a later session.
        while let Ok(req)=layouts.try_recv() {
            let _=req.send(layout_error(opt.device.clone(),error.clone().unwrap_or_else(||"Keyboard disconnected".into())));
        }
        let delay=tokio::time::sleep(RETRY);
        tokio::pin!(delay);
        loop {
            tokio::select! {
                _=&mut delay=>break,
                req=layouts.recv()=>match req {
                    Some(req)=>{let _=req.send(layout_error(opt.device.clone(),error.clone().unwrap_or_else(||"Keyboard disconnected".into())));},
                    None=>return,
                }
            }
        }
    }
}

pub(super) async fn serve(opt:&Options)->Result<(),String> {
    let path=opt.socket.as_ref().ok_or("Missing socket path")?;
    let uid=safe_path(path,true)?;
    let (listener,_guard)=bind(path)?;
    let (state,state_rx)=watch::channel(Status::disconnected(opt,None));
    let (layout_tx,layout_rx)=mpsc::channel(4);
    let (stop_tx,mut stop_rx)=mpsc::channel(1);
    eprintln!("Shared read-only RMK owner listening on {}",path.display());
    tokio::select! {
        r=accept_loop(listener,uid,state_rx,layout_tx,stop_tx)=>r,
        _=owner_loop(opt,state,layout_rx)=>Ok(()),
        _=stop_rx.recv()=>Ok(())
    }
}

pub(super) async fn client(opt:&Options)->Result<(),String> {
    let path=opt.socket.as_ref().ok_or("Missing socket path")?;
    let uid=safe_path(path,false)?;
    let meta=fs::symlink_metadata(path).map_err(|e|format!("Shared socket unavailable: {e}"))?;
    if !meta.file_type().is_socket() || meta.uid()!=uid || meta.mode()&0o077!=0 {
        return Err("Shared socket is not a private owner-owned Unix socket".into());
    }
    let mut stream=tokio::time::timeout(IO_TIMEOUT,UnixStream::connect(path)).await
        .map_err(|_|"Shared socket connect timed out".to_string())?
        .map_err(|e|format!("Shared socket unavailable: {e}"))?;
    if stream.peer_cred().map_err(|e|e.to_string())?.uid()!=uid {
        return Err("Shared socket owner UID mismatch".into());
    }
    let request=if opt.stop {"stop"} else if opt.layout {"layout"} else if opt.watch {
        if opt.waybar {"watch-waybar"} else {"watch"}
    } else if opt.waybar {"waybar"} else {"status"};
    stream.write_all(format!("{request}\n").as_bytes()).await.map_err(|e|e.to_string())?;
    let mut reader=BufReader::new(stream);
    let mut first=true;
    loop {
        let mut line=String::new();
        let mut bounded=(&mut reader).take(MAX_RESPONSE+1);
        let read=bounded.read_line(&mut line);
        let n=if first {
            tokio::time::timeout(LAYOUT_REPLY_TIMEOUT+IO_TIMEOUT,read).await.map_err(|_|"Shared owner response timed out".to_string())?
        } else { read.await }.map_err(|e|e.to_string())?;
        first=false;
        if n==0 { return Err("Shared owner disconnected".into()) }
        if n as u64>MAX_RESPONSE || !line.ends_with('\n') { return Err("Invalid shared owner response".into()) }
        let value:Value=serde_json::from_str(&line).map_err(|e|format!("Invalid shared owner JSON: {e}"))?;
        println!("{value}");
        let _=std::io::Write::flush(&mut std::io::stdout());
        if !opt.watch { return Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn shared_watch_and_layout_use_same_fake_session() {
        let (state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),layer:Some(0),..Status::default()});
        let (layout_tx,mut layout_rx)=mpsc::channel(4);
        let (stop_tx,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),layout_tx.clone(),stop_tx.clone()));
        a.write_all(b"watch\n").await.unwrap();
        let mut reader=BufReader::new(a);
        let mut line=String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],0);
        let (mut a2,b2)=UnixStream::pair().unwrap();
        let peer2=tokio::spawn(serve_peer(b2,rx.clone(),layout_tx.clone(),stop_tx.clone()));
        a2.write_all(b"watch\n").await.unwrap();
        let mut reader2=BufReader::new(a2);
        let mut line2=String::new();
        reader2.read_line(&mut line2).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line2).unwrap()["layer"],0);
        publish(&state,Status{connected:true,device:Some("shortblock".into()),layer:Some(4),..Status::default()});
        line.clear(); reader.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],4);
        line2.clear(); reader2.read_line(&mut line2).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line2).unwrap()["layer"],4);

        let (mut c,d)=UnixStream::pair().unwrap();
        let inspector=tokio::spawn(serve_peer(d,rx,layout_tx,stop_tx));
        c.write_all(b"layout\n").await.unwrap();
        // The sole fake session handles the request while the watcher remains open.
        layout_rx.recv().await.unwrap().send(json!({"connected":true,"layout":{"fixture":true}})).unwrap();
        let mut result=String::new();
        BufReader::new(c).read_line(&mut result).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap()["layout"]["fixture"],true);
        inspector.await.unwrap().unwrap();
        drop(reader); peer.await.unwrap().unwrap();
        drop(reader2); peer2.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn refuses_duplicate_bind_and_preserves_regular_files_and_symlinks() {
        // Fresh, private runtime root; do not touch actual user runtime paths.
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root=std::env::temp_dir().join(format!("rmk-socket-test-{}-{nonce}",std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let path=root.join("tmk-rmk/test.sock");
        safe_path_in(&root,&path,true).unwrap();
        let (listener,guard)=bind(&path).unwrap();
        assert!(bind(&path).is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_socket());
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode()&0o777,0o600);
        drop(listener); drop(guard);
        assert!(!path.exists());
        fs::write(&path,b"not a socket").unwrap();
        assert!(bind(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(),b"not a socket");
        fs::remove_file(&path).unwrap();
        let target=root.join("target");
        fs::write(&target,b"unrelated").unwrap();
        std::os::unix::fs::symlink(&target,&path).unwrap();
        assert!(bind(&path).is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&target).unwrap(),b"unrelated");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn refuses_unrecognized_command_and_replies_to_stop() {
        let (_state,rx)=watch::channel(Status::default());
        let (layout_tx,_)=mpsc::channel(4);
        let (stop_tx,mut stop_rx)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),layout_tx.clone(),stop_tx.clone()));
        a.write_all(b"unlock\n").await.unwrap();
        let mut result=String::new();
        BufReader::new(a).read_line(&mut result).await.unwrap();
        assert!(serde_json::from_str::<Value>(&result).unwrap()["error"].is_string());
        peer.await.unwrap().unwrap();
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,layout_tx,stop_tx));
        a.write_all(b"stop\n").await.unwrap();
        result.clear(); BufReader::new(a).read_line(&mut result).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap()["stopped"],true);
        assert_eq!(stop_rx.recv().await,Some(()));
        peer.await.unwrap().unwrap();
    }
}
