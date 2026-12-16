//! Screen implementations. Each screen is an inherent `impl KinetApp` block.

mod downloads;
mod history;
mod placeholders;
mod settings;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Label, Layout, Margin, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use kinet_core::presets::Preset;
use kinet_core::queue::JobStatus;

use crate::app::{KinetApp, Screen, ToastKind};
use crate::theme::{self, font, Weight};
use crate::widgets::{self, Icon};

// ---------------------------------------------------------------- helpers ---

/// Small upper-case mono field label.
pub(crate) fn field_label(text: &str) -> RichText {
    RichText::new(text)
        .font(font(Weight::MonoMed, 10.5))
        .color(theme::TEXT_3)
}

/// Centered content column used by every screen.
pub(crate) struct Column {
    pub max_w: f32,
    pub pad: f32,
}

impl Column {
    pub fn new(ui: &Ui, max_w: f32) -> Self {
        let avail = ui.available_width();
        let w = max_w.min(avail);
        Self {
            max_w: w,
            pad: ((avail - w) * 0.5).max(0.0),
        }
    }
}

fn shorten_path(path: &str, max_chars: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max_chars {
        return path.to_owned();
    }
    let head: String = chars[..1.min(chars.len())].iter().collect();
    let keep = max_chars.saturating_sub(2);
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head}…{tail}")
}

fn dot(ui: &mut Ui, color: Color32, hollow: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    if hollow {
        ui.painter().circle_stroke(r.center(), 3.0, Stroke::new(1.3, color));
    } else {
        ui.painter().circle_filled(r.center(), 3.0, color);
    }
}

/// One column of the hairline-divided info strip on Home.
fn strip_col(ui: &mut Ui, width: f32, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 32.0).max(80.0));
            ui.set_min_height(76.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            body(ui);
        });
    });
}

/// "● yt-dlp" inline status used in the info strip.
fn status_inline(ui: &mut Ui, name: &str, ok: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        dot(ui, if ok { theme::SUCCESS } else { theme::WARN }, !ok);
        let color = if ok { theme::TEXT } else { theme::TEXT_2 };
        ui.label(
            RichText::new(name)
                .font(font(Weight::Med, 12.5))
                .color(color),
        );
    });
}

// ------------------------------------------------------------------- home ---

