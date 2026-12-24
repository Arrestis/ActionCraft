//! Mesh data, primitive builders, sample generators, file I/O (STL / OBJ),
//! manifold checks, scale normalisation, plane cutting and sculpt brushes.
//!
//! Units are millimetres. The viewport is Y-up; the figure stands on Y = 0.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

pub const FIGURE_HEIGHT_MM: f32 = 140.0; // 5.5 inch

pub type V3 = [f32; 3];

pub fn add(a: V3, b: V3) -> V3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
pub fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn scale(a: V3, s: f32) -> V3 { [a[0] * s, a[1] * s, a[2] * s] }
pub fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: V3) -> f32 { dot(a, a).sqrt() }
pub fn normalize(a: V3) -> V3 {
    let l = length(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}
pub fn lerp(a: V3, b: V3, t: f32) -> V3 { add(a, scale(sub(b, a), t)) }

/// Any vector perpendicular to `n` (unit length).
pub fn perpendicular(n: V3) -> V3 {
    let t = if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    normalize(cross(n, t))
}

/// Rotation of `p` around axis `axis` (unit) by `angle` radians (Rodrigues).
pub fn rotate_axis(p: V3, axis: V3, angle: f32) -> V3 {
    let (s, c) = angle.sin_cos();
    add(add(scale(p, c), scale(cross(axis, p), s)), scale(axis, dot(axis, p) * (1.0 - c)))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub positions: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
    pub color: [u8; 3],
    pub visible: bool,
    /// Joint point this part rotates around when posed.
    pub pivot: V3,
    /// Parent part index (pose hierarchy).
    pub parent: Option<usize>,
    /// Pose angles in degrees: bend forward/back (X), twist (Y), bend sideways (Z).
    #[serde(default)]
    pub pose: V3,
}

impl Part {
    pub fn new(name: &str, color: [u8; 3]) -> Self {
        Self {
            name: name.to_string(),
            positions: Vec::new(),
            tris: Vec::new(),
            color,
            visible: true,
            pivot: [0.0; 3],
            parent: None,
            pose: [0.0; 3],
        }
    }

    pub fn append(&mut self, other: &Part) {
        let off = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.tris.extend(other.tris.iter().map(|t| [t[0] + off, t[1] + off, t[2] + off]));
    }

    pub fn bounds(&self) -> (V3, V3) {
        let fold = |(mut lo, mut hi): (V3, V3), p: &V3| {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            (lo, hi)
        };
        let empty = ([f32::MAX; 3], [f32::MIN; 3]);
        if self.positions.len() < 100_000 {
            return self.positions.iter().fold(empty, fold);
        }
        // big parts: all cores (this is asked for many times a frame on multi-million-point meshes)
        use rayon::prelude::*;
        self.positions.par_chunks(32_768).map(|c| c.iter().fold(empty, fold)).reduce(
            || empty,
            |a, b| ([a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])], [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])]),
        )
    }

    pub fn centroid(&self) -> V3 {
        let (lo, hi) = self.bounds();
        scale(add(lo, hi), 0.5)
    }

    pub fn vertex_normals(&self) -> Vec<V3> {
        let mut n = vec![[0.0f32; 3]; self.positions.len()];
        for t in &self.tris {
            let a = self.positions[t[0] as usize];
            let b = self.positions[t[1] as usize];
            let c = self.positions[t[2] as usize];
            let fn_ = cross(sub(b, a), sub(c, a));
            for &i in t {
                n[i as usize] = add(n[i as usize], fn_);
            }
        }
        n.into_iter().map(normalize).collect()
    }

    pub fn neighbours(&self) -> Vec<Vec<u32>> {
        let mut nb: Vec<Vec<u32>> = vec![Vec::new(); self.positions.len()];
        for t in &self.tris {
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                if !nb[a as usize].contains(&b) {
                    nb[a as usize].push(b);
                }
                if !nb[b as usize].contains(&a) {
                    nb[b as usize].push(a);
                }
            }
        }
        nb
    }

    /// Lossless import step: share only corners at bit-identical positions (STL repeats each corner per
    /// triangle). Nothing moves and no triangle is dropped, so every original face and detail stays.
    pub fn share_identical(&mut self) {
        let mut map: HashMap<[u32; 3], u32> = HashMap::new();
        let mut out: Vec<V3> = Vec::new();
        let remap: Vec<u32> = self
            .positions
            .iter()
            .map(|p| {
                *map.entry([p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]).or_insert_with(|| {
                    out.push(*p);
                    (out.len() - 1) as u32
                })
            })
            .collect();
        self.positions = out;
        for t in self.tris.iter_mut() {
            *t = [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]];
        }
    }

    /// Merge vertices closer than `eps` so the surface is connected.
    pub fn weld(&mut self, eps: f32) {
        // grid hash that also looks in the neighbouring cells, so two points a hair apart on either
        // side of a cell boundary still merge
        //
        // Same result as merging the points one by one in file order (each point joins the first
        // earlier kept point within `eps`, searching the neighbour cells in a fixed order), but the
        // work runs on every CPU core: cells are found by sorting instead of hashing, and only the
        // few points that have a close earlier neighbour need the one-by-one pass.
        use rayon::prelude::*;
        let eps = eps.max(1e-6);
        let inv = 1.0 / eps;
        let n = self.positions.len();
        if n == 0 {
            return;
        }
        let pos = &self.positions;
        let cell = |p: &V3| [(p[0] * inv).floor() as i64, (p[1] * inv).floor() as i64, (p[2] * inv).floor() as i64];
        let keys: Vec<[i64; 3]> = pos.par_iter().map(cell).collect();
        let mut sorted: Vec<u32> = (0..n as u32).collect();
        sorted.par_sort_unstable_by(|&a, &b| keys[a as usize].cmp(&keys[b as usize]).then(a.cmp(&b)));
        // all points of one cell, in index order
        let cell_range = |k: [i64; 3]| -> &[u32] {
            let lo = sorted.partition_point(|&i| keys[i as usize] < k);
            let hi = lo + sorted[lo..].partition_point(|&i| keys[i as usize] == k);
            &sorted[lo..hi]
        };
        const NB: [[i64; 3]; 27] = {
            let mut o = [[0i64; 3]; 27];
            let mut i = 0;
            let mut dx = -1;
            while dx <= 1 {
                let mut dy = -1;
                while dy <= 1 {
                    let mut dz = -1;
                    while dz <= 1 {
                        o[i] = [dx, dy, dz];
                        i += 1;
                        dz += 1;
                    }
                    dy += 1;
                }
                dx += 1;
            }
            o
        };
        // which points have any earlier point within eps (only those can be merged)
        let close: Vec<bool> = (0..n)
            .into_par_iter()
            .map(|i| {
                let k = keys[i];
                NB.iter().any(|d| cell_range([k[0] + d[0], k[1] + d[1], k[2] + d[2]]).iter().take_while(|&&j| (j as usize) < i).any(|&j| length(sub(pos[j as usize], pos[i])) <= eps))
            })
            .collect();
        // target[i] = the original index of the kept point i merges into (i itself if it's kept)
        let mut target: Vec<u32> = (0..n as u32).collect();
        let mut kept = vec![true; n];
        for i in 0..n {
            if !close[i] {
                continue;
            }
            let k = keys[i];
            'search: for d in NB.iter() {
                for &j in cell_range([k[0] + d[0], k[1] + d[1], k[2] + d[2]]) {
                    if j as usize >= i {
                        break;
                    }
                    if kept[j as usize] && length(sub(pos[j as usize], pos[i])) <= eps {
                        target[i] = j;
                        kept[i] = false;
                        break 'search;
                    }
                }
            }
        }
        // new index of every kept point, in order
        let mut new_index = vec![0u32; n];
        let mut out: Vec<V3> = Vec::with_capacity(n);
        for i in 0..n {
            if kept[i] {
                new_index[i] = out.len() as u32;
                out.push(pos[i]);
            }
        }
        let remap: Vec<u32> = (0..n).into_par_iter().map(|i| new_index[target[i] as usize]).collect();
        self.positions = out;
        self.tris = self
            .tris
            .par_iter()
            .map(|t| [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]])
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .collect();
    }

    /// Remove pairs of identical, opposite-facing triangles (two cut caps pressed
    /// together), which re-joins pieces that were cut and then put back together.
    pub fn remove_twin_faces(&mut self) {
        let key = |t: &[u32; 3]| {
            let mut k = *t;
            k.sort_unstable();
            k
        };
        // sort the sorted-corner keys on all cores; any key seen twice is a twin
        use rayon::prelude::*;
        let mut keys: Vec<[u32; 3]> = self.tris.par_iter().map(key).collect();
        keys.par_sort_unstable();
        let twins: std::collections::HashSet<[u32; 3]> = keys.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]).collect();
        if twins.is_empty() {
            return;
        }
        let tris = std::mem::take(&mut self.tris);
        self.tris = tris.into_par_iter().filter(|t| !twins.contains(&key(t))).collect();
    }

    /// Subdivide, then relax only the curved areas (Taubin smoothing, which doesn't shrink),
    /// so round shapes get rounder while box edges and cut faces stay sharp.
    pub fn smooth_subdivide(&mut self) {
        self.weld(1e-4);
        self.subdivide();
        let normals = self.vertex_normals();
        let nb = self.neighbours();
        let curved: Vec<bool> = (0..self.positions.len())
            .map(|i| !nb[i].is_empty() && nb[i].iter().all(|&j| dot(normals[i], normals[j as usize]) > 0.82))
            .collect();
        for _ in 0..3 {
            for factor in [0.5f32, -0.53] {
                let old = self.positions.clone();
                for i in 0..old.len() {
                    if !curved[i] {
                        continue;
                    }
                    let mut avg = [0.0; 3];
                    for &j in &nb[i] {
                        avg = add(avg, old[j as usize]);
                    }
                    avg = scale(avg, 1.0 / nb[i].len() as f32);
                    self.positions[i] = add(old[i], scale(sub(avg, old[i]), factor));
                }
            }
        }
    }

    /// Loop-free midpoint subdivision (each triangle becomes four).
    pub fn subdivide(&mut self) {
        let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
        let mut tris = Vec::with_capacity(self.tris.len() * 4);
        let old = std::mem::take(&mut self.tris);
        for t in old {
            let mut m = [0u32; 3];
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                m[k] = *mids.entry(key).or_insert_with(|| {
                    let p = lerp(self.positions[a as usize], self.positions[b as usize], 0.5);
                    self.positions.push(p);
                    (self.positions.len() - 1) as u32
                });
            }
            tris.push([t[0], m[0], m[2]]);
            tris.push([t[1], m[1], m[0]]);
            tris.push([t[2], m[2], m[1]]);
            tris.push([m[0], m[1], m[2]]);
        }
        self.tris = tris;
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    pub parts: Vec<Part>,
}

