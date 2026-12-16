//! Settings screen: flat sections separated by hairlines, no boxed cards.

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use kinet_core::presets::Preset;
use kinet_core::settings::CookieSource;

use crate::app::KinetApp;
use crate::screens::{field_label, Column};
use crate::theme::{self, font, Weight};
use crate::widgets::{self, Icon};

fn hairline(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::HAIRLINE);
}

fn next_section(ui: &mut Ui) {
    ui.add_space(22.0);
    hairline(ui);
    ui.add_space(20.0);
}

fn helper(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(font(Weight::Reg, 12.0))
                .color(theme::TEXT_3),
        )
        .wrap(),
    );
}

/// Title + description on the left, switch on the right.
fn toggle_row(ui: &mut Ui, title: &str, desc: &str, value: &mut bool) {
    ui.horizontal(|ui| {
        let tw = (ui.available_width() - 56.0).max(140.0);
        ui.allocate_ui_with_layout(Vec2::new(tw, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(title)
                    .font(font(Weight::Med, 14.0))
                    .color(theme::TEXT),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(desc)
                        .font(font(Weight::Reg, 12.5))
                        .color(theme::TEXT_2),
                )
                .wrap(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            widgets::toggle(ui, value);
        });
    });
}

fn engine_row(ui: &mut Ui, name: &str, path: Option<&std::path::Path>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (slot, _) = ui.allocate_exact_size(Vec2::new(10.0, 34.0), Sense::hover());
        let cy = slot.center().y;
        match path {
            Some(_) => {
                ui.painter().circle_filled(egui::pos2(slot.center().x, cy), 4.0, theme::SUCCESS);
            }
            None => {
                ui.painter()
                    .circle_stroke(egui::pos2(slot.center().x, cy), 4.0, Stroke::new(1.5, theme::WARN));
            }
        }
        let tw = (ui.available_width() - 84.0).max(120.0);
        ui.allocate_ui_with_layout(Vec2::new(tw, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(name)
                    .font(font(Weight::Med, 14.0))
                    .color(theme::TEXT),
            );
            let sub = match path {
                Some(p) => p.display().to_string(),
                None => "Not found in Kinet's bin folder or on PATH".to_owned(),
            };
            ui.add(
                egui::Label::new(
                    RichText::new(sub)
                        .font(font(Weight::Mono, 11.0))
                        .color(theme::TEXT_3),
                )
                .truncate(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| match path {
            Some(_) => {
                widgets::tag(ui, "READY", theme::SUCCESS);
            }
            None => {
                widgets::tag(ui, "MISSING", theme::WARN);
            }
        });
    });
}

impl KinetApp {
    pub(crate) fn screen_settings(&mut self, ui: &mut Ui) {
        let before = self.settings.clone();
        let col = Column::new(ui, 760.0);
        let maxw = col.max_w;
        let pad = col.pad;
        let mut browse = false;
        let mut open_folder = false;

        let ytdlp = self.engine.yt_dlp.clone();
        let ffmpeg = self.engine.ffmpeg.clone();
        let provisioning = self.engine.provisioning.clone();
        let engine_ready = ytdlp.is_some() && ffmpeg.is_some();
        let mut provision = false;
        let mut recheck = false;
        let mut open_bin = false;

        ScrollArea::vertical()
            .id_salt("settings-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(maxw);
                        ui.add_space(14.0);
                        widgets::screen_header(
                            ui,
                            "Settings",
                            "Where files land, how they're named, and how the engine behaves.",
                        );

                        // ------------------------------------------ downloads
                        ui.add_space(26.0);
                        widgets::section_label(ui, "01", "DOWNLOADS");
                        ui.add_space(14.0);
                        ui.label(field_label("DOWNLOAD FOLDER"));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let bw = widgets::ghost_button_width(ui, "Browse…", Some(Icon::Folder));
                            let ow = widgets::ghost_button_width(ui, "Open", Some(Icon::External));
                            let input_w =
                                (ui.available_width() - bw - ow - 16.0).max(160.0);
                            widgets::text_input(
                                ui,
                                "set-root",
                                &mut self.settings.download_root,
                                "C:\\Users\\you\\Downloads\\Kinet",
                                input_w,
                                38.0,
                                13.5,
                                Some(Icon::Folder),
                            );
                            if widgets::ghost_button(ui, "Browse…", Some(Icon::Folder), true).clicked() {
                                browse = true;
                            }
                            if widgets::ghost_button(ui, "Open", Some(Icon::External), true).clicked() {
                                open_folder = true;
                            }
                        });

