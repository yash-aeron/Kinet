#![allow(dead_code)]
//! Kinet design system — "Studio".
//!
//! Matte charcoal surfaces, ink-white typography, one signal-lime accent used
//! only for actions and selection. No gradients, no glow, no animated
//! background: the UI repaints on demand.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Painter, Pos2, Rect,
    Stroke, Vec2,
};

// ---------------------------------------------------------------- palette ---

pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x0D);
pub const SURFACE: Color32 = Color32::from_rgb(0x12, 0x13, 0x16);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x18, 0x1A, 0x1E);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x20, 0x22, 0x27);
pub const HAIRLINE: Color32 = Color32::from_rgb(0x24, 0x27, 0x2C);
pub const HAIRLINE_HI: Color32 = Color32::from_rgb(0x38, 0x3C, 0x44);

pub const TEXT: Color32 = Color32::from_rgb(0xEE, 0xEF, 0xF2);
pub const TEXT_2: Color32 = Color32::from_rgb(0x9B, 0x9F, 0xA8);
pub const TEXT_3: Color32 = Color32::from_rgb(0x64, 0x68, 0x72);

/// Signal accent — actions, selection, live progress.
pub const ACCENT: Color32 = Color32::from_rgb(0xE4, 0xFB, 0x53);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xF0, 0xFF, 0x86);
/// Text/icon colour placed on top of `ACCENT`.
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x0D);

pub const SUCCESS: Color32 = Color32::from_rgb(0x57, 0xD1, 0x92);
pub const WARN: Color32 = Color32::from_rgb(0xE9, 0xB4, 0x4C);
pub const DANGER: Color32 = Color32::from_rgb(0xEF, 0x6B, 0x6B);
pub const INFO: Color32 = Color32::from_rgb(0x7A, 0xA2, 0xFF);

/// Re-tint `c` with the given opacity (0..=1).
pub fn a(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn mix(c0: Color32, c1: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [r0, g0, b0, a0] = c0.to_srgba_unmultiplied();
    let [r1, g1, b1, a1] = c1.to_srgba_unmultiplied();
    let l = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(l(r0, r1), l(g0, g1), l(b0, b1), l(a0, a1))
}

/// Smooth ease-out-cubic.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Critically-damped approach for progress values so digits/bars never jump.
pub fn approach(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    let alpha = 1.0 - (-dt / tau.max(0.0001)).exp();
    current + (target - current) * alpha
}

// ------------------------------------------------------------------ fonts ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Reg,
    Med,
    Semi,
    Bold,
    Display,
    Mono,
    MonoMed,
    MonoBold,
}

