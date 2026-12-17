//! Downloads screen: live queue with per-item progress, speed, ETA and
//! pause / resume / cancel / retry / open controls.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Label, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};
use kinet_core::probe::format_duration;
use kinet_core::queue::{JobId, JobStage, JobStatus, JobView};
use kinet_core::ytdlp::{format_bytes, format_eta, format_speed};

use crate::app::{KinetApp, Screen, ToastKind};
use crate::screens::Column;
use crate::theme::{self, font, Weight};
use crate::widgets::{self, Icon};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobAction {
    Pause,
    Resume,
    Cancel,
    Retry,
    Remove,
}

fn status_color(status: JobStatus) -> Color32 {
    match status {
        JobStatus::Running => theme::ACCENT,
        JobStatus::Queued => theme::TEXT_2,
        JobStatus::Pausing | JobStatus::Paused => theme::WARN,
        JobStatus::Canceling | JobStatus::Canceled => theme::TEXT_3,
        JobStatus::Done => theme::SUCCESS,
        JobStatus::Failed => theme::DANGER,
    }
}

fn bar_color(job: &JobView) -> Color32 {
    match job.status {
        JobStatus::Running if job.stage == JobStage::Processing => theme::INFO,
        JobStatus::Running => theme::ACCENT,
        JobStatus::Pausing | JobStatus::Paused => theme::WARN,
        JobStatus::Done => theme::SUCCESS,
        JobStatus::Failed => theme::DANGER,
        _ => theme::TEXT_3,
    }
}

fn fraction_of(job: &JobView) -> f32 {
    match job.status {
        JobStatus::Done => 1.0,
        JobStatus::Canceled => 0.0,
        _ => job.fraction(),
    }
}

fn percent_text(job: &JobView) -> Option<String> {
    match job.status {
        JobStatus::Done => Some("100%".to_owned()),
        JobStatus::Queued | JobStatus::Canceled => None,
        JobStatus::Running if job.stage == JobStage::Preparing => job
            .total
            .filter(|t| *t > 0 && job.downloaded > 0)
            .map(|_| format!("{}%", (job.fraction() * 100.0).round() as u32)),
        JobStatus::Running if job.stage == JobStage::Processing => Some("100%".to_owned()),
        _ => job
            .total
            .filter(|t| *t > 0)
            .map(|_| format!("{}%", (job.fraction() * 100.0).round() as u32)),
    }
}

fn detail_text(job: &JobView) -> (String, Color32) {
    match job.status {
        JobStatus::Queued => ("Waiting for a free slot".to_owned(), theme::TEXT_3),
        JobStatus::Paused => {
            let text = match percent_text(job) {
                Some(pct) => format!("Paused at {pct} — resume picks up where it stopped"),
                None => "Paused".to_owned(),
            };
            (text, theme::WARN)
        }
        JobStatus::Pausing => ("Stopping the download process…".to_owned(), theme::WARN),
        JobStatus::Canceling => ("Stopping and cleaning up partial files…".to_owned(), theme::TEXT_2),
        JobStatus::Canceled => ("Canceled — partial files removed".to_owned(), theme::TEXT_3),
        JobStatus::Done => match &job.output_path {
            Some(p) => (format!("Saved to {}", p.display()), theme::TEXT_3),
            None => ("Finished".to_owned(), theme::TEXT_3),
        },
        JobStatus::Failed => (
            job.error
                .clone()
                .unwrap_or_else(|| "yt-dlp exited unexpectedly".to_owned()),
            theme::DANGER,
        ),
        JobStatus::Running => match job.stage {
            JobStage::Preparing if job.downloaded > 0 => (
                format!("Resuming from {}…", format_bytes(job.downloaded)),
                theme::TEXT_2,
            ),
            JobStage::Preparing => ("Preparing formats…".to_owned(), theme::TEXT_2),
            JobStage::Processing => ("Muxing and embedding with FFmpeg…".to_owned(), theme::TEXT_2),
            JobStage::Downloading => {
                let mut parts = Vec::new();
                match job.total {
                    Some(t) if t > 0 => {
                        parts.push(format!("{} / {}", format_bytes(job.downloaded), format_bytes(t)));
                    }
                    _ => parts.push(format_bytes(job.downloaded)),
                }
                if let Some(speed) = job.speed.filter(|s| *s > 0.0) {
                    parts.push(format_speed(speed));
                }
                if let Some(eta) = job.eta {
                    parts.push(format!("ETA {}", format_eta(eta)));
                }
                (parts.join("  ·  "), theme::TEXT_2)
            }
        },
    }
}

