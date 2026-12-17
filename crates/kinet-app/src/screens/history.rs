//! History screen: completed downloads from the local SQLite store.

use eframe::egui::{
    self, Align, CornerRadius, Label, Layout, Margin, RichText, ScrollArea, Stroke, Ui, Vec2,
};
use kinet_core::history::HistoryEntry;

use crate::app::{KinetApp, ToastKind};
use crate::screens::Column;
use crate::screens::downloads::thumbnail;
use crate::theme::{self, Weight, font};
use crate::widgets::{self, Icon};

enum Action {
    Open(HistoryEntry),
    Copy(HistoryEntry),
    Remove(i64),
    Redownload(HistoryEntry),
}

fn row(ui: &mut Ui, e: &HistoryEntry, action: &mut Option<Action>) {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let w = ui.available_width();
            let ctrl_w = 150.0;
            let thumb_w = 96.0;
            let main_w = (w - ctrl_w - thumb_w - 28.0).max(160.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                thumbnail(ui, e.thumbnail.as_deref(), e.preset.contains("Audio") || e.preset.contains("MP3"), thumb_w, 54.0);
                ui.vertical(|ui| {
                    ui.set_width(main_w);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(
                        Label::new(
                            RichText::new(&e.title)
                                .font(font(Weight::Med, 14.5))
                                .color(theme::TEXT),
                        )
                        .truncate(),
                    );
                    let when = chrono::DateTime::from_timestamp(e.finished_at, 0)
                        .map(|t| {
                            t.with_timezone(&chrono::Local)
                                .format("%d %b %Y, %H:%M")
                                .to_string()
                        })
                        .unwrap_or_default();
                    let meta = match &e.channel {
                        Some(c) => format!("{c}  ·  {}  ·  {when}", e.preset),
                        None => format!("{}  ·  {when}", e.preset),
                    };
                    ui.add(
                        Label::new(
                            RichText::new(meta)
                                .font(font(Weight::Mono, 10.5))
                                .color(theme::TEXT_3),
                        )
                        .truncate(),
                    );
                });
                ui.allocate_ui_with_layout(
                    Vec2::new(ctrl_w, 32.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::icon_button(ui, Icon::Trash, 30.0, true, true).clicked() {
                            *action = Some(Action::Remove(e.id));
                        }
                        if widgets::icon_button(ui, Icon::Refresh, 30.0, true, false).clicked() {
                            *action = Some(Action::Redownload(e.clone()));
                        }
                        if e.path.is_some() {
                            if widgets::icon_button(ui, Icon::Copy, 30.0, true, false).clicked() {
                                *action = Some(Action::Copy(e.clone()));
                            }
                            if widgets::ghost_button(ui, "Open", Some(Icon::Folder), true).clicked() {
                                *action = Some(Action::Open(e.clone()));
                            }
                        }
                    },
                );
            });
        });
}

impl KinetApp {
    pub(crate) fn screen_history(&mut self, ui: &mut Ui) {
        widgets::screen_header(
            ui,
            "History",
            "Everything Kinet has downloaded, stored locally.",
        );
        let col = Column::new(ui, 940.0);
        let mut action = None;
        let mut clear = false;
        let mut filter_changed = false;

        ui.horizontal_top(|ui| {
            ui.add_space(col.pad);
            ui.vertical(|ui| {
                ui.set_width(col.max_w);
                ui.horizontal(|ui| {
                    let r = widgets::text_input(
                        ui,
                        "history_filter",
                        &mut self.history_filter,
                        "Search title or channel",
                        (col.max_w - 120.0).max(160.0),
                        36.0,
                        13.0,
                        None,
                    );
                    filter_changed = r.changed;
                    if widgets::ghost_button(ui, "Clear all", Some(Icon::Trash), !self.history_entries.is_empty())
                        .clicked()
                    {
                        clear = true;
                    }
                });
                ui.add_space(12.0);
                if self.history_entries.is_empty() {
                    let msg = if self.history_filter.trim().is_empty() {
                        "No history yet. Completed downloads will appear here."
                    } else {
                        "No matches."
                    };
                    ui.label(RichText::new(msg).font(font(Weight::Reg, 13.0)).color(theme::TEXT_2));
                }
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for e in &self.history_entries {
                        row(ui, e, &mut action);
                    }
                });
            });
        });

        if filter_changed {
            self.refresh_history();
        }
        if clear {
            if let Some(h) = &self.history {
                let _ = h.clear();
            }
            self.refresh_history();
        }
        match action {
            Some(Action::Open(e)) => {
                if let Some(p) = e.path {
                    let target = if p.exists() { p } else { p.parent().map(Into::into).unwrap_or(p) };
                    let _ = kinet_core::paths::reveal_in_explorer(&target);
                }
            }
            Some(Action::Copy(e)) => {
                if let Some(p) = e.path {
                    if arboard::Clipboard::new()
                        .and_then(|mut c| c.set_text(p.display().to_string()))
                        .is_ok()
                    {
                        self.toast(ToastKind::Info, "Path copied");
                    }
                }
            }
            Some(Action::Redownload(e)) => {
                if !kinet_core::urls::is_youtube_url(&e.url) {
                    self.toast(ToastKind::Error, "That saved link is not a YouTube URL");
                } else {
                    let item = kinet_core::probe::ProbeItem {
                        id: None,
                        url: e.url,
                        title: e.title,
                        channel: e.channel.clone(),
                        duration: None,
                        thumbnail: e.thumbnail,
                    };
                    let spec = self.build_job(&item, None, None, e.channel.as_deref());
                    self.manager.enqueue(vec![spec]);
                    self.toast(ToastKind::Success, "Queued again");
                }
            }
            Some(Action::Remove(id)) => {
                if let Some(h) = &self.history {
                    let _ = h.remove(id);
                }
                self.refresh_history();
            }
            None => {}
        }
    }
}
