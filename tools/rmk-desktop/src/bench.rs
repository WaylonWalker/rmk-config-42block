//! Direction A instrument surface: graphite bench tokens, embedded tool faces,
//! and the etched-plate / matrix-crosshair drawing primitives. UI-only; no
//! device, transport or identity logic lives here.
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, RichText, Shape, Stroke, Vec2};

// Graphite case + one deliberate TMK lime signal.
#[path="theme.rs"]
pub mod theme;
#[cfg(not(target_arch="wasm32"))]
#[path="theme_preference.rs"] pub mod theme_preference;
use std::cell::Cell;
thread_local! { static ACTIVE_PALETTE:Cell<theme::Palette>=Cell::new(theme::Palette::bundled(theme::Preference::Graphite,true)); }
pub fn palette()->theme::Palette{ACTIVE_PALETTE.with(Cell::get)}
pub fn set_palette(p:theme::Palette){ACTIVE_PALETTE.with(|slot|slot.set(p));}
fn rgb(c:theme::Rgb)->Color32 { Color32::from_rgb(c.0,c.1,c.2) }
fn alpha(c:Color32,a:u8)->Color32{Color32::from_rgba_unmultiplied(c.r(),c.g(),c.b(),a)}
pub fn case()->Color32{rgb(palette().case)}
pub fn plate_color()->Color32{rgb(palette().plate)}
pub fn raised()->Color32{rgb(palette().raised)}
pub fn etch_color()->Color32{rgb(palette().etch)}
pub fn etch_soft()->Color32{rgb(palette().etch_soft)}
pub fn key()->Color32{rgb(palette().key)}
pub fn key_edge()->Color32{rgb(palette().key_edge)}
pub fn ink()->Color32{rgb(palette().ink)}
pub fn dim()->Color32{rgb(palette().dim)}
pub fn faint()->Color32{rgb(palette().faint)}
pub fn accent()->Color32{rgb(palette().accent)}
pub fn accent_fill()->Color32{rgb(palette().accent_fill)}
pub fn accent_ink()->Color32{rgb(palette().accent_ink)}
pub fn cyan()->Color32{rgb(palette().cyan)}
pub fn error()->Color32{rgb(palette().error)}
pub fn warning()->Color32{rgb(palette().warning)}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono-bold".into()))
}

/// Embed the iA Writer tool faces (OFL, see assets/fonts/LICENSE.md) and wire
/// real bold families, since egui `.strong()` only adjusts color.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), egui::FontData::from_static(bytes).into());
    };
    add("quattro", include_bytes!("../assets/fonts/iAWriterQuattroS-Regular.ttf"));
    add("quattro-bold", include_bytes!("../assets/fonts/iAWriterQuattroS-Bold.ttf"));
    add("mono", include_bytes!("../assets/fonts/iAWriterMonoS-Regular.ttf"));
    add("mono-bold", include_bytes!("../assets/fonts/iAWriterMonoS-Bold.ttf"));
    fonts.families.insert(FontFamily::Proportional, vec!["quattro".into(), "emoji-icon-font".into(), "NotoEmoji-Regular".into()]);
    fonts.families.insert(FontFamily::Monospace, vec!["mono".into(), "emoji-icon-font".into(), "NotoEmoji-Regular".into()]);
    fonts.families.insert(FontFamily::Name("display".into()), vec!["quattro-bold".into(), "emoji-icon-font".into(), "NotoEmoji-Regular".into()]);
    fonts.families.insert(FontFamily::Name("mono-bold".into()), vec!["mono-bold".into(), "emoji-icon-font".into(), "NotoEmoji-Regular".into()]);
    ctx.set_fonts(fonts);
}

