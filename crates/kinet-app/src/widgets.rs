#![allow(dead_code)]
//! Custom-painted widgets for the "Studio" design system.
//!
//! Everything is flat: solid fills, 1px hairlines, rounded 8px controls and one
//! signal accent. Hover/press feedback is a quick 100 ms cross-fade.

use eframe::egui::{
    self, epaint::PathStroke, Color32, CursorIcon, Id, Margin, Pos2, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{self, a, font, mix, Weight};

// ------------------------------------------------------------------- icons ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Close,
    Minimize,
    Maximize,
    Restore,
    Download,
    Folder,
    History,
    Settings,
    Playlist,
    Home,
    Search,
    Check,
    Refresh,
    ChevronDown,
    ChevronRight,
    Trash,
    Copy,
    Audio,
    Video,
    Alert,
    Sparkle,
    Plus,
    Minus,
    Link,
    External,
    Clipboard,
    Clock,
    Info,
}

/// Paint a vector icon inside `rect` (square). Coordinates are normalized to
/// -1..=1 across the rect, with y pointing down.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, w: f32) {
    let c = rect.center();
    let hx = rect.width() * 0.5;
    let hy = rect.height() * 0.5;
    let p = |x: f32, y: f32| Pos2::new(c.x + x * hx, c.y + y * hy);

    let line = |pts: Vec<Pos2>| {
        painter.add(egui::Shape::line(pts, PathStroke::new(w, color)));
    };
    let closed = |pts: Vec<Pos2>| {
        let mut pts = pts;
        if let Some(first) = pts.first().copied() {
            pts.push(first);
        }
        painter.add(egui::Shape::line(pts, PathStroke::new(w, color)));
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32| {
        closed(vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]);
    };
    let fill = |pts: Vec<Pos2>| {
        painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    let dot = |x: f32, y: f32, r: f32| {
        painter.circle_filled(p(x, y), r * hx.min(hy), color);
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32, steps: usize| {
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = a0 + (a1 - a0) * (i as f32 / steps as f32);
                p(cx + t.cos() * r, cy + t.sin() * r)
            })
            .collect();
        line(pts);
    };

    match icon {
        Icon::Play => fill(vec![p(-0.5, -0.72), p(0.78, 0.0), p(-0.5, 0.72)]),
        Icon::Pause => {
            painter.rect_filled(Rect::from_min_max(p(-0.56, -0.68), p(-0.18, 0.68)), 2.0, color);
            painter.rect_filled(Rect::from_min_max(p(0.18, -0.68), p(0.56, 0.68)), 2.0, color);
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_min_max(p(-0.55, -0.55), p(0.55, 0.55)), 2.0, color);
        }
        Icon::Close => {
            line(vec![p(-0.6, -0.6), p(0.6, 0.6)]);
            line(vec![p(-0.6, 0.6), p(0.6, -0.6)]);
        }
        Icon::Minimize => line(vec![p(-0.62, 0.0), p(0.62, 0.0)]),
        Icon::Maximize => boxed(-0.56, -0.56, 0.56, 0.56),
        Icon::Restore => {
            boxed(-0.62, -0.18, 0.18, 0.62);
            closed(vec![p(-0.18, -0.18), p(-0.18, -0.62), p(0.62, -0.62), p(0.62, 0.18), p(0.18, 0.18)]);
        }
        Icon::Download => {
            line(vec![p(0.0, -0.68), p(0.0, 0.34)]);
            line(vec![p(-0.44, -0.02), p(0.0, 0.44), p(0.44, -0.02)]);
            line(vec![p(-0.62, 0.66), p(0.62, 0.66)]);
        }
        Icon::Folder => {
            closed(vec![
                p(-0.74, -0.48),
                p(-0.24, -0.48),
                p(-0.08, -0.28),
                p(0.74, -0.28),
                p(0.74, 0.56),
                p(-0.74, 0.56),
            ]);
        }
        Icon::History | Icon::Clock => {
            arc(0.0, 0.0, 0.66, 0.0, std::f32::consts::TAU, 28);
            line(vec![p(0.0, -0.38), p(0.0, 0.0), p(0.3, 0.17)]);
        }
        Icon::Settings => {
            for (y, kx) in [(-0.46, -0.22), (0.0, 0.24), (0.46, -0.06)] {
                line(vec![p(-0.66, y), p(0.66, y)]);
                dot(kx, y, 0.14 * 1.15);
            }
        }
        Icon::Playlist => {
            for y in [-0.48, 0.0, 0.48] {
                dot(-0.58, y, 0.11);
                line(vec![p(-0.28, y), p(0.68, y)]);
            }
        }
        Icon::Home => {
            line(vec![p(-0.8, -0.04), p(0.0, -0.68), p(0.8, -0.04)]);
            line(vec![p(-0.56, 0.06), p(-0.56, 0.6), p(0.56, 0.6), p(0.56, 0.06)]);
            line(vec![p(-0.16, 0.6), p(-0.16, 0.2), p(0.16, 0.2), p(0.16, 0.6)]);
        }
        Icon::Search => {
            arc(-0.14, -0.14, 0.46, 0.0, std::f32::consts::TAU, 22);
            line(vec![p(0.22, 0.22), p(0.64, 0.64)]);
        }
        Icon::Check => line(vec![p(-0.62, 0.02), p(-0.2, 0.44), p(0.66, -0.48)]),
        Icon::Refresh => {
            arc(0.0, 0.0, 0.58, -1.0, 4.2, 22);
            line(vec![p(0.6, 0.28), p(0.42, 0.66), p(0.02, 0.6)]);
        }
        Icon::ChevronDown => line(vec![p(-0.52, -0.26), p(0.0, 0.26), p(0.52, -0.26)]),
        Icon::ChevronRight => line(vec![p(-0.26, -0.52), p(0.26, 0.0), p(-0.26, 0.52)]),
        Icon::Trash => {
            line(vec![p(-0.66, -0.46), p(0.66, -0.46)]);
            line(vec![p(-0.24, -0.46), p(-0.24, -0.66), p(0.24, -0.66), p(0.24, -0.46)]);
            line(vec![p(-0.5, -0.46), p(-0.42, 0.64), p(0.42, 0.64), p(0.5, -0.46)]);
            line(vec![p(-0.17, -0.2), p(-0.14, 0.38)]);
            line(vec![p(0.17, -0.2), p(0.14, 0.38)]);
        }
        Icon::Copy => {
            boxed(-0.28, -0.28, 0.64, 0.64);
            line(vec![p(-0.64, 0.26), p(-0.64, -0.64), p(0.26, -0.64)]);
        }
        Icon::Audio => {
            dot(-0.36, 0.46, 0.22);
            dot(0.4, 0.34, 0.22);
            line(vec![p(-0.14, 0.46), p(-0.14, -0.48)]);
            line(vec![p(0.62, 0.34), p(0.62, -0.62)]);
            line(vec![p(-0.14, -0.48), p(0.62, -0.62)]);
            line(vec![p(-0.14, -0.24), p(0.62, -0.38)]);
        }
        Icon::Video => {
            boxed(-0.72, -0.42, 0.28, 0.42);
            fill(vec![p(0.28, -0.16), p(0.72, -0.44), p(0.72, 0.44), p(0.28, 0.16)]);
        }
        Icon::Alert => {
            closed(vec![p(0.0, -0.64), p(0.7, 0.58), p(-0.7, 0.58)]);
            line(vec![p(0.0, -0.2), p(0.0, 0.16)]);
            dot(0.0, 0.38, 0.085);
        }
        Icon::Sparkle => {
            fill(vec![p(0.0, -0.74), p(0.17, 0.0), p(0.0, 0.74), p(-0.17, 0.0)]);
            fill(vec![p(0.0, -0.17), p(0.74, 0.0), p(0.0, 0.17), p(-0.74, 0.0)]);
        }
        Icon::Plus => {
            line(vec![p(-0.58, 0.0), p(0.58, 0.0)]);
            line(vec![p(0.0, -0.58), p(0.0, 0.58)]);
        }
        Icon::Minus => line(vec![p(-0.58, 0.0), p(0.58, 0.0)]),
        Icon::Link => {
            // Two interlocking capsule outlines, rotated 45Â°.
            let dir = (std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
            let perp = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
            for (cx, cy) in [(-0.2, 0.2), (0.2, -0.2)] {
                let (hl, r) = (0.14_f32, 0.2_f32);
                let mut pts = Vec::new();
                let cap = 10;
                for i in 0..=cap {
                    let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / cap as f32);
                    let (along, side) = (hl + r * t.cos(), r * t.sin());
                    pts.push(p(cx + dir.0 * along + perp.0 * side, cy + dir.1 * along + perp.1 * side));
                }
                for i in 0..=cap {
                    let t = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / cap as f32);
                    let (along, side) = (hl + r * t.cos(), r * t.sin());
                    pts.push(p(cx - dir.0 * along + perp.0 * side, cy - dir.1 * along + perp.1 * side));
                }
                closed(pts);
            }
        }
        Icon::External => {
            line(vec![p(0.2, -0.58), p(-0.58, -0.58), p(-0.58, 0.58), p(0.58, 0.58), p(0.58, -0.2)]);
            line(vec![p(-0.08, 0.08), p(0.56, -0.56)]);
            line(vec![p(0.1, -0.56), p(0.56, -0.56), p(0.56, -0.1)]);
        }
        Icon::Clipboard => {
            boxed(-0.5, -0.6, 0.5, 0.68);
            painter.rect_filled(Rect::from_min_max(p(-0.24, -0.78), p(0.24, -0.46)), 2.5, color);
            line(vec![p(-0.26, -0.12), p(0.26, -0.12)]);
            line(vec![p(-0.26, 0.16), p(0.26, 0.16)]);
            line(vec![p(-0.26, 0.42), p(0.1, 0.42)]);
        }
        Icon::Info => {
            arc(0.0, 0.0, 0.66, 0.0, std::f32::consts::TAU, 28);
            dot(0.0, -0.34, 0.085);
            line(vec![p(0.0, -0.12), p(0.0, 0.38)]);
        }
    }
}

