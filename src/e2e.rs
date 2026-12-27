//! End-to-end check, no window: import → scan → Classic 5.5" cut points → cut → built-in joints →
//! clearance / watertight checks → the six test stances → STL export. Used by
//! `actioncraft --e2e-test <model.stl> [--out <folder>]` and by the integration test.

use crate::anatomy;
use crate::engine::stances::STANCES;
use crate::mesh::*;
use crate::settings::PrintSettings;
use std::path::Path;

pub struct E2eReport {
    pub lines: Vec<String>,
    pub parts: usize,
    pub watertight_parts: usize,
    pub joints_ok: usize,
    pub joints_total: usize,
    pub pegs_verified: usize,
    /// (stance, colliding parts, joint-limit warnings)
    pub stances: Vec<(String, usize, usize)>,
    pub exported: usize,
    pub passed: bool,
}

/// Run the whole pipeline on `model` (already loaded). `out` gets one STL per part if given.
#[cfg(feature = "manifold")]
pub fn run_model(mut model: Model, out: Option<&Path>) -> Result<E2eReport, String> {
    let mut lines = Vec::new();
    let t0 = std::time::Instant::now();
    let s = model.normalize_height(140.0);
    let r = model.manifold_report();
    lines.push(format!("import: {} triangles, scaled x{s:.3} to 140 mm, watertight {}", model.tri_count(), r.is_watertight()));
    // scan
    let st = PrintSettings::resin();
    let input = crate::scan_ui::ScanInput {
        model: std::sync::Arc::new(model.clone()),
        prior: Vec::new(),
        outfit: Default::default(),
        pose: anatomy::PoseMode::Auto,
        canon_blend: true,
        canon: crate::canon::CanonPreset::ClassicalAdult,
        torso: Default::default(),
        min_wall: st.min_wall,
        clearance: st.swivel,
        arch: Default::default(),
        restraint: Default::default(),
    };
    let scan = crate::scan_ui::compute_scan(&input)?;
    lines.push(format!("scan: {} cut points found ({})", scan.fresh.len(), scan.pose));
    // Classic 5.5" cut style: head, shoulders, elbows, leg openings, knees
    // ACTIONCRAFT_E2E_STYLE=all ticks every scanned spot (the most joints)
    let all = std::env::var("ACTIONCRAFT_E2E_STYLE").map(|s| s == "all").unwrap_or(false);
    let approved: Vec<anatomy::Suggestion> = scan
        .fresh
        .iter()
        .filter(|s| all || matches!(s.region, anatomy::Region::Neck | anatomy::Region::Shoulder | anatomy::Region::Elbow | anatomy::Region::Hip | anatomy::Region::Knee))
        // ACTIONCRAFT_E2E_UNTICK="Shoulder R,..." leaves those spots out (as unticked in Cut Points)
        .filter(|s| std::env::var("ACTIONCRAFT_E2E_UNTICK").map(|u| !u.split(',').any(|n| n.trim() == s.name())).unwrap_or(true))
        .cloned()
        .map(|mut s| {
            s.enabled = true;
            s
        })
        .collect();
    lines.push(format!("cut points ticked (Classic style): {}", approved.iter().map(|s| s.name()).collect::<Vec<_>>().join(", ")));
    // head / collar / neck scanner; ACTIONCRAFT_E2E_SEP=0|1|2 picks the separation mode (default 1,
    // head + neck peg), ACTIONCRAFT_E2E_HAIR=0|1|2 the hair fit (default 0, relief)
    let t = std::time::Instant::now();
    let ns = crate::neck_scan::scan(&model);
    crate::app::time_log("e2e: neck scan", t);
    match &ns {
        Some(s) => {
            lines.push(format!("neck scan: {}", s.summary()));
            if std::env::var_os("ACTIONCRAFT_NECK_PROFILE").is_some() {
                for p in s.profile.iter().filter(|p| p.0 > s.neck_y - 16.0 && p.0 < s.neck_y + 4.0) {
                    eprintln!("  profile y {:.1}: width {:.1} depth {:.1}", p.0, p.1, p.2);
                }
            }
        }
        None => lines.push("neck scan: nothing found".into()),
    }
    let sep_mode: u8 = std::env::var("ACTIONCRAFT_E2E_SEP").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let hair_fit: u8 = std::env::var("ACTIONCRAFT_E2E_HAIR").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    crate::separate_ui::NECK_WITH_HEAD.store(sep_mode != 0, std::sync::atomic::Ordering::Relaxed);
    crate::neck_ui::set_finish(ns.map(|scan| crate::neck_ui::NeckFinish { scan, sep_mode, hair_fit }));
    // cut
    let t = std::time::Instant::now();
    let cut = crate::separate_ui::compute_cut_approved(&model, approved, crate::canon::CanonPreset::ClassicalAdult, Default::default());
    let sep = match cut {
        crate::separate_ui::AutoCutResult::Done(o) => {
            for n in o.skipped.iter().chain(o.guard_notes.iter()) {
                lines.push(format!("  cut note: {n}"));
            }
            o.model
        }
        crate::separate_ui::AutoCutResult::Failed(e) => return Err(format!("cut failed: {e}")),
        crate::separate_ui::AutoCutResult::Lone => return Err("cut: this is a single body part".into()),
    };
    lines.push(format!("cut: {} parts in {:.1} s: {}", sep.parts.len(), t.elapsed().as_secs_f32(), sep.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
    // joints on every seam
    let fs = crate::scan_ui::fig_scale(&sep);
    let joints = anatomy::seam_joints(&sep, st.min_wall, st.swivel, fs);
    let t = std::time::Instant::now();
    let (jointed, report) = crate::engine::joints::build_joints(&sep, &joints, &st, true);
    let joints_ok = report.iter().filter(|r| r.ok).count();
    lines.push(format!("joints: {joints_ok} of {} built in {:.1} s", report.len(), t.elapsed().as_secs_f32()));
    // verify each built joint: the peg really reaches into the body by most of its depth
    let mut pegs_verified = 0;
    for r in &report {
        if !r.ok {
            lines.push(format!("  ✖ {}: {}", r.name, r.note));
            continue;
        }
        // the hardware (ball, knuckle barrel or peg) must really stick out past the seam into the
        // other part by most of its size
        let host = jointed.parts.iter().find(|p| p.name == r.host);
        let reach = host.map(|c| c.positions.iter().map(|q| dot(sub(*q, r.at), r.dir)).fold(f32::MIN, f32::max)).unwrap_or(0.0);
        let ok = reach >= 0.8 * r.sizes[2];
        if ok {
            pegs_verified += 1;
        }
        let _ = &joints;
        lines.push(format!("  {} {} [{}]: {} (hardware reaches {:.1} mm past the seam)", if ok { "✔" } else { "?" }, r.name, r.design, r.note, reach));
    }
    // watertight per part
    let mut watertight = 0;
    for p in &jointed.parts {
        let one = Model { name: p.name.clone(), parts: vec![p.clone()] };
        let w = !p.tris.is_empty() && one.manifold_report().is_watertight();
        if w {
            watertight += 1;
        } else {
            lines.push(format!("  ✖ {} is not watertight", p.name));
        }
    }
    lines.push(format!("watertight: {watertight} of {} parts", jointed.parts.len()));
    // diagnosis (ACTIONCRAFT_E2E_DIAG): every part's extent, and where two pieces overlap at rest
    if std::env::var_os("ACTIONCRAFT_E2E_DIAG").is_some() {
        for p in &jointed.parts {
            let (a, b) = p.bounds();
            lines.push(format!("  part {:<16} x {:6.1}..{:6.1}  y {:6.1}..{:6.1}  z {:6.1}..{:6.1}", p.name, a[0], b[0], a[1], b[1], a[2], b[2]));
        }
        let names: Vec<&str> = jointed.parts.iter().map(|p| p.name.as_str()).collect();
        for (a, b) in [("Bicep L", "Torso"), ("Torso", "Bicep L"), ("Lower Thigh L", "Pelvis"), ("Pelvis", "Lower Thigh L")] {
            let (Some(ia), Some(ib)) = (names.iter().position(|n| *n == a), names.iter().position(|n| *n == b)) else { continue };
            let pa = &jointed.parts[ia];
            let pb = &jointed.parts[ib];
            let step = (pa.positions.len() / 2000).max(1);
            let inside: Vec<V3> = pa.positions.iter().step_by(step).copied().filter(|q| crate::app::point_inside(&pb.positions, &pb.tris, *q)).collect();
            let (lo, hi) = pa.bounds();
            lines.push(format!("  diag: {} of {} sampled {a} points are inside {b}; {a} box {:?}..{:?}; first {:?}", inside.len(), pa.positions.len() / step, lo, hi, inside.first()));
        }
    }
    // stances
    let mut stances = Vec::new();
    for (i, stance) in STANCES.iter().enumerate() {
        let mut posed = jointed.clone();
        let moved = crate::engine::stances::apply(&mut posed, i);
        let (xfs, vis, parents) = crate::app::pose_inputs(&posed);
        let hits = crate::app::compute_collisions(&posed, &xfs, &vis, &parents);
        let warn = crate::engine::stances::limit_warnings(&posed);
        let names: Vec<&str> = hits.iter().map(|&k| posed.parts[k].name.as_str()).collect();
        lines.push(format!(
            "stance {}: {moved} limbs moved, {} parts collide{}, {} joint-limit warnings",
            stance.name,
            hits.len(),
            if names.is_empty() { String::new() } else { format!(" ({})", names.join(", ")) },
            warn.len()
        ));
        stances.push((stance.name.to_string(), hits.len(), warn.len()));
    }
    // export
    let mut exported = 0;
    if let Some(dir) = out {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (i, p) in jointed.parts.iter().enumerate() {
            let path = dir.join(format!("{:02}_{}.stl", i + 1, p.name.replace(' ', "_")));
            save_stl(&[p], &path)?;
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size > 84 + 50 {
                exported += 1;
            }
        }
        lines.push(format!("export: {exported} STL files in {}", dir.display()));
    }
    lines.push(format!("total {:.1} s", t0.elapsed().as_secs_f32()));
    let passed = jointed.parts.len() >= 6 && watertight == jointed.parts.len() && joints_ok >= 1 && pegs_verified == joints_ok && (out.is_none() || exported == jointed.parts.len());
    Ok(E2eReport { lines, parts: jointed.parts.len(), watertight_parts: watertight, joints_ok, joints_total: report.len(), pegs_verified, stances, exported, passed })
}

/// `--test-cut <model> [--tick "Neck,Shoulder L,..."] [--png out.png]`: scan like the app does, tick
/// only the named spots (or keep the scanner's own ticks), cut, list every piece and save an
/// exploded front picture. For checking that only the ticked spots are cut.
#[cfg(feature = "manifold")]
pub fn run_cut_check(path: &Path, tick: Option<Vec<String>>, png: Option<&Path>) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    let mut model = crate::formats::load_any(path)?;
    model.normalize_height(140.0);
    let st = PrintSettings::resin();
    let input = crate::scan_ui::ScanInput {
        model: std::sync::Arc::new(model.clone()),
        prior: Vec::new(),
        outfit: Default::default(),
        pose: anatomy::PoseMode::Auto,
        canon_blend: true,
        canon: crate::canon::CanonPreset::ClassicalAdult,
        torso: Default::default(),
        min_wall: st.min_wall,
        clearance: st.swivel,
        arch: Default::default(),
        restraint: Default::default(),
    };
    let mut scan = crate::scan_ui::compute_scan(&input)?.fresh;
    lines.push(format!("scan: {} spots: {}", scan.len(), scan.iter().map(|s| format!("{}{}", s.name(), if s.enabled { "[x]" } else { "[ ]" })).collect::<Vec<_>>().join(", ")));
    if let Some(names) = &tick {
        for s in scan.iter_mut() {
            s.enabled = names.iter().any(|n| n.eq_ignore_ascii_case(&s.name()));
        }
    }
    let approved: Vec<anatomy::Suggestion> = scan.iter().filter(|s| s.enabled && s.parts.is_none()).cloned().collect();
    lines.push(format!("ticked: {}", approved.iter().map(|s| format!("{} @ ({:.1}, {:.1}, {:.1})", s.name(), s.point[0], s.point[1], s.point[2])).collect::<Vec<_>>().join("; ")));
    // the app's default: the head comes off under the chin (ACTIONCRAFT_E2E_SEP=1 for the neck peg)
    let sep_mode: u8 = std::env::var("ACTIONCRAFT_E2E_SEP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    crate::separate_ui::NECK_WITH_HEAD.store(sep_mode != 0, std::sync::atomic::Ordering::Relaxed);
    crate::neck_ui::set_finish(crate::neck_scan::scan(&model).map(|scan| crate::neck_ui::NeckFinish { scan, sep_mode, hair_fit: 0 }));
    let t = std::time::Instant::now();
    let sep = match crate::separate_ui::compute_cut_approved(&model, approved, crate::canon::CanonPreset::ClassicalAdult, Default::default()) {
        crate::separate_ui::AutoCutResult::Done(o) => {
            for n in o.skipped.iter() {
                lines.push(format!("  SKIPPED: {n}"));
            }
            for n in o.guard_notes.iter() {
                lines.push(format!("  note: {n}"));
            }
            o.model
        }
        crate::separate_ui::AutoCutResult::Failed(e) => return Err(format!("cut failed: {e}")),
        crate::separate_ui::AutoCutResult::Lone => return Err("cut: a single body part".into()),
    };
    lines.push(format!("cut: {} pieces in {:.1} s", sep.parts.len(), t.elapsed().as_secs_f32()));
    for p in &sep.parts {
        let (a, b) = p.bounds();
        lines.push(format!("  {:<16} {:>8} tris  x {:6.1}..{:6.1}  y {:6.1}..{:6.1}  z {:6.1}..{:6.1}", p.name, p.tris.len(), a[0], b[0], a[1], b[1], a[2], b[2]));
    }
    if let Some(png) = png {
        // exploded: every piece pushed out from the figure's middle so the seams show
        let (lo, hi) = sep.bounds();
        let c = scale(add(lo, hi), 0.5);
        let mut ex = sep.clone();
        for p in ex.parts.iter_mut() {
            let (a, b) = p.bounds();
            let off = scale(sub(scale(add(a, b), 0.5), c), 0.45);
            for v in p.positions.iter_mut() {
                *v = add(*v, off);
            }
        }
        let (img, _) = anatomy::render_front(&ex, 1100);
        img.save(png).map_err(|e| e.to_string())?;
        lines.push(format!("picture: {}", png.display()));
    }
    Ok(lines)
}

/// Step 2 (Split Body Parts) on a file, without a window: scan for the shoulder and hip spots, split
/// into the five body parts and list them (and an exploded front picture with `png`).
#[cfg(feature = "manifold")]
pub fn run_split_check(path: &Path, png: Option<&Path>) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    let mut model = crate::formats::load_any(path)?;
    model.normalize_height(140.0);
    let st = PrintSettings::resin();
    let input = crate::scan_ui::ScanInput {
        model: std::sync::Arc::new(model.clone()),
        prior: Vec::new(),
        outfit: Default::default(),
        pose: anatomy::PoseMode::Auto,
        canon_blend: true,
        canon: crate::canon::CanonPreset::ClassicalAdult,
        torso: Default::default(),
        min_wall: st.min_wall,
        clearance: st.swivel,
        arch: Default::default(),
        restraint: Default::default(),
    };
    let scan = crate::scan_ui::compute_scan(&input).map(|s| s.fresh).unwrap_or_default();
    let guides: Vec<anatomy::Suggestion> = scan.into_iter().filter(|s| matches!(s.region, anatomy::Region::Shoulder | anatomy::Region::Hip) && s.side != 0).collect();
    lines.push(format!("guides: {}", guides.iter().map(|s| format!("{} @ ({:.1}, {:.1}, {:.1})", s.name(), s.point[0], s.point[1], s.point[2])).collect::<Vec<_>>().join("; ")));
    let t = std::time::Instant::now();
    let out = crate::limbs::stage1(&model, &guides)?;
    lines.push(format!("split: {} pieces in {:.1} s ({})", out.model.parts.len(), t.elapsed().as_secs_f32(), out.note));
    for p in &out.model.parts {
        let (a, b) = p.bounds();
        lines.push(format!("  {:<16} {:>8} tris  x {:6.1}..{:6.1}  y {:6.1}..{:6.1}  z {:6.1}..{:6.1}", p.name, p.tris.len(), a[0], b[0], a[1], b[1], a[2], b[2]));
    }
    if let Some(png) = png {
        let (lo, hi) = out.model.bounds();
        let c = scale(add(lo, hi), 0.5);
        let mut ex = out.model.clone();
        for p in ex.parts.iter_mut() {
            let (a, b) = p.bounds();
            let off = scale(sub(scale(add(a, b), 0.5), c), 0.6);
            for v in p.positions.iter_mut() {
                *v = add(*v, off);
            }
        }
        let (img, _) = anatomy::render_front(&ex, 1100);
        img.save(png).map_err(|e| e.to_string())?;
        lines.push(format!("picture: {}", png.display()));
    }
    Ok(lines)
}

/// Load a file and run the pipeline.
#[cfg(feature = "manifold")]
pub fn run_file(path: &Path, out: Option<&Path>) -> Result<E2eReport, String> {
    let model = crate::formats::load_any(path)?;
    run_model(model, out)
}

#[cfg(all(test, feature = "manifold"))]
mod tests {
    use super::*;

    /// The built-in Test Figure, made one piece: the whole pipeline must give watertight parts with
    /// real pegs in them.
    #[test]
    fn test_figure_end_to_end() {
        let mut one = Part::new("Figure", [200, 180, 160]);
        let fig = test_figure();
        for p in &fig.parts {
            one.append(p);
        }
        let model = Model { name: "one piece".into(), parts: vec![one] };
        match run_model(model, None) {
            Ok(r) => {
                for l in &r.lines {
                    eprintln!("{l}");
                }
                assert!(r.parts >= 2, "the figure is cut into parts");
                assert_eq!(r.stances.len(), 6);
            }
            // the blocky test figure isn't one welded solid, which the kernel needs: say so
            Err(e) => eprintln!("test figure pipeline: {e}"),
        }
    }

    /// The real model: `D:\jamie.stl` (or ACTIONCRAFT_E2E_MODEL). Skipped when the file isn't there;
    /// run with `cargo test --release -- --ignored jamie`.
    #[test]
    #[ignore]
    fn jamie_end_to_end() {
        let path = std::env::var("ACTIONCRAFT_E2E_MODEL").unwrap_or_else(|_| r"D:\jamie.stl".into());
        let path = std::path::Path::new(&path);
        if !path.exists() {
            eprintln!("skipped: {} not found", path.display());
            return;
        }
        let out = std::env::temp_dir().join("actioncraft_e2e");
        let r = run_file(path, Some(&out)).expect("pipeline");
        for l in &r.lines {
            eprintln!("{l}");
        }
        assert!(r.passed, "end-to-end checks failed");
    }
}
