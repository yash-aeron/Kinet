#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod screens;
mod theme;
mod widgets;

use std::sync::Arc;

use eframe::egui;

fn app_icon() -> Arc<egui::IconData> {
    // 64×64 rounded square with the violet→cyan gradient and a white chevron.
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let fx = x as f32 / (n - 1) as f32;
            let fy = y as f32 / (n - 1) as f32;
            // Signed distance to a rounded square (radius 16).
            let r = 16.0_f32;
            let px = (x as f32 - 31.5).abs() - (32.0 - r);
            let py = (y as f32 - 31.5).abs() - (32.0 - r);
            let dist = (px.max(0.0).powi(2) + py.max(0.0).powi(2)).sqrt() + px.max(py).min(0.0) - r;
            let alpha = (0.5 - dist / 2.0).clamp(0.0, 1.0);
            let t = (fx * 0.55 + fy * 0.45).clamp(0.0, 1.0);
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            let mut cr = lerp(0x8B as f32, 0x22 as f32);
            let mut cg = lerp(0x5C as f32, 0xD3 as f32);
            let mut cb = lerp(0xF6 as f32, 0xEE as f32);

            // White download glyph: shaft + chevron + baseline in normalized space.
            let gx = (x as f32 - 31.5) / 32.0;
            let gy = (y as f32 - 31.5) / 32.0;
            let mut glyph = 0.0_f32;
            let shaft = gx.abs() < 0.07 && (-0.42..0.1).contains(&gy);
            let head = gy >= 0.02 && gy <= 0.36 && gx.abs() <= (0.36 - gy) * 0.95;
            let base = gx.abs() < 0.34 && (gy - 0.5).abs() < 0.055;
            if shaft || head || base {
                glyph = 1.0;
            }
            cr = cr + (255.0 - cr) * glyph;
            cg = cg + (255.0 - cg) * glyph;
            cb = cb + (255.0 - cb) * glyph;

            let a = (alpha * 255.0) as u8;
            let idx = (y * n + x) * 4;
            rgba[idx] = (cr * alpha) as u8;
            rgba[idx + 1] = (cg * alpha) as u8;
            rgba[idx + 2] = (cb * alpha) as u8;
            rgba[idx + 3] = a;
        }
    }
    Arc::new(egui::IconData {
        rgba,
        width: n as u32,
        height: n as u32,
    })
}

fn main() -> eframe::Result {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("kinet=info,kinet_core=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 840.0])
            .with_min_inner_size([1000.0, 680.0])
            .with_decorations(false)
            .with_transparent(false)
            .with_title("Kinet")
            .with_icon(app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Kinet",
        options,
        Box::new(|cc| Ok(Box::new(app::KinetApp::new(cc)))),
    )
}
