//! Portable TMK keyboard geometry, keymap search, and egui presentation.
//! This module has no subprocess, socket, device, or desktop-only imports.
use crate::{bench, case_reference};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Shape, Stroke, Vec2};
use serde::Deserialize;

const PANEL: Color32 = bench::PLATE;
const INK: Color32 = bench::INK;
const MUTED: Color32 = bench::DIM;
const ACCENT: Color32 = bench::LIME;
const ERR: Color32 = bench::ERR;

#[derive(Deserialize)]
pub(crate) struct Layout {
    pub(crate) default_variant: usize,
    pub(crate) variants: Vec<Variant>,
}
#[derive(Deserialize)]
pub(crate) struct Variant {
    pub(crate) name: String,
    pub(crate) keys: Vec<Key>,
}
#[derive(Deserialize)]
pub(crate) struct Key {
    pub(crate) row: usize,
    pub(crate) col: usize,
    pub(crate) rect: Geometry,
    #[serde(default)]
    pub(crate) r: f32,
    pub(crate) rect2: Option<Geometry>,
}
#[derive(Clone, Copy, Deserialize)]
pub(crate) struct Geometry {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}
#[derive(Deserialize)]
pub(crate) struct Keymap {
    pub(crate) rows: usize,
    pub(crate) cols: usize,
    pub(crate) layers: usize,
    pub(crate) labels: Vec<String>,
    #[serde(default)]
    pub(crate) actions: Vec<serde_json::Value>,
    #[serde(default)]
    pub(crate) layer_names: Vec<String>,
}
impl Keymap {
    pub(crate) fn index(&self, layer: usize, row: usize, col: usize) -> Option<usize> {
        if layer >= self.layers || row >= self.rows || col >= self.cols { return None; }
        layer.checked_mul(self.rows)?.checked_add(row)?.checked_mul(self.cols)?.checked_add(col)
    }
    pub(crate) fn label(&self, layer: usize, row: usize, col: usize) -> Option<&str> {
        self.labels.get(self.index(layer,row,col)?).map(String::as_str)
    }
    pub(crate) fn action(&self, layer: usize, row: usize, col: usize) -> Option<&serde_json::Value> {
        self.actions.get(self.index(layer,row,col)?)
    }
}