pub fn visuals() -> egui::Visuals {
    let mut v = if palette().dark {egui::Visuals::dark()} else {egui::Visuals::light()};
    v.override_text_color = Some(ink());
    v.panel_fill = case();
    v.window_fill = plate_color();
    v.extreme_bg_color = rgb(palette().extreme);
    v.faint_bg_color = plate_color();
    v.widgets.noninteractive.bg_fill = plate_color();
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, dim());
    v.widgets.inactive.bg_fill = raised();
    v.widgets.inactive.weak_bg_fill = raised();
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, ink());
    v.widgets.hovered.bg_fill = rgb(palette().raised.mix(palette().ink,0.08));
    v.widgets.hovered.weak_bg_fill = rgb(palette().raised.mix(palette().ink,0.08));
    v.widgets.hovered.fg_stroke = Stroke::new(1.25_f32, ink());
    v.widgets.active.bg_fill = accent_fill();
    v.widgets.active.weak_bg_fill = accent_fill();
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, ink());
    v.widgets.open.bg_fill = raised();
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, ink());
    v.selection.bg_fill = accent_fill();
    v.selection.stroke = Stroke::new(2.0_f32, accent());
    v.hyperlink_color = accent();
    v.warn_fg_color = warning();
    v.error_fg_color = error();
    v.window_stroke = Stroke::new(1.0_f32, etch_color());
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.window_shadow = egui::epaint::Shadow::NONE;
    for style in [&mut v.widgets.noninteractive,&mut v.widgets.inactive,&mut v.widgets.hovered,&mut v.widgets.active,&mut v.widgets.open] {style.corner_radius=egui::CornerRadius::same(4);}
    v
}

/// Round the already-rotated rendered quad; hit testing keeps the full rect.
pub fn rounded_key_quad(corners: [Pos2; 4], radius: f32) -> Vec<Pos2> {
    let mut points = Vec::with_capacity(20);
    for i in 0..4 {
        let corner = corners[i];
        let before = corners[(i + 3) % 4] - corner;
        let after = corners[(i + 1) % 4] - corner;
        let r = radius.max(0.).min(before.length() * 0.45).min(after.length() * 0.45);
        let start = corner + before.normalized() * r;
        let end = corner + after.normalized() * r;
        for step in 0..=4 {
            let t = step as f32 / 4.;
            let a = 1. - t;
            points.push((start.to_vec2() * (a * a) + corner.to_vec2() * (2. * a * t) + end.to_vec2() * (t * t)).to_pos2());
        }
    }
    points
}

/// Etched bench plate: graphite slab, hairline bevel, corner registration
/// ticks and a faint split seam. `seam_x` is the mapped split center, if any.
pub fn plate(p: &egui::Painter, rect: Rect, scale: f32, seam_x: Option<f32>) {
    let radius = (scale * 0.32).clamp(6., 18.);
    p.rect_filled(rect, radius, plate_color());
    // Sparse, deterministic hairline grain gives the plate a brushed graphite
    // finish. It stays below keys, captions, and the matrix registration marks.
    let grain = Stroke::new(0.7_f32, alpha(ink(),10));
    let span_x = (rect.width() - 26.).max(1.);
    let span_y = (rect.height() - 28.).max(1.);
    for i in 0..34 {
        let x = rect.left() + 13. + ((i * 97) as f32 % span_x);
        let y = rect.top() + 14. + ((i * 53) as f32 % span_y);
        let length = 7. + ((i % 5) as f32 * 3.);
        p.line_segment([Pos2::new(x, y), Pos2::new((x + length).min(rect.right() - 12.), y)], grain);
    }
    p.rect_stroke(rect, radius, Stroke::new(1.25_f32, etch_color()), egui::StrokeKind::Inside);
    let inner = rect.shrink((scale * 0.16).clamp(3., 8.));
    p.rect_stroke(inner, radius * 0.7, Stroke::new(1.0_f32, etch_soft()), egui::StrokeKind::Inside);
    // Corner registration ticks, like a jig locating the board.
    let t = (scale * 0.28).clamp(6., 13.);
    let tick = Stroke::new(1.25_f32, faint());
    for (cx, cy, sx, sy) in [
        (rect.left() + 7., rect.top() + 7., 1., 1.),
        (rect.right() - 7., rect.top() + 7., -1., 1.),
        (rect.left() + 7., rect.bottom() - 7., 1., -1.),
        (rect.right() - 7., rect.bottom() - 7., -1., -1.),
    ] {
        let c = Pos2::new(cx, cy);
        p.line_segment([c, c + Vec2::new(t * sx, 0.)], tick);
        p.line_segment([c, c + Vec2::new(0., t * sy)], tick);
    }
    if let Some(x) = seam_x {
        let top = rect.top() + (scale * 0.3).clamp(6., 14.);
        let bottom = rect.bottom() - (scale * 0.5).clamp(10., 22.);
        let mut y = top;
        while y < bottom {
            let end = (y + 5.).min(bottom);
            p.line_segment([Pos2::new(x, y), Pos2::new(x, end)], Stroke::new(1.0_f32, etch_soft()));
            y = end + 6.;
        }
    }
}