impl Model {
    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for part in &self.parts {
            if part.positions.is_empty() {
                continue;
            }
            let (a, b) = part.bounds();
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        if lo[0] > hi[0] {
            return ([0.0; 3], [0.0; 3]);
        }
        (lo, hi)
    }

    pub fn tri_count(&self) -> usize { self.parts.iter().map(|p| p.tris.len()).sum() }

    /// Scale uniformly so the model is `height` mm tall, standing on Y = 0, centred in X/Z.
    pub fn normalize_height(&mut self, height: f32) -> f32 {
        let (lo, hi) = self.bounds();
        let h = hi[1] - lo[1];
        if h <= 1e-6 {
            return 1.0;
        }
        let s = height / h;
        let c = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
        for part in &mut self.parts {
            for p in &mut part.positions {
                *p = scale(sub(*p, c), s);
            }
            part.pivot = scale(sub(part.pivot, c), s);
        }
        s
    }

    pub fn manifold_report(&self) -> ManifoldReport {
        let mut r = ManifoldReport::default();
        for part in &self.parts {
            let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
            for t in &part.tris {
                for k in 0..3 {
                    let a = t[k];
                    let b = t[(k + 1) % 3];
                    let key = if a < b { (a, b) } else { (b, a) };
                    *edges.entry(key).or_insert(0) += 1;
                }
            }
            let boundary = edges.values().filter(|&&c| c == 1).count();
            let non_manifold = edges.values().filter(|&&c| c > 2).count();
            if boundary == 0 && non_manifold == 0 {
                r.closed_parts += 1;
            } else {
                r.open_parts.push(part.name.clone());
            }
            r.boundary_edges += boundary;
            r.non_manifold_edges += non_manifold;
        }
        r
    }
}

