//! Temporary screens replaced as later milestones land.

use eframe::egui::{self, Sense, Stroke, Ui, Vec2};

use crate::app::KinetApp;
use crate::screens::Column;
use crate::theme;
use crate::widgets::{self, Icon};

fn upcoming(ui: &mut Ui, icon: Icon, title: &str, body: &str, milestone: &str) {
    ui.add_space(22.0);
    let col = Column::new(ui, 520.0);
    ui.horizontal_top(|ui| {
        ui.add_space(col.pad);
        ui.vertical(|ui| {
            ui.set_width(col.max_w);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                ui.painter().rect_filled(r, 12.0, theme::SURFACE_HI);
                ui.painter()
                    .rect_stroke(r, 12.0, Stroke::new(1.0, theme::HAIRLINE), egui::StrokeKind::Inside);
                widgets::paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(r.center(), Vec2::splat(22.0)),
                    icon,
                    theme::TEXT_2,
                    1.8,
                );
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new(title)
                        .font(theme::font(theme::Weight::Semi, 18.0))
                        .color(theme::TEXT),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(body)
                        .font(theme::font(theme::Weight::Reg, 13.0))
                        .color(theme::TEXT_2),
                );
                ui.add_space(12.0);
                widgets::tag(ui, milestone, theme::TEXT_3);
            });
        });
        ui.add_space(col.pad);
    });
}

impl KinetApp {
    pub(crate) fn screen_playlist(&mut self, ui: &mut Ui) {
        widgets::screen_header(
            ui,
            "Playlist",
            "Inspect a playlist or channel and pick what to download.",
        );
        upcoming(
            ui,
            Icon::Playlist,
            "Playlist browser",
            "Paste a playlist link on Home and every entry will be listed here with thumbnails.",
            "M4 — PLAYLIST",
        );
    }
}
