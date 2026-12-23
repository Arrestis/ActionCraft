//! `actioncraft --bench`: speed check on a high-poly figure. Times the viewport frame preparation
//! (old single-threaded full-mesh path vs. the cached / proxied / parallel path) and a pass of plane
//! cuts through every part (one after another vs. all cores), and checks that the exported mesh keeps
//! every triangle.

use crate::mesh::*;
use crate::render::{self, Camera, DrawOptions, Shading};
use rayon::prelude::*;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

pub fn run() {
    let t = Instant::now();
    let mut fig = test_figure();
    for p in fig.parts.iter_mut() {
        for _ in 0..4 {
            p.subdivide();
        }
    }
    let tris = fig.tri_count();
    println!("ActionCraft benchmark: Test Figure subdivided to {tris} triangles ({} parts) in {:.0} ms", fig.parts.len(), ms(t));
    println!("CPU threads: {}", rayon::current_num_threads());
    let cam = Camera::default();
    let view = cam.view(eframe::egui::Rect::from_min_size(eframe::egui::pos2(0.0, 0.0), eframe::egui::vec2(1440.0, 900.0)));
    let opt = DrawOptions { shading: Shading::Solid, explode: 0.0, selected: None, highlight: vec![], cut_plane: None, joint_marker: None, brush: None, ghosts: vec![], section: None, smooth: true, sheet: false, ghost: 0.0, gpu: None };
    // viewport frame preparation
    let t = Instant::now();
    let (old_tris, _, old_drawn) = render::prepare_frame(&view, &fig, &opt, false);
    let old = ms(t);
    let t = Instant::now();
    let _ = render::prepare_frame(&view, &fig, &opt, true);
    let cold = ms(t);
    let t = Instant::now();
    let (new_tris, _, new_drawn) = render::prepare_frame(&view, &fig, &opt, true);
    let warm = ms(t);
    println!("Viewport frame prep: before {old:.0} ms ({old_drawn} tris drawn, {} shaded) | after {warm:.0} ms per frame ({new_drawn} drawn, {} shaded; first frame {cold:.0} ms builds the cache) | {:.1}x faster", old_tris.len(), new_tris.len(), old / warm.max(0.01));
    // one heavy sculpt in a single part: drawn from the display proxy, picked / cut / exported at full resolution
    let mut one = Part::new("Sculpt", [200, 180, 160]);
    for p in &fig.parts {
        one.append(p);
    }
    let sculpt = Model { name: "sculpt".into(), parts: vec![one] };
    let t = Instant::now();
    let (a, _, _) = render::prepare_frame(&view, &sculpt, &opt, false);
    let old1 = ms(t);
    let _ = render::prepare_frame(&view, &sculpt, &opt, true);
    let t = Instant::now();
    let (b, _, _) = render::prepare_frame(&view, &sculpt, &opt, true);
    let new1 = ms(t);
    println!("One-piece {}-triangle sculpt: before {old1:.0} ms per frame ({} shaded) | after {new1:.0} ms ({} shaded from the display proxy; the mesh itself is untouched: {} triangles) | {:.1}x faster", sculpt.tri_count(), a.len(), b.len(), sculpt.tri_count(), old1 / new1.max(0.01));
    // per-limb plane cuts
    let cut = |p: &Part| {
        let c = p.centroid();
        cut_part(p, c, [0.0, 1.0, 0.0])
    };
    let t = Instant::now();
    let seq: Vec<_> = fig.parts.iter().map(cut).collect();
    let seq_ms = ms(t);
    let t = Instant::now();
    let par: Vec<_> = fig.parts.par_iter().map(cut).collect();
    let par_ms = ms(t);
    let pieces = |v: &[Option<(Part, Part)>]| v.iter().flatten().map(|(a, b)| a.tris.len() + b.tris.len()).sum::<usize>();
    assert_eq!(pieces(&seq), pieces(&par), "parallel cuts must give the same result");
    println!("Cut pass through all {} parts: before {seq_ms:.0} ms (one after another) | after {par_ms:.0} ms (all cores) | {:.1}x faster", fig.parts.len(), seq_ms / par_ms.max(0.01));
    // full-resolution export check
    let dir = std::env::temp_dir().join("actioncraft_bench");
    let _ = std::fs::create_dir_all(&dir);
    let parts: Vec<&Part> = fig.parts.iter().collect();
    for (name, res) in [
        ("figure.stl", save_stl(&parts, &dir.join("figure.stl"))),
        ("figure.3mf", crate::formats::save_3mf(&parts, &dir.join("figure.3mf"))),
        ("figure.glb", crate::formats::save_glb(&parts, &dir.join("figure.glb"))),
    ] {
        match res.and_then(|_| crate::formats::verify_written(&parts, &dir.join(name))) {
            Ok((v, tin, tout)) => println!("Export {name}: {v} vertices / {tin} triangles in -> {tout} triangles in the file ({})", if tin == tout { "100%, nothing simplified" } else { "MISMATCH" }),
            Err(e) => println!("Export {name}: failed: {e}"),
        }
    }
}
