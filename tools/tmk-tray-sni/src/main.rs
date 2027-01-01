//! Optional KDE/freedesktop StatusNotifierItem. No HID, owner, service or
//! firmware access: one existing TMK panel NDJSON subscriber only.
use ksni::{Tray, TrayMethods, ToolTip, Category, Status, Orientation, MenuItem};
use ksni::menu::StandardItem;
use serde::Deserialize;
use std::{collections::HashSet, env, io, os::{fd::AsRawFd,unix::fs::{MetadataExt, PermissionsExt,OpenOptionsExt}}, path::{Path,PathBuf}, process::Stdio, time::Duration};
use tokio::{io::{AsyncBufReadExt,BufReader},process::Command,sync::{mpsc,watch},time};

const MAX: usize = 65_536;
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Snapshot {
    schema: u8, available: bool, mode: String, selected: Option<String>,
    boards: Vec<Board>,
}
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Board {
    id:String, name:String, connected:bool,
    #[serde(default)] session_generation:Option<u64>,
    #[serde(default)] legacy_text:Option<String>,
    #[serde(default)] layer:Option<u8>,
    #[serde(default)] layer_name:Option<String>,
    #[serde(default)] profile:Option<u8>,
    #[serde(default)] bt_name:Option<String>,
    #[serde(default)] wpm:Option<u16>,
    #[serde(default)] battery_percent:Option<u8>,
    #[serde(default)] transport:Option<String>,
    #[serde(default)] active_transport:Option<String>,
}
fn profile_id(s:&str)->bool {
    s=="default" || s.strip_prefix("board-").is_some_and(|x|x.len()==12 && x.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}
fn printable(s:&str,max:usize)->bool { !s.is_empty() && s.len()<=max && !s.chars().any(char::is_control) }
fn optional_text(s:&Option<String>,max:usize)->bool { s.as_deref().is_none_or(|v|printable(v,max)) }
fn decode(line:&[u8])->Result<Snapshot,&'static str> {
    if line.len()>MAX {return Err("oversized frame")}
    let mut s:Snapshot=serde_json::from_slice(line).map_err(|_|"invalid JSON")?;
    if s.schema!=1 || !matches!(s.mode.as_str(),"structured"|"legacy-display"|"unavailable") || s.boards.len()>8 {return Err("unsupported snapshot")}
    let mut ids=HashSet::new();
    for b in &mut s.boards {
        if !profile_id(&b.id) || !ids.insert(b.id.clone()) || !printable(&b.name,128) {return Err("invalid board identity")}
        if !s.available || !b.connected {
            // Explicitly discard any stale fields, even if malformed sender
            // retained old live data. No inferred device fallback.
            b.connected=false;b.session_generation=None;b.legacy_text=None;b.layer=None;b.layer_name=None;b.profile=None;
            b.bt_name=None;b.wpm=None;b.battery_percent=None;b.transport=None;b.active_transport=None;
        } else if s.mode=="legacy-display" {
            if b.legacy_text.as_deref().is_none_or(|x|!printable(x,512)) {return Err("malformed legacy text")}
            b.session_generation=None;b.layer=None;b.layer_name=None;b.profile=None;b.bt_name=None;b.wpm=None;
            b.battery_percent=None;b.transport=None;b.active_transport=None;
        } else if s.mode=="structured" {
            if b.session_generation.is_none() || b.legacy_text.is_some() || !optional_text(&b.layer_name,128) || !optional_text(&b.bt_name,128) ||
                b.battery_percent.is_some_and(|v|v>100) ||
                [&b.transport,&b.active_transport].iter().any(|v|v.as_deref().is_some_and(|x|!matches!(x,"usb"|"ble"))) {
                return Err("malformed structured telemetry")
            }
        } else {return Err("unavailable mode cannot be connected")}
    }
    if s.selected.as_ref().is_some_and(|id|!ids.contains(id)) {return Err("unknown selected identity")}
    Ok(s)
}
fn html(s:&str)->String {
    s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&#39;")
}
fn label(s:&str)->String { s.replace('_',"__") } // DBusMenu mnemonic escaping
fn status(b:&Board)->String {
    if !b.connected {return "Offline".into()}
    if let Some(text)=&b.legacy_text {return text.clone()}
    let layer=b.layer_name.clone().unwrap_or_else(||b.layer.map_or("L—".into(),|x|format!("L{x}")));
    let wpm=b.wpm.map_or("— WPM".into(),|v|format!("{v} WPM"));
    let bt=b.profile.map_or("BT—".into(),|v|format!("BT{v}{}",b.bt_name.as_ref().map_or(String::new(),|n|format!(" {n}"))));
    let battery=b.battery_percent.map_or("—%".into(),|v|format!("{v}%"));
    let transport=b.active_transport.as_deref().or(b.transport.as_deref()).unwrap_or("—").to_uppercase();
    format!("{layer} · {wpm} · {bt} · {battery} · {transport}")
}
impl Snapshot {
    fn title(&self)->String {format!("Tickle My Keys · {} connected / {} enrolled",self.boards.iter().filter(|b|b.connected).count(),self.boards.len())}
    fn description(&self)->String {
        let mut lines:Vec<_>=self.boards.iter().map(|b|format!("{}{} — {}",if self.selected.as_deref()==Some(b.id.as_str()) {"• "}else{""},html(&b.name),html(&status(b)))).collect();
        if !self.available {lines.push("Owner status unavailable".into())}
        if self.mode=="legacy-display" {lines.push("Legacy display; individual fields unavailable".into())}
        lines.join("<br/>")
    }
    fn contains(&self,id:&str)->bool {self.boards.iter().any(|b|b.id==id)}
}
#[derive(Clone,Debug)]
enum Action { Select(String), Open(Option<String>), Cycle(bool), Density, Quit }
fn argv(a:&Action,s:&Snapshot)->Option<Vec<String>> {
    let args=match a {
        Action::Select(id) if s.contains(id) => vec!["select".into(),id.clone()],
        Action::Open(Some(id)) if s.contains(id) => vec!["open".into(),"--profile".into(),id.clone()],
        Action::Open(None) => vec!["open".into()],
        Action::Cycle(next) if !s.boards.is_empty() => vec![(if *next {"next"}else{"previous"}).into()],
        Action::Density => vec!["density".into(),"cycle".into()],
        _ => return None,
    };
    Some(args)
}
struct TmkTray { snap:Snapshot, tx:mpsc::Sender<Action> }
impl TmkTray {
    fn send(&self,a:Action){let _=self.tx.try_send(a);}
}
impl Tray for TmkTray {
    const MENU_ON_ACTIVATE:bool=true;
    fn id(&self)->String {"com.ticklemykeys.panel".into()}
    fn category(&self)->Category {Category::Hardware}
    fn title(&self)->String {self.snap.title()}
    fn status(&self)->Status {Status::Active} // visible even when no board
    fn icon_name(&self)->String {"input-keyboard".into()}
    fn tool_tip(&self)->ToolTip {ToolTip{icon_name:self.icon_name(),title:self.snap.title(),description:self.snap.description(),..Default::default()}}
    fn secondary_activate(&mut self,_x:i32,_y:i32){self.send(Action::Density)}
    fn scroll(&mut self,delta:i32,orientation:Orientation){if delta!=0 && orientation==Orientation::Vertical{self.send(Action::Cycle(delta>0))}}
    fn menu(&self)->Vec<MenuItem<Self>> {
        let mut out=vec![StandardItem{label:label(&self.snap.title()),enabled:false,..Default::default()}.into(),MenuItem::Separator];
        for b in &self.snap.boards {
            let id=b.id.clone(); let selected=self.snap.selected.as_deref()==Some(id.as_str());
            out.push(StandardItem{label:label(&format!("{}{} — {}",if selected{"✓ "}else{""},b.name,status(b))),activate:Box::new(move|t:&mut Self|{if t.snap.contains(&id){t.send(Action::Select(id.clone()))}}),..Default::default()}.into());
        }
        out.push(MenuItem::Separator);
        out.push(StandardItem{label:"Open Workbench".into(),activate:Box::new(|t:&mut Self|t.send(Action::Open(t.snap.selected.clone()))),..Default::default()}.into());
        out.push(StandardItem{label:"Cycle panel density".into(),activate:Box::new(|t:&mut Self|t.send(Action::Density)),..Default::default()}.into());
        out.push(StandardItem{label:"Quit tray".into(),activate:Box::new(|t:&mut Self|t.send(Action::Quit)),..Default::default()}.into());
        out
    }
}
fn helper()->io::Result<PathBuf> {
    // Never accept an arbitrary backend or elevated uid. Only the optional
    // installer path in the actual non-root user's home is executable here.
    let uid=unsafe{libc::geteuid()};
    if uid==0 {return Err(io::Error::other("Run the tray as your normal desktop user, not root"))}
    let home=PathBuf::from(env::var_os("HOME").ok_or(io::Error::other("HOME missing"))?);
    if !home.is_absolute(){return Err(io::Error::other("HOME must be absolute"))}
    let p=home.join(".local/bin/tmk-panel");let m=std::fs::symlink_metadata(&p)?;
    if !m.file_type().is_file() || m.uid()!=uid || m.permissions().mode()&0o111==0 || m.permissions().mode()&0o022!=0 {
        return Err(io::Error::other("Expected user-owned executable tmk-panel; no links or group/world writes"))
    }
    Ok(p)
}
async fn line<R:tokio::io::AsyncBufRead+Unpin>(r:&mut R)->io::Result<Option<Vec<u8>>> {
    let mut out=Vec::new();
    loop {
        let buf=r.fill_buf().await?;
        if buf.is_empty(){return Ok(if out.is_empty(){None}else{Some(out)})}
        let n=buf.iter().position(|x|*x==b'\n').map_or(buf.len(),|n|n+1);
        if out.len()+n>MAX {return Err(io::Error::other("oversized frame"))}
        let done=buf[n-1]==b'\n';out.extend_from_slice(&buf[..n]);r.consume(n);
        if done{return Ok(Some(out))}
    }
}
fn tray_lock()->io::Result<std::fs::File> {
    let uid=unsafe{libc::geteuid()};
    let root=PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or(io::Error::other("XDG_RUNTIME_DIR missing"))?);
    let m=std::fs::symlink_metadata(&root)?;
    if !root.is_absolute() || !m.is_dir() || m.uid()!=uid || m.permissions().mode()&0o077!=0 {
        return Err(io::Error::other("Expected real private per-user runtime directory"))
    }
    let lock=std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(root.join("tmk-tray-sni.lock"))?;
    let m=lock.metadata()?;
    if !m.is_file() || m.uid()!=uid || m.nlink()!=1 || m.permissions().mode()&0o077!=0 {
        return Err(io::Error::other("Unsafe tray lock"))
    }
    if unsafe{libc::flock(lock.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0 {
        return Err(io::Error::other("A TMK status tray is already running"))
    }
    Ok(lock)
}
async fn clear(tx:&watch::Sender<Snapshot>) {
    tx.send_if_modified(|old|if *old!=Snapshot::default(){*old=Snapshot::default();true}else{false});
}
async fn stop_child(child:&mut tokio::process::Child) {
    // The process group was created only for this exact subscriber and its
    // read-only command children; never signal a managed owner service.
    if child.try_wait().ok().flatten().is_some(){return}
    if let Some(pid)=child.id() {
        let pg=unsafe{libc::getpgid(pid as i32)};
        if pg==pid as i32 {unsafe{libc::kill(-pg,libc::SIGTERM)};}
        else {let _=child.start_kill();}
        if time::timeout(Duration::from_secs(3),child.wait()).await.is_err() {
            if pg==pid as i32 {unsafe{libc::kill(-pg,libc::SIGKILL)};}
            let _=child.kill().await;
            let _=child.wait().await;
        }
    }
}
async fn supervise(path:PathBuf,tx:watch::Sender<Snapshot>,mut stop:watch::Receiver<bool>) {
    let mut delay=3;
    loop {
        if *stop.borrow(){break}
        if let Ok(mut child)=Command::new(&path).args(["watch","--format","json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0).kill_on_drop(true).spawn() {
            let mut r=BufReader::new(child.stdout.take().expect("piped stdout"));
            loop {
                tokio::select! {
                    _=stop.changed()=>break,
                    value=line(&mut r)=>match value{
                        Ok(Some(b))=>match decode(&b){Ok(s)=>{delay=3;tx.send_if_modified(|old|if *old!=s{*old=s;true}else{false});},Err(_)=>break},
                        _=>break
                    }
                }
            }
            clear(&tx).await;
            stop_child(&mut child).await;
        }
        clear(&tx).await;
        if *stop.borrow(){break}
        tokio::select!{_=stop.changed()=>break,_=time::sleep(Duration::from_secs(delay))=>{}}
        delay=(delay*2).min(30);
    }
}
async fn act(path:&Path,a:Action,snap:&Snapshot) {
    let Some(args)=argv(&a,snap) else{return};
    if let Ok(mut child)=Command::new(path).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).spawn() {
        let _=time::timeout(Duration::from_secs(5),child.wait()).await;
    }
}
#[tokio::main(flavor="current_thread")]
async fn main()->Result<(),Box<dyn std::error::Error>> {
    if env::args_os().nth(1).is_some_and(|a|a=="--help"){println!("tmk-tray-sni: optional KDE/Freedesktop tray, reads existing TMK panel owner telemetry only");return Ok(())}
    if env::args_os().nth(1).is_some_and(|a|a=="--version"){println!("tmk-tray-sni {}",env!("CARGO_PKG_VERSION"));return Ok(())}
    if env::args_os().len()!=1{return Err("Unknown argument (see --help)".into())}
    let path=helper()?;
    let _lock=tray_lock()?;
    let (tx,mut actions)=mpsc::channel(8);
    let tray=TmkTray{snap:Snapshot::default(),tx};
    let handle=tray.spawn().await?;
    let (state,mut updates)=watch::channel(Snapshot::default());
    let (stop,stop_rx)=watch::channel(false);
    let mut reader=tokio::spawn(supervise(path.clone(),state,stop_rx));
    let mut term=tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut running_action:Option<tokio::task::JoinHandle<()>>=None;
    loop {
        tokio::select! {
            _=tokio::signal::ctrl_c()=>break,
            _=term.recv()=>break,
            changed=updates.changed()=>{if changed.is_err(){break} let snap=updates.borrow_and_update().clone();if handle.update(move|t|t.snap=snap).await.is_none(){break}},
            action=actions.recv()=>match action {
                Some(Action::Quit)|None=>break,
                Some(a)=>{if running_action.as_ref().is_none_or(|h|h.is_finished()){
                    let path=path.clone(); let snap=updates.borrow().clone();
                    running_action=Some(tokio::spawn(async move{act(&path,a,&snap).await;}));
                }}
            }
        }
    }
    let _=stop.send(true);
    if time::timeout(Duration::from_secs(5),&mut reader).await.is_err(){reader.abort();let _=reader.await;}
    if let Some(task)=running_action{task.abort();let _=task.await;}
    handle.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame()->serde_json::Value {serde_json::json!({"schema":1,"available":true,"mode":"structured","selected":"default","boards":[{"id":"default","name":"A<&_","connected":true,"session_generation":1,"layer_name":"NAV","profile":0,"bt_name":"Desktop","wpm":42,"battery_percent":80,"active_transport":"usb"},{"id":"board-0123456789ab","name":"Other","connected":false}]})}
    fn parse(v:&serde_json::Value)->Snapshot {decode(&serde_json::to_vec(v).unwrap()).unwrap()}
    #[test]fn two_boards_and_markup_escaped(){let s=parse(&frame());assert_eq!(s.boards.len(),2);assert!(s.title().contains("1 connected / 2 enrolled"));assert!(s.description().contains("A&lt;&amp;"));assert!(s.description().contains("42 WPM"));assert_eq!(label("A_"),"A__");}
    #[test]fn malformed_or_ambiguous_refused(){let mut f=frame();f["boards"][1]["id"]="default".into();assert!(decode(&serde_json::to_vec(&f).unwrap()).is_err());let mut f=frame();f["selected"]="board-ffffffffffff".into();assert!(decode(&serde_json::to_vec(&f).unwrap()).is_err());let mut f=frame();f["boards"][0]["session_generation"]=serde_json::Value::Null;assert!(decode(&serde_json::to_vec(&f).unwrap()).is_err());}
    #[test]fn stale_data_cleared_and_legacy_opaque(){let mut f=frame();f["boards"][0]["connected"]=false.into();let s=parse(&f);assert_eq!(status(&s.boards[0]),"Offline");assert!(!s.description().contains("42 WPM"));let mut f=frame();f["mode"]="legacy-display".into();f["boards"][0]["legacy_text"]="raw BT1".into();let s=parse(&f);assert_eq!(status(&s.boards[0]),"raw BT1");assert!(s.boards[0].profile.is_none());}
    #[test]fn argv_exact_local_preferences_only(){let s=parse(&frame());assert_eq!(argv(&Action::Open(Some("default".into())),&s).unwrap(),["open","--profile","default"]);assert!(argv(&Action::Select("other".into()),&s).is_none());assert!(argv(&Action::Quit,&s).is_none());}
    #[tokio::test]async fn bounded_line(){let b=vec![b'x';MAX+1];let mut r=BufReader::new(b.as_slice());assert!(line(&mut r).await.is_err());}
}
