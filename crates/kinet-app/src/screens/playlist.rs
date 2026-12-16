//! Playlist screen: pick entries from a probed playlist and queue them.

use eframe::egui::{Align, Label, Layout, RichText, ScrollArea, Ui};
use kinet_core::probe::format_duration;

use crate::app::{KinetApp, Screen, ToastKind};
use crate::screens::Column;
use crate::screens::downloads::thumbnail;
use crate::theme::{self, Weight, font};
use crate::widgets::{self, Icon};

impl KinetApp {
    pub(crate) fn screen_playlist(&mut self, ui: &mut Ui) {
        widgets::screen_header(
            ui,
            "Playlist",
            "Inspect a playlist or channel and pick what to download.",
        );
        let col = Column::new(ui, 940.0);
        let Some(pl) = self.playlist.clone() else {
            ui.horizontal(|ui| {
                ui.add_space(col.pad);
                ui.label(
                    RichText::new("Paste a playlist link on Home and its videos will be listed here.")
                        .font(font(Weight::Reg, 13.0))
                        .color(theme::TEXT_2),
                );
            });
            return;
        };
        self.playlist_sel.resize(pl.entries.len(), true);
        let selected = self.playlist_sel.iter().filter(|s| **s).count();
        let mut queue = false;

        ui.horizontal_top(|ui| {
            ui.add_space(col.pad);
            ui.vertical(|ui| {
                ui.set_width(col.max_w);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&pl.title)
                            .font(font(Weight::Semi, 16.0))
                            .color(theme::TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = format!("Download {selected}");
                        if widgets::primary_button(ui, &label, Some(Icon::Download), selected > 0).clicked() {
                            queue = true;
                        }
                        if widgets::ghost_button(ui, "None", None, true).clicked() {
                            self.playlist_sel.fill(false);
                        }
                        if widgets::ghost_button(ui, "All", None, true).clicked() {
                            self.playlist_sel.fill(true);
                        }
                    });
                });
                ui.add_space(10.0);
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (i, item) in pl.entries.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.playlist_sel[i], "");
                            thumbnail(ui, item.thumbnail.as_deref(), false, 72.0, 40.0);
                            ui.label(
                                RichText::new(format!("{:>3}", i + 1))
                                    .font(font(Weight::Mono, 11.0))
                                    .color(theme::TEXT_3),
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(&item.title)
                                        .font(font(Weight::Med, 13.5))
                                        .color(theme::TEXT),
                                )
                                .truncate(),
                            );
                            if let Some(d) = item.duration {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format_duration(d))
                                            .font(font(Weight::Mono, 11.0))
                                            .color(theme::TEXT_3),
                                    );
                                });
                            }
                        });
                    }
                });
            });
        });

        if queue {
            let specs: Vec<_> = pl
                .entries
                .iter()
                .enumerate()
                .filter(|(i, _)| self.playlist_sel[*i])
                .map(|(i, item)| {
                    self.build_job(item, pl.playlist_title.as_deref(), Some(i + 1), pl.channel.as_deref())
                })
                .collect();
            let n = specs.len();
            self.manager.enqueue(specs);
            self.screen = Screen::Downloads;
            self.toast(ToastKind::Success, format!("Queued {n} videos"));
        }
    }
}