/// Matrix registration crosshair for the selected physical key: lime hairlines
/// to the plate edges with R/C tick labels. Grounded in the board's addressing.
pub fn crosshair(p: &egui::Painter, plate_rect: Rect, center: Pos2, row: usize, col: usize, scale: f32) {
    let line = Stroke::new(1.0_f32, alpha(accent(),120));
    let left = plate_rect.left() + 4.;
    let right = plate_rect.right() - 4.;
    let top = plate_rect.top() + 4.;
    let bottom = plate_rect.bottom() - 4.;
    p.line_segment([Pos2::new(left, center.y), Pos2::new(right, center.y)], line);
    p.line_segment([Pos2::new(center.x, top), Pos2::new(center.x, bottom)], line);
    let tick = Stroke::new(1.5_f32, accent());
    p.line_segment([Pos2::new(left, center.y - 4.), Pos2::new(left, center.y + 4.)], tick);
    p.line_segment([Pos2::new(center.x - 4., top), Pos2::new(center.x + 4., top)], tick);
    let font = mono((scale * 0.2).clamp(8., 11.));
    p.text(Pos2::new(left + 5., center.y - 7.), egui::Align2::LEFT_BOTTOM, format!("R{row}"), font.clone(), accent());
    p.text(Pos2::new(center.x + 6., top + 2.), egui::Align2::LEFT_TOP, format!("C{col}"), font, accent());
}

/// A keycap polygon with distinct selected / matched / idle states.
pub fn keycap(pts: Vec<Pos2>, selected: bool, matched: bool) -> Shape {
    let (fill, stroke) = if selected {
        (accent_fill(), Stroke::new(2.0_f32, accent()))
    } else if matched {
        (rgb(palette().case.mix(palette().accent,0.10)), Stroke::new(1.25_f32, alpha(accent(),110)))
    } else {
        (key(), Stroke::new(1.0_f32, key_edge()))
    };
    Shape::convex_polygon(pts, fill, stroke)
}

// ---- Small instrument widgets -------------------------------------------

/// Uppercase etched section label.
pub fn etch(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(mono(10.5)).color(faint()));
}

/// Primary lime action button.
pub fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let response=ui.add_enabled(enabled, egui::Button::new(RichText::new(label).font(display(14.)).color(if enabled { accent_ink() } else { dim() }))
        .fill(if enabled { accent() } else { raised() }).min_size(Vec2::new(0., 36.)));
    response.clicked()
}

/// Secondary ghost button.
pub fn ghost(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let response=ui.add_enabled(enabled, egui::Button::new(RichText::new(label).font(FontId::proportional(13.)).color(ink()))
        .fill(raised()).stroke(Stroke::new(1.0_f32, etch_soft())).min_size(Vec2::new(0., 32.)));
    response.clicked()
}

