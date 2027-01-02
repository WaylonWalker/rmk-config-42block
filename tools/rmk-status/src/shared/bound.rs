//! Manual identity-bound edit owner. No default/follow enrollment is edited.
//! Shares the existing socket controls, client status, and edit.rs transaction.
use super::*;
use crate::edit_identity as gate;
pub(crate) mod readonly;
use std::{collections::{BTreeMap,BTreeSet},time::Instant};

#[derive(Debug)]
pub(crate) struct BoundSelection {expected:gate::Identity}
impl BoundSelection {
    pub(crate) fn new(product:String,serial:String,transport:Transport)->Result<Self,String>{
        let expected=gate::Identity{product:product.clone(),serial:serial.clone(),vendor_id:0x4c4b,product_id:0x4643};
        if !expected.valid(){return Err("Expected independently USB-verified product and non-default Rynk serial".into())}
        if transport!=Transport::Usb{return Err("Bound editing is USB-only until paired BLE identity is physically qualified".into())}
        Ok(Self{expected})
    }
    pub(crate) fn expected_serial(&self)->&str{&self.expected.serial}
    async fn discover(&self)->Result<Option<(Device,gate::Identity)>,String>{
        // Independently match all four USB descriptor fields to the actual
        // discovered device handle, not a name or a persisted bus/address.
        let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,UsbDevice::discover()).await
            .map_err(|_|"Bound USB discovery timed out")?.map_err(|e|e.to_string())?;
        let descriptors=tokio::time::timeout(DISCOVERY_TIMEOUT,nusb::list_devices()).await
            .map_err(|_|"Bound USB descriptor discovery timed out")?.map_err(|e|e.to_string())?;
        let matching:Vec<_>=descriptors.filter_map(|d|{
            let identity=gate::Identity{product:d.product_string()?.into(),serial:d.serial_number()?.into(),
                vendor_id:d.vendor_id(),product_id:d.product_id()};
            (identity==self.expected).then(||(d.id(),identity))
        }).collect();
        if matching.len()>1{return Err("Ambiguous exact USB physical identity; refusing edit owner".into())}
        let Some((id,identity))=matching.into_iter().next() else{return Ok(None)};
        let mut matched=devices.into_iter().filter(|d|d.id()==id);
        let Some(device)=matched.next() else{return Ok(None)};
        if matched.next().is_some()||device.label()!=identity.product{return Err("USB descriptor/handle mismatch".into())}
        Ok(Some((Device::Usb(device),identity)))
    }
}

fn live_socket(path:&Path,uid:u32)->Result<gate::SocketBinding,String>{
    if safe_path(path,false)?!=uid{return Err("Socket runtime owner changed".into())}
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !meta.file_type().is_socket()||meta.uid()!=uid||meta.mode()&0o777!=0o600 {
        return Err("Bound owner socket changed or is not private".into())
    }
    Ok(gate::SocketBinding{path:path.to_str().ok_or("Socket path must be UTF-8")?.into(),
        uid,dev:meta.dev(),ino:meta.ino()})
}
fn info_identity(value:&Value)->Result<gate::Identity,String>{
    let text=|key:&str|value.get(key).and_then(Value::as_str).map(str::to_owned).ok_or("Missing protocol identity");
    let number=|key:&str|value.get(key).and_then(Value::as_u64).and_then(|v|u16::try_from(v).ok()).ok_or("Missing protocol VID/PID");
    Ok(gate::Identity{product:text("product_name")?,serial:text("serial_number")?,
        vendor_id:number("vendor_id")?,product_id:number("product_id")?})
}
// Default physical variant only, exact serialized raw key actions. Verify
// the full capture's identity again on the same connected driver.
fn capture_keys(value:&Value,expected:&gate::Identity)->Result<(BTreeMap<gate::Position,Value>,bool,bool),String>{
    if info_identity(value.get("device_info").ok_or("Missing device info")?)?!=*expected {
        return Err("Layout identity changed".into())
    }
    let map=value.get("keymap").ok_or("Missing keymap")?;
    let dim=|key:&str|map.get(key).and_then(Value::as_u64).and_then(|v|u8::try_from(v).ok())
        .filter(|&v|v>0).ok_or("Invalid keymap dimensions");
    let (rows,cols,layers)=(dim("rows")?,dim("cols")?,dim("layers")?);
    let actions=map.get("actions").and_then(Value::as_array).ok_or("Missing raw actions")?;
    if actions.len()!=usize::from(rows)*usize::from(cols)*usize::from(layers){return Err("Incomplete raw keymap".into())}
    let layout=value.get("layout").ok_or("Missing physical layout")?;
    let variant=layout.get("default_variant").and_then(Value::as_u64).and_then(|i|usize::try_from(i).ok())
        .and_then(|i|layout.get("variants")?.as_array()?.get(i)).ok_or("Missing default physical variant")?;
    let mut physical=BTreeSet::new();
    for key in variant.get("keys").and_then(Value::as_array).ok_or("Missing physical keys")? {
        let coord=|name:&str|key.get(name).and_then(Value::as_u64).and_then(|v|u8::try_from(v).ok()).ok_or("Invalid physical coordinate");
        let (row,col)=(coord("row")?,coord("col")?);
        if row>=rows||col>=cols||!physical.insert((row,col)){return Err("Invalid/duplicate physical coordinate".into())}
    }
    let mut keys=BTreeMap::new();
    for layer in 0..layers {for &(row,col) in &physical {
        let index=(usize::from(layer)*usize::from(rows)+usize::from(row))*usize::from(cols)+usize::from(col);
        keys.insert(gate::Position{layer,row,col},actions[index].clone());
    }}
    let lock=value.get("lock").ok_or("Missing lock status")?;
    Ok((keys,lock.get("locked").and_then(Value::as_bool).ok_or("Missing locked")?,
        lock.get("unlocking").and_then(Value::as_bool).ok_or("Missing unlocking")?))
}