pub(crate) fn compact(s: &str) -> String {
    if s.chars().count() <= 10 { s.to_string() } else {
        format!("{}…", s.chars().take(9).collect::<String>())
    }
}
pub(crate) fn text_width(ui: &egui::Ui, text: &str, font: FontId) -> f32 {
    ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x)
}
/// A rendered keycap glyph beside the inspector text, echoing the selected cap.
pub(crate) fn inspector_cap(ui: &mut egui::Ui, face: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(56., 56.), egui::Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 9., bench::LIME_DEEP);
    p.rect_stroke(r, 9., Stroke::new(1.5_f32, ACCENT), egui::StrokeKind::Inside);
    let face = compact(face);
    let font = (30. / (face.chars().count().max(1) as f32 * 0.6)).clamp(11., 26.);
    p.text(r.center(), egui::Align2::CENTER_CENTER, face, bench::mono_bold(font), ACCENT);
}
// Pinned RMK 357ec559 rmk-types serde enums, not debug-string parsing.
// Unknown or newly introduced actions keep their raw debug text as fallback.
pub(crate) fn hid_label(name: &str) -> String {
    if let Some(n)=name.strip_prefix("Kc").filter(|s| s.len()==1 && s.bytes().all(|c|c.is_ascii_digit())) { return n.into(); }
    match name {
        "No"=>"—", "Escape"=>"Esc", "Backspace"=>"Bksp", "Enter"=>"Enter",
        "Space"=>"Space", "Minus"=>"-", "Equal"=>"=", "LeftBracket"=>"[", "RightBracket"=>"]",
        "Backslash"=>"\\", "Semicolon"=>";", "Quote"=>"'", "Grave"=>"`", "Comma"=>",", "Dot"=>".", "Slash"=>"/",
        "CapsLock"=>"Caps", "Delete"=>"Del", "Insert"=>"Ins", "PageUp"=>"PgUp", "PageDown"=>"PgDn",
        "PrintScreen"=>"PrtSc", "ScrollLock"=>"ScrLk", "NumLock"=>"NumLk",
        _=>name,
    }.into()
}
fn mod_label(v: &serde_json::Value) -> Option<String> {
    let fields=[("left_ctrl","LCtrl"),("left_shift","LShift"),("left_alt","LAlt"),("left_gui","LGui"),
        ("right_ctrl","RCtrl"),("right_shift","RShift"),("right_alt","RAlt"),("right_gui","RGui")];
    let object=v.as_object()?;
    if !fields.iter().all(|(name,_)|object.get(*name).and_then(|x|x.as_bool()).is_some()) { return None; }
    Some(fields.iter().filter(|(name,_)|object.get(*name).and_then(|x|x.as_bool())==Some(true))
        .map(|(_,label)|*label).collect::<Vec<_>>().join("+"))
}
pub(crate) fn action_label(v: &serde_json::Value) -> Option<String> {
    if v.as_str()==Some("No") { return Some("—".into()); }
    if let Some(k)=v.get("Key") {
        if let Some(n)=k.get("Hid").and_then(|x|x.as_str()) {return Some(hid_label(n));}
        for kind in ["Consumer","SystemControl"] {
            if let Some(n)=k.get(kind).and_then(|x|x.as_str()) {return Some(n.into());}
        }
    }
    if let Some(m)=v.get("Modifier") { return mod_label(m); }
    if let Some(a)=v.get("KeyWithModifier").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        return Some(format!("{}+{}",mod_label(&a[1])?,hid_label(a[0].as_str()?)));
    }
    for (tag,prefix) in [("LayerOn","MO"),("LayerOff","OFF"),("LayerToggle","TG"),("DefaultLayer","DF"),
        ("LayerToggleOnly","TO"),("OneShotLayer","OSL"),("PersistentDefaultLayer","PDF"),("TriggerMacro","M"),("User","U")] {
        if let Some(n)=v.get(tag).and_then(|x|x.as_u64()) { return Some(format!("{prefix}{n}")); }
    }
    if let Some(n)=v.get("Special").and_then(|x|x.as_str()) { return Some(n.into()); }
    None
}
pub(crate) fn key_action_label(v: &serde_json::Value) -> Option<String> {
    match v.as_str() { Some("No")=>return Some("—".into()), Some("Transparent")=>return Some("Trns".into()), _=>{} }
    if let Some(a)=v.get("Single").or_else(||v.get("Tap")) { return action_label(a); }
    if let Some(a)=v.get("TapHold").and_then(|x|x.as_array()).filter(|a|a.len()==3) {
        return Some(format!("{}/{}", action_label(&a[0])?,action_label(&a[1])?));
    }
    if let Some(n)=v.get("Morse").and_then(|x|x.as_u64()) {return Some(format!("Morse{n}"));}
    if let Some(a)=v.get("Sticky").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        return Some(format!("S:{}",action_label(&a[0])?));
    }
    None
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct SearchHit {
    pub(crate) layer: usize, pub(crate) row: usize, pub(crate) col: usize,
    pub(crate) face: String, pub(crate) layer_name: String, pub(crate) raw_label: String,
    pub(crate) access_target: Option<usize>, pub(crate) access_name: Option<String>,
    pub(crate) rank: u8,
}
pub(crate) fn layer_title(keymap:&Keymap, layer:usize)->String {
    keymap.layer_names.get(layer).filter(|s|!s.is_empty())
        .cloned().unwrap_or_else(||format!("L{layer}"))
}
pub(crate) fn face_at(keymap:&Keymap,layer:usize,row:usize,col:usize)->String {
    keymap.action(layer,row,col).and_then(key_action_label)
        .unwrap_or_else(||keymap.label(layer,row,col).unwrap_or("—").into())
}
pub(crate) fn layer_access_target(value:&serde_json::Value)->Option<usize> {
    for tag in ["LayerOn","LayerToggle","LayerToggleOnly","OneShotLayer","DefaultLayer","PersistentDefaultLayer"] {
        if let Some(target)=value.get(tag).and_then(|value|value.as_u64()).and_then(|target|usize::try_from(target).ok()) {
            return Some(target);
        }
    }
    if let Some(action)=value.get("Single").or_else(||value.get("Tap")) {
        return layer_access_target(action);
    }
    if let Some(actions)=value.get("TapHold").and_then(serde_json::Value::as_array).filter(|actions|actions.len()==3) {
        return layer_access_target(&actions[0]).or_else(||layer_access_target(&actions[1]));
    }
    if let Some(actions)=value.get("Sticky").and_then(serde_json::Value::as_array).filter(|actions|actions.len()==2) {
        return layer_access_target(&actions[0]);
    }
    None
}
pub(crate) fn layer_query_matches(term:&str,layer:usize,name:&str)->bool {
    if let Ok(index)=term.parse::<usize>() { layer==index }
    else if let Some(index)=term.strip_prefix('l').and_then(|n|n.parse::<usize>().ok()) { layer==index }
    else { !term.is_empty()&&name.to_ascii_lowercase().contains(term) }
}
// M01 is a common visual miss for MO1. Keep M1 itself available for macros.
pub(crate) fn explicit_access_target(term:&str)->Option<usize> {
    if let Some(number)=term.strip_prefix("mo").and_then(|value|value.parse::<usize>().ok()) {
        return Some(number);
    }
    let number=term.strip_prefix('m')?;
    (number.len()>1&&number.starts_with('0')).then(||number.parse::<usize>().ok()).flatten()
}
// Index only actual positions from the selected layout. Cache the index by
// layout/variant and filter only when the query changes.
pub(crate) struct SearchEntry {
    hit:SearchHit, face_lower:String, raw_lower:String, layer_lower:String,
    tokens:Vec<String>, chords:Vec<Vec<String>>,
}
#[derive(Default)]
pub(crate) struct SearchState {
    pub(crate) query:String, pub(crate) previous_query:Option<String>, pub(crate) cursor:usize,
    pub(crate) focus_pending:bool,
    pub(crate) variant:Option<usize>, index:Vec<SearchEntry>, pub(crate) hits:Vec<SearchHit>,
}
fn alias(term:&str)->&str {
    match term {
        "return"=>"enter", "spacebar"=>"space", "escape"=>"esc", "backspace"=>"bksp",
        "control"=>"ctrl", "super"|"command"|"cmd"|"win"=>"gui", "option"=>"alt", _=>term,
    }
}
fn hid_tokens(name:&str)->Vec<String> {
    let mut t=vec![name.to_ascii_lowercase(),hid_label(name).to_ascii_lowercase()];
    match name {
        "KpPlus"=>t.push("+".into()),"KpAsterisk"=>t.push("*".into()),
        "KpMinus"=>t.push("-".into()),"KpSlash"=>t.push("/".into()),_=>{}
    }
    if let Some(n)=name.strip_prefix("Kp").filter(|s|s.len()==1&&s.bytes().all(|b|b.is_ascii_digit())) {t.push(n.into());}
    t
}
fn modifiers(v:&serde_json::Value)->Vec<String> {
    [("left_ctrl","lctrl","ctrl"),("left_shift","lshift","shift"),("left_alt","lalt","alt"),("left_gui","lgui","gui"),
     ("right_ctrl","rctrl","ctrl"),("right_shift","rshift","shift"),("right_alt","ralt","alt"),("right_gui","rgui","gui")]
        .iter().flat_map(|(name,side,generic)|if v.get(*name).and_then(|v|v.as_bool())==Some(true) {
            vec![(*side).into(),(*generic).into()]
        } else {Vec::new()}).collect()
}
fn index_action(v:&serde_json::Value,tokens:&mut Vec<String>,chords:&mut Vec<Vec<String>>) {
    if let Some(n)=v.get("Key").and_then(|x|x.get("Hid")).and_then(|x|x.as_str()) {tokens.extend(hid_tokens(n));}
    if let Some(m)=v.get("Modifier") {tokens.extend(modifiers(m));}
    if let Some(a)=v.get("KeyWithModifier").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        if let Some(n)=a[0].as_str() {
            let mut parts=hid_tokens(n);parts.extend(modifiers(&a[1]));
            tokens.extend(parts.iter().cloned());chords.push(parts);
        }
    }
}
fn action_index(v:&serde_json::Value)->(Vec<String>,Vec<Vec<String>>) {
    let mut tokens=Vec::new();let mut chords=Vec::new();
    if let Some(a)=v.get("Single").or_else(||v.get("Tap")) {index_action(a,&mut tokens,&mut chords);}
    if let Some(a)=v.get("TapHold").and_then(|x|x.as_array()).filter(|a|a.len()==3) {
        index_action(&a[0],&mut tokens,&mut chords);index_action(&a[1],&mut tokens,&mut chords);
    }
    if let Some(a)=v.get("Sticky").and_then(|x|x.as_array()).filter(|a|a.len()==2) {index_action(&a[0],&mut tokens,&mut chords);}
    (tokens,chords)
}
pub(crate) fn build_search_index(variant:&Variant,keymap:&Keymap)->Vec<SearchEntry> {
    let mut positions:Vec<_>=variant.keys.iter().map(|k|(k.row,k.col)).collect();
    positions.sort_unstable();positions.dedup();
    let mut out=Vec::new();
    for layer in 0..keymap.layers.min(256) {
        let name=layer_title(keymap,layer);
        for &(row,col) in &positions {
            let Some(raw)=keymap.label(layer,row,col) else {continue;};
            let face=face_at(keymap,layer,row,col);
            let (tokens,chords)=keymap.action(layer,row,col).map(action_index).unwrap_or_default();
            let access_target=keymap.action(layer,row,col).and_then(layer_access_target);
            let access_name=access_target.map(|target|layer_title(keymap,target));
            out.push(SearchEntry{face_lower:face.to_ascii_lowercase(),raw_lower:raw.to_ascii_lowercase(),
                layer_lower:name.to_ascii_lowercase(),tokens,chords,
                hit:SearchHit{layer,row,col,face,layer_name:name.clone(),raw_label:raw.into(),access_target,access_name,rank:2}});
        }
    }
    out
}
pub(crate) fn filter_search(index:&[SearchEntry],query:&str)->Vec<SearchHit> {
    let q=query.trim().to_ascii_lowercase();
    if q.is_empty(){return Vec::new();}
    let terms:Vec<_>=q.split_whitespace().collect();
    let mut out=Vec::new();
    for e in index {
        let h=&e.hit;
        let layer_number=format!("l{}",h.layer);
        let one=|term:&str| {
            let term=alias(term);
            if term.len()==1 {e.face_lower==term||e.tokens.iter().any(|t|t==term)}
            else {e.face_lower.contains(term)||e.raw_lower.contains(term)||e.tokens.iter().any(|t|t==term)}
        };
        let action_matches=|term:&str| {
            if term.contains('+')&&term!="+" {
                let (prefix,plus)=term.strip_suffix("++").map_or((term,false),|x|(x,true));
                let mut parts:Vec<_>=prefix.split('+').map(alias).collect();
                if plus {parts.push("+");}
                // Components must coexist in one typed chord, not merely
                // occur separately in a tap-hold action.
                !parts.iter().any(|p|p.is_empty())&&e.chords.iter().any(|chord|parts.iter().all(|p|chord.iter().any(|c|c.as_str()==*p)))
            } else {one(term)}
        };
        let matches=terms.iter().all(|&term| {
            if let Some(v)=term.strip_prefix("layer:") {
                layer_query_matches(v,h.layer,&e.layer_lower)
                    || h.access_target.zip(h.access_name.as_deref())
                        .is_some_and(|(target,name)|layer_query_matches(v,target,name))
            } else if let Some(v)=term.strip_prefix("to:").or_else(||term.strip_prefix("access:")) {
                h.access_target.zip(h.access_name.as_deref())
                    .is_some_and(|(target,name)|layer_query_matches(v,target,name))
            } else if term=="layer"||term=="layers" {
                h.access_target.is_some()
            } else if let Some(v)=term.strip_prefix("key:") {!v.is_empty()&&action_matches(v)}
            else if let Some(v)=term.strip_prefix("row:") {v.parse::<usize>().ok()==Some(h.row)}
            else if let Some(v)=term.strip_prefix("col:") {v.parse::<usize>().ok()==Some(h.col)}
            else {explicit_access_target(term).is_some_and(|target|h.access_target==Some(target))
                ||action_matches(term)||(term.len()>1&&(e.layer_lower.contains(term)||layer_number==term
                    ||h.access_name.as_deref().is_some_and(|name|name.to_ascii_lowercase().contains(term))))}
        });
        if matches {
            let mut h=h.clone();h.rank=if e.face_lower==q {0}else if e.face_lower.starts_with(&q){1}else{2};
            out.push(h);
        }
    }
    out.sort_by_key(|h|(h.layer,h.rank,h.row,h.col));out
}
impl SearchState {
    pub(crate) fn ensure_index(&mut self,variant:usize,geometry:&Variant,keymap:&Keymap) {
        if self.variant!=Some(variant) {
            self.index=build_search_index(geometry,keymap);
            self.variant=Some(variant);self.previous_query=None;self.cursor=0;
        }
    }
    pub(crate) fn refresh(&mut self) {
        if self.previous_query.as_ref()!=Some(&self.query) {
            self.hits=filter_search(&self.index,&self.query);
            self.previous_query=Some(self.query.clone());self.cursor=0;
        }
    }
}
// Upstream Rynk layout Key.rect/r are final geometry. The optional pivot is editor metadata only, never applied again.
pub(crate) fn geometry_points(g: Geometry, degrees: f32, anchor: (f32, f32)) -> Option<[Pos2; 4]> {
    if ![g.x, g.y, g.w, g.h, degrees].iter().all(|v| v.is_finite() && v.abs() < 1000.0)
        || g.w <= 0.0 || g.h <= 0.0 { return None; }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (cx, cy) = anchor;
    Some([(-g.w / 2., -g.h / 2.), (g.w / 2., -g.h / 2.),
          (g.w / 2., g.h / 2.), (-g.w / 2., g.h / 2.)].map(|(x, y)| {
        let x = x + g.x - cx; let y = y + g.y - cy;
        Pos2::new(cx + x * cos - y * sin, cy + x * sin + y * cos)
    }))
}
pub(crate) struct RouteMark {
    pub(crate) row: usize,
    pub(crate) col: usize,
    pub(crate) number: u8,
    pub(crate) target: bool,
}