#[derive(Clone, Debug, Default)]
pub struct ManifoldReport {
    pub closed_parts: usize,
    pub open_parts: Vec<String>,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
}

impl ManifoldReport {
    pub fn is_watertight(&self) -> bool { self.boundary_edges == 0 && self.non_manifold_edges == 0 }
    pub fn summary(&self) -> String {
        if self.is_watertight() {
            format!("Watertight: all {} parts are closed (manifold)", self.closed_parts)
        } else {
            format!(
                "Not watertight: {} open edges, {} non-manifold edges in {} part(s)",
                self.boundary_edges,
                self.non_manifold_edges,
                self.open_parts.len()
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Primitive builders (closed, outward-facing, counter-clockwise triangles)
// ---------------------------------------------------------------------------

pub fn make_box(center: V3, size: V3) -> Part {
    let h = scale(size, 0.5);
    let mut p = Part::new("box", [200, 200, 200]);
    for i in 0..8 {
        let x = if i & 1 == 0 { -h[0] } else { h[0] };
        let y = if i & 2 == 0 { -h[1] } else { h[1] };
        let z = if i & 4 == 0 { -h[2] } else { h[2] };
        p.positions.push(add(center, [x, y, z]));
    }
    let quads = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    for q in quads {
        p.tris.push([q[0], q[1], q[2]]);
        p.tris.push([q[0], q[2], q[3]]);
    }
    p
}

/// Frustum/cylinder between points `a` and `b` with radii `ra`, `rb`.
pub fn make_cylinder(a: V3, b: V3, ra: f32, rb: f32, segs: usize) -> Part {
    let mut p = Part::new("cylinder", [200, 200, 200]);
    let axis = normalize(sub(b, a));
    let u = perpendicular(axis);
    let v = cross(axis, u);
    for (c, r) in [(a, ra), (b, rb)] {
        for i in 0..segs {
            let t = i as f32 / segs as f32 * std::f32::consts::TAU;
            let d = add(scale(u, t.cos() * r), scale(v, t.sin() * r));
            p.positions.push(add(c, d));
        }
    }
    let ca = p.positions.len() as u32;
    p.positions.push(a);
    let cb = p.positions.len() as u32;
    p.positions.push(b);
    let n = segs as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        p.tris.push([i, j, n + j]);
        p.tris.push([i, n + j, n + i]);
        p.tris.push([ca, j, i]);
        p.tris.push([cb, n + i, n + j]);
    }
    p
}

pub fn make_ellipsoid(c: V3, r: V3, segs: usize, rings: usize) -> Part {
    let mut p = Part::new("ellipsoid", [200, 200, 200]);
    p.positions.push(add(c, [0.0, -r[1], 0.0]));
    for j in 1..rings {
        let phi = std::f32::consts::PI * (j as f32 / rings as f32) - std::f32::consts::FRAC_PI_2;
        for i in 0..segs {
            let th = std::f32::consts::TAU * i as f32 / segs as f32;
            p.positions.push(add(
                c,
                [r[0] * phi.cos() * th.cos(), r[1] * phi.sin(), r[2] * phi.cos() * th.sin()],
            ));
        }
    }
    p.positions.push(add(c, [0.0, r[1], 0.0]));
    let top = (p.positions.len() - 1) as u32;
    let s = segs as u32;
    let ring = |j: u32, i: u32| 1 + j * s + (i % s);
    for i in 0..s {
        p.tris.push([0, ring(0, i), ring(0, i + 1)]);
    }
    for j in 0..(rings as u32 - 2) {
        for i in 0..s {
            p.tris.push([ring(j, i), ring(j + 1, i), ring(j + 1, i + 1)]);
            p.tris.push([ring(j, i), ring(j + 1, i + 1), ring(j, i + 1)]);
        }
    }
    let last = rings as u32 - 2;
    for i in 0..s {
        p.tris.push([top, ring(last, i + 1), ring(last, i)]);
    }
    p
}

/// Thick-walled tube along Y (a socket sleeve / test ring).
pub fn make_tube(center: V3, r_in: f32, r_out: f32, height: f32, segs: usize) -> Part {
    let mut p = Part::new("tube", [200, 200, 200]);
    let y0 = center[1] - height * 0.5;
    let y1 = center[1] + height * 0.5;
    // rings: 0 outer-bottom, 1 outer-top, 2 inner-bottom, 3 inner-top
    for (r, y) in [(r_out, y0), (r_out, y1), (r_in, y0), (r_in, y1)] {
        for i in 0..segs {
            let t = i as f32 / segs as f32 * std::f32::consts::TAU;
            p.positions.push([center[0] + r * t.cos(), y, center[2] + r * t.sin()]);
        }
    }
    let n = segs as u32;
    let ob = 0;
    let ot = n;
    let ib = 2 * n;
    let it = 3 * n;
    for i in 0..n {
        let j = (i + 1) % n;
        // outer wall (normals out)
        p.tris.push([ob + i, ot + i, ot + j]);
        p.tris.push([ob + i, ot + j, ob + j]);
        // inner wall (normals in)
        p.tris.push([ib + i, ib + j, it + j]);
        p.tris.push([ib + i, it + j, it + i]);
        // top annulus
        p.tris.push([ot + i, it + i, it + j]);
        p.tris.push([ot + i, it + j, ot + j]);
        // bottom annulus
        p.tris.push([ob + i, ob + j, ib + j]);
        p.tris.push([ob + i, ib + j, ib + i]);
    }
    p
}

fn named(mut p: Part, name: &str, color: [u8; 3], pivot: V3, parent: Option<usize>) -> Part {
    p.name = name.to_string();
    p.color = color;
    p.pivot = pivot;
    p.parent = parent;
    p
}

// ---------------------------------------------------------------------------
// Sample generators
// ---------------------------------------------------------------------------

/// A 140 mm (5.5 inch) articulated test mannequin made of separate parts.
pub fn test_figure() -> Model {
    let skin = [214, 170, 140];
    let shirt = [70, 120, 200];
    let pants = [60, 66, 80];
    let boots = [90, 60, 45];
    let mut parts: Vec<Part> = Vec::new();
    // 0 pelvis (root)
    let mut pelvis = make_ellipsoid([0.0, 72.0, 0.0], [12.5, 8.0, 8.0], 20, 12);
    pelvis = named(pelvis, "Pelvis", pants, [0.0, 72.0, 0.0], None);
    parts.push(pelvis);
    // 1 torso
    let mut torso = make_cylinder([0.0, 79.0, 0.0], [0.0, 106.0, 0.0], 10.5, 14.0, 22);
    torso.append(&make_ellipsoid([0.0, 106.0, 0.0], [17.0, 6.0, 8.5], 22, 10));
    parts.push(named(torso, "Torso", shirt, [0.0, 80.0, 0.0], Some(0)));
    // 2 neck
    parts.push(named(make_cylinder([0.0, 110.0, 0.0], [0.0, 119.0, 0.0], 4.2, 4.0, 14), "Neck", skin, [0.0, 111.0, 0.0], Some(1)));
    // 3 head
    parts.push(named(make_ellipsoid([0.0, 129.5, 0.5], [8.6, 10.5, 9.6], 24, 16), "Head", skin, [0.0, 119.0, 0.0], Some(2)));
    for (side, sx) in [("L", 1.0f32), ("R", -1.0f32)] {
        let torso_i = 1;
        // upper arm
        let ua = make_cylinder([sx * 20.0, 106.0, 0.0], [sx * 22.0, 84.0, 0.0], 4.6, 4.0, 16);
        let mut ua = named(ua, &format!("Upper Arm {side}"), shirt, [sx * 20.0, 106.0, 0.0], Some(torso_i));
        ua.append(&make_ellipsoid([sx * 20.0, 106.0, 0.0], [5.2, 5.2, 5.2], 14, 8));
        let ua_i = parts.len();
        parts.push(ua);
        let fa = make_cylinder([sx * 22.0, 84.0, 0.0], [sx * 23.0, 63.0, 0.0], 3.8, 3.1, 16);
        let fa_i = parts.len();
        parts.push(named(fa, &format!("Forearm {side}"), skin, [sx * 22.0, 84.0, 0.0], Some(ua_i)));
        let hand = make_ellipsoid([sx * 23.2, 57.5, 0.0], [2.8, 5.5, 4.0], 12, 8);
        parts.push(named(hand, &format!("Hand {side}"), skin, [sx * 23.0, 63.0, 0.0], Some(fa_i)));
    }
    for (side, sx) in [("L", 1.0f32), ("R", -1.0f32)] {
        let th = make_cylinder([sx * 7.2, 70.0, 0.0], [sx * 6.5, 38.0, 0.0], 6.2, 4.8, 18);
        let th_i = parts.len();
        parts.push(named(th, &format!("Thigh {side}"), pants, [sx * 7.2, 70.0, 0.0], Some(0)));
        let sh = make_cylinder([sx * 6.5, 38.0, 0.0], [sx * 6.5, 7.0, 0.0], 4.9, 3.6, 18);
        let sh_i = parts.len();
        parts.push(named(sh, &format!("Shin {side}"), boots, [sx * 6.5, 38.0, 0.0], Some(th_i)));
        let foot = make_box([sx * 6.5, 3.5, 3.0], [8.0, 7.0, 19.0]);
        parts.push(named(foot, &format!("Foot {side}"), boots, [sx * 6.5, 7.0, 0.0], Some(sh_i)));
    }
    Model { name: "Test Figure (140 mm / 5.5 in)".into(), parts }
}

/// Two limb blocks joined by a peg and a socket sleeve sized to `clearance`.
pub fn limb_block(clearance: f32, peg_d: f32) -> Model {
    let r = peg_d * 0.5;
    let lower = named(make_box([0.0, 12.0, 0.0], [18.0, 24.0, 18.0]), "Lower Block", [120, 170, 220], [0.0, 24.0, 0.0], None);
    let peg = named(make_cylinder([0.0, 24.0, 0.0], [0.0, 34.0, 0.0], r, r, 32), "Peg", [240, 180, 80], [0.0, 24.0, 0.0], Some(0));
    let mut upper = make_tube([0.0, 31.0, 0.0], r + clearance, r + 5.0, 14.0, 32);
    upper.append(&make_box([0.0, 50.0, 0.0], [18.0, 24.0, 18.0]));
    let upper = named(upper, "Upper Block + Socket", [150, 200, 140], [0.0, 25.0, 0.0], Some(0));
    Model { name: format!("Limb Block (peg {:.1} mm, clearance {:.2} mm)", peg_d, clearance), parts: vec![lower, peg, upper] }
}

/// A strip of fixed pegs and matching rings stepping through clearances.
pub fn calibration_strip(peg_d: f32, from: f32, to: f32, step: f32) -> Model {
    let r = peg_d * 0.5;
    let mut steps = Vec::new();
    let mut c = from;
    while c <= to + 1e-4 {
        steps.push(c);
        c += step;
    }
    let pitch = 14.0;
    let len = steps.len() as f32 * pitch + 6.0;
    let x0 = -len * 0.5;
    let mut base = make_box([0.0, 2.0, 0.0], [len, 4.0, 12.0]);
    for (i, _) in steps.iter().enumerate() {
        let x = x0 + 10.0 + i as f32 * pitch;
        base.append(&make_cylinder([x, 4.0, 0.0], [x, 12.0, 0.0], r, r, 32));
        // notch marks: i+1 small bumps so each step is identifiable after printing
        for k in 0..=i.min(8) {
            base.append(&make_box([x - 4.0 + k as f32 * 1.0, 4.3, 5.2], [0.6, 0.6, 1.0]));
        }
    }
    let mut parts = vec![named(base, "Peg Strip", [150, 160, 175], [0.0, 0.0, 0.0], None)];
    for (i, c) in steps.iter().enumerate() {
        let x = x0 + 10.0 + i as f32 * pitch;
        let ring = make_tube([x, 3.0, 18.0], r + c, r + c + 2.0, 6.0, 40);
        parts.push(named(ring, &format!("Ring {:.2} mm", c), [240, 170, 70], [x, 3.0, 18.0], None));
    }
    Model { name: format!("Tolerance Calibration Strip ({:.2}-{:.2} mm)", from, to), parts }
}

// ---------------------------------------------------------------------------
// File I/O
// ---------------------------------------------------------------------------

/// STL files are Z-up; the viewport is Y-up.
fn zup_to_yup(p: V3) -> V3 { [p[0], p[2], -p[1]] }
fn yup_to_zup(p: V3) -> V3 { [p[0], -p[2], p[1]] }

pub fn load_stl(path: &Path) -> Result<Model, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut part = Part::new("Imported", [190, 190, 200]);
    let is_binary = data.len() >= 84 && {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        84 + n * 50 == data.len()
    };
    if is_binary {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        for i in 0..n {
            let o = 84 + i * 50 + 12;
            let f = |k: usize| f32::from_le_bytes([data[o + k * 4], data[o + k * 4 + 1], data[o + k * 4 + 2], data[o + k * 4 + 3]]);
            let base = part.positions.len() as u32;
            for v in 0..3 {
                part.positions.push(zup_to_yup([f(v * 3), f(v * 3 + 1), f(v * 3 + 2)]));
            }
            part.tris.push([base, base + 1, base + 2]);
        }
    } else {
        let text = String::from_utf8_lossy(&data);
        let mut cur: Vec<V3> = Vec::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if it.next() == Some("vertex") {
                let v: Vec<f32> = it.filter_map(|s| s.parse().ok()).collect();
                if v.len() == 3 {
                    cur.push(zup_to_yup([v[0], v[1], v[2]]));
                }
                if cur.len() == 3 {
                    let base = part.positions.len() as u32;
                    part.positions.extend_from_slice(&cur);
                    part.tris.push([base, base + 1, base + 2]);
                    cur.clear();
                }
            }
        }
    }
    if part.tris.is_empty() {
        return Err("No triangles found in STL file".into());
    }
    // zero-decimation import: keep every triangle exactly as in the file
    part.share_identical();
    part.name = file_stem(path);
    Ok(Model { name: file_stem(path), parts: vec![part] })
}

pub fn load_obj(path: &Path) -> Result<Model, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut verts: Vec<V3> = Vec::new();
    let mut groups: Vec<(String, Vec<[usize; 3]>)> = vec![(file_stem(path), Vec::new())];
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let v: Vec<f32> = it.take(3).filter_map(|s| s.parse().ok()).collect();
                if v.len() == 3 {
                    verts.push([v[0], v[1], v[2]]);
                }
            }
            Some("o") | Some("g") => {
                let name = it.collect::<Vec<_>>().join(" ");
                if groups.last().map(|g| g.1.is_empty()).unwrap_or(false) {
                    groups.last_mut().unwrap().0 = name;
                } else {
                    groups.push((name, Vec::new()));
                }
            }
            Some("f") => {
                let idx: Vec<usize> = it
                    .filter_map(|s| s.split('/').next()?.parse::<i64>().ok())
                    .map(|i| if i < 0 { (verts.len() as i64 + i) as usize } else { (i - 1) as usize })
                    .collect();
                for k in 1..idx.len().saturating_sub(1) {
                    groups.last_mut().unwrap().1.push([idx[0], idx[k], idx[k + 1]]);
                }
            }
            _ => {}
        }
    }
    let palette = [[120, 170, 220], [214, 170, 140], [150, 200, 140], [240, 180, 80], [190, 140, 210], [200, 120, 120]];
    let mut model = Model { name: file_stem(path), parts: Vec::new() };
    for (gi, (name, faces)) in groups.into_iter().filter(|g| !g.1.is_empty()).enumerate() {
        let mut map: HashMap<usize, u32> = HashMap::new();
        let mut part = Part::new(&name, palette[gi % palette.len()]);
        for f in faces {
            let mut t = [0u32; 3];
            for k in 0..3 {
                let vi = f[k];
                if vi >= verts.len() {
                    return Err(format!("Face refers to missing vertex {}", vi + 1));
                }
                t[k] = *map.entry(vi).or_insert_with(|| {
                    part.positions.push(verts[vi]);
                    (part.positions.len() - 1) as u32
                });
            }
            part.tris.push(t);
        }
        part.pivot = part.centroid();
        model.parts.push(part);
    }
    if model.parts.is_empty() {
        return Err("No faces found in OBJ file".into());
    }
    Ok(model)
}

