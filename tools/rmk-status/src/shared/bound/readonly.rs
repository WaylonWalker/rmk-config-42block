//! Temporary exact-selected USB owner for read-only inspection.
//! No edit gate, unlock, mutation, enrollment, or service management.
use super::*;

const ALLOWED:&[&str]=&["status","watch","waybar","watch-waybar","watch-waybar-profile","layout","behaviors"];
fn allowed(cmd:&str)->bool{ALLOWED.contains(&cmd)}
fn refusal()->Value{json!({"ok":false,"write_attempted":false,"error":"Temporary read-only owner accepts inspection only"})}
async fn peer(mut stream:UnixStream,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,
    stop:mpsc::Sender<()>,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>)->Result<(),String>{
    let command=match read_bound_frame(&mut stream).await{Ok(c)=>c,Err(_)=>return write_json(&mut stream,refusal()).await};
    // No stop, plan, legacy edit, bound JSON or arbitrary command. Lifetime
    // belongs only to the private parent stdin pipe. Not even a preview token.
    if !allowed(&command){return write_json(&mut stream,refusal()).await}
    serve_peer_command(stream,state,layouts,stop,false,editing,behavior_reads,command).await
}
async fn accept(listener:UnixListener,uid:u32,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,stop:mpsc::Sender<()>,
    editing:Arc<AtomicBool>)->Result<(),String>{
    let permits=Arc::new(Semaphore::new(MAX_PEERS));
    let behavior_reads=Arc::new(Semaphore::new(1));
    loop{
        let (stream,_)=listener.accept().await.map_err(|_|"Temporary owner listener failed")?;
        if stream.peer_cred().ok().is_none_or(|c|c.uid()!=uid){continue}
        let Ok(permit)=permits.clone().try_acquire_owned()else{continue};
        let (state,layouts,stop,editing)=(state.clone(),layouts.clone(),stop.clone(),editing.clone());
        let behavior_reads=behavior_reads.clone();
        tokio::spawn(async move{let _permit=permit;let _=peer(stream,state,layouts,stop,editing,behavior_reads).await;});
    }
}
async fn read_session<D:RynkDevice>(device:D,expected:&gate::Identity,state:&watch::Sender<Status>,
    layouts:&mut mpsc::Receiver<OwnerRequest>)->Result<(),String>{
    let (client,mut driver)=tokio::time::timeout(HANDSHAKE_TIMEOUT,device.connect()).await
        .map_err(|_|"Temporary read-only USB handshake timed out")?.map_err(|_|"Temporary USB connection unavailable")?;
    let work=async{
        let info=required(client.get_device_info()).await?;
        let reported=info_identity(&serde_json::to_value(info).map_err(|_|"Invalid reported USB identity")?)?;
        if &reported!=expected{return Err("Temporary USB descriptor/protocol identity mismatch".into())}
        let labels=layer_names();
        // Only one physical connection per temporary owner. No reconnect.
        let mut status=Status{connected:true,device:Some(reported.product.clone()),transport:Some("usb"),
            owner_identity:Some(reported.serial.clone()),session_generation:Some(1),
            guarded_single_hid_enabled:Some(false),edit_session:None,..Status::default()};
        refresh_live(&client,&mut status,&labels,|s|publish(state,s.clone())).await?;
        let mut tick=tokio::time::interval(RESYNC);tick.tick().await;
        loop{
            tokio::select!{
                topic=client.next_topic()=>{status.topic(topic,&labels);publish(state,status.clone());},
                _=tick.tick()=>{refresh_live(&client,&mut status,&labels,|s|publish(state,s.clone())).await?;},
                req=layouts.recv()=>match req{
                    Some(OwnerRequest::Layout(reply))=>{
                        if reply.is_closed(){continue}
                        let value=during_topics(&client,&labels,state,&mut status,inspect_layout(&client,"usb",&labels,None)).await;
                        let mut answer=match value{
                            Ok(v)=>v,Err(e)=>{let _=reply.send(layout_error(status.device.clone(),e));continue}
                        };
                        if answer.get("device_info").and_then(|v|info_identity(v).ok()).as_ref()!=Some(expected){
                            let _=reply.send(layout_error(status.device.clone(),"Temporary read-only layout identity changed".into()));
                            return Err("Temporary read-only identity changed".into())
                        }
                        answer["owner_identity"]=json!(&reported.serial);
                        answer["session_generation"]=json!(1);
                        answer["guarded_single_hid_enabled"]=json!(false);
                        let _=reply.send(answer);
                    },
                    Some(OwnerRequest::Behaviors(reply,_permit))=>{
                        if reply.is_closed(){continue}
                        let snapshot=status.clone();
                        let answer=during_topics(&client,&labels,state,&mut status,behavior_inspection::inspect(&client,&snapshot,||reply.is_closed())).await;
                        let _=reply.send(answer);
                    },
                    // Defense in depth: peer admission cannot enqueue these,
                    // and there is no EditLink or mutation call in this loop.
                    Some(OwnerRequest::Plan(_,_,_,_,reply))=>{let _=reply.send(refusal());},
                    #[cfg(feature="profile-switch-lab")]
                    Some(OwnerRequest::ProfileControl(_,reply))=>{let _=reply.send(profile_control::refused("Temporary read-only owner cannot perform profile control"));},
                    Some(OwnerRequest::Preview(_,_,reply)|OwnerRequest::Apply(_,reply)|OwnerRequest::Bound(_,_,reply)|OwnerRequest::BehaviorBound(_,_,reply))=>{let _=reply.send(refusal());},
                    None=>return Ok(())
                }
            }
        }
    };
    tokio::select!{result=work=>result,_=driver.run(&client)=>Err("Temporary read-only USB connection ended".into())}
}
async fn run(selection:&BoundSelection,state:&watch::Sender<Status>,layouts:&mut mpsc::Receiver<OwnerRequest>)->Result<(),String>{
    match selection.discover().await?{
        Some((Device::Usb(d),identity))=>read_session(d,&identity,state,layouts).await,
        _=>Err("Exact selected USB keyboard unavailable; no alternate device was opened".into())
    }
}
async fn parent_closed(shutdown:Arc<AtomicBool>){
    while !shutdown.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(50)).await}
}
fn absent(path:&Path)->bool{path.symlink_metadata().is_err_and(|e|e.kind()==io::ErrorKind::NotFound)}
pub(crate) async fn serve(opt:&Options)->Result<(),String>{
    let path=opt.socket.as_ref().ok_or("Missing temporary reader socket")?;
    let selection=opt.bound_read.as_ref().ok_or("Missing exact temporary reader selection")?;
    let uid=safe_path(path,true)?;
    let serial_path=path.parent().ok_or("Missing runtime directory")?.join(follow::serial_guard_name(selection.expected_serial()));
    if path==&serial_path{return Err("Temporary reader socket must differ from serial lease".into())}
    // Only bind absent paths. Existing sockets, even stale ones, are never
    // unlinked by this owner; the shared bind guard removes only its inode.
    let (listener,guard)=bind(path)?;
    let (serial_listener,serial_guard)=bind(&serial_path)?;
    let(state,rx)=watch::channel(Status::disconnected(opt,None));let(tx,mut requests)=mpsc::channel(4);
    let(stop,_stop_rx)=mpsc::channel(1);let editing=Arc::new(AtomicBool::new(false));
    let shutdown=Arc::new(AtomicBool::new(false));
    let parent=shutdown.clone();
    std::thread::spawn(move||{let _=std::io::copy(&mut std::io::stdin(),&mut std::io::sink());parent.store(true,Ordering::Release);});
    let result=tokio::select!{
        r=accept(listener,uid,rx,tx,stop,editing)=>r,
        r=run(selection,&state,&mut requests)=>r,
        _=parent_closed(shutdown)=>Ok(())
    };
    // Readers are cancellable because they never unlock or write. Dropping
    // the driver precedes releasing the exact serial lease and private path.
    drop(serial_listener);drop(serial_guard);drop(guard);
    if !absent(path)||!absent(&serial_path){return Err("Temporary reader teardown not proved; inspect exact sockets before proceeding".into())}
    result
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn only_read_commands_are_admitted(){
        for command in ALLOWED{assert!(allowed(command));}
        for command in ["stop","plan-key 0 0 0 A B","plan-layer-key 1 0 0 No Transparent","edit-preview 0 0 0 B","edit-apply token","{\"version\":1}","{\"version\":2}","layout extra","set-macro 0 SECRET","get-macro 0",""]{assert!(!allowed(command));}
    }
    #[tokio::test]
    async fn mutation_commands_never_reach_owner_queue(){
        let(_state,rx)=watch::channel(Status{connected:true,..Status::default()});let(tx,mut requests)=mpsc::channel(4);
        let(stop,_)=mpsc::channel(1);
        for cmd in ["stop","edit-preview 0 0 0 B","edit-apply token","plan-key 0 0 0 A B","set-macro 0 SECRET","get-macro 0","{\"version\":1}","{\"version\":2}"]{
            let(mut client,server)=UnixStream::pair().unwrap();
            let h=tokio::spawn(peer(server,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false)),Arc::new(Semaphore::new(1))));
            client.write_all(format!("{cmd}\n").as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(client).read_line(&mut line).await.unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
            assert!(requests.try_recv().is_err());h.await.unwrap().unwrap();
        }
    }
    #[tokio::test]
    async fn temporary_read_only_owner_shares_single_behavior_summary_permit(){
        let(_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),transport:Some("usb"),owner_identity:Some("rynk:fixture".into()),session_generation:Some(1),..Status::default()});
        let(tx,mut requests)=mpsc::channel(4);let(stop,_)=mpsc::channel(1);
        let editing=Arc::new(AtomicBool::new(false));let gate=Arc::new(Semaphore::new(1));
        let(mut a,b)=UnixStream::pair().unwrap();
        let first=tokio::spawn(peer(b,rx.clone(),tx.clone(),stop.clone(),editing.clone(),gate.clone()));
        a.write_all(b"behaviors\n").await.unwrap();
        let OwnerRequest::Behaviors(reply,permit)=requests.recv().await.unwrap()else{panic!("expected read-only summary")};
        let(mut a2,b2)=UnixStream::pair().unwrap();
        let second=tokio::spawn(peer(b2,rx,tx,stop,editing,gate.clone()));
        a2.write_all(b"behaviors\n").await.unwrap();let mut line=String::new();
        BufReader::new(a2).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["error"],"Behavior read already in progress");
        second.await.unwrap().unwrap();assert!(requests.try_recv().is_err());
        drop(a);first.await.unwrap().unwrap();assert!(reply.is_closed());assert_eq!(gate.available_permits(),0);
        drop(permit);drop(reply);assert_eq!(gate.available_permits(),1);
    }
    #[tokio::test]
    async fn parent_eof_fence_returns_only_on_signal(){
        let s=Arc::new(AtomicBool::new(false));assert!(tokio::time::timeout(Duration::from_millis(5),parent_closed(s.clone())).await.is_err());
        s.store(true,Ordering::Release);tokio::time::timeout(Duration::from_millis(100),parent_closed(s)).await.unwrap();
    }
}