pub(crate) fn keyboard(ui: &mut egui::Ui, variant: &Variant, keymap: Option<&Keymap>, layer: usize, selected: Option<(usize,usize)>, matches: &[(usize,usize)], jump:bool) -> Option<(usize,usize)> {
    render_keyboard(ui, variant, keymap, layer, selected, matches, jump, None, &[])
}
// The workbench passes the reported product so a source-verified CAD silhouette
// can replace the derived plate envelope; the editor challenge passes None.
pub(crate) fn render_keyboard(ui: &mut egui::Ui, variant: &Variant, keymap: Option<&Keymap>, layer: usize, selected: Option<(usize,usize)>, matches: &[(usize,usize)], jump:bool, product:Option<&str>, route_marks:&[RouteMark]) -> Option<(usize,usize)> {
    let keys: Vec<_> = variant.keys.iter().filter_map(|key| {
        let a = (key.rect.x, key.rect.y);
        let polygon = geometry_points(key.rect, key.r, a)?;
        let polygon2 = key.rect2.and_then(|g| geometry_points(g, key.r, a));
        Some((key, polygon, polygon2))
    }).collect();
    if keys.is_empty() || keys.len() != variant.keys.len() {
        ui.label(RichText::new("Device returned invalid or empty key geometry.").color(ERR));
        return None;
    }
    let mut picked=None;
    let mut bounds = Rect::NOTHING;
    for (_, a, b) in &keys {
        for p in a.iter().chain(b.iter().flatten()) { bounds.extend_with(*p); }
    }
    let reference = product.and_then(|p| case_reference::for_layout(Some(p), variant));
    // Use a verified CAD silhouette when available. The fallback is a marked
    // geometry work surface, never presented as a physical case outline.
    let mut plate_bounds = bounds;
    if let Some(case) = reference { for p in case.points() { plate_bounds.extend_with(p); } }
    let pad_x = 0.55; let pad_top = 0.5; let pad_bottom = 0.95;
    let plate_units = Rect::from_min_max(
        Pos2::new(plate_bounds.left() - pad_x, plate_bounds.top() - pad_top),
        Pos2::new(plate_bounds.right() + pad_x, plate_bounds.bottom() + pad_bottom));
    let width = ui.available_width().max(1.0);
    let width_scale = ((width - 24.0).max(1.) / plate_units.width().max(0.1)).min(52.0);
    let scale=if route_marks.is_empty(){width_scale}else{
        let height_budget=(ui.available_height()-18.0).max(180.);
        width_scale.min((height_budget/plate_units.height().max(0.1)).max(18.))
    };
    let height = plate_units.height() * scale + 12.0;
    let (space, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if jump {ui.scroll_to_rect(space,Some(egui::Align::Center));}
    let p = ui.painter_at(space);
    let origin = space.center() - plate_units.center().to_vec2() * scale;
    let map = |xy: Pos2| origin + xy.to_vec2() * scale;
    let plate_rect = Rect::from_min_max(map(plate_units.min), map(plate_units.max));
    // Split seam echoes the physical gap between halves.
    let seam_x = if reference.is_none() { Some(map(Pos2::new(bounds.center().x, 0.)).x) } else { None };
    bench::plate(&p, plate_rect, scale, seam_x);
    if let Some(case) = reference {
        p.add(Shape::closed_line(case.points().map(map).collect(), Stroke::new(1.5_f32, bench::KEY_EDGE)));
        p.text(plate_rect.left_top() + Vec2::new(12., 9.), egui::Align2::LEFT_TOP,
            if width < 470. { "CAD case outline" } else { &case.display_label },
            bench::mono(10.), bench::DIM);
    } else if let Some(k) = keymap {
        p.text(plate_rect.left_top() + Vec2::new(12., 9.), egui::Align2::LEFT_TOP,
            format!("NO VERIFIED {} CASE OUTLINE", product.unwrap_or("MODEL").to_ascii_uppercase()),
            bench::mono_bold(10.), bench::DIM);
        p.text(plate_rect.left_bottom() + Vec2::new(12., -9.), egui::Align2::LEFT_BOTTOM,
            format!("{} KEYS · {}×{} MATRIX · GEOMETRY FROM DEVICE", variant.keys.len(), k.rows, k.cols),
            bench::mono(10.), bench::FAINT);
    }
    // Crosshair under the caps, over the plate, for the selected physical key.
    if let Some((row, col)) = selected {
        if let Some((key, _, _)) = keys.iter().find(|(k, _, _)| (k.row, k.col) == (row, col)) {
            bench::crosshair(&p, plate_rect, map(Pos2::new(key.rect.x, key.rect.y)), row, col, scale);
        }
    }
    for (key, a, b) in keys {
        let label = keymap.and_then(|k| k.label(layer, key.row, key.col)).unwrap_or("—");
        let raw = keymap.and_then(|k| k.action(layer,key.row,key.col));
        let face = raw.and_then(key_action_label).unwrap_or_else(||label.into());
        let pos=(key.row,key.col);
        let focused=selected==Some(pos);
        let route_mark=route_marks.iter().find(|mark|mark.row==key.row&&mark.col==key.col);
        let matched=matches.contains(&pos)||route_mark.is_some();
        let shape = |r: [Pos2; 4]| {
            let center = r.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0;
            let corners: Vec<Pos2> = r.map(|p| map((center + (p.to_vec2()-center)*0.90).to_pos2())).to_vec();
            let pts = bench::rounded_key_quad([corners[0],corners[1],corners[2],corners[3]], (scale*0.14).clamp(2.,7.));
            bench::keycap(pts, focused, matched)
        };
        p.add(shape(a));
        if let Some(b) = b { p.add(shape(b)); }
        let center = map(Pos2::new(key.rect.x, key.rect.y));
        if let Some(mark)=route_mark {
            let badge=map(Pos2::new(key.rect.x+key.rect.w*0.34,key.rect.y-key.rect.h*0.34));
            let radius=(scale*0.17).clamp(7.,10.);
            p.circle_filled(badge,radius,if mark.target{bench::LIME}else{bench::PLATE_RAISE});
            p.circle_stroke(badge,radius,Stroke::new(1.0_f32,if mark.target{bench::LIME}else{bench::KEY_EDGE}));
            p.text(badge,egui::Align2::CENTER_CENTER,mark.number.to_string(),bench::mono_bold((radius*1.15).clamp(8.,11.)),if mark.target{bench::LIME_INK}else{INK});
        }
        let legend_color = if focused { bench::LIME } else if matched { bench::INK } else { bench::INK };
        // Tap/hold dual-role legends stack: tap above, hold below a hairline.
        if let Some((tap, hold)) = face.split_once('/') {
            let tap = compact(tap); let hold = compact(hold);
            let base = (scale * 0.26).clamp(7., 15.);
            let fit = |s: &str, f: f32| f.min((key.rect.w*scale*0.82)/(s.chars().count().max(1) as f32*0.62));
            let tf = fit(&tap, base).max(6.); let hf = fit(&hold, base*0.82).max(5.5);
            p.text(center + Vec2::new(0., -tf*0.42), egui::Align2::CENTER_CENTER, tap, bench::mono_bold(tf), legend_color);
            p.line_segment([center + Vec2::new(-key.rect.w*scale*0.26, tf*0.18), center + Vec2::new(key.rect.w*scale*0.26, tf*0.18)],
                Stroke::new(1.0_f32, if focused { bench::LIME } else { bench::ETCH }));
            p.text(center + Vec2::new(0., tf*0.52 + hf*0.3), egui::Align2::CENTER_CENTER, hold, bench::mono(hf), if focused { bench::LIME } else { bench::DIM });
        } else {
            let face = compact(&face);
            let base = (scale * 0.30).clamp(7., 16.);
            let room = key.rect.w * scale * 0.78;
            let font = base.min(room / (face.chars().count().max(1) as f32 * 0.62));
            let (face, font) = if font < 6. && face.chars().count() > 3 {
                (face.chars().take(3).collect::<String>(), base.min(room / 1.86))
            } else {
                (face, font)
            };
            p.text(center, egui::Align2::CENTER_CENTER, face, bench::mono_bold(font), legend_color);
        }
        let key_box = Rect::from_points(&a.map(map));
        let response=ui.interact(key_box,ui.id().with((key.row,key.col)),egui::Sense::click())
            .on_hover_text(format!("Row {} · Col {}\n{}{}",key.row,key.col,label,
                raw.map(|v|format!("\n{v}")).unwrap_or_default()));
        if response.clicked() {picked=Some(pos);}
    }
    picked
}
pub(crate) fn search_view(ui:&mut egui::Ui,state:&mut SearchState,is_compact:bool,variant:&Variant,product:Option<&str>,training_open:bool)->Option<SearchHit> {
    let ctx=ui.ctx().clone();
    let field_id=egui::Id::new("cross-layer-search");
    let focused=ctx.memory(|m|m.has_focus(field_id));
    let focus_pending=std::mem::take(&mut state.focus_pending);
    let (jump,next,prev,clear,focus)=ctx.input_mut(|i|(
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Enter),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Escape),
        i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND,egui::Key::F))
    ));
    let mut chosen=None;
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, bench::ETCH_SOFT)).inner_margin(egui::Margin::symmetric(10, 8)).corner_radius(6).show(ui,|ui|{
        if clear {state.query.clear();}
        ui.horizontal(|ui|{
            ui.label(RichText::new("FIND").font(bench::mono_bold(10.)).color(ACCENT));
            let reserve = 84.0 + if state.query.trim().is_empty() { 0.0 } else { 76.0 };
            let min_field = if ui.available_width() < 360. { 96.0 } else { 160.0 };
            let field_width = (ui.available_width() - reserve).clamp(min_field, 860.0);
            let response=ui.add(egui::TextEdit::singleline(&mut state.query)
                .id(field_id).hint_text("Find keys — layer, to:symbols, M01, return, key:a")
                .font(bench::mono(13.))
                .desired_width(field_width));
            if focus||focus_pending {response.request_focus();}
            state.refresh();
            if !state.query.trim().is_empty() {
                let count=if state.hits.len()>4 {format!("{} matches · scroll",state.hits.len())}else{format!("{} matches",state.hits.len())};
                ui.label(RichText::new(count).font(bench::mono(11.)).color(MUTED));
            }
            if ui.add_enabled(!state.query.is_empty(),egui::Button::new(RichText::new("Clear").font(FontId::proportional(12.))).min_size(Vec2::new(0.,26.))).clicked() {state.query.clear();response.request_focus();}
        });
        if !is_compact {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 14.),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(RichText::new("Ctrl+F · Up/Down · Enter · Esc")
                        .font(bench::mono(10.)).color(bench::FAINT));
                },
            );
        }
        let hits=&state.hits;
        if !state.query.trim().is_empty() {
            if hits.is_empty() {ui.label(RichText::new("No matching keys. Try fewer terms.").font(FontId::proportional(12.)).color(MUTED));}
            else {
                state.cursor=state.cursor.min(hits.len()-1);
                if next {state.cursor=(state.cursor+1).min(hits.len()-1);}
                if prev {state.cursor=state.cursor.saturating_sub(1);}
                if jump {chosen=Some(hits[state.cursor].clone());}
                let mut rows=Vec::with_capacity(hits.len()+256);
                let mut last_layer=None;
                for (i,h) in hits.iter().enumerate() {
                    if last_layer!=Some(h.layer){rows.push((i,true));last_layer=Some(h.layer);}
                    rows.push((i,false));
                }
                ui.add_space(4.);
                let matches=hits.iter().map(|hit|(hit.row,hit.col)).collect::<Vec<_>>();
                if training_open {
                    search_result_rows(ui,state,&rows,next,prev,true,&mut chosen);
                } else if ui.available_width()>=820. {
                    let map_width=250.;
                    let list_width=(ui.available_width()-map_width-10.).max(260.);
                    ui.horizontal(|ui|{
                        ui.allocate_ui_with_layout(Vec2::new(list_width,136.),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_min_width(list_width);
                            ui.set_max_width(list_width);
                            search_result_rows(ui,state,&rows,next,prev,is_compact,&mut chosen);
                        });
                        let selected=state.hits[state.cursor].clone();
                        ui.add_space(8.);
                        ui.allocate_ui_with_layout(Vec2::new(map_width,136.),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_min_width(map_width);
                            ui.set_max_width(map_width);
                            search_minimap(ui,variant,product,&selected,&matches,116.);
                        });
                    });
                } else {
                    search_result_rows(ui,state,&rows,next,prev,is_compact,&mut chosen);
                    let selected=state.hits[state.cursor].clone();
                    ui.add_space(6.);
                    search_minimap(ui,variant,product,&selected,&matches,108.);
                }
            }
        }
    });
    chosen
}