// ----------------------------------------------------------------- buttons ---

/// Width a `primary_button` with this label/icon will occupy.
pub fn primary_button_width(ui: &Ui, label: &str, icon: Option<Icon>) -> f32 {
    let probe = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(Weight::Semi, 13.5), theme::TEXT);
    let icon_w = if icon.is_some() { 19.0 } else { 0.0 };
    30.0 + probe.size().x + icon_w
}

/// Solid accent button. The only place the accent is used as a fill.
pub fn primary_button(ui: &mut Ui, label: &str, icon: Option<Icon>, enabled: bool) -> Response {
    primary_button_sized(ui, label, icon, enabled, 36.0)
}

/// Solid accent button with an explicit height (e.g. 44 to match a URL bar).
pub fn primary_button_sized(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    enabled: bool,
    h: f32,
) -> Response {
    let w = primary_button_width(ui, label, icon);
    let icon_w = if icon.is_some() { 19.0 } else { 0.0 };
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hv"), enabled && resp.hovered(), 0.10);
    let pressed = enabled && resp.is_pointer_button_down_on();

    let (bg, fg) = if !enabled {
        (theme::SURFACE_HI, theme::TEXT_3)
    } else if pressed {
        (mix(theme::ACCENT, theme::TEXT, 0.16), theme::ON_ACCENT)
    } else {
        (mix(theme::ACCENT, theme::ACCENT_HOVER, hovered), theme::ON_ACCENT)
    };

    let p = ui.painter();
    p.rect_filled(rect, 8.0, bg);
    if !enabled {
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, theme::HAIRLINE), StrokeKind::Inside);
    }
    let cy = rect.center().y;
    let mut x = rect.left() + 15.0;
    if let Some(ic) = icon {
        paint_icon(p, Rect::from_center_size(Pos2::new(x + 7.0, cy), Vec2::splat(14.0)), ic, fg, 1.9);
        x += icon_w;
    }
    let galley = p.layout_no_wrap(label.to_owned(), font(Weight::Semi, 13.5), fg);
    let size = galley.size();
    p.galley(Pos2::new(x, cy - size.y * 0.5), galley, fg);

    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Width a `ghost_button` with this label/icon will occupy.