impl KinetApp {
    pub(crate) fn screen_home(&mut self, ui: &mut Ui) {
        let settings_before = self.settings.clone();
        let col = Column::new(ui, 880.0);
        let maxw = col.max_w;
        let pad = col.pad;

        let mut submitted = false;
        let mut go_settings = false;
        let mut go_downloads = false;
        let mut open_folder = false;

        let dest = self.settings.download_root.clone();
        let dest_short = shorten_path(&dest, 30);
        let ytdlp_ok = self.engine.ytdlp_ready();
        let ffmpeg_ok = self.engine.ffmpeg_ready();
        let provisioning = self.engine.provisioning.clone();
        let probing = self.probing.is_some();
        let clipboard_watch = self.settings.clipboard_watch;
        let concurrency = self.settings.concurrency;
        let preset = self.preset;
        let pending_jobs = self.jobs.iter().filter(|j| j.status.is_pending()).count();
        let running_jobs = self
            .jobs
            .iter()
            .filter(|j| matches!(j.status, JobStatus::Running | JobStatus::Pausing))
            .count();
        let done_jobs = self.jobs.iter().filter(|j| j.status == JobStatus::Done).count();
        let failed_jobs = self.jobs.iter().filter(|j| j.status == JobStatus::Failed).count();

        ScrollArea::vertical()
            .id_salt("home-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(maxw);
                        ui.add_space(16.0);

                        // ------------------------------------------------ hero
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (sq, _) = ui.allocate_exact_size(Vec2::new(7.0, 7.0), Sense::hover());
                            ui.painter().rect_filled(sq, 1.5, theme::ACCENT);
                            ui.label(
                                RichText::new("YOUTUBE DOWNLOADER")
                                    .font(font(Weight::MonoMed, 10.5))
                                    .color(theme::TEXT_3),
                            );
                        });
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Paste a link.")
                                .font(font(Weight::Display, 46.0))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("Kinet does the rest.")
                                .font(font(Weight::Display, 46.0))
                                .color(theme::TEXT_2),
                        );
                        ui.add_space(12.0);
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "Video, playlists and audio from YouTube — fetched with yt-dlp, muxed with FFmpeg, filed by playlist.",
                                )
                                .font(font(Weight::Reg, 14.5))
                                .color(theme::TEXT_2),
                            )
                            .wrap(),
                        );

                        // -------------------------------------------- url bar
                        ui.add_space(24.0);
                        let bar = egui::Frame::new()
                            .fill(theme::SURFACE)
                            .stroke(Stroke::new(1.0, theme::HAIRLINE))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width((maxw - 18.0).max(200.0));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let dl_label = if probing { "Reading…" } else { "Download" };
                                    let dl_icon = if probing { None } else { Some(Icon::Download) };
                                    let btn_w = widgets::primary_button_width(ui, dl_label, dl_icon);
                                    let input_w = (ui.available_width() - btn_w - 8.0).max(160.0);
                                    let inp = widgets::text_input(
                                        ui,
                                        "hero-url",
                                        &mut self.url,
                                        "https://www.youtube.com/watch?v=…",
                                        input_w,
                                        44.0,
                                        15.0,
                                        Some(Icon::Link),
                                    );
                                    if widgets::primary_button_sized(
                                        ui,
                                        dl_label,
                                        dl_icon,
                                        !self.url.trim().is_empty() && !probing,
                                        44.0,
                                    )
                                    .clicked()
                                    {
                                        submitted = true;
                                    }
                                    if inp.submitted {
                                        submitted = true;
                                    }
                                });
                            });
                        let _ = bar;

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new("ENTER TO DOWNLOAD")
                                    .font(font(Weight::Mono, 10.5))
                                    .color(theme::TEXT_3),
                            );
                            ui.label(
                                RichText::new("·")
                                    .font(font(Weight::Mono, 10.5))
                                    .color(theme::TEXT_3),
                            );
                            ui.label(
                                RichText::new(if clipboard_watch {
                                    "CLIPBOARD AUTO-DETECT ON"
                                } else {
                                    "CLIPBOARD AUTO-DETECT OFF"
                                })
                                .font(font(Weight::Mono, 10.5))
                                .color(theme::TEXT_3),
                            );
                        });

                        // --------------------------------------------- format
                        ui.add_space(28.0);
                        widgets::section_label(ui, "02", "FORMAT");
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for p in Preset::ALL.into_iter().chain(std::iter::once(Preset::Custom)) {
                                let icon = if p == Preset::Custom {
                                    Some(Icon::Settings)
                                } else {
                                    p.is_audio().then_some(Icon::Audio)
                                };
                                if widgets::chip(ui, p.label(), icon, preset == p).clicked() {
                                    self.preset = p;
                                    self.settings.default_preset = p;
                                }
                            }
                        });

                        if preset == Preset::Custom {
                            ui.add_space(12.0);
                            ui.label(field_label("CUSTOM FORMAT SELECTOR  ·  -f"));
                            ui.add_space(2.0);
                            let w = (maxw * 0.72).max(320.0).min(maxw);
                            widgets::text_input(
                                ui,
                                "hero-format",
                                &mut self.settings.custom_format,
                                "bestvideo[height<=1080]+bestaudio / 137+140",
                                w,
                                38.0,
                                13.0,
                                None,
                            );
                        }

                        ui.add_space(6.0);
                        let adv_label = if self.show_advanced {
                            "Hide advanced"
                        } else {
                            "Advanced options"
                        };
                        let adv_icon = if self.show_advanced {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        };
                        if widgets::ghost_button(ui, adv_label, Some(adv_icon), true).clicked() {
                            self.show_advanced = !self.show_advanced;
                        }

                        if self.show_advanced {
                            ui.add_space(4.0);
                            theme::card(12, 16).show(ui, |ui| {
                                ui.set_width((maxw - 34.0).max(200.0));
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.label(field_label("EXTRA YT-DLP ARGUMENTS"));
                                let w = ui.available_width();
                                widgets::text_input(
                                    ui,
                                    "hero-extra",
                                    &mut self.settings.extra_args,
                                    "--proxy socks5://127.0.0.1:1080   --limit-rate 2M",
                                    w,
                                    38.0,
                                    13.0,
                                    None,
                                );
                                ui.label(
                                    RichText::new(
                                        "Passed verbatim to yt-dlp after the preset arguments.",
                                    )
                                    .font(font(Weight::Reg, 12.0))
                                    .color(theme::TEXT_3),
                                );
                                ui.add_space(2.0);
                                let args = if preset == Preset::Custom {
                                    format!("-f {}", self.settings.custom_format.trim())
                                } else {
                                    preset.ytdlp_args().join(" ")
                                };
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("Preset resolves to:  {args}"))
                                            .font(font(Weight::Mono, 11.0))
                                            .color(theme::TEXT_3),
                                    )
                                    .wrap(),
                                );
                            });
                        }

                        // ----------------------------------------- info strip
                        ui.add_space(30.0);
                        let col_w = (maxw - 2.0) / 3.0;
                        let strip = egui::Frame::new()
                            .fill(theme::SURFACE)
                            .stroke(Stroke::new(1.0, theme::HAIRLINE))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.horizontal(|ui| {
                                    // destination
                                    strip_col(ui, col_w, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(field_label("DESTINATION"));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if widgets::ghost_button(
                                                        ui,
                                                        "Open",
                                                        Some(Icon::ChevronRight),
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        open_folder = true;
                                                    }
                                                });
                                            });
                                            ui.add(
                                                Label::new(
                                                    RichText::new(&dest_short)
                                                        .font(font(Weight::Med, 13.5))
                                                        .color(theme::TEXT),
                                                )
                                                .truncate(),
                                            );
                                            ui.label(
                                                RichText::new("Per-playlist folders, singles at root")
                                                    .font(font(Weight::Reg, 12.0))
                                                    .color(theme::TEXT_3),
                                            );
                                        });

                                    // engine
                                    strip_col(ui, col_w, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(field_label("ENGINE"));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    let label = if ytdlp_ok && ffmpeg_ok {
                                                        "Manage"
                                                    } else {
                                                        "Set up"
                                                    };
                                                    if widgets::ghost_button(
                                                        ui,
                                                        label,
                                                        Some(Icon::ChevronRight),
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        go_settings = true;
                                                    }
                                                });
                                            });
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 14.0;
                                                status_inline(ui, "yt-dlp", ytdlp_ok);
                                                status_inline(ui, "FFmpeg", ffmpeg_ok);
                                            });
                                            if let Some(p) = &provisioning {
                                                let (caption, _) = p.caption();
                                                ui.label(
                                                    RichText::new(caption)
                                                        .font(font(Weight::Reg, 12.0))
                                                        .color(theme::INFO),
                                                );
                                            } else {
                                                ui.label(
                                                    RichText::new(if ytdlp_ok && ffmpeg_ok {
                                                        "Ready to download"
                                                    } else {
                                                        "Binaries missing — open Settings"
                                                    })
                                                    .font(font(Weight::Reg, 12.0))
                                                    .color(if ytdlp_ok && ffmpeg_ok {
                                                        theme::TEXT_3
                                                    } else {
                                                        theme::WARN
                                                    }),
                                                );
                                            }
                                        });

                                    // queue
                                    let queue_headline = if running_jobs > 0 {
                                        format!("{running_jobs} downloading")
                                    } else if pending_jobs > 0 {
                                        format!("{pending_jobs} queued")
                                    } else {
                                        "Idle".to_owned()
                                    };
                                    let queue_sub = if done_jobs + failed_jobs > 0 {
                                        let mut parts = Vec::new();
                                        if done_jobs > 0 {
                                            parts.push(format!("{done_jobs} done"));
                                        }
                                        if failed_jobs > 0 {
                                            parts.push(format!("{failed_jobs} failed"));
                                        }
                                        format!("{} · up to {concurrency} parallel", parts.join(" · "))
                                    } else {
                                        format!("Up to {concurrency} parallel downloads")
                                    };
                                    strip_col(ui, col_w, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(field_label("QUEUE"));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if widgets::ghost_button(
                                                        ui,
                                                        "Open",
                                                        Some(Icon::ChevronRight),
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        go_downloads = true;
                                                    }
                                                });
                                            });
                                            ui.label(
                                                RichText::new(queue_headline)
                                                    .font(font(Weight::Med, 13.5))
                                                    .color(theme::TEXT),
                                            );
                                            ui.label(
                                                RichText::new(queue_sub)
                                                    .font(font(Weight::Reg, 12.0))
                                                    .color(theme::TEXT_3),
                                            );
                                        });
                                });
                            });

                        let r = strip.response.rect;
                        for i in 1..3 {
                            let x = r.left() + 1.0 + col_w * i as f32;
                            ui.painter().line_segment(
                                [egui::pos2(x, r.top() + 14.0), egui::pos2(x, r.bottom() - 14.0)],
                                Stroke::new(1.0, theme::HAIRLINE),
                            );
                        }
                        ui.add_space(22.0);
                    });
                    ui.add_space(pad);
                });
            });

        if self.settings != settings_before {
            self.schedule_save(ui.ctx());
        }
        if submitted {
            self.submit_url(ui.ctx());
        }
        if open_folder {
            let _ = kinet_core::paths::reveal_in_explorer(&self.settings.download_root_path());
        }
        if go_settings {
            self.screen = Screen::Settings;
        }
        if go_downloads {
            self.screen = Screen::Downloads;
        }
    }

    /// Entry point for the hero URL bar: validate, then probe and queue.
    pub(crate) fn submit_url(&mut self, ctx: &egui::Context) {
        if self.probing.is_some() {
            return;
        }
        let url = self.url.trim().to_owned();
        if url.is_empty() {
            self.toast(ToastKind::Warn, "Paste a YouTube link first");
            return;
        }
        if !crate::app::is_youtube_url(&url) {
            self.toast(ToastKind::Error, "That doesn't look like a YouTube link");
            return;
        }
        self.start_probe(url, ctx);
    }
}