                        ui.add_space(16.0);
                        ui.label(field_label("FILENAME TEMPLATE"));
                        ui.add_space(4.0);
                        let w = ui.available_width();
                        widgets::text_input(
                            ui,
                            "set-template",
                            &mut self.settings.template,
                            "{playlist}/{title} [{id}].{ext}",
                            w,
                            38.0,
                            13.5,
                            None,
                        );
                        ui.add_space(5.0);
                        helper(
                            ui,
                            "Placeholders: {playlist} {channel} {title} {id} {index} {ext}. The {playlist} segment is dropped for single videos.",
                        );

                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            let tw = (ui.available_width() - 130.0).max(140.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(tw, 36.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.label(
                                        RichText::new("Parallel downloads")
                                            .font(font(Weight::Med, 14.0))
                                            .color(theme::TEXT),
                                    );
                                    ui.label(
                                        RichText::new("Files fetched at the same time (1–8)")
                                            .font(font(Weight::Reg, 12.5))
                                            .color(theme::TEXT_2),
                                    );
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if widgets::icon_button(ui, Icon::Plus, 30.0, true, false).clicked() {
                                    self.settings.concurrency = (self.settings.concurrency + 1).min(8);
                                }
                                ui.allocate_ui_with_layout(
                                    Vec2::new(28.0, 30.0),
                                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                                    |ui| {
                                        ui.label(
                                            RichText::new(self.settings.concurrency.to_string())
                                                .font(font(Weight::MonoMed, 14.0))
                                                .color(theme::TEXT),
                                        );
                                    },
                                );
                                if widgets::icon_button(ui, Icon::Minus, 30.0, true, false).clicked() {
                                    self.settings.concurrency =
                                        self.settings.concurrency.saturating_sub(1).max(1);
                                }
                            });
                        });

                        // ---------------------------------------------- format
                        next_section(ui);
                        widgets::section_label(ui, "02", "FORMAT");
                        ui.add_space(14.0);
                        ui.label(field_label("DEFAULT PRESET"));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for p in Preset::ALL {
                                let icon = p.is_audio().then_some(Icon::Audio);
                                if widgets::chip(
                                    ui,
                                    p.label(),
                                    icon,
                                    self.settings.default_preset == p,
                                )
                                .clicked()
                                {
                                    self.settings.default_preset = p;
                                }
                            }
                        });

                        ui.add_space(16.0);
                        ui.label(field_label("CUSTOM FORMAT SELECTOR  ·  -f"));
                        ui.add_space(4.0);
                        let w = (ui.available_width() * 0.78).max(300.0);
                        widgets::text_input(
                            ui,
                            "set-custom-format",
                            &mut self.settings.custom_format,
                            "bestvideo[height<=1080]+bestaudio / 137+140",
                            w,
                            38.0,
                            13.0,
                            None,
                        );

                        ui.add_space(16.0);
                        ui.label(field_label("EXTRA YT-DLP ARGUMENTS"));
                        ui.add_space(4.0);
                        let w = ui.available_width();
                        widgets::text_input(
                            ui,
                            "set-extra-args",
                            &mut self.settings.extra_args,
                            "--proxy socks5://127.0.0.1:1080   --limit-rate 2M",
                            w,
                            38.0,
                            13.0,
                            None,
                        );
                        ui.add_space(5.0);
                        helper(
                            ui,
                            "Appended verbatim to every yt-dlp invocation, after the preset arguments.",
                        );

                        // ------------------------------------ post-processing
                        next_section(ui);
                        widgets::section_label(ui, "03", "POST-PROCESSING");
                        ui.add_space(14.0);
                        toggle_row(
                            ui,
                            "Embed subtitles",
                            "Mux subtitles into video files. yt-dlp also writes them alongside.",
                            &mut self.settings.embed_subs,
                        );
                        if self.settings.embed_subs {
                            ui.add_space(10.0);
                            ui.label(field_label("SUBTITLE LANGUAGES"));
                            ui.add_space(4.0);
                            let w = (ui.available_width() * 0.5).max(240.0);
                            widgets::text_input(
                                ui,
                                "set-sub-langs",
                                &mut self.settings.subtitle_langs,
                                "en.*,en",
                                w,
                                36.0,
                                13.0,
                                None,
                            );
                            ui.add_space(4.0);
                            helper(ui, "Comma-separated yt-dlp language list, e.g. en.*,en,de.");
                        }
                        ui.add_space(14.0);
                        hairline(ui);
                        ui.add_space(14.0);
                        toggle_row(
                            ui,
                            "Embed thumbnail",
                            "Cover art for audio files, poster frame for video.",
                            &mut self.settings.embed_thumbnail,
                        );
                        ui.add_space(14.0);
                        hairline(ui);
                        ui.add_space(14.0);
                        toggle_row(
                            ui,
                            "Write metadata tags",
                            "Title, artist, album and upload date into the file.",
                            &mut self.settings.embed_metadata,
                        );
                        ui.add_space(14.0);
                        hairline(ui);
                        ui.add_space(14.0);
                        toggle_row(
                            ui,
                            "SponsorBlock",
                            "Mark sponsored and self-promo segments via yt-dlp's SponsorBlock integration.",
                            &mut self.settings.sponsorblock,
                        );

                        // ---------------------------------------------- access
                        next_section(ui);
                        widgets::section_label(ui, "04", "ACCESS");
                        ui.add_space(14.0);
                        ui.label(field_label("COOKIES FROM BROWSER"));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for c in CookieSource::ALL {
                                if widgets::chip(
                                    ui,
                                    c.label(),
                                    None,
                                    self.settings.cookies_browser == c,
                                )
                                .clicked()
                                {
                                    self.settings.cookies_browser = c;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        helper(
                            ui,
                            "Used for age-restricted, private or members-only videos. yt-dlp reads the browser's cookie database directly — close the browser if decryption fails.",
                        );

                        // ---------------------------------------------- engine
                        next_section(ui);
                        widgets::section_label(ui, "05", "ENGINE");
                        ui.add_space(14.0);
                        engine_row(ui, "yt-dlp", ytdlp.as_deref());
                        ui.add_space(12.0);
                        hairline(ui);
                        ui.add_space(12.0);
                        engine_row(ui, "FFmpeg", ffmpeg.as_deref());
                        ui.add_space(12.0);
                        if let Some(p) = &provisioning {
                            let (caption, frac) = p.caption();
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 6.0),
                                Sense::hover(),
                            );
                            theme::paint_progress_bar(ui.painter(), rect, frac);
                            ui.add_space(6.0);
                            let bytes = match p.total {
                                Some(total) if total > 0 && !p.verifying => format!(
                                    "{} of {}",
                                    kinet_core::ytdlp::format_bytes(p.downloaded),
                                    kinet_core::ytdlp::format_bytes(total)
                                ),
                                _ if p.verifying => "Checking the SHA-256 digest before install".to_owned(),
                                _ => kinet_core::ytdlp::format_bytes(p.downloaded),
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(caption)
                                        .font(font(Weight::Med, 13.0))
                                        .color(theme::TEXT),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(bytes)
                                            .font(font(Weight::Mono, 11.0))
                                            .color(theme::TEXT_3),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                            helper(
                                ui,
                                "Downloading straight from the official GitHub release into %APPDATA%\\Kinet\\bin. You can keep using the app — the engine strip updates live.",
                            );
                        } else {
                            helper(
                                ui,
                                if engine_ready {
                                    "The engine is ready. Kinet keeps its own checksum-verified yt-dlp in %APPDATA%\\Kinet\\bin and uses FFmpeg from there or from PATH."
                                } else {
                                    "Kinet fetches yt-dlp from its official GitHub release, verifies the published SHA-256 digest, and installs it into %APPDATA%\\Kinet\\bin. FFmpeg is added too if no copy is on PATH."
                                },
                            );
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if !engine_ready {
                                    if widgets::primary_button(ui, "Install engine", Some(Icon::Download), true).clicked() {
                                        provision = true;
                                    }
                                }
                                if widgets::ghost_button(ui, "Re-check", Some(Icon::Refresh), !engine_ready).clicked() {
                                    recheck = true;
                                }
                                if widgets::ghost_button(ui, "Open bin folder", Some(Icon::Folder), true).clicked() {
                                    open_bin = true;
                                }
                            });
                        }

                        // ------------------------------------------- behaviour
                        next_section(ui);
                        widgets::section_label(ui, "06", "BEHAVIOUR");
                        ui.add_space(14.0);
                        toggle_row(
                            ui,
                            "Clipboard auto-detect",
                            "Fill the URL bar whenever a YouTube link is copied.",
                            &mut self.settings.clipboard_watch,
                        );

                        // ----------------------------------------------- about
                        next_section(ui);
                        widgets::section_label(ui, "07", "ABOUT");
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Kinet")
                                    .font(font(Weight::Semi, 14.0))
                                    .color(theme::TEXT),
                            );
                            widgets::tag(ui, concat!("v", env!("CARGO_PKG_VERSION")), theme::TEXT_2);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("MIT licensed · Rust + egui · no browser under the hood")
                                        .font(font(Weight::Reg, 12.0))
                                        .color(theme::TEXT_3),
                                );
                            });
                        });
                        ui.add_space(24.0);
                    });
                    ui.add_space(pad);
                });
            });

        if browse {
            let start = self.settings.download_root_path();
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Choose download folder")
                .set_directory(&start)
                .pick_folder()
            {
                self.settings.download_root = dir.to_string_lossy().into_owned();
            }
        }
        if open_folder {
            let _ = kinet_core::paths::reveal_in_explorer(&self.settings.download_root_path());
        }
        if provision {
            self.start_provisioning(ui.ctx());
        }
        if recheck {
            self.engine.refresh();
            if self.engine.ready() {
                self.toast(crate::app::ToastKind::Success, "Engine binaries found");
            } else {
                self.toast(crate::app::ToastKind::Warn, "Engine still incomplete — install it to continue");
            }
        }
        if open_bin {
            let _ = kinet_core::paths::open_path(&kinet_core::paths::bin_dir());
        }

        if self.settings != before {
            self.settings.concurrency = self.settings.concurrency.clamp(1, 8);
            self.preset = self.settings.default_preset;
            self.schedule_save(ui.ctx());
        }
    }
}