pub fn ghost_button_width(ui: &Ui, label: &str, icon: Option<Icon>) -> f32 {
    let probe = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(Weight::Med, 13.0), theme::TEXT_2);
    let icon_w = if icon.is_some() { 17.0 } else { 0.0 };
    22.0 + probe.size().x + icon_w
}

/// Quiet secondary button: no fill until hovered, optional trailing icon.
pub fn ghost_button(ui: &mut Ui, label: &str, icon: Option<Icon>, enabled: bool) -> Response {
    let w = ghost_button_width(ui, label, icon);
    let h = 32.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hv"), enabled && resp.hovered(), 0.10);
    let pressed = enabled && resp.is_pointer_button_down_on();

    let p = ui.painter();
    let bg = if !enabled {
        Color32::TRANSPARENT
    } else if pressed {
        a(theme::TEXT, 0.11)
    } else {
        a(theme::TEXT, 0.065 * hovered)
    };
    if bg != Color32::TRANSPARENT {
        p.rect_filled(rect, 8.0, bg);
    }
    let fg = if !enabled {
        theme::TEXT_3
    } else {
        mix(theme::TEXT_2, theme::TEXT, hovered)
    };
    let cy = rect.center().y;
    let x = rect.left() + 11.0;
    let galley = p.layout_no_wrap(label.to_owned(), font(Weight::Med, 13.0), fg);
    let size = galley.size();
    p.galley(Pos2::new(x, cy - size.y * 0.5), galley, fg);
    if let Some(ic) = icon {
        let ix = x + size.x + 4.0 + 6.5;
        paint_icon(p, Rect::from_center_size(Pos2::new(ix, cy), Vec2::splat(13.0)), ic, fg, 1.8);
    }

    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Square icon-only button.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, enabled: bool, danger: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hv"), enabled && resp.hovered(), 0.10);
    let p = ui.painter();
    let bg = if !enabled {
        Color32::TRANSPARENT
    } else if danger {
        a(theme::DANGER, 0.14 * hovered)
    } else {
        a(theme::TEXT, 0.07 * hovered)
    };
    if bg != Color32::TRANSPARENT {
        p.rect_filled(rect, 8.0, bg);
    }
    let fg = if !enabled {
        theme::TEXT_3
    } else if danger {
        mix(theme::TEXT_2, theme::DANGER, hovered)
    } else {
        mix(theme::TEXT_2, theme::TEXT, hovered)
    };
    let ic = (size * 0.44).clamp(12.0, 20.0);
    paint_icon(p, Rect::from_center_size(rect.center(), Vec2::splat(ic)), icon, fg, 1.8);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Selectable pill used for presets, filters and source pickers.
pub fn chip(ui: &mut Ui, label: &str, icon: Option<Icon>, selected: bool) -> Response {
    let probe = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(Weight::Med, 12.5), theme::TEXT);
    let icon_w = if icon.is_some() { 17.0 } else { 0.0 };
    let w = 22.0 + probe.size().x + icon_w;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let hovered = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.10);
    let pressed = resp.is_pointer_button_down_on();

    let p = ui.painter();
    let (bg, stroke, fg) = if selected {
        let bg = if pressed {
            a(theme::ACCENT, 0.22)
        } else {
            a(theme::ACCENT, 0.12 + 0.05 * hovered)
        };
        (bg, Stroke::new(1.0, a(theme::ACCENT, 0.55)), theme::ACCENT)
    } else {
        let bg = if pressed {
            theme::SURFACE_HOVER
        } else {
            mix(theme::SURFACE_HI, theme::SURFACE_HOVER, hovered)
        };
        let stroke = Stroke::new(1.0, mix(theme::HAIRLINE, theme::HAIRLINE_HI, hovered));
        (bg, stroke, mix(theme::TEXT_2, theme::TEXT, hovered))
    };
    p.rect_filled(rect, 8.0, bg);
    p.rect_stroke(rect, 8.0, stroke, StrokeKind::Inside);

    let cy = rect.center().y;
    let mut x = rect.left() + 11.0;
    if let Some(ic) = icon {
        paint_icon(p, Rect::from_center_size(Pos2::new(x + 6.0, cy), Vec2::splat(12.0)), ic, fg, 1.7);
        x += icon_w;
    }
    let galley = p.layout_no_wrap(label.to_owned(), font(Weight::Med, 12.5), fg);
    let size = galley.size();
    p.galley(Pos2::new(x, cy - size.y * 0.5), galley, fg);

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Small rounded switch. Returns the click response (with `changed` set).
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id.with("t"), *on, 0.12);
    let p = ui.painter();
    p.rect_filled(rect, 11.0, mix(theme::SURFACE_HOVER, theme::ACCENT, t));
    if t < 0.5 {
        p.rect_stroke(rect, 11.0, Stroke::new(1.0, theme::HAIRLINE_HI), StrokeKind::Inside);
    }
    let cx = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    p.circle_filled(Pos2::new(cx, rect.center().y), 7.5, mix(theme::TEXT_2, theme::ON_ACCENT, t));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// ------------------------------------------------------------- text input ---