pub fn save_obj(model: &Model, path: &Path, only_visible: bool) -> Result<(), String> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    writeln!(out, "# ActionCraft export - units: millimetres, Y up").ok();
    let mut base = 1usize;
    for part in model.parts.iter().filter(|p| p.visible || !only_visible) {
        writeln!(out, "o {}", part.name.replace(' ', "_")).ok();
        for p in &part.positions {
            writeln!(out, "v {:.5} {:.5} {:.5}", p[0], p[1], p[2]).ok();
        }
        for t in &part.tris {
            writeln!(out, "f {} {} {}", t[0] as usize + base, t[1] as usize + base, t[2] as usize + base).ok();
        }
        base += part.positions.len();
    }
    out.flush().map_err(|e| e.to_string())
}

pub fn save_stl(parts: &[&Part], path: &Path) -> Result<(), String> {
    let n: usize = parts.iter().map(|p| p.tris.len()).sum();
    let mut buf = Vec::with_capacity(84 + n * 50);
    let mut header = [0u8; 80];
    let h = b"ActionCraft binary STL - millimetres, Z up";
    header[..h.len()].copy_from_slice(h);
    buf.extend_from_slice(&header);
    buf.extend_from_slice(&(n as u32).to_le_bytes());
    for part in parts {
        for t in &part.tris {
            let a = yup_to_zup(part.positions[t[0] as usize]);
            let b = yup_to_zup(part.positions[t[1] as usize]);
            let c = yup_to_zup(part.positions[t[2] as usize]);
            let nrm = normalize(cross(sub(b, a), sub(c, a)));
            for v in [nrm, a, b, c] {
                for k in 0..3 {
                    buf.extend_from_slice(&v[k].to_le_bytes());
                }
            }
            buf.extend_from_slice(&[0, 0]);
        }
    }
    std::fs::write(path, buf).map_err(|e| e.to_string())
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mesh".into())
}

