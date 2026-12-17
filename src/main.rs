// ActionCraft: turn reference pictures into articulated, print-ready
// 5.5-inch (140 mm) action figures for resin and filament 3D printing.
// Copyright (C) 2026 ActionCraft contributors. Licensed under GPL-3.0-or-later.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anatomy;
mod app;
mod articulation;
mod autoseg;
mod bench;
mod contain;
mod formats;
mod learn;
mod draw_cut;
mod vision;
mod blender;
mod icon;
mod gpu;
mod icons;
mod manual;
mod brain;
mod brain_ui;
mod references;
mod scan_ui;
mod separate_ui;
mod sheet;
mod shells_ui;
mod mesh;
mod precision_ui;
mod render;
mod settings;
mod template_ui;
mod templates;
mod tabs;
mod ui;
mod xform;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--bench") {
        bench::run();
        return Ok(());
    }
    let mut screenshot: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" && i + 1 < args.len() {
            screenshot = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        }
        i += 1;
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ActionCraft")
        .with_icon(std::sync::Arc::new(icon::icon_data()))
        // Linux: Wayland desktops ignore window icons and take it from actioncraft.desktop,
        // matched by this id (and StartupWMClass=actioncraft on X11)
        .with_app_id("actioncraft")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1100.0, 680.0]);
    if screenshot.is_some() {
        // Open quietly for automated checks: no focus, and behind other windows on Windows.
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    let result = eframe::run_native("ActionCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot)))));
    // Don't leave AI downloads running in the background after the window closes: they'd hold the
    // download locks. The next Resume carries on from the part-downloaded files.
    brain::stop_all_helpers();
    result
}
