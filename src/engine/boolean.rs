//! In-process booleans. Plane cuts (torso clamshells, limb splits) run in memory
//! through the same watertight cut the Cut tab uses — no Blender cold boot and no
//! temporary `.stl`/`.obj` files between clicks. The full CSG difference (ball
//! sockets, ROM relief, pin channels) is available through the Manifold kernel with
//! the `manifold` feature.

use crate::mesh::{self, Model, Part, V3};

/// Split `part` along the plane through `point` facing `normal`, in memory.
/// Both halves are closed and watertight (the cut face is filled).
pub fn plane_cut(part: &Part, point: V3, normal: V3) -> Option<(Part, Part)> {
    mesh::cut_part(part, point, normal)
}

/// Cut every visible part of a model along one plane, all cores in parallel.
#[allow(dead_code)] // public API: also exercised by the benchmark / smoke tests
pub fn plane_cut_all(model: &Model, point: V3, normal: V3) -> Vec<(Part, Part)> {
    use rayon::prelude::*;
    model
        .parts
        .par_iter()
        .filter(|p| p.visible)
        .filter_map(|p| mesh::cut_part(p, point, normal))
        .collect()
}

/// Whether a single part is watertight and ready to print.
#[allow(dead_code)] // public API: per-part watertight check for the export / check pipeline
pub fn is_watertight(part: &Part) -> bool {
    crate::mesh::Model { name: "check".into(), parts: vec![part.clone()] }
        .manifold_report()
        .is_watertight()
}

/// A bounded cut: everything of `part` inside an oriented box goes to the cut-off piece, the rest
/// stays as the body, both closed and watertight (Manifold kernel). The box starts on the cut plane
/// through `origin`, runs `depth` along `n` and spans `ur` × `vr` across it (along `u` and `v`).
/// Only the piece touching `pin` (nearest to it) is cut off; anything else that fell inside the box
/// is given back to the body. Returns (body, cut-off piece), or None if the kernel can't take the
/// mesh (not watertight) or the box misses it.
/// One box of a bounded cut: starts on the plane through `origin`, runs `depth` along `n`, and spans
/// `ur` × `vr` across it (along `u` and `v`, measured from `origin`).
#[derive(Clone, Copy, Debug)]
pub struct BoxSpec {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub n: V3,
    pub ur: (f32, f32),
    pub vr: (f32, f32),
    pub depth: f32,
}

#[cfg(feature = "manifold")]
fn box_manifold(b: &BoxSpec) -> manifold_csg::Manifold {
    use manifold_csg::Manifold;
    let (w, h) = ((b.ur.1 - b.ur.0).max(0.1), (b.vr.1 - b.vr.0).max(0.1));
    let local = Manifold::cube(w as f64, h as f64, b.depth.max(0.1) as f64, false).translate(b.ur.0 as f64, b.vr.0 as f64, 0.0);
    // a mirrored frame would turn the box inside out: keep it right-handed (u × v = n)
    let n = mesh::normalize(b.n);
    let v = mesh::normalize(b.v);
    let mut u = mesh::cross(v, n);
    if mesh::dot(u, b.u) < 0.0 {
        // keep the caller's u direction: flip the range instead of the axis
        u = mesh::scale(u, -1.0);
        let local = Manifold::cube(w as f64, h as f64, b.depth.max(0.1) as f64, false).translate(-b.ur.1 as f64, b.vr.0 as f64, 0.0);
        let u2 = mesh::scale(u, -1.0);
        let m = [u2[0], u2[1], u2[2], v[0], v[1], v[2], n[0], n[1], n[2], b.origin[0], b.origin[1], b.origin[2]].map(|x| x as f64);
        return local.transform(&m);
    }
    let m = [u[0], u[1], u[2], v[0], v[1], v[2], n[0], n[1], n[2], b.origin[0], b.origin[1], b.origin[2]].map(|x| x as f64);
    local.transform(&m)
}

/// A bounded cut with a cutter made of several boxes joined together (e.g. the arm plus the
/// shoulder cap above it), see `box_cut`.

/// A cylinder (from, to, radius) in a cutter.
pub type CylSpec = (V3, V3, f32);

