//! Read-only selected-owner behavior inspection. Macro content never leaves this module.
use super::{Client,Status};
use rynk::rmk_types::{action::KeyAction,keyboard_macros::Macro,morse::MorseProfile};
use serde_json::{Value,json};
use std::{future::Future,time::Duration};

const MAX_SLOTS:u8=64;
const SECTION_TIME:Duration=Duration::from_secs(5);
pub(super) fn unavailable(reason:&str)->Value{json!({"schema":"tmk.behaviors.v1","connected":false,"error":reason})}
fn section_value(slots:u8,rows:Vec<Value>)->Value{
    json!({"state":"available","slots":slots,"rows":rows})
}
fn no_section(slots:u8,state:&str,reason:&str)->Value{json!({"state":state,"slots":slots,"rows":[],"reason":reason})}
async fn section<F:Future<Output=Result<Vec<Value>,()>>>(slots:u8,work:F)->Value{
    if slots==0{return no_section(slots,"unsupported","No allocated slots reported by this firmware")}
    if slots>MAX_SLOTS{return no_section(slots,"unavailable","Slot count exceeds this inspector's read bound")}
    match tokio::time::timeout(SECTION_TIME,work).await{
        Ok(Ok(rows)) if rows.len()==usize::from(slots)=>section_value(slots,rows),
        _=>no_section(slots,"unavailable","The complete read did not finish; try again")
    }
}
fn macro_summary(slot:u8,m:&Macro)->Value{
    // In particular, never serialize the operations, debug-print this Macro,
    // or put the content or character values in errors or receipts.
    let text_steps=m.ops().filter(|op|matches!(op,rynk::rmk_types::keyboard_macros::MacroOp::Char(_))).count();
    json!({"slot":slot,"configured":!m.as_bytes().is_empty(),"encoded_bytes":m.as_bytes().len(),
        "operations":m.ops().count(),"text_steps":text_steps})
}
fn profile(p:MorseProfile)->Value{
    json!({"mode":p.mode(),"hold_timeout_ms":p.hold_timeout_ms(),"gap_timeout_ms":p.gap_timeout_ms(),
        "quick_tap_timeout_ms":p.quick_tap_timeout_ms(),"flow_tap":p.enable_flow_tap(),"unilateral_tap":p.unilateral_tap()})
}
fn gesture(raw:u16)->String{
    if raw<2{return "Invalid/empty pattern".into()}
    let n=15-raw.leading_zeros();(0..n).rev().map(|i|if raw&(1<<i)==0{"Tap"}else{"Hold"}).collect::<Vec<_>>().join(" · ")
}
fn ensure_live(cancelled:&(impl Fn()->bool+Sync))->Result<(),()>{if cancelled(){Err(())}else{Ok(())}}
fn add_macro_bytes(total:&mut usize,count:usize,capacity:usize)->Result<(),()>{
    *total=total.checked_add(count).ok_or(())?;if *total>capacity{return Err(())}Ok(())
}
/// Standard RMK 0.9.0 User actions from the exact pinned c803cdf firmware.
/// Do not infer from Rynk protocol version or numeric codes alone.
fn user_action_context(info:&rynk::rmk_types::protocol::rynk::DeviceInfo,caps:&rynk::rmk_types::protocol::rynk::DeviceCapabilities,transport:&str)->Option<Value>{
    let version=info.rmk_version;
    if (version.major,version.minor,version.patch)!=(0,9,0)||info.vendor_id!=0x4c4b||info.product_id!=0x4643||info.manufacturer.as_str()!="TickleMyKeys"||!caps.ble_enabled||!(1..=250).contains(&caps.num_ble_profiles){return None}
    Some(json!({"mapping":"tmk-rmk-0.9.0-user-actions-v1","ble_profiles":caps.num_ble_profiles,"usb_confirmed":transport=="usb","split":caps.is_split,"dongle":caps.dongle_profile.is_some()}))
}
async fn read_inner(client:&Client,status:&Status,cancelled:&(impl Fn()->bool+Sync))->Result<Value,()>{
    ensure_live(cancelled)?;
    let serial=status.owner_identity.as_deref().ok_or(())?;
    let product=status.device.as_deref().ok_or(())?;
    let generation=status.session_generation.filter(|g|*g>0).ok_or(())?;
    let transport=status.transport.filter(|t|matches!(*t,"usb"|"ble")).ok_or(())?;
    if !status.connected{return Err(())}
    let first=client.get_device_info().await.map_err(|_|())?;
    if first.product_name.as_str()!=product||first.serial_number.as_str()!=serial{return Err(())}
    ensure_live(cancelled)?;
    let caps=client.get_capabilities().await.map_err(|_|())?;
    let combos=section(caps.max_combos,async{
        let mut rows=vec![];for slot in 0..caps.max_combos{
            ensure_live(cancelled)?;
            let c=client.get_combo(slot).await.map_err(|_|())?;
            if c.actions.len()>usize::from(caps.max_combo_keys){return Err(())}
            rows.push(json!({"slot":slot,"configured":!c.actions.is_empty(),"triggers":c.actions.iter().map(|a|format!("{a:?}")).collect::<Vec<_>>(),
                "output":format!("{:?}",c.output),"layer":c.layer}));
        }Ok(rows)
    }).await;
    let macros=section(caps.max_macros,async{
        let mut rows=vec![];let mut total=0;for slot in 0..caps.max_macros{
            ensure_live(cancelled)?;
            let m=client.get_macro(slot).await.map_err(|_|())?;
            add_macro_bytes(&mut total,m.as_bytes().len(),usize::from(caps.macro_space_size))?;
            rows.push(macro_summary(slot,&m));
        }Ok(rows)
    }).await;
    let morses=section(caps.max_morses,async{
        let mut rows=vec![];for slot in 0..caps.max_morses{
            ensure_live(cancelled)?;
            let m=client.get_morse(slot).await.map_err(|_|())?;
            if m.actions.len()>usize::from(caps.max_patterns_per_key){return Err(())}
            let patterns=m.actions.iter().map(|(pattern,action)|json!({"gesture":gesture(pattern.to_u16()),"action":format!("{action:?}")})).collect::<Vec<_>>();
            rows.push(json!({"slot":slot,"configured":!patterns.is_empty(),"patterns":patterns,"profile":profile(m.profile)}));
        }Ok(rows)
    }).await;
    let stickies=if caps.max_sticky_profiles>=MAX_SLOTS{
        no_section(caps.max_sticky_profiles,"unavailable","Named profile count exceeds the inspector's read bound")
    }else{section(caps.max_sticky_profiles+1,async{
        let mut rows=vec![];for slot in (0..caps.max_sticky_profiles).chain(std::iter::once(255)){
            ensure_live(cancelled)?;
            let p=client.get_sticky_profile(slot).await.map_err(|_|())?;
            rows.push(json!({"slot":slot,"release_key":format!("{:?}",p.release_on.key),"release_on_layer_change":p.release_on.layer_change,
                "wait_timeout_ms":p.wait_timeout_ms,"hold_timeout_ms":p.hold_timeout_ms,"ignore":p.ignore}));
        }Ok(rows)
    }).await};
    let forks=section(caps.max_forks,async{
        let mut rows=vec![];for slot in 0..caps.max_forks{
            ensure_live(cancelled)?;
            let f=client.get_fork(slot).await.map_err(|_|())?;
            rows.push(json!({"slot":slot,"configured":f.trigger!=KeyAction::No,"trigger":format!("{:?}",f.trigger),
                "positive":format!("{:?}",f.positive_output),"negative":format!("{:?}",f.negative_output),
                "match_any":f.match_any,"match_none":f.match_none,"kept_modifiers":f.kept_modifiers,"bindable":f.bindable,"layers":f.layers}));
        }Ok(rows)
    }).await;
    let timings=tokio::time::timeout(SECTION_TIME,async{
        ensure_live(cancelled).ok()?;
        let b=client.get_behavior().await.ok()?;
        Some(json!({"combo_timeout_ms":b.combo_timeout_ms,"tap_interval_ms":b.tap_interval_ms,"tap_capslock_interval_ms":b.tap_capslock_interval_ms,
            "morse_prior_idle_time_ms":b.morse_prior_idle_time_ms,"morse_default":profile(b.morse_default_profile)}))
    }).await.ok().flatten();
    ensure_live(cancelled)?;
    let last=client.get_device_info().await.map_err(|_|())?;
    ensure_live(cancelled)?;
    if last!=first{return Err(())}
    Ok(json!({"schema":"tmk.behaviors.v1","connected":true,"identity":{"product":product,"serial":serial,"transport":transport,"generation":generation,
        "instance":status.edit_session.as_ref().map(|s|s.instance.as_str())},
        "combos":combos,"macros":macros,"morse":morses,"sticky":stickies,"forks":forks,"timings":timings,
        "macro_space_bytes":caps.macro_space_size,"macro_writable":caps.macros_writable,"user_action_context":user_action_context(&first,&caps,transport)}))
}
pub(super) async fn inspect(client:&Client,status:&Status,cancelled:impl Fn()->bool+Sync+Send)->Value{
    match tokio::time::timeout(Duration::from_secs(40),read_inner(client,status,&cancelled)).await{
        Ok(Ok(v))=>v,_=>unavailable("Behavior read unavailable for the exact selected owner")
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use rynk::rmk_types::keyboard_macros::MacroOp;
    #[test]
    fn user_action_mapping_requires_known_device_version_and_capabilities(){
        use rynk::rmk_types::protocol::rynk::{DeviceInfo,DeviceCapabilities,FirmwareVersion};
        let mut info=DeviceInfo{rmk_version:FirmwareVersion{major:0,minor:9,patch:0},vendor_id:0x4c4b,product_id:0x4643,manufacturer:"TickleMyKeys".try_into().unwrap(),product_name:"tmk-sam".try_into().unwrap(),serial_number:"rynk:fixture".try_into().unwrap()};
        let mut caps=DeviceCapabilities{ble_enabled:true,num_ble_profiles:5,..Default::default()};
        let value=user_action_context(&info,&caps,"usb").unwrap();assert_eq!(value["ble_profiles"],5);assert_eq!(value["usb_confirmed"],true);
        assert_eq!(user_action_context(&info,&caps,"ble").unwrap()["usb_confirmed"],false);
        info.rmk_version.patch=1;assert!(user_action_context(&info,&caps,"usb").is_none());info.rmk_version.patch=0;
        info.manufacturer="Unknown".try_into().unwrap();assert!(user_action_context(&info,&caps,"usb").is_none());info.manufacturer="TickleMyKeys".try_into().unwrap();
        caps.ble_enabled=false;assert!(user_action_context(&info,&caps,"usb").is_none());
    }
    #[test]
    fn macro_summary_never_transmits_text_or_actions(){
        let m=Macro::from_slice(&[MacroOp::Char(b'Z'),MacroOp::Delay(103),MacroOp::PauseForRelease]).unwrap();
        let v=macro_summary(2,&m);assert_eq!(v["operations"],3);assert_eq!(v["text_steps"],1);
        assert_eq!(v.as_object().unwrap().len(),5);assert!(v.get("ops").is_none()&&v.get("text").is_none());
        assert_eq!(macro_summary(0,&Macro::default())["configured"],false);
    }
    #[test]
    fn cancellation_and_aggregate_macro_bounds(){
        assert!(ensure_live(&||true).is_err());assert!(ensure_live(&||false).is_ok());
        let mut n=0;assert!(add_macro_bytes(&mut n,8,10).is_ok());assert!(add_macro_bytes(&mut n,2,10).is_ok());
        assert!(add_macro_bytes(&mut n,1,10).is_err());let mut n=usize::MAX;assert!(add_macro_bytes(&mut n,1,usize::MAX).is_err());
    }
    #[test]
    fn actual_morse_bit_order(){assert_eq!(gesture(0b10),"Tap");assert_eq!(gesture(0b101),"Tap · Hold");assert_eq!(gesture(0b110),"Hold · Tap");assert_eq!(gesture(0),"Invalid/empty pattern");}
    #[tokio::test]
    async fn section_bounds_and_failure_are_distinct(){
        assert_eq!(section(0,async{panic!("must not read")}).await["state"],"unsupported");
        assert_eq!(section(65,async{panic!("must not read")}).await["state"],"unavailable");
        assert_eq!(section(2,async{Ok(vec![json!({})])}).await["state"],"unavailable");
        assert_eq!(section(1,async{Ok(vec![json!({})])}).await["state"],"available");
    }
}