pub(crate) struct BoundState {gate:gate::OwnerGate,pending:Option<edit::Preview>,session:Option<gate::Session>,undo:Option<edit::UndoReceipt>,combo:behavior_combo_transaction::Coordinator,paired:crate::behavior_key_combo_transaction::Coordinator,extended:crate::behavior_transaction::Coordinator}
impl BoundState {
    pub(crate) fn new(socket:gate::SocketBinding,nonce:[u8;16])->Result<Self,String>{
        Ok(Self{gate:gate::OwnerGate::new(socket,nonce,true,false)?,pending:None,session:None,undo:None,combo:behavior_combo_transaction::Coordinator::default(),paired:crate::behavior_key_combo_transaction::Coordinator::default(),extended:crate::behavior_transaction::Coordinator::default()})
    }
    pub(crate) fn start(&mut self,independent:&gate::Identity,reported:&gate::Identity)->Result<gate::Session,String>{
        self.clear();
        let s=self.gate.start_session(independent,reported)?;self.session=Some(s.clone());Ok(s)
    }
    fn clear(&mut self){self.pending=None;self.session=None;self.undo=None;self.combo=behavior_combo_transaction::Coordinator::default();self.paired=crate::behavior_key_combo_transaction::Coordinator::default();self.extended=crate::behavior_transaction::Coordinator::default();self.gate.revoke();}
    fn invalidate(&mut self){self.pending=None;self.combo.invalidate();self.paired.invalidate();self.extended.invalidate();self.gate.invalidate_capture();}
    pub(crate) fn capture(&mut self,value:&Value,expected:&gate::Identity)->Result<u64,String>{
        self.invalidate();
        let (keys,locked,unlocking)=capture_keys(value,expected)?;
        self.gate.capture(keys,locked,unlocking)
    }
    /// Uses the exact existing validated edit transaction, including physical
    /// challenge, one setter, readback and relock. No duplicate write routine.
    pub(crate) async fn process<L:edit::EditLink>(&mut self,link:&L,req:gate::Request,uid:u32,socket:&gate::SocketBinding,
        editing:&AtomicBool,clock:&Instant,cancelled:impl Fn()->bool)->(Value,bool) {
        let now=||u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
        if cancelled(){self.invalidate();return (edit::rejected("Client disconnected before edit"),false)}
        match req {
            gate::Request::Preview(req)=>{
                let preserve=req.candidate_name.strip_prefix("ComboPreserve:");
                let automatic=req.candidate_name.strip_prefix("AutoComboReview:");
                let Some(new)= (if let Some(name)=preserve.or(automatic){edit::replacement(name)}else{edit::bound_replacement(&req.candidate_name)}) else {
                    self.invalidate();return (edit::rejected("Replacement is not allowed"),false)
                };
                let allowed=serde_json::to_value(new).ok();
                let ticket=match self.gate.begin_preview(uid,socket,&req,allowed,now()) {
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let p=ticket.position();
                let position=edit::Position{layer:p.layer,row:p.row,col:p.col};
                let actual=if preserve.is_some(){edit::preview_combo_preserve(link,position,new).await}else if automatic.is_some(){edit::preview_auto_combo(link,position,new).await}else{edit::preview_bound_with_undo(link,position,new,self.undo.as_ref()).await};
                let (pending,reply)=match actual {Ok((p,v))=>(Some(p),v),Err(e)=>(None,edit::rejected(e))};
                if cancelled(){self.invalidate();return (edit::rejected("Preview client disconnected"),false)}
                match self.gate.finish_preview(&ticket,&reply,now()) {
                    Ok(bound)=>{
                        if bound.result.get("ok")==Some(&json!(true)){self.pending=pending;}
                        else {self.invalidate();}
                        (serde_json::to_value(bound).expect("bound receipt serializes"),false)
                    },
                    Err(e)=>{self.invalidate();(edit::rejected(e),false)}
                }
            },
            gate::Request::Apply(req)=>{
                let Some(_active)=ActiveEdit::acquire(editing) else {
                    self.invalidate();return (edit::rejected("Owner stopping or edit active"),false)
                };
                let ticket=match self.gate.begin_apply(uid,socket,&req,now()) {
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let p=match edit::take_preview(&mut self.pending,&req.token){
                    Ok(p)=>p,
                    Err(e)=>{
                        let reply=self.gate.finish_apply(&ticket,&edit::rejected(e))
                            .ok().and_then(|v|serde_json::to_value(v).ok()).unwrap_or_else(interrupted_edit);
                        self.invalidate();return (reply,false)
                    }
                };
                let inverse=edit::new_momentary_undo(&p);
                let result=edit::apply(link,p,cancelled).await;
                let reconnect=result.reconnect;
                let reply=self.gate.finish_apply(&ticket,&result.reply)
                    .ok().and_then(|v|serde_json::to_value(v).ok()).unwrap_or_else(interrupted_edit);
                self.invalidate();
                // In any unknown/failed attempted write, force a fresh physical
                // session; the caller still must manually re-read and verify.
                let data=reply.get("result").unwrap_or(&reply);
                let uncertain=data.get("write_attempted").is_none_or(Value::is_null)||
                    (data.get("write_attempted")==Some(&json!(true))&&data.get("ok")!=Some(&json!(true)));
                self.undo=if !reconnect&&!uncertain&&data.get("ok")==Some(&json!(true))&&data.get("lock_verified")==Some(&json!(true))&&data.get("write_attempted")==Some(&json!(true)){inverse}else{None};
                (reply,reconnect||uncertain)
            }
        }
    }
    pub(crate) async fn process_behavior<L:crate::behavior_key_combo_transaction::Link>(&mut self,link:&L,req:behavior_wire::Request,uid:u32,socket:&gate::SocketBinding,
        editing:&AtomicBool,clock:&Instant,cancelled:impl Fn()->bool)->(Value,bool){
        use behavior_wire::Request;
        let now=||u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
        if cancelled(){self.invalidate();return (edit::rejected("Behavior client disconnected"),false)}
        let id=req.identity().clone();
        let binding=combo_binding(&id.session,id.capture_id);
        let envelope=|result:Value|json!({"session":id.session,"capture_id":id.capture_id,"request_id":id.request_id,"result":result});
        match req{
            Request::InspectExtended(_)|Request::PreviewExtended(_)|Request::ApplyExtended(_)=>{
                self.invalidate();(edit::rejected("Extended behavior request routed to wrong adapter"),false)
            },
            Request::InspectCombos(_)=>{
                if let Err(e)=self.gate.behavior_inspect(uid,socket,&id.session,id.capture_id,id.request_id){self.invalidate();return (edit::rejected(e),false)}
                let result=match behavior_combo_transaction::inspect(link,&binding).await{
                    Ok(c) if !cancelled()=>{let eligibility=behavior_combo_policy::validate_snapshot(&c.map);json!({"ok":true,"stage":"combo_inspect","slots":c.map.combos,"max_combo_keys":c.map.limits.max_combo_keys,"ble_enabled":c.map.limits.ble_enabled,"num_ble_profiles":c.map.limits.num_ble_profiles,"editable":eligibility.is_ok(),"reason":eligibility.err(),"write_attempted":false})},
                    Ok(_)=>edit::rejected("Combo inspection cancelled"),Err(e)=>edit::rejected(e),
                };
                (envelope(result),false)
            },
            Request::PreviewCombo(req)=>{
                let draft=match req.draft.typed(){Ok(d)=>d,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}};
                let ticket=match self.gate.begin_behavior_preview(uid,socket,&id.session,id.capture_id,id.request_id,gate::BehaviorKind::Combo,req.slot,req.expected_old.clone(),now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                self.pending=None;self.undo=None;self.paired.invalidate();self.extended.invalidate();
                let preview=self.combo.preview(link,&binding,id.request_id,req.slot,&req.expected_old,&draft,&cancelled).await;
                match preview{
                    Ok(p) if !cancelled()=>{
                        if let Err(e)=self.gate.finish_behavior_preview(&ticket,p.new_definition.clone(),&p.token,&p.challenge,p.expires_in_seconds,now()){
                            self.invalidate();return (envelope(edit::rejected(e)),false)
                        }
                        (envelope(json!({"ok":true,"stage":"combo_preview","receipt":p})),false)
                    },
                    Ok(_)=>{self.invalidate();(envelope(edit::rejected("Combo preview cancelled")),false)},
                    Err(e)=>{self.invalidate();(envelope(edit::rejected(e)),false)}
                }
            },
            Request::PreviewBatch(req)=>{
                let old=req.keys.iter().map(|k|(k.row,k.col,k.old.clone())).collect::<Vec<_>>();
                let ticket=match self.gate.begin_batch_preview(uid,socket,&id.session,id.capture_id,id.request_id,&old,now()){Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}};
                self.pending=None;self.undo=None;self.combo.invalidate();self.extended.invalidate();
                match self.paired.preview_batch(link,&binding,id.request_id,req.keys,&cancelled).await{
                    Ok(crate::behavior_key_combo_transaction::BatchPreviewOutcome::Blocked(p)) if !cancelled()=>{
                        self.invalidate();
                        (envelope(json!({"ok":false,"stage":"batch_blocked","receipt":p})),false)
                    },
                    Ok(crate::behavior_key_combo_transaction::BatchPreviewOutcome::Reviewed(p)) if !cancelled()=>{
                        let new=json!(p.keys.iter().map(|k|json!({"row":k.row,"col":k.col,"key":k.new})).collect::<Vec<_>>());
                        if let Err(e)=self.gate.finish_behavior_preview(&ticket,new,&p.token,&p.challenge,p.expires_in_seconds,now()){
                            self.invalidate();return (envelope(edit::rejected(e)),false)
                        }
                        (envelope(json!({"ok":true,"stage":"batch_preview","receipt":p})),false)
                    },
                    Ok(_)=>{self.invalidate();(envelope(edit::rejected("Batch review cancelled")),false)},
                    Err(e)=>{self.invalidate();(envelope(edit::rejected(e)),false)}
                }
            },
            Request::ApplyBatch(req)=>{
                let Some(_active)=ActiveEdit::acquire(editing)else{self.invalidate();return (edit::rejected("Owner stopping or edit active"),false)};
                if req.keys.is_empty()||req.keys.len()>8{return (edit::rejected("Invalid bounded batch"),false)}
                let old=json!(req.keys.iter().map(|k|json!({"row":k.row,"col":k.col,"key":k.old})).collect::<Vec<_>>());
                let new=json!(req.keys.iter().map(|k|json!({"row":k.row,"col":k.col,"key":k.new})).collect::<Vec<_>>());
                let ticket=match self.gate.begin_behavior_apply(uid,socket,&id.session,id.capture_id,id.request_id,req.preview_request_id,gate::BehaviorKind::KeyBatch,0,&old,&new,&req.token,now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let receipt=self.paired.confirm(link,&binding,id.request_id,req.preview_request_id,&req.token,req.choice,&req.rewritten_slots,cancelled).await;
                let reconnect=receipt.reconnect;
                if self.gate.finish_behavior_apply(&ticket).is_err(){self.invalidate();return (interrupted_edit(),true)}
                self.invalidate();self.undo=None;
                (envelope(json!({"ok":receipt.status==behavior_combo_transaction::Outcome::Verified,"stage":"batch_apply","keys":req.keys,"choice":req.choice,"receipt":receipt})),reconnect)
            },
            Request::PreviewKeyCombo(req)=>{
                let Some(new)=edit::replacement(&req.candidate_name) else{self.invalidate();return (edit::rejected("Replacement is not allowed"),false)};
                let ticket=match self.gate.begin_key_combo_preview(uid,socket,&id.session,id.capture_id,id.request_id,req.row,req.col,req.expected_old.clone(),now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                self.pending=None;self.undo=None;self.combo.invalidate();self.extended.invalidate();
                match self.paired.preview(link,&binding,id.request_id,req.row,req.col,req.expected_old,new,&cancelled).await{
                    Ok(p) if !cancelled()=>{
                        if let Err(e)=self.gate.finish_behavior_preview(&ticket,json!({"col":p.col,"key":p.new_key}),&p.token,&p.challenge,p.expires_in_seconds,now()){
                            self.invalidate();return (envelope(edit::rejected(e)),false)
                        }
                        (envelope(json!({"ok":true,"stage":"key_combo_preview","receipt":p})),false)
                    },
                    Ok(_)=>{self.invalidate();(envelope(edit::rejected("Paired preview cancelled")),false)},
                    Err(e)=>{self.invalidate();(envelope(edit::rejected(e)),false)}
                }
            },
            Request::ApplyKeyCombo(req)=>{
                let Some(_active)=ActiveEdit::acquire(editing)else{self.invalidate();return (edit::rejected("Owner stopping or edit active"),false)};
                let old=json!({"col":req.col,"key":req.expected_old});
                let new=json!({"col":req.col,"key":req.expected_new});
                let ticket=match self.gate.begin_behavior_apply(uid,socket,&id.session,id.capture_id,id.request_id,req.preview_request_id,gate::BehaviorKind::KeyCombo,req.row,&old,&new,&req.token,now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let receipt=self.paired.confirm(link,&binding,id.request_id,req.preview_request_id,&req.token,req.choice,&req.rewritten_slots,cancelled).await;
                let reconnect=receipt.reconnect;
                if self.gate.finish_behavior_apply(&ticket).is_err(){self.invalidate();return (interrupted_edit(),true)}
                self.invalidate();self.undo=None;
                (envelope(json!({"ok":receipt.status==behavior_combo_transaction::Outcome::Verified,"stage":"key_combo_apply","row":req.row,"col":req.col,"choice":req.choice,"receipt":receipt})),reconnect)
            },
            Request::ApplyCombo(req)=>{
                let Some(_active)=ActiveEdit::acquire(editing)else{self.invalidate();return (edit::rejected("Owner stopping or edit active"),false)};
                let ticket=match self.gate.begin_behavior_apply(uid,socket,&id.session,id.capture_id,id.request_id,req.preview_request_id,gate::BehaviorKind::Combo,req.slot,&req.expected_old,&req.expected_new,&req.token,now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let receipt=self.combo.confirm(link,&binding,id.request_id,req.preview_request_id,&req.token,cancelled).await;
                let reconnect=receipt.reconnect;
                if self.gate.finish_behavior_apply(&ticket).is_err(){self.invalidate();return (interrupted_edit(),true)}
                self.invalidate();self.undo=None;
                (envelope(json!({"ok":receipt.status==behavior_combo_transaction::Outcome::Verified,"stage":"combo_apply","slot":req.slot,
                    "old_definition":req.expected_old,"new_definition":req.expected_new,"receipt":receipt})),reconnect)
            },
        }
    }
    pub(crate) async fn process_extended<L:crate::behavior_transaction::Link>(&mut self,link:&L,req:behavior_wire::Request,uid:u32,socket:&gate::SocketBinding,
        editing:&AtomicBool,clock:&Instant,cancelled:impl Fn()->bool)->(Value,bool){
        use crate::behavior_transaction::{self as tx,Draft};
        use crate::behavior_review::{BehaviorValue,Binding};
        use behavior_wire::{Request,ExtendedKind};
        let now=||u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
        if cancelled(){self.invalidate();return (edit::rejected("Behavior client disconnected"),false)}
        let id=req.identity().clone();let request_id=id.request_id.to_string();
        let binding=Binding{product:id.session.product.clone(),serial:id.session.serial.clone(),vendor_id:id.session.vendor_id,product_id:id.session.product_id,
            socket:id.session.socket.clone(),instance:id.session.instance.clone(),generation:id.session.generation,capture_id:id.capture_id,transport:"usb".into()};
        let envelope=|result:Value|json!({"session":id.session,"capture_id":id.capture_id,"request_id":id.request_id,"result":result});
        let kind=|k|match k{ExtendedKind::Morse=>gate::BehaviorKind::Morse,ExtendedKind::Sticky=>gate::BehaviorKind::Sticky,ExtendedKind::Fork=>gate::BehaviorKind::Fork};
        match req{
            Request::InspectExtended(req)=>{
                if let Err(e)=self.gate.behavior_inspect(uid,socket,&id.session,id.capture_id,id.request_id){self.invalidate();return (edit::rejected(e),false)}
                let result=match tx::capture(link,&binding).await{
                    Ok(c) if !cancelled()=>{
                        let s=c.snapshot;
                        if let Err(e)=s.validate(){edit::rejected(e)}else{
                            let value=match req.kind{
                                ExtendedKind::Morse=>s.morses.get(req.index as usize).cloned().map(BehaviorValue::Morse),
                                ExtendedKind::Sticky if req.index==255=>Some(BehaviorValue::Sticky(s.default_sticky)),
                                ExtendedKind::Sticky=>s.sticky_profiles.get(req.index as usize).cloned().map(BehaviorValue::Sticky),
                                ExtendedKind::Fork=>s.forks.get(req.index as usize).cloned().map(BehaviorValue::Fork),
                            };
                            match value{Some(v)=>json!({"ok":true,"stage":"extended_inspect","kind":req.kind,"index":req.index,"value":v,
                                "num_layers":s.capabilities.num_layers,"max_morses":s.capabilities.max_morses,"max_sticky_profiles":s.capabilities.max_sticky_profiles,"max_forks":s.capabilities.max_forks,
                                "max_patterns_per_key":s.capabilities.max_patterns_per_key,"max_key_group_items":s.capabilities.max_key_group_items,
                                "pool_used":s.pool_used,"pool_size":s.capabilities.key_group_pool_size,"write_attempted":false}),
                                None=>edit::rejected("Slot outside allocated capacity")}
                        }
                    },
                    Ok(_)=>edit::rejected("Inspection cancelled"),Err(e)=>edit::rejected(e)
                };
                (envelope(result),false)
            },
            Request::PreviewExtended(req)=>{
                let draft:Draft=match serde_json::from_value(req.draft.clone()){Ok(d)=>d,Err(_)=>{self.invalidate();return (edit::rejected("Invalid typed behavior draft"),false)}};
                if serde_json::to_value(&draft).ok().as_ref()!=Some(&req.draft){self.invalidate();return (edit::rejected("Noncanonical behavior draft"),false)}
                let (k,index,old)=match &draft{
                    Draft::Morse{index,expected,..}=>(ExtendedKind::Morse,*index,BehaviorValue::Morse(expected.clone())),
                    Draft::Sticky{index,expected,..}=>(ExtendedKind::Sticky,*index,BehaviorValue::Sticky(expected.clone())),
                    Draft::Fork{index,expected,..}=>(ExtendedKind::Fork,*index,BehaviorValue::Fork(expected.clone())),
                };
                let ticket=match self.gate.begin_behavior_preview(uid,socket,&id.session,id.capture_id,id.request_id,kind(k),index,json!(old),now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                self.pending=None;self.undo=None;self.combo.invalidate();self.paired.invalidate();
                match self.extended.preview(link,&binding,&request_id,&draft,&cancelled).await{
                    Ok(p) if !cancelled()=>{
                        if let Some(token)=p.token.as_ref(){
                            if let Err(e)=self.gate.finish_behavior_preview(&ticket,json!(p.review.after),token,&p.challenge,p.expires_in_seconds,now()){
                                self.invalidate();return (envelope(edit::rejected(e)),false)
                            }
                        }else{self.invalidate();}
                        (envelope(json!({"ok":true,"stage":"extended_preview","kind":k,"index":index,"receipt":p})),false)
                    },
                    Ok(_)=>{self.invalidate();(envelope(edit::rejected("Extended review cancelled")),false)},
                    Err(e)=>{let reconnect=self.extended.requires_reconnect();self.invalidate();(envelope(edit::rejected(e)),reconnect)}
                }
            },
            Request::ApplyExtended(req)=>{
                let Some(_active)=ActiveEdit::acquire(editing)else{self.invalidate();return (edit::rejected("Owner stopping or edit active"),false)};
                let ticket=match self.gate.begin_behavior_apply(uid,socket,&id.session,id.capture_id,id.request_id,req.preview_request_id,kind(req.kind),req.index,&req.expected_old,&req.expected_new,&req.token,now()){
                    Ok(t)=>t,Err(e)=>{self.invalidate();return (edit::rejected(e),false)}
                };
                let receipt=self.extended.confirm(link,&binding,&request_id,&req.preview_request_id.to_string(),&req.token,true,cancelled).await;
                let reconnect=receipt.reconnect_required;
                if self.gate.finish_behavior_apply(&ticket).is_err(){self.invalidate();return (interrupted_edit(),true)}
                self.invalidate();self.undo=None;
                (envelope(json!({"ok":receipt.ok,"stage":"extended_apply","kind":req.kind,"index":req.index,"receipt":receipt})),reconnect)
            },
            _=>{self.invalidate();(edit::rejected("Nonextended behavior routed to extended adapter"),false)}
        }
    }
}
fn combo_binding(session:&gate::Session,capture_id:u64)->behavior_combo_policy::Binding{
    behavior_combo_policy::Binding{product:session.product.clone(),serial:session.serial.clone(),vendor_id:session.vendor_id,product_id:session.product_id,
        instance:session.instance.clone(),generation:session.generation,capture_id,exact_usb:true}
}
async fn read_bound_frame(stream:&mut UnixStream)->Result<String,String>{
    tokio::time::timeout(IO_TIMEOUT,async {
        let mut line=Vec::with_capacity(128);
        for _ in 0..gate::MAX_REQUEST_BYTES {
            let b=stream.read_u8().await.map_err(|e|e.to_string())?;
            if b==b'\n'{return String::from_utf8(line).map_err(|_|"Invalid UTF-8 request".into())}
            line.push(b);
        }
        Err("Bound request exceeds 4096-byte frame".into())
    }).await.map_err(|_|"Bound request timed out".to_owned())?
}
#[cfg(test)]
async fn bound_peer(stream:UnixStream,uid:u32,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,stop:mpsc::Sender<()>,editing:Arc<AtomicBool>)->Result<(),String>{
    bound_peer_with_behavior_gate(stream,uid,state,layouts,stop,editing,Arc::new(Semaphore::new(1))).await
}
async fn bound_peer_with_behavior_gate(mut stream:UnixStream,uid:u32,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,
    stop:mpsc::Sender<()>,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>)->Result<(),String>{
    let command=match read_bound_frame(&mut stream).await {
        Ok(v)=>v,Err(e)=>return write_json(&mut stream,edit::rejected(e)).await
    };
    if command.starts_with("edit-preview")||command.starts_with("edit-apply"){
        return write_json(&mut stream,edit::rejected("Legacy unbound edit commands refused on bound owner")).await
    }
    if !command.starts_with('{'){
        return serve_peer_command(stream,state,layouts,stop,false,editing,behavior_reads,command).await
    }
    let connected=state.borrow().connected;
    if !connected{return write_json(&mut stream,edit::rejected("Bound keyboard disconnected")).await}
    let behavior=serde_json::from_str::<Value>(&command).ok().and_then(|v|v.get("version").and_then(Value::as_u64))==Some(2);
    let (tx,rx)=oneshot::channel();
    let (request,apply,timeout)=if behavior{
        let req=match behavior_wire::decode(command.as_bytes()){Ok(r)=>r,Err(e)=>return write_json(&mut stream,edit::rejected(e)).await};
        let apply=req.request.is_apply();(OwnerRequest::BehaviorBound(req,uid,tx),apply,Duration::from_secs(140))
    }else{
        let req=match gate::decode_wire_request(command.as_bytes()){Ok(r)=>r,Err(e)=>return write_json(&mut stream,edit::rejected(e)).await};
        let apply=matches!(&req.request,gate::Request::Apply(_));(OwnerRequest::Bound(req,uid,tx),apply,EDIT_REPLY_TIMEOUT)
    };
    if layouts.try_send(request).is_err(){
        return write_json(&mut stream,edit::rejected("Bound owner request queue busy")).await
    }
    let mut byte=[0u8;1];
    let answer=tokio::select! {
        r=tokio::time::timeout(timeout,rx)=>match r {Ok(Ok(v))=>v,_ if apply=>interrupted_edit(),_=>edit::rejected("Preview interrupted")},
        _=stream.read(&mut byte)=>return Ok(())
    };
    write_json(&mut stream,answer).await
}
async fn bound_accept(listener:UnixListener,uid:u32,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,
    stop:mpsc::Sender<()>,editing:Arc<AtomicBool>)->Result<(),String>{
    let permits=Arc::new(Semaphore::new(MAX_PEERS));
    let behavior_reads=Arc::new(Semaphore::new(1));
    loop {
        let (stream,_)=listener.accept().await.map_err(|e|e.to_string())?;
        let Ok(cred)=stream.peer_cred() else{continue};
        if cred.uid()!=uid{continue}
        let Ok(permit)=permits.clone().try_acquire_owned()else{continue};
        let peer_uid=cred.uid();
        let (state,layouts,stop,editing)=(state.clone(),layouts.clone(),stop.clone(),editing.clone());
        let behavior_reads=behavior_reads.clone();
        tokio::spawn(async move {let _permit=permit;let _=bound_peer_with_behavior_gate(stream,peer_uid,state,layouts,stop,editing,behavior_reads).await;});
    }
}
fn bind_layout_identity(answer:&mut Value,session:&gate::Session,capture:Option<u64>){
    let connected=answer.get("connected")==Some(&json!(true));
    let capture=if connected{capture}else{None};
    if connected{
        // Existing shared viewer checks these top-level fields against status.
        // Preserve the exact verified identity even when lock/capture is absent.
        answer["owner_identity"]=json!(&session.serial);
        answer["session_generation"]=json!(session.generation);
        answer["edit_session"]=json!(session);
        if let Some(id)=capture{answer["capture_id"]=json!(id);}
    }
    answer["guarded_single_hid_enabled"]=json!(capture.is_some());
}
async fn bound_session<D:RynkDevice>(device:D,transport:&'static str,independent:&gate::Identity,labels:&[String],
    state:&watch::Sender<Status>,layouts:&mut mpsc::Receiver<OwnerRequest>,editing:&AtomicBool,
    bound:&mut BoundState,path:&Path,uid:u32,clock:&Instant,shutdown:&AtomicBool)->Result<(),String>{
    let (client,mut driver)=tokio::time::timeout(HANDSHAKE_TIMEOUT,device.connect()).await
        .map_err(|_|"Bound Rynk handshake timed out")?.map_err(|e|e.to_string())?;
    let work=async {
        if shutdown.load(Ordering::Acquire){return Ok(())}
        let info=required(client.get_device_info()).await?;
        let reported=info_identity(&serde_json::to_value(info).map_err(|e|e.to_string())?)?;
        let session=bound.start(independent,&reported)?;
        let mut status=Status{connected:true,device:Some(reported.product.clone()),transport:Some(transport),
            owner_identity:Some(reported.serial.clone()),session_generation:Some(session.generation),
            edit_session:Some(session.clone()),guarded_single_hid_enabled:Some(true),..Status::default()};
        refresh_live(&client, &mut status, labels, |status| publish(state, status.clone())).await?;
        let mut tick=tokio::time::interval(RESYNC);tick.tick().await;
        let mut parent_tick=tokio::time::interval(Duration::from_millis(100));
        loop {
            if shutdown.load(Ordering::Acquire){return Ok(())}
            tokio::select! {
            _=parent_tick.tick()=>{},
            topic=client.next_topic()=>{status.topic(topic,labels);publish(state,status.clone());},
            _=tick.tick()=>{refresh(&client,&mut status,labels).await?;publish(state,status.clone());},
            req=layouts.recv()=>match req {
                Some(OwnerRequest::Layout(reply))=>{
                    bound.invalidate();
                    if reply.is_closed(){continue}
                    let mut answer=during_topics(&client,labels,state,&mut status,inspect_layout(&client,transport,labels,None)).await
                        .unwrap_or_else(|e|layout_error(status.device.clone(),e));
                    if answer.get("connected")==Some(&json!(true))&&
                        answer.get("device_info").and_then(|v|info_identity(v).ok()).as_ref()!=Some(&reported){
                        let _=reply.send(layout_error(status.device.clone(),"Bound layout identity mismatch".into()));
                        return Err("Bound layout identity changed".into())
                    }
                    let capture=bound.capture(&answer,&reported).ok();
                    bind_layout_identity(&mut answer,&session,capture);
                    if reply.send(answer).is_err(){bound.invalidate();}
                },
                Some(OwnerRequest::Behaviors(reply,_permit))=>{
                    if reply.is_closed(){continue}
                    if editing.load(Ordering::Acquire){let _=reply.send(behavior_inspection::unavailable("Finish the current edit first"));continue}
                    let snapshot=status.clone();
                    let answer=during_topics(&client,labels,state,&mut status,behavior_inspection::inspect(&client,&snapshot,||reply.is_closed()||shutdown.load(Ordering::Acquire))).await;
                    let _=reply.send(answer);
                },
                Some(OwnerRequest::Bound(req,peer_uid,reply))=>{
                    let socket=match live_socket(path,uid){Ok(s)=>s,Err(e)=>{
                        bound.invalidate();let _=reply.send(edit::rejected(e));return Err("Bound socket changed".into())
                    }};
                    // Immediately verify the same live driver's exact identity for each request.
                    let live=during_topics(&client,labels,state,&mut status,required(client.get_device_info())).await
                        .and_then(|info|serde_json::to_value(info).map_err(|e|e.to_string()))
                        .and_then(|info|info_identity(&info));
                    if live.as_ref().ok()!=Some(&reported) {
                        bound.invalidate();
                        let _=reply.send(edit::rejected("Fresh bound protocol identity unavailable or changed"));
                        return Err("Fresh bound protocol identity mismatch; restarting session".into())
                    }
                    let (answer,reconnect)=during_topics(&client,labels,state,&mut status,
                        bound.process(&client,req.request,peer_uid,&socket,editing,clock,||reply.is_closed()||shutdown.load(Ordering::Acquire))).await;
                    if reply.send(answer).is_err(){bound.invalidate();}
                    if reconnect{return Err("Bound apply uncertain or lock unverified; reconnecting read-only state".into())}
                },
                Some(OwnerRequest::BehaviorBound(req,peer_uid,reply))=>{
                    let socket=match live_socket(path,uid){Ok(s)=>s,Err(e)=>{
                        bound.invalidate();let _=reply.send(edit::rejected(e));return Err("Bound socket changed".into())
                    }};
                    let live=during_topics(&client,labels,state,&mut status,required(client.get_device_info())).await
                        .and_then(|info|serde_json::to_value(info).map_err(|e|e.to_string())).and_then(|info|info_identity(&info));
                    if live.as_ref().ok()!=Some(&reported){bound.invalidate();let _=reply.send(edit::rejected("Fresh bound protocol identity unavailable or changed"));return Err("Bound behavior identity mismatch".into())}
                    // Session is the independently verified bound owner session, not
                    // the wire identity. The gate checks capture before any link I/O.
                    let (answer,reconnect)=if req.request.is_extended(){
                        let link=crate::behavior_transaction::RynkBehaviorLink::new(&client);
                        during_topics(&client,labels,state,&mut status,
                            bound.process_extended(&link,req.request,peer_uid,&socket,editing,clock,||reply.is_closed()||shutdown.load(Ordering::Acquire))).await
                    }else{
                        let link=behavior_combo_transaction::RynkComboLink::new(&client,combo_binding(&session,req.request.identity().capture_id));
                        during_topics(&client,labels,state,&mut status,
                            bound.process_behavior(&link,req.request,peer_uid,&socket,editing,clock,||reply.is_closed()||shutdown.load(Ordering::Acquire))).await
                    };
                    if reply.send(answer).is_err(){bound.invalidate();}
                    if reconnect{return Err("Bound behavior apply uncertain; reconnecting read-only state".into())}
                },
                Some(OwnerRequest::Plan(_,_,_,_,reply))=>{let _=reply.send(edit::plan_rejected("ENROLLED_USB_OWNER_REQUIRED"));},
                Some(OwnerRequest::Preview(_,_,reply)|OwnerRequest::Apply(_,reply))=>{
                    bound.invalidate();let _=reply.send(edit::rejected("Legacy unbound edit refused"));
                },
                None=>return Ok(())
            }
        }}
    };
    tokio::select! {e=driver.run(&client)=>Err(e.to_string()),result=work=>result}
}
async fn bound_owner_loop(opt:&Options,state:watch::Sender<Status>,mut layouts:mpsc::Receiver<OwnerRequest>,editing:Arc<AtomicBool>,
    mut bound:BoundState,path:&Path,uid:u32,shutdown:Arc<AtomicBool>){
    let labels=layer_names();let clock=Instant::now();
    let selection=opt.bound_edit.as_ref().expect("bound mode");
    loop {
        if shutdown.load(Ordering::Acquire){return}
        bound.clear();
        let result=match selection.discover().await {
            Ok(Some((Device::Usb(d),i)))=>bound_session(d,"usb",&i,&labels,&state,&mut layouts,&editing,&mut bound,path,uid,&clock,&shutdown).await,
            Ok(Some((Device::Ble(_),_)))=>Err("Bound BLE editing is not enabled".into()),
            Ok(None)=>Ok(()),Err(e)=>Err(e)
        };
        bound.clear();
        let error=result.err();publish(&state,Status::disconnected(opt,error.clone()));
        while let Ok(req)=layouts.try_recv(){req.disconnected(opt.device.clone(),error.clone().unwrap_or_else(||"Bound keyboard disconnected".into()));}
        if opt.temporary_bound_edit || shutdown.load(Ordering::Acquire){return}
        let delay=tokio::time::sleep(RETRY);tokio::pin!(delay);
        loop {tokio::select! {_=&mut delay=>break,req=layouts.recv()=>match req {
            Some(req)=>req.disconnected(opt.device.clone(),error.clone().unwrap_or_else(||"Bound keyboard disconnected".into())),
            None=>return
        }}}
    }
}
pub(super) async fn serve(opt:&Options)->Result<(),String>{
    let path=opt.socket.as_ref().ok_or("Missing socket path")?;
    let uid=safe_path(path,true)?;
    let (listener,_guard)=bind(path)?;
    let selection=opt.bound_edit.as_ref().ok_or("Missing explicit bound selection")?;
    let dir=path.parent().ok_or("Missing socket directory")?;
    // Same per-serial lease name as read-only auto-follow; no simultaneous owner.
    let serial_name=format!("enrolled-{}.sock",selection.expected.serial.bytes().map(|b|format!("{b:02x}")).collect::<String>());
    let _serial_guard=bind(&dir.join(serial_name))?;
    let bound=BoundState::new(live_socket(path,uid)?,gate::owner_instance_nonce()?)?;
    let (state,rx)=watch::channel(Status::disconnected(opt,None));let (tx,requests)=mpsc::channel(4);
    let (stop_tx,mut stop_rx)=mpsc::channel(1);let editing=Arc::new(AtomicBool::new(false));
    let shutdown=Arc::new(AtomicBool::new(false));
    if opt.temporary_bound_edit {
        let parent_closed=shutdown.clone();
        std::thread::spawn(move||{let _=std::io::copy(&mut std::io::stdin(),&mut std::io::sink());parent_closed.store(true,Ordering::Release);});
    }
    eprintln!("Manual identity-bound RMK edit owner listening on {}",path.display());
    tokio::select! {
        r=bound_accept(listener,uid,rx,tx,stop_tx,editing.clone())=>r,
        _=bound_owner_loop(opt,state,requests,editing,bound,path,uid,shutdown)=>Ok(()),
        _=stop_rx.recv()=>Ok(())
    }
}

#[cfg(test)]
pub(crate) async fn rejected_noise_never_enqueues() {
    let (_state,rx)=watch::channel(Status{connected:true,..Status::default()});
    let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
    for command in ["edit-preview 1 2 3 B\n","edit-apply abc-1\n","plan-key 1 2 3 A B\n","plan-layer-key 1 2 3 No Transparent\n","{bad json}\n","{\"version\":2}\n"] {
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(bound_peer(b,1000,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
        a.write_all(command.as_bytes()).await.unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
        assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bound_owner_rejects_plan_without_consuming_request() {
        let session=gate::Session{socket:"/tmp/fixture".into(),product:"shortblock".into(),serial:"rynk:fixture".into(),
            vendor_id:0x4c4b,product_id:0x4643,instance:"07".repeat(16),generation:1};
        let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),transport:Some("usb"),
            owner_identity:Some("rynk:fixture".into()),session_generation:Some(1),edit_session:Some(session),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        for command in ["plan-key 1 2 3 A B\n","plan-layer-key 1 2 3 No Transparent\n"] {
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(bound_peer(b,1000,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
        a.write_all(command.as_bytes()).await.unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        let answer:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(answer["error_code"],"ENROLLED_USB_OWNER_REQUIRED");
        assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn bound_peer_rejects_legacy_malformed_and_offline_requests() {
        let (_state,rx)=watch::channel(Status::default());
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        for command in ["edit-preview 1 2 3 B\n","{bad json}\n","{\"version\":2}\n"] {
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(bound_peer(b,1000,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
            a.write_all(command.as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
            let reply:Value=serde_json::from_str(&line).unwrap();
            assert_eq!(reply["write_attempted"],false);assert!(requests.try_recv().is_err());
            peer.await.unwrap().unwrap();
        }
    }
    #[tokio::test]
    async fn bound_peer_routes_only_typed_request_with_actual_peer_uid() {
        let (_state,rx)=watch::channel(Status{connected:true,..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let uid=b.peer_cred().unwrap().uid();
        let peer=tokio::spawn(bound_peer(b,uid,rx,tx,stop,Arc::new(AtomicBool::new(false))));
        let message=json!({"version":1,"request":{"op":"preview","data":{
            "session":{"socket":"/tmp/fake","product":"shortblock","serial":"rynk:fixture","vendor_id":0x4c4b,
                "product_id":0x4643,"instance":"07".repeat(16),"generation":1},"capture_id":1,"request_id":1,
            "position":{"layer":1,"row":2,"col":3},"expected_old":{"Single":{"Key":{"Hid":"A"}}},"candidate_name":"B"}}});
        a.write_all(format!("{message}\n").as_bytes()).await.unwrap();
        let OwnerRequest::Bound(req,actual,reply)=requests.recv().await.unwrap()else{panic!("expected bound request")};
        assert_eq!(actual,uid);assert!(matches!(req.request,gate::Request::Preview(_)));
        reply.send(edit::rejected("fixture only")).unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
        peer.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn bound_status_and_layout_share_verified_identity_even_when_capture_unavailable() {
        let opt=parse(["--serve","--socket","/tmp/test.sock","--transport","usb","--device","shortblock","--exact-device",
            "--allow-key-edits","--bound-edit-serial","rynk:fixture"].map(str::to_owned)).unwrap().unwrap();
        let mut gate=BoundState::new(gate::SocketBinding{path:"/tmp/test.sock".into(),uid:1000,dev:1,ino:2},[7;16]).unwrap();
        let id=gate::Identity{product:"shortblock".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643};
        let first=gate.start(&id,&id).unwrap();
        let status_for=|s:&gate::Session|Status{connected:true,device:Some(s.product.clone()),transport:Some("usb"),
            owner_identity:Some(s.serial.clone()),session_generation:Some(s.generation),
            edit_session:Some(s.clone()),guarded_single_hid_enabled:Some(true),..Status::default()};
        let (state,rx)=watch::channel(status_for(&first));
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        let flag=Arc::new(AtomicBool::new(false));
        async fn command(value:&str,rx:watch::Receiver<Status>,tx:mpsc::Sender<OwnerRequest>,
            stop:mpsc::Sender<()>,flag:Arc<AtomicBool>)->(UnixStream,tokio::task::JoinHandle<Result<(),String>>){
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(bound_peer(b,1000,rx,tx,stop,flag));
            a.write_all(format!("{value}\n").as_bytes()).await.unwrap();(a,peer)
        }
        let (stream,peer)=command("status",rx.clone(),tx.clone(),stop.clone(),flag.clone()).await;
        let mut line=String::new();BufReader::new(stream).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
        let observed:Value=serde_json::from_str(&line).unwrap();
        for capture in [Some(4),None] {
            let (stream,peer)=command("layout",rx.clone(),tx.clone(),stop.clone(),flag.clone()).await;
            let OwnerRequest::Layout(reply)=requests.recv().await.unwrap() else{panic!("expected layout")};
            let mut layout=json!({"connected":true,"layout":{"fixture":true}});
            bind_layout_identity(&mut layout,&first,capture);reply.send(layout).unwrap();
            line.clear();BufReader::new(stream).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
            let l:Value=serde_json::from_str(&line).unwrap();
            assert_eq!(l["owner_identity"],observed["owner_identity"]);
            assert_eq!(l["session_generation"],observed["session_generation"]);
            assert_eq!(l["edit_session"],observed["edit_session"]);
            assert_eq!(l["guarded_single_hid_enabled"],capture.is_some());
            assert_eq!(l.get("capture_id").is_some(),capture.is_some());
        }
        gate.clear();publish(&state,Status::disconnected(&opt,Some("fixture offline".into())));
        let (stream,peer)=command("status",rx.clone(),tx.clone(),stop.clone(),flag.clone()).await;
        line.clear();BufReader::new(stream).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
        let offline:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(offline["connected"],false);assert_eq!(offline["owner_identity"],observed["owner_identity"]);
        assert!(offline["session_generation"].is_null());assert!(offline.get("edit_session").is_none());
        assert_eq!(offline["guarded_single_hid_enabled"],false);
        let second=gate.start(&id,&id).unwrap();assert!(second.generation>first.generation);
        publish(&state,status_for(&second));
        let (stream,peer)=command("status",rx,tx,stop,flag).await;
        line.clear();BufReader::new(stream).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
        let again:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(again["owner_identity"],observed["owner_identity"]);
        assert_ne!(again["session_generation"],observed["session_generation"]);
    }
    #[tokio::test]
    async fn behavior_v2_routes_exact_peer_and_rejects_wrong_version(){
        let (_state,rx)=watch::channel(Status{connected:true,..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();let uid=b.peer_cred().unwrap().uid();
        let peer=tokio::spawn(bound_peer(b,uid,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
        let s=json!({"socket":"/tmp/fake","product":"shortblock","serial":"rynk:fixture","vendor_id":0x4c4b,"product_id":0x4643,"instance":"07".repeat(16),"generation":1});
        let msg=json!({"version":2,"request":{"op":"inspect_combos","data":{"session":s,"capture_id":1,"request_id":1}}});
        a.write_all(format!("{msg}\n").as_bytes()).await.unwrap();
        let OwnerRequest::BehaviorBound(req,actual,reply)=requests.recv().await.unwrap() else{panic!("expected version2 bound request")};
        assert_eq!(actual,uid);assert!(matches!(req.request,behavior_wire::Request::InspectCombos(_)));
        reply.send(edit::rejected("fixture only")).unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
        for version in [1,3]{
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(bound_peer(b,uid,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
            let mut bad=msg.clone();bad["version"]=json!(version);
            a.write_all(format!("{bad}\n").as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);assert!(requests.try_recv().is_err());
        }
        for op in ["inspect_macro","preview_macro","apply_macro","get_macro","set_macro"]{
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(bound_peer(b,uid,rx.clone(),tx.clone(),stop.clone(),Arc::new(AtomicBool::new(false))));
            let mut bad=msg.clone();bad["request"]["op"]=json!(op);bad["request"]["data"]["content"]=json!("SECRET");
            a.write_all(format!("{bad}\n").as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();peer.await.unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);assert!(requests.try_recv().is_err());assert!(!line.contains("SECRET"));
        }
    }

    #[tokio::test]
    async fn combo_bound_owner_add_edit_delete_exactly_one_set_each(){
        use behavior_combo_policy::{Limits,Snapshot};
        use behavior_combo_transaction::{Capture,Link};
        use rynk::rmk_types::{action::KeyAction,combo::Combo,protocol::rynk::LockStatus};
        use std::cell::{Cell,RefCell};
        fn hid(n:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":n}}})).unwrap()}
        struct Fake{capture:RefCell<Capture>,writes:Cell<usize>,polls:Cell<usize>,locks:Cell<usize>}
        impl Fake{fn status(&self)->LockStatus{let c=self.capture.borrow();LockStatus{locked:c.map.locked,unlocking:false,remaining_keys:if c.map.locked{1}else{0},key_positions:[(0,3)].into_iter().collect()}}}
        impl Link for Fake{
            async fn snapshot(&self)->Result<Capture,String>{Ok(self.capture.borrow().clone())}
            async fn unlock_poll(&self)->Result<LockStatus,String>{self.polls.set(self.polls.get()+1);self.capture.borrow_mut().map.locked=false;Ok(self.status())}
            async fn lock(&self)->Result<(),String>{self.locks.set(self.locks.get()+1);self.capture.borrow_mut().map.locked=true;Ok(())}
            async fn lock_status(&self)->Result<LockStatus,String>{Ok(self.status())}
            async fn write_slot_once(&self,slot:u8,new:Combo)->Result<(),String>{
                assert!(!self.capture.borrow().map.locked);self.writes.set(self.writes.get()+1);self.capture.borrow_mut().map.combos[slot as usize]=new;Ok(())
            }
        }
        impl crate::behavior_key_combo_transaction::Link for Fake{
            async fn write_base_key_once(&self,row:u8,col:u8,new:KeyAction)->Result<(),String>{
                assert_eq!(row,0);assert!(!self.capture.borrow().map.locked);
                self.writes.set(self.writes.get()+1);self.capture.borrow_mut().map.actions[col as usize]=new;Ok(())
            }
        }
        let socket=gate::SocketBinding{path:"/tmp/test.sock".into(),uid:1000,dev:1,ino:2};
        let mut owner=BoundState::new(socket.clone(),[9;16]).unwrap();
        let identity=gate::Identity{product:"fixture".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643};
        let session=owner.start(&identity,&identity).unwrap();
        let keys=|| (0..4).map(|c|(gate::Position{layer:0,row:0,col:c},json!(hid(["A","B","C","D"][c as usize])))).collect();
        let first=owner.gate.capture(keys(),true,false).unwrap();
        let fake=Fake{capture:RefCell::new(Capture{map:Snapshot{binding:combo_binding(&session,first),limits:Limits{
            rows:1,cols:4,layers:1,max_combos:2,max_combo_keys:2,storage_enabled:true,ble_enabled:false,num_ble_profiles:0},
            locked:true,unlocking:false,challenge:vec![(0,3)],physical:(0..4).map(|c|(0,c)).collect(),
            actions:["A","B","C","D"].into_iter().map(hid).collect(),current_layer:0,default_layer:0,indirect_empty:true,
            combos:vec![Combo::empty(),Combo::empty()]},evidence:json!({"fixture":true})}),
            writes:Cell::new(0),polls:Cell::new(0),locks:Cell::new(0)};
        let clock=Instant::now();let editing=AtomicBool::new(false);let mut capture=first;let mut initial_combo=None;
        for (i,(triggers,output,layer)) in [(vec!["A","B"],hid("Enter"),Some(0)),(vec!["A","C"],hid("Space"),Some(0)),(vec![],KeyAction::No,None)].into_iter().enumerate(){
            if i>0{capture=owner.gate.capture(keys(),true,false).unwrap();fake.capture.borrow_mut().map.binding.capture_id=capture;}
            let ident=|request_id|json!({"session":session,"capture_id":capture,"request_id":request_id});
            let ins=json!({"version":2,"request":{"op":"inspect_combos","data":ident((i*3+1) as u64)}});
            let (table,reconnect)=owner.process_behavior(&fake,behavior_wire::decode(ins.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(table["result"]["ok"],true);assert_eq!(table["result"]["editable"],true);
            let old=table["result"]["slots"][0].clone();
            let preview=json!({"version":2,"request":{"op":"preview_combo","data":{"identity":ident((i*3+2) as u64),"slot":0,"expected_old":old,
                "draft":{"triggers":triggers.iter().map(|n|json!(hid(n))).collect::<Vec<_>>(),"output":output,"layer":layer}}}});
            let (p,reconnect)=owner.process_behavior(&fake,behavior_wire::decode(preview.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(p["result"]["ok"],true,"{p}");assert_eq!(fake.writes.get(),i);
            let receipt=&p["result"]["receipt"];
            let apply=json!({"version":2,"request":{"op":"apply_combo","data":{"identity":ident((i*3+3) as u64),"slot":0,
                "expected_old":receipt["old_definition"],"expected_new":receipt["new_definition"],"preview_request_id":receipt["request_id"],"token":receipt["token"]}}});
            let (a,reconnect)=owner.process_behavior(&fake,behavior_wire::decode(apply.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(a["result"]["ok"],true,"{a}");assert_eq!(fake.writes.get(),i+1);
            assert_eq!(fake.polls.get(),i+1);assert_eq!(fake.locks.get(),i+1);assert!(fake.capture.borrow().map.locked);
            if i==0{initial_combo=Some(fake.capture.borrow().map.combos[0].clone());}
        }
        assert_eq!(json!(fake.capture.borrow().map.combos[0]),json!(Combo::empty()));
        assert_eq!(json!(fake.capture.borrow().map.combos[1]),json!(Combo::empty()));
        // Seed only synthetic fixture; no device writes are involved in setup.
        fake.capture.borrow_mut().map.combos[0]=initial_combo.unwrap();
        for (i,(old,new,choice,slots,expected_writes)) in [("A","E","preserve_physical",vec![0u8],5usize),("E","F","preserve_values",vec![],6usize)].into_iter().enumerate(){
            let current=(0..4).map(|c|(gate::Position{layer:0,row:0,col:c},json!(fake.capture.borrow().map.actions[c as usize]))).collect();
            let capture=owner.gate.capture(current,true,false).unwrap();fake.capture.borrow_mut().map.binding.capture_id=capture;
            let ident=|request_id|json!({"session":session,"capture_id":capture,"request_id":request_id});
            let preview=json!({"version":2,"request":{"op":"preview_key_combo","data":{"identity":ident(10+i as u64*2),"row":0,"col":0,"expected_old":hid(old),"candidate_name":new}}});
            let (p,reconnect)=owner.process_behavior(&fake,behavior_wire::decode(preview.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(p["result"]["ok"],true,"{p}");
            let receipt=&p["result"]["receipt"];
            let apply=json!({"version":2,"request":{"op":"apply_key_combo","data":{"identity":ident(11+i as u64*2),"row":0,"col":0,
                "expected_old":receipt["old_key"],"expected_new":receipt["new_key"],"preview_request_id":receipt["request_id"],"token":receipt["token"],"choice":choice,"rewritten_slots":slots}}});
            let (a,reconnect)=owner.process_behavior(&fake,behavior_wire::decode(apply.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(a["result"]["ok"],true,"{a}");assert_eq!(fake.writes.get(),expected_writes);
            assert_eq!(fake.capture.borrow().map.actions[0],hid(new));
            assert!(fake.capture.borrow().map.combos[0].actions.iter().any(|a|*a==hid("E")));
            assert!(fake.capture.borrow().map.locked);
        }
    }

    #[tokio::test]
    async fn bound_extended_slots_require_exact_user_confirmation_and_lock(){
        use crate::behavior_transaction::tests::{Fake,fork_fixture,fork_draft};
        use crate::behavior_review::Binding;
        for (kind,index) in [("morse",0u8),("sticky",255u8),("fork",0u8)]{
            let socket=gate::SocketBinding{path:"/tmp/tmk-rmk/extended.sock".into(),uid:1000,dev:1,ino:2};
            let mut owner=BoundState::new(socket.clone(),[8;16]).unwrap();
            let identity=gate::Identity{product:"shortblock".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643};
            let session=owner.start(&identity,&identity).unwrap();let fake=if kind=="fork"{fork_fixture()}else{Fake::new()};
            let keys=(0..2).flat_map(|layer|(0..2).flat_map(move |row|(0..3).map(move |col|(layer,row,col)))).map(|(layer,row,col)|{
                let n=usize::from(layer)*6+usize::from(row)*3+usize::from(col);
                (gate::Position{layer,row,col},json!(fake.state.borrow().snapshot.keymap[n]))
            }).collect();
            let capture=owner.gate.capture(keys,true,false).unwrap();
            fake.state.borrow_mut().snapshot.binding=Binding{product:session.product.clone(),serial:session.serial.clone(),vendor_id:session.vendor_id,product_id:session.product_id,
                socket:session.socket.clone(),instance:session.instance.clone(),generation:session.generation,capture_id:capture,transport:"usb".into()};
            let draft=match kind{"morse"=>fake.draft(),"sticky"=>fake.sticky(),_=>fork_draft(&fake)};
            let ident=|request_id|json!({"session":session,"capture_id":capture,"request_id":request_id});
            let clock=Instant::now();let editing=AtomicBool::new(false);
            let inspect=json!({"version":2,"request":{"op":"inspect_extended","data":{"identity":ident(1),"kind":kind,"index":index}}});
            let (old,reconnect)=owner.process_extended(&fake,behavior_wire::decode(inspect.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(old["result"]["ok"],true,"{kind}: {old}");assert_eq!(fake.writes(),0);
            let preview=json!({"version":2,"request":{"op":"preview_extended","data":{"identity":ident(2),"draft":draft}}});
            let (p,reconnect)=owner.process_extended(&fake,behavior_wire::decode(preview.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(p["result"]["ok"],true,"{kind}: {p}");let receipt=&p["result"]["receipt"];
            assert_eq!(receipt["review"]["before"],old["result"]["value"]);assert!(receipt["token"].is_string(),"{kind}: {p}");
            assert_eq!(fake.writes(),0);
            let apply=json!({"version":2,"request":{"op":"apply_extended","data":{"identity":ident(3),"kind":kind,"index":index,
                "expected_old":receipt["review"]["before"],"expected_new":receipt["review"]["after"],"preview_request_id":2,"token":receipt["token"]}}});
            let (a,reconnect)=owner.process_extended(&fake,behavior_wire::decode(apply.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert!(!reconnect);assert_eq!(a["result"]["ok"],true,"{kind}: {a}");assert_eq!(fake.writes(),1);assert_eq!(fake.locks(),1);
            let (retry,_)=owner.process_extended(&fake,behavior_wire::decode(apply.to_string().as_bytes()).unwrap().request,1000,&socket,&editing,&clock,||false).await;
            assert_ne!(retry["result"]["ok"],true);assert_eq!(fake.writes(),1);
        }
    }

}