/// `boxes_cut` with cylinders joined into the cutter as well (a neck plug under a head box).
#[cfg(feature = "manifold")]
pub fn shapes_cut(part: &Part, pin: V3, boxes: &[BoxSpec], cyls: &[CylSpec], keep_whole_inside: bool) -> Option<(Part, Part)> {
    use manifold_csg::Manifold;
    use rayon::prelude::*;
    let first = boxes.first()?;
    let (origin, u, v, n, ur, vr, depth) = (first.origin, first.u, first.v, first.n, first.ur, first.vr, first.depth);
    let to_m = |p: &Part| {
        let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
        let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
        Manifold::from_mesh_f32(&verts, 3, &tris).ok()
    };
    let from_m = |m: &Manifold, like: &Part| -> Part {
        let (vp, np, tv) = m.to_mesh_f32();
        let np = np.max(3);
        let mut out = Part::new(&like.name, like.color);
        out.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
        out.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
        out
    };
    let Some(solid) = to_m(part) else {
        eprintln!("ActionCraft box cut: {} isn't a closed solid the kernel can take", part.name);
        return None;
    };
    if solid.is_empty() || solid.status().is_err() {
        eprintln!("ActionCraft box cut: {} isn't a closed solid the kernel can take", part.name);
        return None;
    }
    // each box in its own frame (x along u, y along v, z along n), placed on its plane, all joined
    let _ = (origin, u, v, n, ur, vr, depth);
    let mut cutter = box_manifold(first);
    for b in &boxes[1..] {
        cutter = cutter.union(&box_manifold(b));
    }
    for &(a, b, r) in cyls {
        let d = mesh::sub(b, a);
        let len = mesh::length(d).max(0.05);
        let z = mesh::scale(d, 1.0 / len);
        let x = mesh::perpendicular(z);
        let y = mesh::cross(z, x);
        let cyl = Manifold::cylinder(len as f64, r as f64, r as f64, ((r * 14.0) as i32).clamp(32, 96), false)
            .transform(&[x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2], a[0], a[1], a[2]].map(|v| v as f64));
        cutter = cutter.union(&cyl);
    }
    let (inside, outside) = solid.split(&cutter);
    if inside.is_empty() || outside.is_empty() {
        eprintln!("ActionCraft box cut: the box {} {} (box {:?})", if inside.is_empty() { "missed" } else { "swallowed" }, part.name, boxes.first());
        return None;
    }
    // keep only the piece at the pin; the rest of what the box caught goes back to the body
    let mut pieces = inside.decompose();
    let dist = |mm: &Manifold| {
        let p = from_m(mm, part);
        p.positions.par_iter().map(|q| mesh::length(mesh::sub(*q, pin))).reduce(|| f32::MAX, f32::min)
    };
    let best = (0..pieces.len()).min_by(|&a, &b| dist(&pieces[a]).partial_cmp(&dist(&pieces[b])).unwrap_or(std::cmp::Ordering::Equal))?;
    let mut child = pieces.remove(best);
    let mut body = outside;
    // anything else the box caught goes with whichever side it actually touches (it shares faces
    // with it); a piece touching neither stays with the body
    if !pieces.is_empty() {
        let key = |q: &V3| [(q[0] * 50.0).round() as i64, (q[1] * 50.0).round() as i64, (q[2] * 50.0).round() as i64];
        let child_keys: std::collections::HashSet<[i64; 3]> = from_m(&child, part).positions.iter().map(key).collect();
        // a piece the cutter didn't cut at all (none of it lies on the cutter's surface) was wholly
        // inside: with `keep_whole_inside` (the head) it goes with the cut-off piece — a separate hair,
        // ear or crest shell is never left behind on the body
        let on_cutter = |q: &V3| {
            boxes.iter().any(|b| mesh::dot(mesh::sub(*q, b.origin), mesh::normalize(b.n)).abs() < 2e-3)
                || cyls.iter().any(|&(a, c, r)| {
                    let d = mesh::sub(c, a);
                    let len = mesh::length(d).max(1e-6);
                    let z = mesh::scale(d, 1.0 / len);
                    let w = mesh::sub(*q, a);
                    let t = mesh::dot(w, z);
                    t >= -2e-3 && t <= len + 2e-3 && (mesh::length(mesh::sub(w, mesh::scale(z, t))) - r).abs() < 2e-3
                })
        };
        for extra in pieces {
            let ep = from_m(&extra, part);
            let whole = keep_whole_inside && !ep.positions.iter().any(on_cutter);
            if whole || ep.positions.iter().any(|q| child_keys.contains(&key(q))) {
                child = child.union(&extra);
            } else {
                body = body.union(&extra);
            }
        }
    }
    let child = from_m(&child, part);
    let body = from_m(&body, part);
    if child.tris.is_empty() || body.tris.is_empty() {
        return None;
    }
    Some((body, child))
}

/// Full CSG difference through the Manifold kernel: `solid` minus `cutter`.
/// Compiled whenever the `manifold` feature is on (the default). This is the
/// in-process path for subtractive socket / range-of-motion / pin-channel carving;
/// joint sockets are still built additively through Blender today, so it is the
/// public API the next step wires into the joint pipeline.
#[cfg(feature = "manifold")]
#[allow(dead_code)] // public API: exercised by the unit test below, wired into joints next
pub fn csg_difference(solid: &Part, cutter: &Part) -> Option<Part> {
    use manifold_csg::Manifold;
    // manifold-csg 0.4.x: from_mesh_f32 takes flat vertex props (3 per vertex) and
    // flat triangle indices; to_mesh_f32 returns (flat verts, n_props, flat tris).
    let flat_verts = |p: &Part| {
        p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect::<Vec<f32>>()
    };
    let flat_tris = |p: &Part| {
        p.tris.iter().flat_map(|t| [t[0], t[1], t[2]]).collect::<Vec<u32>>()
    };
    let a = Manifold::from_mesh_f32(&flat_verts(solid), 3, &flat_tris(solid)).ok()?;
    let b = Manifold::from_mesh_f32(&flat_verts(cutter), 3, &flat_tris(cutter)).ok()?;
    let (vp, _, tv) = (&a - &b).to_mesh_f32();
    if vp.is_empty() || tv.is_empty() {
        return None;
    }
    let mut out = Part::new(&solid.name, solid.color);
    out.positions = vp.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
    out.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
    Some(out)
}
