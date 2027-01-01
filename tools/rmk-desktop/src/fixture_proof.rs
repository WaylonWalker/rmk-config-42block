//! Test-only actual native widget rectangles. Excluded from all default/release builds.
//! Records only drawn response rectangles, never invokes user actions.
use eframe::egui::{self,Response,Ui};
use std::{cell::RefCell,path::PathBuf};
thread_local!{static ROWS:RefCell<Vec<serde_json::Value>>=const{RefCell::new(Vec::new())};}
pub fn begin(){ROWS.with(|rows|rows.borrow_mut().clear());}
pub fn record(ui:&Ui,kind:&str,label:&str,response:&Response,enabled:bool){
    if !ui.is_rect_visible(response.rect){return}
    let rect=response.rect.intersect(ui.clip_rect());
    if rect.width()<=0.||rect.height()<=0.{return}
    ROWS.with(|rows|rows.borrow_mut().push(serde_json::json!({
        "kind":kind,"label":label,"enabled":enabled,
        "rect":[rect.min.x,rect.min.y,rect.max.x,rect.max.y]
    })));
}
pub fn finish(ctx:&egui::Context){
    let Some(root)=std::env::var_os("TMK_STABLE_HOTPLUG_FIXTURE").map(PathBuf::from).filter(|p|p.is_absolute()&&p.is_dir())else{return};
    if std::env::var("TMK_STABLE_UI_PROOF").ok().as_deref()!=Some("1"){return}
    let rows=ROWS.with(|r|r.borrow().clone());
    let value=serde_json::json!({"pixels_per_point":ctx.pixels_per_point(),"focused":ctx.input(|i|i.focused),"widgets":rows});
    let tmp=root.join("ui-proof.tmp");let out=root.join("ui-proof.json");
    if std::fs::write(&tmp,serde_json::to_vec(&value).unwrap()).is_ok(){let _=std::fs::rename(tmp,out);}
}