fn meta_text(job: &JobView) -> String {
    let mut parts = Vec::new();
    parts.push(job.spec.preset.label().to_owned());
    if let Some(ch) = &job.spec.channel {
        if !ch.trim().is_empty() {
            parts.push(ch.clone());
        }
    }
    if let Some(pl) = &job.spec.playlist {
        parts.push(format!("in {pl}"));
    }
    if let Some(d) = job.spec.duration {
        if d > 0.0 {
            parts.push(format_duration(d));
        }
    }
    parts.join("  ·  ")
}

fn tag_width(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font(Weight::MonoMed, 10.5), theme::TEXT)
        .size()
        .x
        + 16.0
}

fn paint_bar(painter: &egui::Painter, rect: Rect, fraction: f32, color: Color32) {
    let radius = rect.height() * 0.5;
    painter.rect_filled(rect, radius, Color32::from_rgb(0x23, 0x27, 0x2E));
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * frac).max(rect.height()).min(rect.width()));
        painter.rect_filled(fill, radius, color);
    }
}

fn progress_row(ui: &mut Ui, width: f32, fraction: f32, color: Color32, pct: Option<&str>) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::hover());
    let p = ui.painter();
    let pct_galley = pct.map(|text| {
        let g = p.layout_no_wrap(text.to_owned(), font(Weight::MonoMed, 11.0), theme::TEXT_2);
        let pos = Pos2::new(row.right() - g.size().x, row.center().y - g.size().y * 0.5);
        p.galley(pos, g.clone(), theme::TEXT_2);
        g
    });
    let reserved = pct_galley.map(|g| g.size().x + 10.0).unwrap_or(0.0);
    let bar_w = (width - reserved).max(30.0);
    let bar = Rect::from_min_size(
        Pos2::new(row.left(), row.center().y - 3.0),
        Vec2::new(bar_w, 6.0),
    );
    paint_bar(ui.painter(), bar, fraction, color);
}

pub(crate) fn thumbnail(ui: &mut Ui, url: Option<&str>, audio: bool, w: f32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, Color32::from_rgb(0x1B, 0x1E, 0x24));
    widgets::paint_icon(
        p,
        Rect::from_center_size(rect.center(), Vec2::splat(18.0)),
        if audio { Icon::Audio } else { Icon::Video },
        theme::TEXT_3,
        1.5,
    );
    if let Some(url) = url {
        ui.put(
            rect,
            egui::Image::new(url)
                .fit_to_exact_size(Vec2::new(w, h))
                .corner_radius(8.0)
                .alt_text(""),
        );
    }
}

fn controls(
    ui: &mut Ui,
    job: &JobView,
    action: &mut Option<(JobAction, JobId)>,
    open_path: &mut Option<PathBuf>,
    copy_path: &mut Option<PathBuf>,
) {
    let id = job.id;
    // NOTE: a fixed-height row is essential — right_to_left with Align::Center
    // would otherwise stretch to the scroll area's remaining height and center
    // the buttons halfway down the screen.
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            match job.status {
                JobStatus::Running | JobStatus::Queued => {
                    if widgets::icon_button(ui, Icon::Close, 30.0, true, true).clicked() {
                        *action = Some((JobAction::Cancel, id));
                    }
                    if widgets::icon_button(ui, Icon::Pause, 30.0, true, false).clicked() {
                        *action = Some((JobAction::Pause, id));
                    }
                }
                JobStatus::Pausing => {
                    widgets::icon_button(ui, Icon::Close, 30.0, false, true);
                    widgets::icon_button(ui, Icon::Pause, 30.0, false, false);
                }
                JobStatus::Paused => {
                    if widgets::icon_button(ui, Icon::Close, 30.0, true, true).clicked() {
                        *action = Some((JobAction::Cancel, id));
                    }
                    if widgets::icon_button(ui, Icon::Play, 30.0, true, false).clicked() {
                        *action = Some((JobAction::Resume, id));
                    }
                }
                JobStatus::Canceling => {
                    widgets::icon_button(ui, Icon::Close, 30.0, false, true);
                }
                JobStatus::Done => {
                    if job.output_path.is_some()
                        && widgets::icon_button(ui, Icon::Copy, 30.0, true, false).clicked()
                    {
                        *copy_path = job.output_path.clone();
                    }
                    if widgets::ghost_button(ui, "Open", Some(Icon::Folder), true).clicked() {
                        *open_path = job
                            .output_path
                            .clone()
                            .or_else(|| Some(job.spec.output_root.clone()));
                    }
                }
                JobStatus::Failed | JobStatus::Canceled => {
                    if widgets::icon_button(ui, Icon::Trash, 30.0, true, true).clicked() {
                        *action = Some((JobAction::Remove, id));
                    }
                    if widgets::ghost_button(ui, "Retry", Some(Icon::Refresh), true).clicked() {
                        *action = Some((JobAction::Retry, id));
                    }
                }
            }
        },
    );
}