// ---------------------------------------------------------------------------
// Plane cut with capping
// ---------------------------------------------------------------------------

/// Split `part` by the plane (point, normal). Returns (below, above) or None if
/// the plane misses the part. Cut faces are capped so both halves stay closed.
pub fn cut_part(part: &Part, point: V3, normal: V3) -> Option<(Part, Part)> {
    use rayon::prelude::*;
    let n = normalize(normal);
    let d: Vec<f32> = part.positions.par_iter().map(|p| dot(sub(*p, point), n)).collect();
    let has_neg = d.par_iter().any(|&x| x < -1e-5);
    let has_pos = d.par_iter().any(|&x| x > 1e-5);
    if !(has_neg && has_pos) {
        return None;
    }
    let mut halves = [Part::new(&format!("{} (lower)", part.name), part.color), Part::new(&format!("{} (upper)", part.name), part.color)];
    // vertex maps per side (flat arrays: much faster than hashing millions of vertices) and shared
    // edge intersection points
    let mut vmap: [DenseMap; 2] = [DenseMap::new(part.positions.len()), DenseMap::new(part.positions.len())];
    let mut emap: [HashMap<(u32, u32), u32>; 2] = [HashMap::new(), HashMap::new()];
    let mut segments: Vec<(V3, V3)> = Vec::new();
    let side_of = |i: u32| if d[i as usize] >= 0.0 { 1usize } else { 0usize };

    for t in &part.tris {
        let s = [side_of(t[0]), side_of(t[1]), side_of(t[2])];
        if s[0] == s[1] && s[1] == s[2] {
            let h = &mut halves[s[0]];
            let mut nt = [0u32; 3];
            for k in 0..3 {
                nt[k] = *vmap[s[0]].entry(t[k]).or_insert_with(|| {
                    h.positions.push(part.positions[t[k] as usize]);
                    (h.positions.len() - 1) as u32
                });
            }
            h.tris.push(nt);
            continue;
        }
        // rotate so that vertex `lone` is alone on its side
        let lone = (0..3).find(|&k| s[k] != s[(k + 1) % 3] && s[k] != s[(k + 2) % 3]).unwrap();
        let a = t[lone];
        let b = t[(lone + 1) % 3];
        let c = t[(lone + 2) % 3];
        // always computed from the lower vertex index, so the two triangles sharing an edge
        // get bit-identical crossing points (otherwise tiny float differences leave open edges)
        let interp = |i: u32, j: u32| {
            let (i, j) = if i < j { (i, j) } else { (j, i) };
            let pi = part.positions[i as usize];
            let pj = part.positions[j as usize];
            let ti = d[i as usize] / (d[i as usize] - d[j as usize]);
            lerp(pi, pj, ti)
        };
        let pab = interp(a, b);
        let pac = interp(a, c);
        let sa = s[lone];
        let so = 1 - sa;
        // helper to fetch/create vertex in half `h`
        let mut get_v = |h: usize, key: VertKey, halves: &mut [Part; 2]| -> u32 {
            match key {
                VertKey::Orig(i) => *vmap[h].entry(i).or_insert_with(|| {
                    halves[h].positions.push(part.positions[i as usize]);
                    (halves[h].positions.len() - 1) as u32
                }),
                VertKey::Edge(i, j, p) => {
                    let k = if i < j { (i, j) } else { (j, i) };
                    *emap[h].entry(k).or_insert_with(|| {
                        halves[h].positions.push(p);
                        (halves[h].positions.len() - 1) as u32
                    })
                }
            }
        };
        // lone side: triangle a, ab, ac
        let va = get_v(sa, VertKey::Orig(a), &mut halves);
        let vab = get_v(sa, VertKey::Edge(a, b, pab), &mut halves);
        let vac = get_v(sa, VertKey::Edge(a, c, pac), &mut halves);
        halves[sa].tris.push([va, vab, vac]);
        // other side: quad ab, b, c, ac
        let wab = get_v(so, VertKey::Edge(a, b, pab), &mut halves);
        let wb = get_v(so, VertKey::Orig(b), &mut halves);
        let wc = get_v(so, VertKey::Orig(c), &mut halves);
        let wac = get_v(so, VertKey::Edge(a, c, pac), &mut halves);
        halves[so].tris.push([wab, wb, wc]);
        halves[so].tris.push([wab, wc, wac]);
        segments.push((pab, pac));
    }
    // Cap: chain segments into loops and fan-fill from each loop's centre.
    let loops = chain_loops(&segments);
    for lp in loops {
        if lp.len() < 3 {
            continue;
        }
        let mut c = [0.0; 3];
        for p in &lp {
            c = add(c, *p);
        }
        c = scale(c, 1.0 / lp.len() as f32);
        // orientation: compute loop normal
        let mut ln = [0.0; 3];
        for i in 0..lp.len() {
            ln = add(ln, cross(sub(lp[i], c), sub(lp[(i + 1) % lp.len()], c)));
        }
        let forward = dot(ln, n) > 0.0;
        for (h, want_up) in [(0usize, true), (1usize, false)] {
            let half = &mut halves[h];
            let base = half.positions.len() as u32;
            half.positions.push(c);
            for p in &lp {
                half.positions.push(*p);
            }
            let m = lp.len() as u32;
            for i in 0..m {
                let j = (i + 1) % m;
                // lower half's cap faces +n, upper half's cap faces -n
                if forward == want_up {
                    half.tris.push([base, base + 1 + i, base + 1 + j]);
                } else {
                    half.tris.push([base, base + 1 + j, base + 1 + i]);
                }
            }
        }
    }
    for h in halves.iter_mut() {
        h.weld(1e-4);
    }
    let [lower, upper] = halves;
    Some((lower, upper))
}

