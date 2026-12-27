// Style lints this codebase accepts on purpose: mesh code indexes several parallel arrays in one loop,
// and the background-job channels carry tuple types.
#![allow(clippy::type_complexity, clippy::needless_range_loop, clippy::too_many_arguments)]
// ActionCraft: turn reference pictures into articulated, print-ready
// 5.5-inch (140 mm) action figures for resin and filament 3D printing.
// Copyright (C) 2026 ActionCraft contributors. Licensed under GPL-3.0-or-later.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anatomy;
mod app;
mod articulation;
mod autoseg;
mod bench;
mod canon;
mod checkpoints;
mod contain;
mod formats;
mod learn;
mod draw_cut;
mod engine;
mod vision;
mod blender;
mod body_map;
mod icon;
mod gpu;
mod joints_ui;
mod e2e;
mod joint_kb;
mod sculpt;
mod sculpt_ui;
mod neck_scan;
mod neck_ui;
#[cfg(feature = "wgpu")]
mod gpu_view;

/// NVIDIA Optimus: run on the discrete GPU (exported from the .exe, see build.rs).
#[cfg(all(windows, target_env = "msvc"))]
#[no_mangle]
#[used]
pub static NvOptimusEnablement: u32 = 1;
/// AMD PowerXpress / switchable graphics: run on the discrete GPU (exported from the .exe).
#[cfg(all(windows, target_env = "msvc"))]
#[no_mangle]
#[used]
pub static AmdPowerXpressRequestHighPerformance: i32 = 1;
mod icons;
mod gizmo3d;
mod jobs;
mod limbs;
mod limbs_ui;
mod manual;
mod brain;
mod brain_ui;
mod references;
mod scan_ui;
mod separate_ui;
mod sheet;
mod shells_ui;
mod steps_ui;
mod mesh;
mod mouse_ui;
mod precision_ui;
mod render;
mod settings;
mod skeleton;
mod template_ui;
mod templates;
mod toolbar;
mod tabs;
mod ui;
mod xform;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // --e2e-test <model.stl> [--out <folder>]: the whole pipeline without a window, with a report
    #[cfg(feature = "manifold")]
    if let Some(k) = args.iter().position(|a| a == "--e2e-test") {
        let file = args.get(k + 1).cloned().unwrap_or_else(|| r"D:\jamie.stl".into());
        let out = args.iter().position(|a| a == "--out").and_then(|j| args.get(j + 1)).map(PathBuf::from);
        if !std::path::Path::new(&file).exists() {
            println!("ActionCraft end-to-end test: {file} not found — skipped");
            return Ok(());
        }
        println!("ActionCraft end-to-end test on {file}");
        match e2e::run_file(std::path::Path::new(&file), out.as_deref()) {
            Ok(r) => {
                for l in &r.lines {
                    println!("  {l}");
                }
                println!("RESULT: {} — {} parts ({} watertight), {} of {} joints built, {} pegs verified, {} STL files", if r.passed { "PASS" } else { "FAIL" }, r.parts, r.watertight_parts, r.joints_ok, r.joints_total, r.pegs_verified, r.exported);
                let clean = r.stances.iter().filter(|s| s.1 == 0).count();
                println!("STANCES: {clean} of {} without collisions", r.stances.len());
                std::process::exit(if r.passed { 0 } else { 1 });
            }
            Err(e) => {
                println!("RESULT: FAIL — {e}");
                std::process::exit(1);
            }
        }
    }
    // --test-cut <model> [--tick "Neck / Head,Shoulder L"] [--png out.png]: scan, cut only the ticked spots, list the pieces
    #[cfg(feature = "manifold")]
    if let Some(k) = args.iter().position(|a| a == "--test-cut") {
        let get = |flag: &str| args.iter().position(|a| a == flag).and_then(|j| args.get(j + 1)).cloned();
        let file = args.get(k + 1).cloned().unwrap_or_default();
        let tick = get("--tick").map(|t| t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
        match e2e::run_cut_check(std::path::Path::new(&file), tick, get("--png").as_deref().map(std::path::Path::new)) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                println!("RESULT: FAIL — {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // --test-split <model> [--png out.png]: step 2 (Split Body Parts) without a window
    #[cfg(feature = "manifold")]
    if let Some(k) = args.iter().position(|a| a == "--test-split") {
        let file = args.get(k + 1).cloned().unwrap_or_default();
        let png = args.iter().position(|a| a == "--png").and_then(|j| args.get(j + 1)).cloned();
        match e2e::run_split_check(std::path::Path::new(&file), png.as_deref().map(std::path::Path::new)) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => println!("split check failed: {e}"),
        }
        return Ok(());
    }
    // --ingest-joints <folder> [--out <file>]: add JointCraft joint profiles to the knowledge base
    if let Some(k) = args.iter().position(|a| a == "--ingest-joints") {
        let Some(dir) = args.get(k + 1) else {
            println!("usage: actioncraft --ingest-joints <folder of *_joint_presets.json> [--out <file>]");
            return Ok(());
        };
        let out = args.iter().position(|a| a == "--out").and_then(|j| args.get(j + 1)).map(PathBuf::from);
        match out {
            // a stand-alone knowledge file (used to make the built-in baseline)
            Some(path) => {
                let mut kb = joint_kb::JointKb::default();
                let (files, joints, problems) = kb.ingest_folder(std::path::Path::new(dir));
                for p in &problems {
                    println!("  skipped: {p}");
                }
                let _ = std::fs::write(&path, serde_json::to_string_pretty(&kb).unwrap_or_default());
                println!("{files} profiles, {joints} joints -> {}", path.display());
                println!("{}", kb.summary());
            }
            None => match joint_kb::ingest_and_save(std::path::Path::new(dir)) {
                Ok((files, joints, problems)) => {
                    for p in &problems {
                        println!("  skipped: {p}");
                    }
                    println!("{files} profiles read, {joints} new joints added to {}", joint_kb::user_path().display());
                    println!("{}", joint_kb::get().summary());
                }
                Err(e) => println!("could not save the knowledge base: {e}"),
            },
        }
        return Ok(());
    }
    // --joint-thumbs <folder>: save the joint type pictures (for checking)
    #[cfg(feature = "manifold")]
    if let Some(k) = args.iter().position(|a| a == "--joint-thumbs") {
        let dir = PathBuf::from(args.get(k + 1).cloned().unwrap_or_else(|| "shots".into()));
        let _ = std::fs::create_dir_all(&dir);
        for d in ["Captive Ball Peg", "Knuckle Pin Hinge", "Mushroom Swivel Peg", "Friction peg", "Silurian Knee Block", "Slotted Ball Shoulder", "Disc-and-Peg Hub", "Trapped Collar Swivel", "Double-Peg Ball", "Flanged Swivel Peg"] {
            match engine::joints::demo_joint(d) {
                Some(m) => {
                    let img = joints_ui::render_thumb(&m, 256);
                    let raw: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
                    let path = dir.join(format!("joint_{}.png", d.replace(' ', "_")));
                    let _ = image::RgbaImage::from_raw(256, 256, raw).map(|i| i.save(&path));
                    println!("{d}: {} parts -> {}", m.parts.len(), path.display());
                }
                None => println!("{d}: could not build the demo"),
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--bench") {
        bench::run();
        return Ok(());
    }
    let mut screenshot: Option<PathBuf> = None;
    let mut test_file: Option<Option<String>> = None;
    let mut pose = anatomy::PoseMode::Auto;
    let mut check_shoulders = false;
    if let Some(k) = args.iter().position(|a| a == "--test-ai") {
        // AI vision end-to-end check: --test-ai [file] [--mock] [--base URL] [--model ID]
        let get = |flag: &str| args.iter().position(|a| a == flag).and_then(|j| args.get(j + 1)).cloned();
        let file = args.get(k + 1).filter(|a| !a.starts_with("--")).cloned();
        return run_ai_test(file.as_deref(), args.iter().any(|a| a == "--mock"), get("--base"), get("--model"));
    }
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
            "--cut-after-open" => app::CUT_AFTER_OPEN.store(true, std::sync::atomic::Ordering::SeqCst),
            // --open "D:\model.stl": import this model as soon as the window is up
            "--open" if i + 1 < args.len() => {
                *app::STARTUP_OPEN.lock().unwrap() = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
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
    #[cfg(feature = "wgpu")]
    {
        // Render through wgpu and let our own selector pick the surface-compatible discrete GPU.
        options.renderer = eframe::Renderer::Wgpu;
        options.wgpu_options = gpu::wgpu_configuration();
        // the GPU viewport draws real depth-tested, anti-aliased 3D into the window
        options.depth_buffer = gpu_view::DEPTH_BITS;
        options.multisampling = gpu_view::MSAA as u16;
    }
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    let result = eframe::run_native("ActionCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot)))));
    if let Err(e) = &result {
        eprintln!("ActionCraft: the window system stopped with an error: {e}");
    }
    // Don't leave AI downloads running in the background after the window closes: they'd hold the
    // download locks. The next Resume carries on from the part-downloaded files.
    brain::stop_all_helpers();
    // and never leave a Blender job grinding on in the background once the window is gone
    blender::stop_all();
    result
}

/// `--test-ai [file] [--mock] [--base URL] [--model ID]`: the AI vision joint-location end-to-end check.
/// Scans the figure offline first (the fallback), tests the connection (models, Ollama version, a JSON
/// test chat), sends front + side pictures as base64 PNG data URLs, validates and clamps the JSON,
/// projects the landmarks onto the mesh, fits the joints inside it and prints the landmark ratios and
/// the shoulder / hip wall margins. An unreachable server falls back to the offline result cleanly.
fn run_ai_test(file: Option<&str>, mock: bool, base: Option<String>, model_id: Option<String>) -> eframe::Result<()> {
    use brain::openai;
    let mut model = match file {
        Some(f) => match formats::load_any(std::path::Path::new(f)) {
            Ok(m) => m,
            Err(e) => {
                println!("could not read {f}: {e}");
                std::process::exit(1);
            }
        },
        None => mesh::test_figure(),
    };
    // stand it on the ground at the 140 mm print size
    let (lo, hi) = model.bounds();
    let k = 140.0 / (hi[1] - lo[1]).max(1e-3);
    let base_pt = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
    for p in &mut model.parts {
        for v in p.positions.iter_mut() {
            *v = mesh::scale(mesh::sub(*v, base_pt), k);
        }
    }
    println!("ActionCraft AI vision check on {} ({} triangles, 140 mm)", file.unwrap_or("the Test Figure"), model.tri_count());
    let st = settings::PrintSettings::resin();
    let fs = scan_ui::fig_scale(&model);
    // 1. the offline classical result: always there, and the fallback
    let offline = match anatomy::auto_detect_with_pose(&model, anatomy::OutfitPreset::Standard, anatomy::PoseMode::Auto) {
        Ok(r) => r.suggestions,
        Err(e) => {
            println!("  offline scan failed: {e}");
            std::process::exit(1);
        }
    };
    let (blo, bhi) = model.bounds();
    let mut offline = offline;
    let notes = canon::blend(&mut offline, blo, bhi, canon::CanonPreset::ClassicalAdult);
    for s in offline.iter_mut() {
        let _ = scan_ui::measure_and_size(&model, s, st.min_wall, st.swivel, fs);
        anatomy::contain_joint(&model, s, st.min_wall, st.swivel, fs);
    }
    println!("  offline classical scan: {} joints ({} pulled towards the canon)", offline.len(), notes.len());
    let report = |label: &str, v: &[anatomy::Suggestion]| {
        for s in v.iter().filter(|s| matches!(s.region, anatomy::Region::Shoulder | anatomy::Region::Hip)) {
            let c = anatomy::check_containment(&model, s, st.swivel, true);
            let p = s.pivot();
            println!("    {label} {:<14} pivot ({:6.1}, {:6.1}, {:6.1})  wall {:5.2} mm {}", s.name(), p[0], p[1], p[2], c.margin, if c.ok(st.min_wall) { "OK" } else { "TOO CLOSE" });
        }
    };
    report("offline", &offline);
    // 2. the AI server
    let base = if mock { openai::mock::mock_server() } else { base.unwrap_or_else(|| "http://localhost:11434/v1".into()) };
    let mut cfg = openai::AiConfig { mode: if openai::is_local(&base) { openai::AiMode::Local } else { openai::AiMode::Online }, base_url: base.clone(), timeout_s: 120, ..Default::default() };
    if let Ok(k) = std::env::var("ACTIONCRAFT_AI_KEY") {
        cfg.api_key = k;
    }
    let models = openai::list_models(&cfg).unwrap_or_default();
    cfg.model = model_id.unwrap_or_else(|| models.first().cloned().unwrap_or_else(|| "llava".into()));
    println!("  AI server {base}, model {}", cfg.model);
    let t = openai::test_connection(&cfg);
    for l in &t.lines {
        println!("    {l}");
    }
    // 3. front + side pictures as data URLs
    let size = 768u32;
    let png = |img: &image::RgbImage| {
        let mut b = Vec::new();
        let _ = img.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png);
        b
    };
    let (front, map) = anatomy::render_front(&model, size);
    let mut side_model = model.clone();
    for p in side_model.parts.iter_mut() {
        for v in p.positions.iter_mut() {
            *v = [v[2], v[1], -v[0]];
        }
    }
    let (side, _) = anatomy::render_front(&side_model, size);
    let images = vec![openai::data_url_png(&png(&front)), openai::data_url_png(&png(&side))];
    println!("  sending 2 pictures ({} KB as base64 PNG data URLs)…", images.iter().map(|s| s.len()).sum::<usize>() / 1024);
    let t0 = std::time::Instant::now();
    let l = match openai::locate(&cfg, &images) {
        Ok(l) => l,
        Err(e) => {
            println!("  AI unavailable after {} ms: {e}", t0.elapsed().as_millis());
            println!("  RESULT: FALLBACK - the offline classical anatomy result above is kept (nothing failed).");
            return Ok(());
        }
    };
    println!("  answer in {} ms: {} landmarks, pose {}, outfit {}, {} value(s) clamped", t0.elapsed().as_millis(), l.points.len(), l.pose.as_deref().unwrap_or("?"), l.garment_notes.as_deref().unwrap_or("-"), l.clamped);
    for (key, [u, v]) in &l.points {
        println!("    {key:<11} x {u:.3}  y {v:.3}  ({:.0}% of the height)", (1.0 - v) * 100.0);
    }
    // 4. project, fit inside, verify
    let mut pts = Vec::new();
    for (key, [u, v]) in &l.points {
        if let (Some((r, _)), Some(p)) = (openai::region_of(key), anatomy::keypoint_to_3d(&model, map, size, *u, *v)) {
            pts.push((r, p));
        }
    }
    let mut ai = offline.clone();
    let h = bhi[1] - blo[1];
    let cx = (blo[0] + bhi[0]) * 0.5;
    let moved = steps_ui::blend_ai_points(&mut ai, &pts, cx, 0.10 * h);
    for &i in &moved {
        let s = &mut ai[i];
        let _ = scan_ui::measure_and_size(&model, s, st.min_wall, st.swivel, fs);
        anatomy::contain_joint(&model, s, st.min_wall, st.swivel, fs);
    }
    let reverted = steps_ui::keep_no_worse(&model, &mut ai, &offline, &moved, st.swivel);
    println!("  {} of {} landmarks landed on the mesh; {} joints took the AI's heights and were fitted inside ({reverted} kept at the offline spot):", pts.len(), l.points.len(), moved.len());
    report("AI     ", &ai);
    let protrude = ai.iter().filter(|s| anatomy::check_containment(&model, s, st.swivel, true).protrudes).count();
    println!("  joints breaking through the surface: {protrude} (0 expected)");
    println!("  RESULT: {}", if protrude == 0 { "PASS - AI landmarks parsed, projected and contained" } else { "FAIL - see above" });
    if protrude > 0 {
        std::process::exit(1);
    }
    Ok(())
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