fn job_card(
    ui: &mut Ui,
    job: &JobView,
    action: &mut Option<(JobAction, JobId)>,
    open_path: &mut Option<PathBuf>,
    copy_path: &mut Option<PathBuf>,
) {
    let failed = job.status == JobStatus::Failed;
    let frame = egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(
            1.0,
            if failed { theme::a(theme::DANGER, 0.35) } else { theme::HAIRLINE },
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14));
    frame.show(ui, |ui| {
        let inner_w = ui.available_width();
        let gap = 14.0;
        let ctrl_w = 124.0;
        let thumb_w = 104.0;
        let has_thumb = job.spec.thumbnail.is_some();
        let main_w = (inner_w - ctrl_w - gap - if has_thumb { thumb_w + gap } else { 0.0 }).max(180.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if has_thumb {
                thumbnail(
                    ui,
                    job.spec.thumbnail.as_deref(),
                    job.spec.preset.is_audio(),
                    thumb_w,
                    58.0,
                );
            }
            ui.vertical(|ui| {
                ui.set_width(main_w);
                ui.spacing_mut().item_spacing.y = 5.0;

                let tag_w = tag_width(ui, job.status.label());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new((main_w - tag_w - 6.0).max(60.0), 20.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(job.display_title())
                                        .font(font(Weight::Med, 14.5))
                                        .color(theme::TEXT),
                                )
                                .truncate(),
                            );
                        },
                    );
                    widgets::tag(ui, job.status.label(), status_color(job.status));
                });

                ui.add(
                    Label::new(
                        RichText::new(meta_text(job))
                            .font(font(Weight::Mono, 10.5))
                            .color(theme::TEXT_3),
                    )
                    .truncate(),
                );

                ui.add_space(2.0);
                progress_row(
                    ui,
                    main_w,
                    fraction_of(job),
                    bar_color(job),
                    percent_text(job).as_deref(),
                );

                let (detail, color) = detail_text(job);
                let detail_tip = detail.clone();
                ui.add(
                    Label::new(
                        RichText::new(detail)
                            .font(font(Weight::Reg, 12.0))
                            .color(color),
                    )
                    .truncate(),
                )
                .on_hover_text(detail_tip);
            });
            ui.vertical(|ui| {
                ui.set_width(ctrl_w);
                ui.with_layout(Layout::top_down(Align::RIGHT), |ui| {
                    controls(ui, job, action, open_path, copy_path);
                });
            });
        });
    });
}