/// Familiar left-panel icon; real egui button owns mouse and keyboard focus.
/// Compact mode retains an explicit label alongside the painted vector icon.
pub fn sidebar_toggle(ui:&mut egui::Ui,expanded:bool,show_label:bool)->bool {
    let label=if expanded{"Collapse boards"}else{"Show boards"};
    let response=ui.add(egui::Button::new("").min_size(Vec2::new(if show_label{145.}else{34.},32.))
        .fill(if expanded{accent_fill()}else{raised()})
        .stroke(Stroke::new(1.0_f32,if expanded{accent()}else{etch_soft()})));
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,label));
    let color=if expanded||response.has_focus(){accent()}else{ink()};
    let center=if show_label{Pos2::new(response.rect.left()+17.,response.rect.center().y)}else{response.rect.center()};
    let frame=Rect::from_center_size(center,Vec2::new(17.,14.));
    let split=frame.left()+6.;
    let painter=ui.painter();
    if expanded {
        painter.rect_filled(Rect::from_min_max(frame.min,Pos2::new(split,frame.bottom())),2.,accent_fill());
    }
    painter.rect_stroke(frame,2.,Stroke::new(1.4_f32,color),egui::StrokeKind::Inside);
    painter.line_segment([Pos2::new(split,frame.top()+1.),Pos2::new(split,frame.bottom()-1.)],Stroke::new(1.2_f32,color));
    if show_label {
        painter.text(Pos2::new(response.rect.left()+33.,response.rect.center().y),egui::Align2::LEFT_CENTER,
            label,FontId::proportional(13.),ink());
    }
    let clicked=response.clicked();
    response.on_hover_text(label);
    clicked
}

/// Safe route-level navigation for an existing close/back action. No device
/// or transaction semantics are embedded in these accessible icon buttons.
fn route_icon(ui:&mut egui::Ui,label:&str,back:bool)->bool {
    let response=ui.add(egui::Button::new("").min_size(Vec2::new(34.,32.))
        .fill(raised()).stroke(Stroke::new(1.0_f32,etch_soft())));
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,label));
    let c=response.rect.center();
    let stroke=Stroke::new(1.6_f32,if response.has_focus()||response.hovered(){accent()}else{ink()});
    if back {
        ui.painter().line_segment([c+Vec2::new(-5.,0.),c+Vec2::new(5.,0.)],stroke);
        ui.painter().line_segment([c+Vec2::new(-5.,0.),c+Vec2::new(0.,-5.)],stroke);
        ui.painter().line_segment([c+Vec2::new(-5.,0.),c+Vec2::new(0.,5.)],stroke);
    } else {
        ui.painter().line_segment([c+Vec2::new(-5.,-5.),c+Vec2::new(5.,5.)],stroke);
        ui.painter().line_segment([c+Vec2::new(-5.,5.),c+Vec2::new(5.,-5.)],stroke);
    }
    let clicked=response.clicked();
    response.on_hover_text(label);
    clicked
}
pub fn close_icon(ui:&mut egui::Ui,label:&str)->bool{route_icon(ui,label,false)}
pub fn back_icon(ui:&mut egui::Ui,label:&str)->bool{route_icon(ui,label,true)}

pub fn panel(margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(plate_color()).stroke(Stroke::new(1_f32, etch_soft()))
        .corner_radius(6).inner_margin(margin)
}

pub fn number_mark(p: &egui::Painter, center: Pos2, radius: f32, number: u8, target: bool) {
    p.circle_filled(center, radius, if target { accent() } else { case() });
    p.circle_stroke(center, radius, Stroke::new(1.25_f32, accent()));
    p.text(center, egui::Align2::CENTER_CENTER, number.to_string(),
        mono_bold((radius * 1.14).max(8.)), if target { accent_ink() } else { accent() });
}

#[derive(Clone, Copy)]
pub enum StatusIcon { Battery, Layer, Usb, Bluetooth, Freshness }