enum VertKey {
    Orig(u32),
    Edge(u32, u32, V3),
}

/// A vertex-index map backed by a flat array (`u32::MAX` = not mapped yet), with the same
/// `entry(..).or_insert_with(..)` shape as the HashMap it replaces.
pub struct DenseMap(Vec<u32>);

pub struct DenseEntry<'a>(&'a mut u32);

impl DenseMap {
    pub fn new(n: usize) -> Self { DenseMap(vec![u32::MAX; n]) }
    pub fn entry(&mut self, k: u32) -> DenseEntry<'_> { DenseEntry(&mut self.0[k as usize]) }
}

impl<'a> DenseEntry<'a> {
    pub fn or_insert_with(self, f: impl FnOnce() -> u32) -> &'a mut u32 {
        if *self.0 == u32::MAX {
            *self.0 = f();
        }
        self.0
    }}

pub fn chain_loops(segs: &[(V3, V3)]) -> Vec<Vec<V3>> {
    let key = |p: V3| [(p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64, (p[2] * 1e4).round() as i64];
    let mut adj: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        adj.entry(key(s.0)).or_default().push(i);
        adj.entry(key(s.1)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut loops = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut lp = vec![segs[start].0];
        let mut cur = segs[start].1;
        let first = key(segs[start].0);
        let mut guard = 0;
        while key(cur) != first && guard < segs.len() + 2 {
            guard += 1;
            lp.push(cur);
            let next = adj.get(&key(cur)).and_then(|v| v.iter().copied().find(|&i| !used[i]));
            match next {
                Some(i) => {
                    used[i] = true;
                    cur = if key(segs[i].0) == key(cur) { segs[i].1 } else { segs[i].0 };
                }
                None => break,
            }
        }
        loops.push(lp);
    }
    loops
}

// ---------------------------------------------------------------------------
// Ray picking and sculpt brushes
// ---------------------------------------------------------------------------

/// Closest hit of a ray against visible parts: (part index, hit point, distance).
pub fn raycast(model: &Model, origin: V3, dir: V3) -> Option<(usize, V3)> {
    let mut best: Option<(usize, V3, f32)> = None;
    for (pi, part) in model.parts.iter().enumerate() {
        if !part.visible {
            continue;
        }
        for t in &part.tris {
            let a = part.positions[t[0] as usize];
            let b = part.positions[t[1] as usize];
            let c = part.positions[t[2] as usize];
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let pv = cross(dir, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-9 {
                continue;
            }
            let inv = 1.0 / det;
            let tv = sub(origin, a);
            let u = dot(tv, pv) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let qv = cross(tv, e1);
            let v = dot(dir, qv) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let dist = dot(e2, qv) * inv;
            if dist > 0.0 && best.map(|b| dist < b.2).unwrap_or(true) {
                best = Some((pi, add(origin, scale(dir, dist)), dist));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Brush {
    Smooth,
    PushPull,
    Flatten,
    Crease,
    /// drag a patch of surface with the pointer (Nomad's Move)
    Grab,
    /// build up volume toward a plane above the surface (Nomad's Clay)
    Clay,
    /// even swelling along the normals (Nomad's Inflate)
    Inflate,
    /// pull the surface in toward the stroke line, no depth change
    Pinch,
    /// flatten only what sticks up above the local plane
    Scrape,
}

impl Brush {
    pub fn label(self) -> &'static str {
        match self {
            Brush::Smooth => "Smooth",
            Brush::PushPull => "Push / Pull",
            Brush::Flatten => "Flatten / Trim",
            Brush::Crease => "Crease / Sharpen",
            Brush::Grab => "Move (Grab)",
            Brush::Clay => "Clay / Build",
            Brush::Inflate => "Inflate",
            Brush::Pinch => "Pinch",
            Brush::Scrape => "Scrape",
        }
    }
}

/// One sculpt dab on part `pi` at `hit` (part space), plus the X-mirrored dab when symmetry is on.
/// The mirror dab goes to every visible part, so it lands on the matching limb on the other side.
#[allow(clippy::too_many_arguments)]
pub fn sculpt_dab(model: &mut Model, pi: usize, hit: V3, brush: Brush, radius: f32, strength: f32, invert: bool, symmetry: bool) {
    if pi >= model.parts.len() {
        return;
    }
    apply_brush(&mut model.parts[pi], hit, brush, radius, strength, invert);
    if symmetry && hit[0].abs() > radius * 0.5 {
        let mirror = [-hit[0], hit[1], hit[2]];
        for p in model.parts.iter_mut().filter(|p| p.visible) {
            apply_brush(p, mirror, brush, radius, strength, invert);
        }
    }
}

/// Undo / redo history of whole-model snapshots.
#[derive(Default)]
pub struct History {
    pub undo: Vec<Model>,
    pub redo: Vec<Model>,
}

impl History {
    pub const LIMIT: usize = 40;
    /// Remember `current` before a change.
    pub fn push(&mut self, current: &Model) {
        self.undo.push(current.clone());
        if self.undo.len() > Self::LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn undo(&mut self, current: Model) -> Option<Model> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }
    pub fn redo(&mut self, current: Model) -> Option<Model> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }
}

/// Apply one dab of `brush` centred at `hit` on part `pi`.
pub fn apply_brush(part: &mut Part, hit: V3, brush: Brush, radius: f32, strength: f32, invert: bool) {
    let r2 = radius * radius;
    let affected: Vec<(usize, f32)> = part
        .positions
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let d2 = dot(sub(*p, hit), sub(*p, hit));
            if d2 < r2 {
                let x = 1.0 - (d2 / r2).sqrt();
                Some((i, x * x * (3.0 - 2.0 * x))) // smoothstep falloff
            } else {
                None
            }
        })
        .collect();
    if affected.is_empty() {
        return;
    }
    let normals = part.vertex_normals();
    let mut area_n = [0.0; 3];
    let mut area_c = [0.0; 3];
    let mut wsum = 0.0;
    for &(i, w) in &affected {
        area_n = add(area_n, scale(normals[i], w));
        area_c = add(area_c, scale(part.positions[i], w));
        wsum += w;
    }
    let area_n = normalize(area_n);
    let area_c = scale(area_c, 1.0 / wsum.max(1e-6));
    let sign = if invert { -1.0 } else { 1.0 };
    match brush {
        Brush::Smooth => {
            let nb = part.neighbours();
            let old = part.positions.clone();
            for &(i, w) in &affected {
                if nb[i].is_empty() {
                    continue;
                }
                let mut avg = [0.0; 3];
                for &j in &nb[i] {
                    avg = add(avg, old[j as usize]);
                }
                avg = scale(avg, 1.0 / nb[i].len() as f32);
                part.positions[i] = lerp(old[i], avg, (w * strength).min(1.0));
            }
        }
        Brush::PushPull => {
            for &(i, w) in &affected {
                part.positions[i] = add(part.positions[i], scale(normals[i], sign * w * strength * radius * 0.12));
            }
        }
        Brush::Flatten => {
            for &(i, w) in &affected {
                let p = part.positions[i];
                let dist = dot(sub(p, area_c), area_n);
                part.positions[i] = sub(p, scale(area_n, dist * (w * strength).min(1.0)));
            }
        }
        Brush::Crease => {
            for &(i, w) in &affected {
                let p = part.positions[i];
                let to_c = sub(hit, p);
                let tangential = sub(to_c, scale(area_n, dot(to_c, area_n)));
                let moved = add(p, scale(tangential, w * strength * 0.25));
                part.positions[i] = sub(moved, scale(area_n, sign * w * strength * radius * 0.06));
            }
        }
        // the newer brushes live in the fast sculpt engine (crate::sculpt)
        Brush::Grab | Brush::Clay | Brush::Inflate | Brush::Pinch | Brush::Scrape => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_watertight_and_140mm() {
        let mut fig = test_figure();
        assert!(fig.manifold_report().is_watertight());
        let (lo, hi) = fig.bounds();
        assert!((hi[1] - lo[1] - FIGURE_HEIGHT_MM).abs() < 1.0);
        fig.normalize_height(FIGURE_HEIGHT_MM);
        assert!(limb_block(0.2, 5.0).manifold_report().is_watertight());
        assert!(calibration_strip(5.0, 0.1, 0.5, 0.05).manifold_report().is_watertight());
    }

    #[test]
    fn cut_keeps_both_halves_closed() {
        let cyl = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 5.0, 4.0, 24);
        let (lo, hi) = cut_part(&cyl, [0.0, 17.3, 0.0], [0.0, 1.0, 0.0]).expect("plane hits");
        let m = Model { name: "t".into(), parts: vec![lo, hi] };
        assert!(m.manifold_report().is_watertight(), "{}", m.manifold_report().summary());
        let ball = make_ellipsoid([0.0; 3], [8.0, 10.0, 9.0], 20, 12);
        let (a, b) = cut_part(&ball, [0.0, 2.0, 0.0], normalize([0.3, 1.0, 0.1])).unwrap();
        let m = Model { name: "t".into(), parts: vec![a, b] };
        assert!(m.manifold_report().is_watertight(), "{}", m.manifold_report().summary());
    }

    #[test]
    fn stl_and_obj_round_trip() {
        let fig = test_figure();
        let dir = std::env::temp_dir();
        let stl = dir.join("ac_test.stl");
        let parts: Vec<&Part> = fig.parts.iter().collect();
        save_stl(&parts, &stl).unwrap();
        let back = load_stl(&stl).unwrap();
        assert_eq!(back.tri_count(), fig.tri_count());
        let obj = dir.join("ac_test.obj");
        save_obj(&fig, &obj, false).unwrap();
        let back = load_obj(&obj).unwrap();
        assert_eq!(back.parts.len(), fig.parts.len());
        assert!(back.manifold_report().is_watertight());
    }

    /// A dense sphere (subdivided ellipsoid) to sculpt on.
    fn ball() -> Part {
        let mut p = make_ellipsoid([0.0, 0.0, 0.0], [10.0, 10.0, 10.0], 32, 16);
        p.weld(1e-4);
        p.subdivide();
        p
    }

    fn radius_at(p: &Part, dir: V3) -> f32 {
        // distance from the centre of the vertex closest to direction `dir`
        let d = normalize(dir);
        p.positions.iter().max_by(|a, b| dot(normalize(**a), d).partial_cmp(&dot(normalize(**b), d)).unwrap()).map(|v| length(*v)).unwrap()
    }

    #[test]
    fn brushes_change_the_surface_as_expected() {
        let top = [0.0, 10.0, 0.0];
        // push/pull (inflate) moves the surface outward, inverted moves it inward
        let mut p = ball();
        apply_brush(&mut p, top, Brush::PushPull, 4.0, 0.5, false);
        assert!(radius_at(&p, top) > 10.1, "inflate");
        let mut p = ball();
        apply_brush(&mut p, top, Brush::PushPull, 4.0, 0.5, true);
        assert!(radius_at(&p, top) < 9.9, "deflate");
        // flatten pulls the dome toward a plane: the top comes down
        let mut p = ball();
        for _ in 0..5 {
            apply_brush(&mut p, top, Brush::Flatten, 5.0, 0.8, false);
        }
        assert!(radius_at(&p, top) < 9.9, "flatten");
        // crease pulls the surface in under the brush
        let mut p = ball();
        apply_brush(&mut p, top, Brush::Crease, 4.0, 0.8, false);
        assert!(radius_at(&p, top) < 10.0, "crease");
        // smooth removes a spike
        let mut p = ball();
        let spike = p.positions.iter().enumerate().max_by(|a, b| a.1[1].partial_cmp(&b.1[1]).unwrap()).unwrap().0;
        p.positions[spike][1] += 3.0;
        let before = p.positions[spike][1];
        let tip = p.positions[spike];
        apply_brush(&mut p, tip, Brush::Smooth, 4.0, 1.0, false);
        assert!(p.positions[spike][1] < before - 1.0, "smooth");
        // the far side is untouched by any brush
        assert!((radius_at(&p, [0.0, -1.0, 0.0]) - 10.0).abs() < 0.05);
    }

    #[test]
    fn symmetry_mirrors_strokes_across_x() {
        let mut m = Model { name: "sym".into(), parts: vec![ball()] };
        let left = [7.07, 7.07, 0.0];
        sculpt_dab(&mut m, 0, left, Brush::PushPull, 3.0, 0.6, false, true);
        let l = radius_at(&m.parts[0], left);
        let r = radius_at(&m.parts[0], [-7.07, 7.07, 0.0]);
        assert!(l > 10.1 && (l - r).abs() < 0.02, "left {l} right {r}");
        // without symmetry only one side moves
        let mut m = Model { name: "nosym".into(), parts: vec![ball()] };
        sculpt_dab(&mut m, 0, left, Brush::PushPull, 3.0, 0.6, false, false);
        assert!((radius_at(&m.parts[0], [-7.07, 7.07, 0.0]) - 10.0).abs() < 0.05);
    }

    #[test]
    fn undo_redo_history() {
        let mut h = History::default();
        let a = Model { name: "a".into(), parts: vec![ball()] };
        let mut b = a.clone();
        b.name = "b".into();
        let mut c = a.clone();
        c.name = "c".into();
        h.push(&a); // a -> b
        h.push(&b); // b -> c
        let cur = h.undo(c).unwrap();
        assert_eq!(cur.name, "b");
        let cur = h.undo(cur).unwrap();
        assert_eq!(cur.name, "a");
        assert!(h.undo(cur.clone()).is_none());
        let cur = h.redo(cur).unwrap();
        assert_eq!(cur.name, "b");
        // a new change clears redo
        h.push(&cur);
        assert!(h.redo.is_empty());
        for _ in 0..60 {
            h.push(&cur);
        }
        assert_eq!(h.undo.len(), History::LIMIT);
    }
}
