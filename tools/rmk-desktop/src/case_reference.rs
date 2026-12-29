//! Display-only reference from public source-native CAD. A product name alone
//! never authorizes an outline: verify every reported switch center and yaw.
use super::Variant;
use eframe::egui::Pos2;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(super) struct CaseReference {
    outline: Vec<[f32;2]>,
    keys: Vec<ReferenceKey>,
}
#[derive(Deserialize)]
struct ReferenceKey{row:usize,col:usize,x:f32,y:f32,r:f32}
impl CaseReference {
    pub(super) fn points(&self)->impl Iterator<Item=Pos2>+'_ {
        self.outline.iter().map(|[x,y]|Pos2::new(*x,*y))
    }
    fn matches(&self,variant:&Variant)->bool{
        let close=|a:f32,b:f32|a.is_finite()&&(a-b).abs()<0.0001;
        self.keys.len()==42&&variant.keys.len()==self.keys.len()
            &&self.outline.len()>=3&&self.outline.iter().flatten().all(|v|v.is_finite()&&v.abs()<100.)
            &&self.keys.iter().all(|expected|{
                let mut keys=variant.keys.iter().filter(|k|k.row==expected.row&&k.col==expected.col);
                keys.next().is_some_and(|k|k.rect2.is_none()&&close(k.rect.w,1.)&&close(k.rect.h,1.)
                    &&close(k.rect.x,expected.x)&&close(k.rect.y,expected.y)&&close(k.r,expected.r))
                    &&keys.next().is_none()
            })
    }
}
pub(super) fn for_layout(product:Option<&str>,variant:&Variant)->Option<&'static CaseReference>{
    // Only this one model has a measured registration against public native
    // CAD. Other electrical layouts, even identical key maps, are not evidence
    // of the same physical case. This is a reference revision, not hardware scan.
    if product!=Some("portajohn"){return None}
    static REFERENCE:OnceLock<Option<CaseReference>>=OnceLock::new();
    let reference=REFERENCE.get_or_init(||serde_json::from_str(include_str!("../assets/portajohn-original42-outline.json")).ok()).as_ref()?;
    reference.matches(variant).then_some(reference)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::Layout;
    #[test]
    fn reference_requires_exact_model_and_all_authored_geometry(){
        let mut layout:Layout=serde_json::from_str(include_str!("../tests/fixtures/42-source-layout.json")).unwrap();
        let variant=&mut layout.variants[0];
        let reference=for_layout(Some("portajohn"),variant).unwrap();
        assert_eq!(reference.points().count(),104);
        assert!(for_layout(Some("shortblock"),variant).is_none());
        assert!(for_layout(Some("tmk-sam"),variant).is_none());
        assert!(for_layout(None,variant).is_none());
        variant.keys[0].rect.x+=0.01;
        assert!(for_layout(Some("portajohn"),variant).is_none());
        variant.keys[0].rect.x-=0.01;
        variant.keys[0].r+=1.;
        assert!(for_layout(Some("portajohn"),variant).is_none());
        variant.keys[0].r-=1.;
        variant.keys.pop();
        assert!(for_layout(Some("portajohn"),variant).is_none());
    }
}
