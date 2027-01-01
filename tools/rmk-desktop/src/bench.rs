//! Direction A instrument surface: graphite bench tokens, embedded tool faces,
//! and the etched-plate / matrix-crosshair drawing primitives. UI-only; no
//! device, transport or identity logic lives here.
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, RichText, Shape, Stroke, Vec2};

// Graphite case + one deliberate TMK lime signal.
pub const CASE: Color32 = Color32::from_rgb(20, 22, 25);
pub const PLATE: Color32 = Color32::from_rgb(27, 30, 34);
pub const PLATE_RAISE: Color32 = Color32::from_rgb(33, 37, 42);
pub const ETCH: Color32 = Color32::from_rgb(58, 64, 70);
pub const ETCH_SOFT: Color32 = Color32::from_rgb(44, 49, 55);
pub const KEY: Color32 = Color32::from_rgb(38, 43, 48);
pub const KEY_EDGE: Color32 = Color32::from_rgb(74, 81, 88);
pub const INK: Color32 = Color32::from_rgb(232, 234, 230);
pub const DIM: Color32 = Color32::from_rgb(154, 163, 167);
pub const FAINT: Color32 = Color32::from_rgb(108, 116, 120);
pub const LIME: Color32 = Color32::from_rgb(213, 242, 90);
pub const LIME_DEEP: Color32 = Color32::from_rgb(62, 74, 34);
pub const LIME_INK: Color32 = Color32::from_rgb(20, 24, 12);
pub const CYAN: Color32 = Color32::from_rgb(78, 151, 166);
pub const ERR: Color32 = Color32::from_rgb(255, 151, 126);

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
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(INK);
    v.panel_fill = CASE;
    v.window_fill = PLATE;
    v.extreme_bg_color = Color32::from_rgb(15, 17, 19);
    v.faint_bg_color = PLATE;
    v.widgets.noninteractive.bg_fill = PLATE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, DIM);
    v.widgets.inactive.bg_fill = PLATE_RAISE;
    v.widgets.inactive.weak_bg_fill = PLATE_RAISE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, INK);
    v.widgets.hovered.bg_fill = Color32::from_rgb(45, 50, 56);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(45, 50, 56);
    v.widgets.hovered.fg_stroke = Stroke::new(1.25_f32, INK);
    v.widgets.active.bg_fill = LIME_DEEP;
    v.widgets.active.weak_bg_fill = LIME_DEEP;
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, LIME);
    v.widgets.open.bg_fill = PLATE_RAISE;
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, INK);
    v.selection.bg_fill = LIME_DEEP;
    v.selection.stroke = Stroke::new(1.0_f32, LIME);
    v.hyperlink_color = LIME;
    v.warn_fg_color = ERR;
    v.error_fg_color = ERR;
    v.window_stroke = Stroke::new(1.0_f32, ETCH);
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.window_shadow = egui::epaint::Shadow::NONE;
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
    p.rect_filled(rect, radius, PLATE);
    // Sparse, deterministic hairline grain gives the plate a brushed graphite
    // finish. It stays below keys, captions, and the matrix registration marks.
    let grain = Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(160, 168, 174, 10));
    let span_x = (rect.width() - 26.).max(1.);
    let span_y = (rect.height() - 28.).max(1.);
    for i in 0..34 {
        let x = rect.left() + 13. + ((i * 97) as f32 % span_x);
        let y = rect.top() + 14. + ((i * 53) as f32 % span_y);
        let length = 7. + ((i % 5) as f32 * 3.);
        p.line_segment([Pos2::new(x, y), Pos2::new((x + length).min(rect.right() - 12.), y)], grain);
    }
    p.rect_stroke(rect, radius, Stroke::new(1.25_f32, ETCH), egui::StrokeKind::Inside);
    let inner = rect.shrink((scale * 0.16).clamp(3., 8.));
    p.rect_stroke(inner, radius * 0.7, Stroke::new(1.0_f32, ETCH_SOFT), egui::StrokeKind::Inside);
    // Corner registration ticks, like a jig locating the board.
    let t = (scale * 0.28).clamp(6., 13.);
    let tick = Stroke::new(1.25_f32, FAINT);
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
            p.line_segment([Pos2::new(x, y), Pos2::new(x, end)], Stroke::new(1.0_f32, ETCH_SOFT));
            y = end + 6.;
        }
    }
}