pub fn status_badge(ui: &mut egui::Ui, icon: StatusIcon, label: &str, live: bool, description: &str) {
    let color = if live { accent() } else { dim() };
    panel(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.), egui::Sense::hover());
            let p = ui.painter();
            let center = rect.center();
            let point = |x, y| center + Vec2::new(x, y);
            let stroke = Stroke::new(1.2_f32, color);
            match icon {
                StatusIcon::Battery => {
                    let body = Rect::from_min_max(point(-6., -3.5), point(4., 3.5));
                    p.rect_stroke(body, 1., stroke, egui::StrokeKind::Inside);
                    p.line_segment([point(6., -1.6), point(6., 1.6)], stroke);
                }
                StatusIcon::Layer => {
                    p.add(Shape::closed_line(
                        vec![point(-6., -1.), point(0., -5.), point(6., -1.), point(0., 3.)], stroke,
                    ));
                    p.add(Shape::line(vec![point(-6., 2.), point(0., 6.), point(6., 2.)], stroke));
                }
                StatusIcon::Usb => {
                    p.add(Shape::line(vec![point(0., 6.), point(0., -5.), point(-2., -3.)], stroke));
                    p.line_segment([point(0., -5.), point(2., -3.)], stroke);
                    p.add(Shape::line(vec![point(0., 3.), point(-4., 0.), point(-4., -2.)], stroke));
                    p.add(Shape::line(vec![point(0., 1.), point(4., -1.), point(4., -4.)], stroke));
                }
                StatusIcon::Bluetooth => {
                    p.add(Shape::line(vec![point(-4., -3.), point(4., 3.), point(0., 6.),
                        point(0., -6.), point(4., -3.), point(-4., 3.)], stroke));
                }
                StatusIcon::Freshness => {
                    p.circle_stroke(center, 5.5, stroke);
                    p.add(Shape::line(vec![point(0., -3.), center, point(2.5, 1.5)], stroke));
                }
            }
            let _response=ui.label(RichText::new(label).font(mono(11.)).color(if live { accent() } else { ink() }));
                });
    }).response.on_hover_text(description);
}

pub fn workbench_identity(ui: &mut egui::Ui, board: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("TMK").font(display(22.)).color(accent()));
        ui.add_space(4.);
        ui.vertical(|ui| {
            etch(ui, "WORKBENCH");
            let _response=ui.label(RichText::new(board).font(display(17.)).color(ink()));
                });
    });
}

/// Selected navigation is solid accent plus a thick border; live state can be independently marked.
pub fn tab(ui:&mut egui::Ui,label:&str,selected:bool,height:f32)->egui::Response{
    let t=RichText::new(label).font(mono_bold(11.)).color(if selected{accent_ink()}else{ink()});
    ui.add(egui::Button::new(t).fill(if selected{accent()}else{raised()})
        .stroke(Stroke::new(if selected{2.}else{1.},if selected{accent()}else{etch_color()}))
        .min_size(Vec2::new(0.,height)))
}

