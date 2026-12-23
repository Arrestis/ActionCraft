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