impl KinetApp {
    pub(crate) fn screen_downloads(&mut self, ui: &mut Ui) {
        let jobs = self.jobs.clone();
        let col = Column::new(ui, 940.0);
        let maxw = col.max_w;
        let pad = col.pad;
        let concurrency = self.settings.concurrency;
        let dest = self.settings.download_root_path();

        let running = jobs
            .iter()
            .filter(|j| {
                matches!(
                    j.status,
                    JobStatus::Running
                        | JobStatus::Pausing
                        | JobStatus::Canceling
                )
            })
            .count();
        let waiting = jobs
            .iter()
            .filter(|j| j.status == JobStatus::Queued)
            .count();
        let paused = jobs
            .iter()
            .filter(|j| matches!(j.status, JobStatus::Paused | JobStatus::Pausing))
            .count();
        let done = jobs.iter().filter(|j| j.status == JobStatus::Done).count();
        let failed = jobs.iter().filter(|j| j.status == JobStatus::Failed).count();
        let canceled = jobs.iter().filter(|j| j.status == JobStatus::Canceled).count();
        let finished = jobs.iter().filter(|j| j.status.is_finished()).count();

        let subtitle = if jobs.is_empty() {
            format!("Nothing in the queue. Up to {concurrency} downloads run in parallel.")
        } else {
            let mut parts = Vec::new();
            if running > 0 {
                parts.push(format!("{running} active"));
            }
            if waiting > 0 {
                parts.push(format!("{waiting} waiting"));
            }
            if paused > 0 {
                parts.push(format!("{paused} paused"));
            }
            if done > 0 {
                parts.push(format!("{done} done"));
            }
            if failed > 0 {
                parts.push(format!("{failed} failed"));
            }
            if canceled > 0 {
                parts.push(format!("{canceled} canceled"));
            }
            format!("{}  ·  up to {concurrency} in parallel", parts.join("  ·  "))
        };

        let mut action: Option<(JobAction, JobId)> = None;
        let mut open_path: Option<PathBuf> = None;
        let mut copy_path: Option<PathBuf> = None;
        let mut clear_finished = false;
        let mut open_root = false;
        let mut go_home = false;

        ScrollArea::vertical()
            .id_salt("downloads-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(maxw);
                        ui.add_space(14.0);

                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 5.0;
                                ui.label(
                                    RichText::new("Downloads")
                                        .font(font(Weight::Semi, 26.0))
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    RichText::new(&subtitle)
                                        .font(font(Weight::Reg, 13.5))
                                        .color(theme::TEXT_2),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if finished > 0
                                    && widgets::ghost_button(
                                        ui,
                                        "Clear finished",
                                        Some(Icon::Trash),
                                        true,
                                    )
                                    .clicked()
                                {
                                    clear_finished = true;
                                }
                                if widgets::ghost_button(ui, "Folder", Some(Icon::Folder), true)
                                    .on_hover_text(dest.display().to_string())
                                    .clicked()
                                {
                                    open_root = true;
                                }
                            });
                        });

                        ui.add_space(24.0);
                        widgets::section_label(
                            ui,
                            &format!("{:02}", jobs.len()),
                            if jobs.len() == 1 { "ITEM" } else { "ITEMS" },
                        );

                        if jobs.is_empty() {
                            ui.add_space(30.0);
                            ui.vertical_centered(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                                let p = ui.painter();
                                p.rect_filled(r, 14.0, theme::SURFACE_HI);
                                p.rect_stroke(
                                    r,
                                    14.0,
                                    Stroke::new(1.0, theme::HAIRLINE),
                                    egui::StrokeKind::Inside,
                                );
                                widgets::paint_icon(
                                    p,
                                    Rect::from_center_size(r.center(), Vec2::splat(24.0)),
                                    Icon::Download,
                                    theme::TEXT_2,
                                    1.8,
                                );
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new("Nothing queued yet")
                                        .font(font(Weight::Semi, 18.0))
                                        .color(theme::TEXT),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(
                                        "Paste a YouTube link on Home. It lands here with live speed, ETA and per-item controls.",
                                    )
                                    .font(font(Weight::Reg, 13.0))
                                    .color(theme::TEXT_2),
                                );
                                ui.add_space(12.0);
                                if widgets::ghost_button(
                                    ui,
                                    "Go to Home",
                                    Some(Icon::ChevronRight),
                                    true,
                                )
                                .clicked()
                                {
                                    go_home = true;
                                }
                            });
                        } else {
                            ui.add_space(12.0);
                            for job in &jobs {
                                job_card(ui, job, &mut action, &mut open_path, &mut copy_path);
                                ui.add_space(10.0);
                            }
                        }
                        ui.add_space(20.0);
                    });
                    ui.add_space(pad);
                });
            });

        if let Some((act, id)) = action {
            match act {
                JobAction::Pause => self.manager.pause(id),
                JobAction::Resume => self.manager.resume(id),
                JobAction::Cancel => self.manager.cancel(id),
                JobAction::Retry => self.manager.retry(id),
                JobAction::Remove => self.manager.remove(id),
            }
            self.jobs = self.manager.snapshot();
            ui.ctx().request_repaint();
        }
        if clear_finished {
            self.manager.clear_finished();
            self.jobs = self.manager.snapshot();
            ui.ctx().request_repaint();
        }
        if let Some(path) = open_path {
            if path.exists() {
                let _ = kinet_core::paths::reveal_in_explorer(&path);
            } else {
                self.toast(
                    ToastKind::Warn,
                    "That file has moved from its saved location",
                );
            }
        }
        if let Some(path) = copy_path {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if cb.set_text(path.display().to_string()).is_ok() {
                    self.toast(ToastKind::Success, "File path copied");
                }
            }
        }
        if open_root {
            let _ = std::fs::create_dir_all(&dest);
            let _ = kinet_core::paths::open_path(&dest);
        }
        if go_home {
            self.screen = Screen::Home;
        }
    }
}