pub fn font(w: Weight, size: f32) -> FontId {
    let name: &str = match w {
        Weight::Reg => "reg",
        Weight::Med => "med",
        Weight::Semi => "semi",
        Weight::Bold => "bold",
        Weight::Display => "display",
        Weight::Mono => "mono",
        Weight::MonoMed => "monomed",
        Weight::MonoBold => "monobold",
    };
    FontId::new(size, FontFamily::Name(Arc::from(name)))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("Inter-Regular", include_bytes!("../../../assets/fonts/Inter-Regular.ttf"));
    add("Inter-Medium", include_bytes!("../../../assets/fonts/Inter-Medium.ttf"));
    add("Inter-SemiBold", include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"));
    add("Inter-Bold", include_bytes!("../../../assets/fonts/Inter-Bold.ttf"));
    add("InterDisplay-Bold", include_bytes!("../../../assets/fonts/InterDisplay-Bold.ttf"));
    add("JBMono-Regular", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"));
    add("JBMono-Medium", include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf"));
    add("JBMono-Bold", include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf"));

    let families: [(&str, &[&str]); 8] = [
        ("reg", &["Inter-Regular", "Inter-Medium", "Inter-SemiBold", "Inter-Bold"]),
        ("med", &["Inter-Medium", "Inter-Regular", "Inter-SemiBold", "Inter-Bold"]),
        ("semi", &["Inter-SemiBold", "Inter-Medium", "Inter-Bold", "Inter-Regular"]),
        ("bold", &["Inter-Bold", "Inter-SemiBold", "Inter-Medium", "Inter-Regular"]),
        ("display", &["InterDisplay-Bold", "Inter-Bold", "Inter-SemiBold"]),
        ("mono", &["JBMono-Regular", "JBMono-Medium", "Inter-Regular"]),
        ("monomed", &["JBMono-Medium", "JBMono-Regular", "Inter-Regular"]),
        ("monobold", &["JBMono-Bold", "JBMono-Medium", "JBMono-Regular", "Inter-Bold"]),
    ];
    for (fam, list) in families {
        fonts.families.insert(
            FontFamily::Name(Arc::from(fam)),
            list.iter().map(|s| (*s).to_owned()).collect(),
        );
    }
    fonts.families.insert(
        FontFamily::Proportional,
        vec![
            "Inter-Regular".into(),
            "Inter-Medium".into(),
            "Inter-SemiBold".into(),
            "Inter-Bold".into(),
        ],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["JBMono-Regular".into(), "JBMono-Medium".into(), "Inter-Regular".into()],
    );

    ctx.set_fonts(fonts);
}

// ------------------------------------------------------------------ style ---

pub fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, HAIRLINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    v.menu_corner_radius = CornerRadius::same(10);
    v.hyperlink_color = ACCENT;
    v.faint_bg_color = SURFACE_HI;
    v.extreme_bg_color = SURFACE_HI;
    v.window_highlight_topmost = false;
    v.image_loading_spinners = false;
    v.selection.bg_fill = a(ACCENT, 0.28);
    v.selection.stroke = Stroke::new(1.0, TEXT);

    let r = CornerRadius::same(8);
    {
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = SURFACE;
        w.noninteractive.weak_bg_fill = SURFACE;
        w.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.noninteractive.expansion = 0.0;

        w.inactive.bg_fill = SURFACE_HI;
        w.inactive.weak_bg_fill = SURFACE_HI;
        w.inactive.bg_stroke = Stroke::new(1.0, HAIRLINE);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = SURFACE_HOVER;
        w.hovered.weak_bg_fill = SURFACE_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, HAIRLINE_HI);
        w.hovered.fg_stroke = Stroke::new(1.2, TEXT);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = mix(SURFACE_HOVER, ACCENT, 0.14);
        w.active.weak_bg_fill = mix(SURFACE_HOVER, ACCENT, 0.14);
        w.active.bg_stroke = Stroke::new(1.0, a(ACCENT, 0.6));
        w.active.fg_stroke = Stroke::new(1.2, TEXT);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open.bg_fill = SURFACE_HOVER;
        w.open.weak_bg_fill = SURFACE_HOVER;
        w.open.bg_stroke = Stroke::new(1.0, HAIRLINE_HI);
        w.open.fg_stroke = Stroke::new(1.0, TEXT);
        w.open.corner_radius = r;
        w.open.expansion = 0.0;
    }
    v
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals();
        style.text_styles = [
            (egui::TextStyle::Small, font(Weight::Reg, 11.5)),
            (egui::TextStyle::Body, font(Weight::Reg, 14.0)),
            (egui::TextStyle::Button, font(Weight::Med, 13.5)),
            (egui::TextStyle::Heading, font(Weight::Semi, 20.0)),
            (egui::TextStyle::Monospace, font(Weight::Mono, 13.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size = Vec2::new(34.0, 34.0);
        style.spacing.scroll.foreground_color = false;
        style.spacing.scroll.floating_width = 4.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.dormant_handle_opacity = 0.5;
        style.spacing.scroll.active_handle_opacity = 0.9;
        style.animation_time = 0.12;
    });
}

// -------------------------------------------------------------- primitives ---

fn push_vertex(mesh: &mut Mesh, pos: Pos2, color: Color32) -> u32 {
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(pos, color);
    idx
}

/// Flat window background. Deliberately just a fill: the old animated aurora
/// mesh was both noisy and the reason the UI felt sluggish.
pub fn paint_background(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, BG);
}

/// Hairline rounded frame for cards. Solid fill, crisp 1px border, no shadow.
pub fn card(radius: u8, pad: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(egui::Margin::same(pad))
}

// -------------------------------------------------------- progress visuals ---

/// Rounded progress bar. Solid accent fill on a recessed track.
pub fn paint_progress_bar(painter: &Painter, rect: Rect, fraction: f32) {
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, Color32::from_rgb(0x1B, 0x1E, 0x24));
    let frac = fraction.clamp(0.0, 1.0);
    if frac <= 0.0 {
        return;
    }
    let mut fill = rect;
    fill.set_width((rect.width() * frac).max(rect.height()).min(rect.width()));
    painter.rect_filled(fill, radius, ACCENT);
}

/// Circular progress ring. Solid accent arc on a recessed track.
pub fn paint_ring(painter: &Painter, center: Pos2, radius: f32, thickness: f32, fraction: f32) {
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(thickness, Color32::from_rgb(0x1B, 0x1E, 0x24)),
    );
    let frac = fraction.clamp(0.0, 1.0);
    if frac <= 0.0005 {
        return;
    }
    let segments = ((frac * 96.0).ceil() as usize).max(2);
    let start = -std::f32::consts::FRAC_PI_2;
    let sweep = frac * std::f32::consts::TAU;
    let inner = radius - thickness / 2.0;
    let outer = radius + thickness / 2.0;

    let mut mesh = Mesh::default();
    let mut prev: Option<(Pos2, Pos2)> = None;
    for i in 0..=segments {
        let u = i as f32 / segments as f32;
        let ang = start + sweep * u;
        let (sin, cos) = ang.sin_cos();
        let dir = Vec2::new(cos, sin);
        let p_in = center + dir * inner;
        let p_out = center + dir * outer;
        if let Some((pin, pout)) = prev {
            let i0 = push_vertex(&mut mesh, pin, ACCENT);
            let i1 = push_vertex(&mut mesh, pout, ACCENT);
            let i2 = push_vertex(&mut mesh, p_in, ACCENT);
            let i3 = push_vertex(&mut mesh, p_out, ACCENT);
            mesh.add_triangle(i0, i1, i3);
            mesh.add_triangle(i0, i3, i2);
        }
        prev = Some((p_in, p_out));
    }
    painter.add(mesh);

    // Rounded end caps.
    let tip = center + Vec2::new((start + sweep).cos(), (start + sweep).sin()) * radius;
    painter.circle_filled(tip, thickness / 2.0, ACCENT);
    let head = center + Vec2::new(start.cos(), start.sin()) * radius;
    painter.circle_filled(head, thickness / 2.0, ACCENT);
}