// Native theme selection and system watcher. The watcher never requests a
// frame for unchanged state and never writes anything to Omarchy.
#[cfg(not(target_arch="wasm32"))]
pub struct ThemeUi {
    preference:theme::Preference, path:Option<std::path::PathBuf>,
    preference_seen:Option<theme_preference::Observation>, preference_dirty:std::sync::Arc<std::sync::atomic::AtomicBool>,
    watched:Option<std::sync::mpsc::Receiver<Option<theme::Palette>>>,
    omarchy:Option<theme::Palette>, applied:Option<theme::Palette>,
    stop:std::sync::Arc<std::sync::atomic::AtomicBool>,
    follow:std::sync::Arc<std::sync::atomic::AtomicBool>,
    message:Option<String>, query:String,
}
#[cfg(not(target_arch="wasm32"))]
impl ThemeUi {
    fn blank(path:Option<std::path::PathBuf>)->Self{
        let preference_seen=path.as_deref().map(theme_preference::observe);
        let preference=preference_seen.map(theme_preference::Observation::effective).unwrap_or(theme::Preference::FollowSystem);
        Self{preference,path,preference_seen,preference_dirty:Default::default(),watched:None,omarchy:None,applied:None,stop:Default::default(),follow:std::sync::Arc::new(std::sync::atomic::AtomicBool::new(preference==theme::Preference::FollowSystem)),message:None,query:String::new()}
    }
    pub fn new(ctx:&egui::Context)->Self{
        let mut this=Self::blank(theme_preference::default_path());
        #[cfg(target_os="linux")]
        let mut watcher=std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|p|p.is_absolute()&&p.join(".local/state/omarchy/current").is_dir()
            && (std::env::var_os("OMARCHY_PATH").is_some()||["XDG_CURRENT_DESKTOP","XDG_SESSION_DESKTOP"].into_iter().filter_map(|k|std::env::var(k).ok())
                .any(|v|v.split(':').any(|d|d.eq_ignore_ascii_case("Hyprland")||d.eq_ignore_ascii_case("Omarchy"))))).map(theme::OmarchyTheme::new);
        #[cfg(not(target_os="linux"))]
        let mut watcher:Option<theme::OmarchyTheme>=None;
        if this.preference==theme::Preference::FollowSystem{this.omarchy=watcher.as_mut().and_then(theme::OmarchyTheme::refresh);}
        if this.path.is_some()||watcher.is_some(){
            use std::sync::atomic::Ordering::Relaxed;
            let (tx,rx)=std::sync::mpsc::sync_channel(1);this.watched=Some(rx);
            let (stop,follow,dirty,ctx)=(this.stop.clone(),this.follow.clone(),this.preference_dirty.clone(),ctx.clone());
            let (path,mut observed)=(this.path.clone(),this.preference_seen);
            std::thread::spawn(move||{
                let mut last=None;let mut was_follow=false;
                while !stop.load(Relaxed){
                    std::thread::sleep(std::time::Duration::from_millis(1000));
                    if stop.load(Relaxed){break}
                    let now=path.as_deref().map(theme_preference::observe);
                    if now!=observed{observed=now;dirty.store(true,Relaxed);ctx.request_repaint();}
                    if follow.load(Relaxed){
                        if let Some(watcher)=watcher.as_mut(){
                            let now=watcher.refresh();
                            if !was_follow||now!=last{if tx.try_send(now).is_ok(){last=now;was_follow=true;ctx.request_repaint();}}
                        }
                    }else{was_follow=false;}
                }
            });
        }
        this.apply(ctx);this
    }
    #[cfg(test)] pub fn test_default()->Self{Self::blank(None)}
    pub fn apply(&mut self,ctx:&egui::Context){
        use std::sync::atomic::Ordering::Relaxed;
        if self.preference_dirty.swap(false,Relaxed){
            let now=self.path.as_deref().map(theme_preference::observe);
            if now!=self.preference_seen{self.preference_seen=now;self.preference=now.map(theme_preference::Observation::effective).unwrap_or(theme::Preference::FollowSystem);self.message=None;}
        }
        if let Some(rx)=&self.watched {while let Ok(p)=rx.try_recv(){self.omarchy=p;}}
        self.follow.store(self.preference==theme::Preference::FollowSystem,Relaxed);
        let system_dark=ctx.system_theme().map_or(true,|t|t==egui::Theme::Dark);
        let p=theme::resolve(self.preference,system_dark,self.omarchy);
        set_palette(p);
        if self.applied!=Some(p){
            let t=if p.dark{egui::Theme::Dark}else{egui::Theme::Light};
            ctx.set_theme(t);
            ctx.set_visuals_of(t,visuals());
            ctx.style_mut(|s| {s.spacing.item_spacing=Vec2::new(8.,6.);s.spacing.button_padding=Vec2::new(10.,5.);s.spacing.interact_size=Vec2::new(40.,28.);});
            self.applied=Some(p);
        }
    }
    pub fn choose(&mut self,ui:&mut egui::Ui){
        let old=self.preference;
        let system_dark=ui.ctx().system_theme().map_or(true,|t|t==egui::Theme::Dark);
        egui::ComboBox::from_id_salt("workbench-theme").height(300.).selected_text(old.label()).show_ui(ui,|ui|{
            ui.set_min_width(177.);
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Find a theme"));
            let q=self.query.to_lowercase();
            for p in theme::Preference::all().filter(|p|p.label().to_lowercase().contains(&q)||p.key().contains(&q)) {
                let preview=theme::resolve(p,system_dark,self.omarchy);
                ui.horizontal(|ui|{
                    ui.spacing_mut().item_spacing.x=6.;
                    let (r,_)=ui.allocate_exact_size(Vec2::new(40.,20.),egui::Sense::hover());
                    for (i,c) in [preview.case,preview.ink,preview.accent].into_iter().enumerate(){
                        let rect=Rect::from_min_size(r.left_top()+Vec2::new(i as f32*12.5,3.),Vec2::new(12.,14.));
                        ui.painter().rect_filled(rect,3.,rgb(c));
                        ui.painter().rect_stroke(rect,3.,Stroke::new(1.0,etch_color()),egui::StrokeKind::Inside);
                    }
                    // Swatches are decorative. Accessible choice is always the
                    // labeled, keyboard-focusable selectable value and check.
                    let text=format!("{}  {}",if self.preference==p{"✓"}else{" "},p.label());
                    if ui.selectable_value(&mut self.preference,p,text).changed(){ui.close_menu();}
                });
            }
        });
        if old!=self.preference{
            let saved=self.path.as_deref().map(|p|theme_preference::save(p,self.preference));
            self.preference_seen=self.path.as_deref().map(theme_preference::observe);
            self.message=if matches!(saved,Some(Ok(()))){None}else{Some("Theme applied for this session; preference could not be saved or verified.".into())};
            ui.ctx().request_repaint();
        }
        if let Some(m)=&self.message{ui.label(RichText::new(m).color(dim()).small());}
    }
}
#[cfg(not(target_arch="wasm32"))]
impl Drop for ThemeUi{fn drop(&mut self){self.stop.store(true,std::sync::atomic::Ordering::Relaxed);}}