pub struct TextInputResponse {
    pub response: Response,
    pub changed: bool,
    pub submitted: bool,
}

/// Single-line text input with an optional leading icon, fixed outer size and
/// an accent focus ring.
#[allow(clippy::too_many_arguments)]
pub fn text_input(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
    font_size: f32,
    icon: Option<Icon>,
) -> TextInputResponse {
    let left: i8 = if icon.is_some() { 34 } else { 12 };
    let right: i8 = 12;
    let vpad = (((height - 2.0 - font_size * 1.5) * 0.5).floor() as i32).clamp(0, 40) as i8;
    let w = width.max(64.0);
    let inner_w = (w - 2.0 - left as f32 - right as f32).max(24.0);
    let inner_h = (height - 2.0 - 2.0 * vpad as f32).max(font_size * 1.4);

    let frame = egui::Frame::new()
        .fill(theme::SURFACE_HI)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(egui::CornerRadius::same(8));

    let mut submitted = false;
    let output = frame.show(ui, |ui| {
        let te = egui::TextEdit::singleline(value)
            .id(Id::unique(id))
            .font(font(Weight::Reg, font_size))
            .text_color(theme::TEXT)
            .hint_text(RichText::new(hint).font(font(Weight::Reg, font_size)).color(theme::TEXT_3))
            // NOTE: setting `.frame` makes egui ignore `.margin`, so the
            // padding must be carried by the (otherwise invisible) inner frame.
            .frame(egui::Frame::NONE.inner_margin(Margin {
                left,
                right,
                top: vpad,
                bottom: vpad,
            }))
            .desired_width(inner_w)
            .align(egui::Align2::LEFT_CENTER)
            .min_size(Vec2::new(inner_w, inner_h));
        let out = te.show(ui);
        submitted = out.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        out
    });

    let resp = output.response.clone();
    let rect = output.response.rect;
    let focused = output.response.has_focus();
    let hovered = output.response.hovered();
    let p = ui.painter();

    if focused {
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    } else if hovered {
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, theme::HAIRLINE_HI), StrokeKind::Inside);
    }
    if let Some(ic) = icon {
        let tint = if focused { theme::ACCENT } else { theme::TEXT_3 };
        paint_icon(
            p,
            Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(14.0)),
            ic,
            tint,
            1.7,
        );
    }

    TextInputResponse {
        changed: resp.changed(),
        response: resp,
        submitted,
    }
}