/// Matrix registration crosshair for the selected physical key: lime hairlines
/// to the plate edges with R/C tick labels. Grounded in the board's addressing.
pub fn crosshair(p: &egui::Painter, plate_rect: Rect, center: Pos2, row: usize, col: usize, scale: f32) {
    let line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(213, 242, 90, 120));
    let left = plate_rect.left() + 4.;
    let right = plate_rect.right() - 4.;
    let top = plate_rect.top() + 4.;
    let bottom = plate_rect.bottom() - 4.;
    p.line_segment([Pos2::new(left, center.y), Pos2::new(right, center.y)], line);
    p.line_segment([Pos2::new(center.x, top), Pos2::new(center.x, bottom)], line);
    let tick = Stroke::new(1.5_f32, LIME);
    p.line_segment([Pos2::new(left, center.y - 4.), Pos2::new(left, center.y + 4.)], tick);
    p.line_segment([Pos2::new(center.x - 4., top), Pos2::new(center.x + 4., top)], tick);
    let font = mono((scale * 0.2).clamp(8., 11.));
    p.text(Pos2::new(left + 5., center.y - 7.), egui::Align2::LEFT_BOTTOM, format!("R{row}"), font.clone(), LIME);
    p.text(Pos2::new(center.x + 6., top + 2.), egui::Align2::LEFT_TOP, format!("C{col}"), font, LIME);
}

/// A keycap polygon with distinct selected / matched / idle states.
pub fn keycap(pts: Vec<Pos2>, selected: bool, matched: bool) -> Shape {
    let (fill, stroke) = if selected {
        (LIME_DEEP, Stroke::new(2.0_f32, LIME))
    } else if matched {
        (Color32::from_rgb(42, 48, 36), Stroke::new(1.25_f32, Color32::from_rgba_unmultiplied(213, 242, 90, 110)))
    } else {
        (KEY, Stroke::new(1.0_f32, KEY_EDGE))
    };
    Shape::convex_polygon(pts, fill, stroke)
}

// ---- Small instrument widgets -------------------------------------------

/// Uppercase etched section label.
pub fn etch(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(mono(10.5)).color(FAINT));
}

/// Primary lime action button.
pub fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let response=ui.add_enabled(enabled, egui::Button::new(RichText::new(label).font(display(14.)).color(if enabled { LIME_INK } else { DIM }))
        .fill(if enabled { LIME } else { PLATE_RAISE }).min_size(Vec2::new(0., 36.)));
    #[cfg(all(feature="native-fixture-proof",not(feature="web")))] crate::fixture_proof::record(ui,"button",label,&response,enabled);
    response.clicked()
}

/// Secondary ghost button.
pub fn ghost(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let response=ui.add_enabled(enabled, egui::Button::new(RichText::new(label).font(FontId::proportional(13.)).color(INK))
        .fill(PLATE_RAISE).stroke(Stroke::new(1.0_f32, ETCH_SOFT)).min_size(Vec2::new(0., 32.)));
    #[cfg(all(feature="native-fixture-proof",not(feature="web")))] crate::fixture_proof::record(ui,"button",label,&response,enabled);
    response.clicked()
}

pub const CASE_EDGE: Color32 = Color32::from_rgb(101, 111, 117);

pub fn panel(margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(PLATE).stroke(Stroke::new(1_f32, ETCH_SOFT))
        .corner_radius(6).inner_margin(margin)
}

pub fn number_mark(p: &egui::Painter, center: Pos2, radius: f32, number: u8, target: bool) {
    p.circle_filled(center, radius, if target { LIME } else { CASE });
    p.circle_stroke(center, radius, Stroke::new(1.25_f32, LIME));
    p.text(center, egui::Align2::CENTER_CENTER, number.to_string(),
        mono_bold((radius * 1.14).max(8.)), if target { LIME_INK } else { LIME });
}

#[derive(Clone, Copy)]
pub enum StatusIcon { Battery, Layer, Usb, Bluetooth, Freshness }

pub fn status_badge(ui: &mut egui::Ui, icon: StatusIcon, label: &str, live: bool, description: &str) {
    let color = if live { LIME } else { DIM };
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
            let _response=ui.label(RichText::new(label).font(mono(11.)).color(if live { LIME } else { INK }));
            #[cfg(all(feature="native-fixture-proof",not(feature="web")))] crate::fixture_proof::record(ui,"badge",label,&_response,true);
        });
    }).response.on_hover_text(description);
}

pub fn workbench_identity(ui: &mut egui::Ui, board: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("TMK").font(display(22.)).color(LIME));
        ui.add_space(4.);
        ui.vertical(|ui| {
            etch(ui, "WORKBENCH");
            let _response=ui.label(RichText::new(board).font(display(17.)).color(INK));
            #[cfg(all(feature="native-fixture-proof",not(feature="web")))] crate::fixture_proof::record(ui,"header",board,&_response,true);
        });
    });
}