fn search_result_rows(ui:&mut egui::Ui,state:&mut SearchState,rows:&[(usize,bool)],next:bool,prev:bool,
    is_compact:bool,chosen:&mut Option<SearchHit>) {
    // Virtualize every result, not only the first N keys.
    let results_height=if is_compact { 80. } else { 118. };
    let mut area=egui::ScrollArea::vertical().id_salt("search-results")
        .max_height(results_height).min_scrolled_height(results_height);
    if next||prev {
        if let Some(row)=rows.iter().position(|&(i,heading)|i==state.cursor&&!heading) {
            area=area.vertical_scroll_offset((row.saturating_sub(2) as f32)*(24.+ui.spacing().item_spacing.y));
        }
    }
    area.show_rows(ui,24.,rows.len(),|ui,range|{
        for row in range {
            let (i,heading)=rows[row];let hit=&state.hits[i];
            if heading {
                let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),24.),egui::Sense::hover());
                ui.painter().text(rect.left_center()+Vec2::new(10.,0.),egui::Align2::LEFT_CENTER,
                    format!("L{}  {}",hit.layer,hit.layer_name),bench::mono_bold(11.),ACCENT);
            } else {
                ui.push_id(i,|ui|{
                    let (rect,r)=ui.allocate_exact_size(Vec2::new(ui.available_width(),24.),egui::Sense::click());
                    if r.hovered() && ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
                        state.cursor = i;
                    }
                    let selected=i==state.cursor;
                    if selected||r.hovered(){ui.painter().rect_filled(rect,3.,if selected{bench::LIME_DEEP}else{bench::PLATE_RAISE});}
                    if selected{ui.painter().rect_stroke(rect,3.,Stroke::new(1.0_f32,ACCENT),egui::StrokeKind::Inside);}
                    let col_key=rect.left()+12.;
                    let col_pos = rect.left() + if is_compact { 80. } else { 112. };
                    let col_action = rect.left() + if is_compact { 146. } else { 202. };
                    ui.painter().text(egui::pos2(col_key,rect.center().y),egui::Align2::LEFT_CENTER,
                        compact(&hit.face),bench::mono_bold(12.),if selected{ACCENT}else{INK});
                    ui.painter().text(egui::pos2(col_pos,rect.center().y),egui::Align2::LEFT_CENTER,
                        format!("R{} · C{}",hit.row,hit.col),bench::mono(11.),MUTED);
                    let max_chars=((rect.right()-col_action-12.)/7.0).max(1.0) as usize;
                    let action=hit.access_name.as_ref().map(|name|format!("opens {name}"))
                        .unwrap_or_else(||hit.raw_label.clone());
                    let too_long=action.chars().count()>max_chars;
                    let action=action.chars().take(max_chars).collect::<String>();
                    let action=if too_long{format!("{action}…")}else{action};
                    ui.painter().text(egui::pos2(col_action,rect.center().y),egui::Align2::LEFT_CENTER,
                        action,bench::mono(11.),MUTED);
                    if r.clicked(){state.cursor=i;*chosen=Some(hit.clone());}
                    r.on_hover_text(&hit.raw_label);
                });
            }
        }
    });
}