// ----------------------------------------------------------- navigation -----

/// Sidebar navigation row: icon + label, optional count badge.
pub fn nav_item(ui: &mut Ui, icon: Icon, label: &str, active: bool, badge: Option<u32>) -> Response {
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let hovered = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.10);
    let p = ui.painter();

    if active {
        p.rect_filled(rect, 8.0, theme::SURFACE_HI);
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, theme::HAIRLINE), StrokeKind::Inside);
        let bar = Rect::from_center_size(Pos2::new(rect.left() + 1.5, rect.center().y), Vec2::new(3.0, 16.0));
        p.rect_filled(bar, 1.5, theme::ACCENT);
    } else if hovered > 0.01 {
        p.rect_filled(rect, 8.0, a(theme::TEXT, 0.05 * hovered));
    }

    let fg = if active {
        theme::TEXT
    } else {
        mix(theme::TEXT_2, theme::TEXT, hovered)
    };
    let cy = rect.center().y;
    paint_icon(
        p,
        Rect::from_center_size(Pos2::new(rect.left() + 26.0, cy), Vec2::splat(15.0)),
        icon,
        if active { theme::ACCENT } else { fg },
        1.7,
    );
    let galley = p.layout_no_wrap(label.to_owned(), font(Weight::Med, 13.5), fg);
    let size = galley.size();
    p.galley(Pos2::new(rect.left() + 44.0, cy - size.y * 0.5), galley, fg);

    if let Some(n) = badge.filter(|n| *n > 0) {
        let text = n.to_string();
        let g = p.layout_no_wrap(text.clone(), font(Weight::MonoBold, 10.5), theme::ON_ACCENT);
        let bw = (g.size().x + 14.0).max(22.0);
        let br = Rect::from_center_size(Pos2::new(rect.right() - 12.0 - bw * 0.5, cy), Vec2::new(bw, 18.0));
        p.rect_filled(br, 9.0, theme::ACCENT);
        p.galley(
            Pos2::new(br.center().x - g.size().x * 0.5, cy - g.size().y * 0.5),
            g,
            theme::ON_ACCENT,
        );
    }

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// --------------------------------------------------------------- labels -----

/// Small mono tag with a tinted fill. Returns the response so it can be clicked.
pub fn tag(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(Weight::MonoMed, 10.5), color);
    let w = g.size().x + 16.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 6.0, a(color, 0.13));
    p.galley(
        Pos2::new(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5),
        g,
        color,
    );
    resp
}

/// Editorial section label: `01 â€” ENGINE` followed by a hairline rule.
pub fn section_label(ui: &mut Ui, index: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new(index)
                .font(font(Weight::MonoMed, 10.5))
                .color(theme::ACCENT),
        );
        ui.label(
            RichText::new(title)
                .font(font(Weight::MonoMed, 10.5))
                .color(theme::TEXT_3),
        );
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(0.0), 12.0), Sense::hover());
        ui.painter()
            .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::HAIRLINE));
    });
}

/// Screen title block. Returns the total height used so callers can lay out.
pub fn screen_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(
            RichText::new(title)
                .font(font(Weight::Semi, 26.0))
                .color(theme::TEXT),
        );
        if !subtitle.is_empty() {
            ui.label(
                RichText::new(subtitle)
                    .font(font(Weight::Reg, 13.5))
                    .color(theme::TEXT_2),
            );
        }
    });
}
