//! A local edit-navigation intent. It contains no write authority. A key
//! selected in a verified read-only view may reopen only after the *same*
//! physical board reports a fresh guarded, locked layout and binding.
use super::{LayoutReply,Status,UsbChoice,valid_owner_serial,editor_state::Position};
use serde_json::Value;
use crate::portable::{Geometry,Key};

#[derive(Clone,Debug,PartialEq,Eq)]
struct PhysicalKey {
    row:usize,col:usize,rect:[u32;4],rotation:u32,rect2:Option<[u32;4]>,
}
fn geometry(rect:&Geometry)->Option<[u32;4]>{
    (rect.x.is_finite()&&rect.y.is_finite()&&rect.w.is_finite()&&rect.h.is_finite()&&rect.w>0.&&rect.h>0.)
        .then(||[rect.x.to_bits(),rect.y.to_bits(),rect.w.to_bits(),rect.h.to_bits()])
}
fn physical(k:&Key)->Option<PhysicalKey>{
    if !k.r.is_finite(){return None}
    Some(PhysicalKey{row:k.row,col:k.col,rect:geometry(&k.rect)?,rotation:k.r.to_bits(),
        rect2:match k.rect2.as_ref(){Some(r)=>Some(geometry(r)?),None=>None}})
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super)struct Snapshot {
    pub(super) choice:UsbChoice,
    pub(super) position:Position,
    pub(super) old:Value,
    dimensions:(usize,usize,usize),
    variant:usize,
    variant_name:String,
    physical:Vec<PhysicalKey>,
}
impl Snapshot {
    pub(super)fn capture(status:&Status,reply:&LayoutReply,variant:usize,position:Position)->Option<Self>{
        if !status.connected||!reply.connected||status.error.is_some()||reply.error.is_some()||
            status.device!=reply.device||status.transport!=reply.transport||
            status.owner_identity!=reply.owner_identity||status.direct_serial!=reply.direct_serial||
            status.session_generation!=reply.session_generation{return None}
        if !matches!(status.transport.as_deref(),Some("usb"|"ble")){return None}
        if status.owner_identity.is_some()&&status.session_generation.is_none_or(|g|g==0){return None}
        if matches!((&status.owner_identity,&status.direct_serial),(Some(a),Some(b)) if a!=b){return None}
        let product=status.device.as_ref().filter(|s|!s.is_empty())?.clone();
        let serial=status.owner_identity.as_ref().or(status.direct_serial.as_ref()).filter(|s|valid_owner_serial(s))?.clone();
        let map=reply.keymap.as_ref()?;let layout=reply.layout.as_ref()?;
        if variant!=layout.default_variant{return None}
        let variant_info=layout.variants.get(variant)?;
        let mut keys=variant_info.keys.iter().map(physical).collect::<Option<Vec<_>>>()?;
        keys.sort_by_key(|k|(k.row,k.col));
        if keys.windows(2).any(|w|(w[0].row,w[0].col)==(w[1].row,w[1].col))||
            !keys.iter().any(|k|k.row==usize::from(position.row)&&k.col==usize::from(position.col)){return None}
        let old=map.action(position.layer.into(),position.row.into(),position.col.into())?.clone();
        if !crate::editor_state::editable_old(&old,position.layer){return None}
        Some(Self{choice:UsbChoice{product,serial},position,old,dimensions:(map.rows,map.cols,map.layers),
            variant,variant_name:variant_info.name.clone(),physical:keys})
    }
}
#[derive(Clone,Debug)]
pub(super)struct Intent {
    pub(super) snapshot:Snapshot,
    pub(super) label:String,
    pub(super) generation:u64,
    pub(super) opening:bool,
}
impl Intent {
    pub(super)fn matches(&self,generation:u64,snapshot:Option<&Snapshot>)->bool{
        self.generation==generation&&snapshot==Some(&self.snapshot)
    }
    pub(super)fn begin_opening(&mut self,generation:u64){self.generation=generation;self.opening=true;}
}
#[cfg(test)]mod tests{
    use super::*;
    use serde_json::json;
    fn fixture(transport:&str,serial:&str,action:&str)->(Status,LayoutReply){
        let status=serde_json::from_value(json!({"connected":true,"device":"fixture","transport":transport,"direct_serial":serial})).unwrap();
        let reply=serde_json::from_value(json!({"connected":true,"device":"fixture","transport":transport,"direct_serial":serial,
            "layout":{"default_variant":0,"variants":[{"name":"default","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":[action],"actions":[{"Single":{"Key":{"Hid":action}}}]}})).unwrap();
        (status,reply)
    }
    #[test]fn exact_target_requires_same_identity_old_binding_geometry_and_default_variant(){
        let p=Position{layer:0,row:0,col:0};let(s,r)=fixture("ble","rynk:one","A");
        let before=Snapshot::capture(&s,&r,0,p).unwrap();
        let(mut s2,mut r2)=fixture("usb","rynk:one","A");
        s2.direct_serial=None;r2.direct_serial=None;s2.owner_identity=Some("rynk:one".into());r2.owner_identity=s2.owner_identity.clone();
        s2.session_generation=Some(9);r2.session_generation=Some(9);
        assert_eq!(Snapshot::capture(&s2,&r2,0,p),Some(before.clone()));
        r2.keymap.as_mut().unwrap().actions[0]=json!({"Single":{"Key":{"Hid":"B"}}});
        assert_ne!(Snapshot::capture(&s2,&r2,0,p),Some(before.clone()));
        r2.keymap.as_mut().unwrap().actions[0]=before.old.clone();
        r2.layout.as_mut().unwrap().variants[0].keys[0].rect.x=0.01;
        assert_ne!(Snapshot::capture(&s2,&r2,0,p),Some(before.clone()));
        assert!(Snapshot::capture(&s2,&r2,1,p).is_none());
        r2.owner_identity=Some("rynk:other".into());assert!(Snapshot::capture(&s2,&r2,0,p).is_none());
        let i=Intent{snapshot:before.clone(),label:"A".into(),generation:2,opening:false};
        assert!(i.matches(2,Some(&before)));assert!(!i.matches(3,Some(&before)));assert!(!i.matches(2,None));
    }
}
