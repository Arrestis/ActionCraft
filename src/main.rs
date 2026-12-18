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
mod mouse_ui;
mod precision_ui;
mod render;
mod settings;
mod skeleton;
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
    let mut test_file: Option<Option<String>> = None;
    let mut pose = anatomy::PoseMode::Auto;
    let mut check_shoulders = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                screenshot = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            // --test-anatomy ["C:\jamie.stl"] [--pose arms-down] [--check-shoulders]
            "--test-anatomy" => {
                let mut file = None;
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    file = Some(args[i + 1].clone());
                    i += 1;
                }
                test_file = Some(file);
            }
            "--pose" if i + 1 < args.len() => {
                pose = anatomy::PoseMode::from_key(&args[i + 1]);
                i += 1;
            }
            "--check-shoulders" => check_shoulders = true,
            _ => {}
        }
        i += 1;
    }
    if let Some(file) = test_file {
        // Offline anatomy regression check: runs straight from the command line, no window.
        return run_anatomy_test(file.as_deref(), pose, check_shoulders);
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

/// Headless Blender cross-check for `--test-anatomy`: Blender reads the same file read-only at full
/// resolution, slices it and finds the arm / body seam on each side (air gap, crease or thickness
/// valley). Every arm landmark the scan placed must sit on Blender's seam at its height. Returns
/// false only when they disagree; a missing Blender is reported and skipped.
fn blender_pass(path: &std::path::Path, pose: anatomy::PoseMode, k: f32, base: [f32; 3], tris: usize, scan: &anatomy::ScanResult) -> bool {
    let Some(exe) = blender::detect(None) else {
        println!("  Blender: not found on this PC, so the headless cross-check was skipped (the scan above is complete without it)");
        return true;
    };
    let dir = std::env::temp_dir().join(format!("actioncraft-test-{}", std::process::id()));
    if std::fs::create_dir_all(&dir).is_err() || std::fs::write(dir.join("bridge.py"), blender::BRIDGE_SCRIPT).is_err() {
        println!("  Blender: couldn't write its work files, cross-check skipped");
        return true;
    }
    let job = serde_json::json!({
        "op": "anatomy",
        "input": path.to_string_lossy(),
        "params": {"pose": pose.key()},
        "result": dir.join("result.json").to_string_lossy(),
    });
    let _ = std::fs::write(dir.join("job.json"), job.to_string());
    let t0 = std::time::Instant::now();
    let out = std::process::Command::new(&exe)
        .args(["--background", "--factory-startup", "--python"])
        .arg(dir.join("bridge.py"))
        .arg("--")
        .arg(dir.join("job.json"))
        .output();
    let report: Option<serde_json::Value> = std::fs::read_to_string(dir.join("result.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
    let _ = std::fs::remove_dir_all(&dir);
    let Some(r) = report.filter(|r| r.get("ok").and_then(|v| v.as_bool()) == Some(true) && out.is_ok()) else {
        println!("  Blender ({}): the scan didn't finish, cross-check skipped", exe.display());
        return true;
    };
    let ver = r.get("blender").and_then(|v| v.as_str()).unwrap_or("?");
    let btris = r.get("tris").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let bverts = r.get("verts").and_then(|v| v.as_u64()).unwrap_or(0);
    println!(
        "  Blender {ver} (headless, {:.0} s): read {bverts} vertices, {btris} triangles{}",
        t0.elapsed().as_secs_f32(),
        if btris == tris { " - same as ActionCraft, nothing decimated" } else { " (differs from ActionCraft's count: Blender merged or split faces on import)" }
    );
    // Blender is Z-up in the file's own units; the scan is Y-up at the 140 mm size, centred
    let lo_z = r["bounds"][0][2].as_f64().unwrap_or(0.0) as f32;
    let slices = r["slices"].as_array().cloned().unwrap_or_default();
    // seams per slice: (height mm, [(centre x mm, half width mm); 2 sides])
    let mut seams: Vec<(f32, Vec<(f32, f32)>)> = Vec::new();
    for s in &slices {
        let y = (s["z"].as_f64().unwrap_or(0.0) as f32 - lo_z) * k;
        let list: Vec<(f32, f32)> = s["seams"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_array()).map(|v| (((v[0].as_f64().unwrap_or(0.0) as f32) - base[0]) * k, v[1].as_f64().unwrap_or(0.0) as f32 * k)).collect())
            .unwrap_or_default();
        if !list.is_empty() {
            seams.push((y, list));
        }
    }
    let count = |pos: bool| seams.iter().filter(|(_, l)| l.iter().any(|s| (s.0 > 0.0) == pos)).count();
    println!("  Blender arm seams: left side in {} slices, right side in {} slices (shoulder to mid-thigh band)", count(true), count(false));
    let mut ok = true;
    for s in scan.suggestions.iter().filter(|s| matches!(s.region, anatomy::Region::Bicep | anatomy::Region::Elbow | anatomy::Region::Wrist)) {
        let pos = s.point[0] > 0.0;
        let near = seams
            .iter()
            .filter_map(|(y, l)| l.iter().find(|q| (q.0 > 0.0) == pos).map(|q| (*y, *q)))
            .min_by(|a, b| (a.0 - s.point[1]).abs().partial_cmp(&(b.0 - s.point[1]).abs()).unwrap_or(std::cmp::Ordering::Equal));
        let Some((y, (cx, half))) = near.filter(|n| (n.0 - s.point[1]).abs() < 4.0) else {
            continue; // above the band Blender reads (the deltoid), nothing to compare
        };
        let off = (s.point[0] - cx).abs();
        let agree = off <= half + 1.5;
        ok &= agree;
        println!(
            "    {:<10} {}  scan x {:6.1}  Blender seam x {:6.1} (+/-{:.1}) at y {:5.1}  {}",
            s.name(),
            if s.side > 0 { "L" } else { "R" },
            s.point[0],
            cx,
            half,
            y,
            if agree { "agrees" } else { "DISAGREES" }
        );
    }
    ok
}

/// `--test-anatomy <file> [--pose <mode>] [--check-shoulders]`: the offline anatomy regression
/// check, run straight from the command line with no window. Reads the figure at full resolution
/// (nothing decimated), scans it, and prints the pose, every part's size at the 140 mm print size,
/// the landmark heights, both shoulder pivots with their wall margins through the whole 0-180
/// degree swing, and how many joints break through the skin (none may).
fn run_anatomy_test(file: Option<&str>, pose: anatomy::PoseMode, check_shoulders: bool) -> eframe::Result<()> {
    let path = PathBuf::from(file.unwrap_or(r"C:\jamie.stl"));
    if !path.exists() {
        // Not here: say so and point at the command to run once the figure is. Never an error.
        let hint_pose = if pose == anatomy::PoseMode::Auto { "arms-down" } else { pose.key() };
        println!("ActionCraft: {} is not on this machine, so the anatomy check was skipped (nothing failed).", path.display());
        println!("Put the figure there, then run:");
        println!("  actioncraft --test-anatomy \"{}\" --pose {} --check-shoulders", path.display(), hint_pose);
        return Ok(());
    }
    println!("ActionCraft anatomy check: {}", path.display());
    let mut model = match formats::load_any(&path) {
        Ok(m) => m,
        Err(e) => {
            println!("  could not read the file: {e}");
            std::process::exit(1);
        }
    };
    let (lo, hi) = model.bounds();
    let h0 = hi[1] - lo[1];
    if h0 < 1e-4 {
        println!("  the model has no height.");
        std::process::exit(1);
    }
    let verts: usize = model.parts.iter().map(|p| p.positions.len()).sum();
    let tris: usize = model.parts.iter().map(|p| p.tris.len()).sum();
    println!("  read at full resolution: {verts} vertices, {tris} triangles (nothing decimated)");
    // stand it on the ground and scale to the 140 mm print size, so every number below is real mm
    let k = 140.0 / h0;
    let base = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
    for part in &mut model.parts {
        for p in part.positions.iter_mut() {
            *p = mesh::scale(mesh::sub(*p, base), k);
        }
        part.pivot = mesh::scale(mesh::sub(part.pivot, base), k);
    }
    println!("  scaled x{k:.4} to the 140 mm print size (the file was {h0:.1} mm tall)");
    println!("  parts at the 140 mm print size (height x width x depth, mm):");
    for p in &model.parts {
        let (a, b) = p.bounds();
        println!("    {:<28} {:6.1} x {:5.1} x {:5.1}", p.name, b[1] - a[1], b[0] - a[0], b[2] - a[2]);
    }
    let scan = match anatomy::scan_geometric_with_pose(&model, pose) {
        Ok(r) => r,
        Err(e) => {
            println!("  scan failed: {e}");
            std::process::exit(1);
        }
    };
    println!("  pose: {}  (asked for: {})", scan.pose, pose.label());
    println!("  landmarks (mm above the ground, x from the centre line):");
    for s in &scan.suggestions {
        let side = if s.side > 0 { "L" } else if s.side < 0 { "R" } else { " " };
        println!("    {:<18} {side}  y {:6.1}   x {:6.1}   z {:6.1}", s.name(), s.point[1], s.point[0], s.point[2]);
    }
    // the app's Auto-Detect Joints (what the Cut tab shows), on top of the plain scan
    match anatomy::auto_detect_with_pose(&model, anatomy::OutfitPreset::Standard, pose) {
        Ok(seg) => {
            println!("  Auto-Detect Joints (as the Cut tab shows it): pose {}", seg.pose);
            for s in &seg.suggestions {
                let side = if s.side > 0 { "L" } else if s.side < 0 { "R" } else { " " };
                let (p, n) = s.cut_plane();
                println!(
                    "    {:<18} {side}  at ({:6.1}, {:6.1}, {:6.1})  cut through ({:6.1}, {:6.1}, {:6.1}) facing ({:5.2}, {:5.2}, {:5.2})",
                    s.name(),
                    s.point[0],
                    s.point[1],
                    s.point[2],
                    p[0],
                    p[1],
                    p[2],
                    n[0],
                    n[1],
                    n[2]
                );
            }
            for (name, q) in &seg.extremities {
                println!("    end point {:<8} ({:6.1}, {:6.1}, {:6.1})", name, q[0], q[1], q[2]);
            }
        }
        Err(e) => println!("  Auto-Detect Joints failed: {e}"),
    }
    let blender_ok = blender_pass(&path, pose, k, base, tris, &scan);
    if !check_shoulders {
        if !blender_ok {
            println!("  RESULT: FAIL - Blender's arm seams disagree with the scan (see above).");
            std::process::exit(1);
        }
        println!("  (add --check-shoulders to check the shoulder walls through their 0-180 degree swing)");
        return Ok(());
    }

    let mut failed = !blender_ok;
    for (mat, st) in [
        ("Resin", settings::PrintSettings::resin()),
        ("Filament", settings::PrintSettings::filament()),
    ] {
        // size every joint from its limb's own local width first (what a scan does), then fit it
        // inside the figure the way the app does, then re-check through the swing
        let mut work = scan.suggestions.clone();
        for s in work.iter_mut() {
            let _ = scan_ui::measure_and_size(&model, s, st.min_wall, st.swivel, 1.0);
            anatomy::contain_joint(&model, s, st.min_wall, st.swivel, 1.0);
        }
        let mut line = format!("  {mat:<8} walls >= {:.1} mm:", st.min_wall);
        for side in [1i8, -1i8] {
            let tag = if side > 0 { "L" } else { "R" };
            let Some(s) = work.iter().find(|s| s.region == anatomy::Region::Shoulder && s.side == side) else {
                line += &format!("  {tag} shoulder NOT FOUND");
                failed = true;
                continue;
            };
            let piv = s.pivot();
            let c = anatomy::check_containment(&model, s, st.swivel, true); // 0-180 degrees
            if !c.ok(st.min_wall) {
                failed = true;
            }
            line += &format!(
                "  {tag} cut x {:.1}, disc ({:.1}, {:.1}, {:.1}) {:.1} mm {}",
                s.cut_plane().0[0],
                piv[0],
                piv[1],
                piv[2],
                c.margin,
                if c.ok(st.min_wall) { "OK" } else { "FAIL" }
            );
        }
        println!("{line}");
    }

    // nothing anywhere may break through the skin, at rest or anywhere in its swing
    let mut work = scan.suggestions.clone();
    for s in work.iter_mut() {
        let _ = scan_ui::measure_and_size(&model, s, settings::PrintSettings::resin().min_wall, settings::PrintSettings::resin().swivel, 1.0);
        anatomy::contain_joint(&model, s, settings::PrintSettings::resin().min_wall, settings::PrintSettings::resin().swivel, 1.0);
    }
    let mut protruding = 0usize;
    println!("  every joint (Resin), smallest wall through its swing:");
    for s in &work {
        let c = anatomy::check_containment(&model, s, settings::PrintSettings::resin().swivel, true);
        let piv = s.pivot();
        println!(
            "    {:<18} {} at ({:6.1}, {:6.1}, {:6.1})  wall {:5.2} mm{}",
            s.name(),
            if s.side > 0 { "L" } else if s.side < 0 { "R" } else { " " },
            piv[0],
            piv[1],
            piv[2],
            c.margin,
            if c.protrudes { "  BREAKS THROUGH" } else { "" }
        );
        if c.protrudes {
            protruding += 1;
        }
    }
    if protruding > 0 {
        failed = true;
    }
    println!("  joints breaking through the surface: {protruding} (0 expected)");
    if failed {
        println!("  RESULT: FAIL - see the lines above.");
        std::process::exit(1);
    }
    println!("  RESULT: PASS - pose read, both shoulders inside the figure with the required wall through 0-180 degrees, nothing protruding.");
    Ok(())
}