fn search_minimap(ui:&mut egui::Ui,variant:&Variant,product:Option<&str>,hit:&SearchHit,matches:&[(usize,usize)],height:f32) {
    let width=ui.available_width().max(160.);
    let reference=product.and_then(|name|case_reference::for_layout(Some(name),variant));
    ui.horizontal_wrapped(|ui|{
        ui.label(RichText::new("BOARD MINIMAP").font(bench::mono_bold(9.)).color(bench::FAINT));
        let access=hit.access_name.as_ref().map(|name|format!("{} → {name}",compact(&hit.face)));
        ui.label(RichText::new(access.unwrap_or_else(||format!("{} · R{} C{}",compact(&hit.face),hit.row,hit.col)))
            .font(bench::mono_bold(10.)).color(ACCENT));
    });
    let geometry_status=reference.map(|case|case.display_label.clone()).unwrap_or_else(||
        format!("No verified {} case outline · device key geometry only",product.unwrap_or("model")));
    ui.label(RichText::new(geometry_status)
        .font(bench::mono(9.)).color(if reference.is_some(){bench::DIM}else{bench::FAINT}));
    let (rect,_)=ui.allocate_exact_size(Vec2::new(width,height),egui::Sense::hover());
    let mut bounds=Rect::NOTHING;
    let mut shapes=Vec::with_capacity(variant.keys.len());
    for key in &variant.keys {
        let anchor=(key.rect.x,key.rect.y);
        let Some(poly)=geometry_points(key.rect,key.r,anchor)else{continue};
        let poly2=key.rect2.and_then(|geometry|geometry_points(geometry,key.r,anchor));
        for point in poly.iter().chain(poly2.iter().flatten()){bounds.extend_with(*point);}
        shapes.push((key,poly,poly2));
    }
    let outline=reference.map(|case|case.points().collect::<Vec<_>>());
    if let Some(points)=&outline { for point in points { bounds.extend_with(*point); } }
    if shapes.len()!=variant.keys.len()||bounds.is_negative(){
        ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,"Board geometry unavailable",bench::mono(10.),bench::DIM);
        return;
    }
    let padded=Rect::from_min_max(bounds.min-Vec2::new(0.4,0.4),bounds.max+Vec2::new(0.4,0.4));
    let scale=((rect.width()-16.).max(1.)/padded.width()).min((rect.height()-14.).max(1.)/padded.height());
    let map=|point:Pos2|rect.center()+(point-padded.center())*scale;
    let painter=ui.painter_at(rect);
    painter.rect_filled(rect,5.,PANEL);
    painter.rect_stroke(rect,5.,Stroke::new(1.0_f32,bench::ETCH_SOFT),egui::StrokeKind::Inside);
    if let Some(points)=outline {
        painter.add(Shape::closed_line(points.into_iter().map(map).collect(),Stroke::new(1.4_f32,bench::KEY_EDGE)));
    }
    for (key,poly,poly2) in shapes {
        let is_selected=key.row==hit.row&&key.col==hit.col;
        let is_match=matches.contains(&(key.row,key.col));
        painter.add(bench::keycap(poly.iter().map(|point|map(*point)).collect(),is_selected,is_match));
        if let Some(poly2)=poly2 {
            painter.add(bench::keycap(poly2.iter().map(|point|map(*point)).collect(),is_selected,is_match));
        }
        if is_selected {
            let center=map(Pos2::new(key.rect.x,key.rect.y));
            painter.text(center,egui::Align2::CENTER_CENTER,compact(&hit.face),bench::mono_bold(8.),ACCENT);
        }
    }
}