#[cfg(all(test,target_os="linux"))]
mod preference_watch_tests{
    use super::*;
    #[test] fn external_atomic_change_and_unsaved_session_override(){
        use std::sync::atomic::Ordering::Relaxed;
        let root=std::env::temp_dir().join(format!("tmk-theme-watch-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();let p=root.join("workbench-theme");
        theme_preference::save(&p,theme::Preference::Graphite).unwrap();
        let mut ui=ThemeUi::blank(Some(p.clone()));let ctx=egui::Context::default();
        ui.apply(&ctx);assert_eq!(ui.preference,theme::Preference::Graphite);
        ui.preference=theme::Preference::Plum;ui.message=Some("session only".into());
        ui.preference_dirty.store(true,Relaxed);ui.apply(&ctx);
        assert_eq!(ui.preference,theme::Preference::Plum);assert!(ui.message.is_some());
        theme_preference::save(&p,theme::Preference::Graphite).unwrap();
        ui.preference_dirty.store(true,Relaxed);ui.apply(&ctx);
        assert_eq!(ui.preference,theme::Preference::Graphite);assert!(ui.message.is_none());
        theme_preference::save(&p,theme::Preference::Paper).unwrap();
        ui.preference_dirty.store(true,Relaxed);ui.apply(&ctx);
        assert_eq!(ui.preference,theme::Preference::Paper);assert!(!palette().dark);
        std::fs::remove_dir_all(root).unwrap();
    }
}
