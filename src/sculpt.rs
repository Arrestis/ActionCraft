//! Fast sculpting on multi-million-triangle figures (Nomad-style responsiveness).
//!
//! The old brushes rebuilt the whole part's normals and neighbour lists on every dab, and the
//! view then re-uploaded the whole mesh. Here a per-part [`Cache`] (vertex → triangles, built once
//! on all cores and kept while the topology doesn't change) lets every dab touch only the vertices
//! under the brush. Each dab reports which vertices moved (with their new normals), so the GPU
//! view patches just those vertices in video memory.
//!
//! Also here: the **Grab** brush (drag a patch of surface around) and **limb posing** (swing a
//! limb about a joint with a smooth blend across the joint, to widen the gap between arm and body
//! or repose an imported figure).

use crate::mesh::*;
use rayon::prelude::*;

/// Vertex → triangle adjacency for one part (CSR), valid while its buffers keep their shape.
pub struct Cache {
    id: (usize, usize, usize),
    offs: Vec<u32>,
    vt: Vec<u32>,
}

impl Cache {
    pub fn build(p: &Part) -> Self {
        let n = p.positions.len();
        let mut count = vec![0u32; n + 1];
        for t in &p.tris {
            for &i in t {
                count[i as usize + 1] += 1;
            }
        }
        for i in 0..n {
            count[i + 1] += count[i];
        }
        let offs = count.clone();
        let mut fill = count;
        let mut vt = vec![0u32; offs[n] as usize];
        for (ti, t) in p.tris.iter().enumerate() {
            for &i in t {
                let k = &mut fill[i as usize];
                vt[*k as usize] = ti as u32;
                *k += 1;
            }
        }
        Self { id: Self::id_of(p), offs, vt }
    }

    fn id_of(p: &Part) -> (usize, usize, usize) {
        (p.positions.len(), p.tris.as_ptr() as usize, p.tris.len())
    }

    pub fn valid_for(&self, p: &Part) -> bool {
        self.id == Self::id_of(p)
    }

    fn tris_of(&self, v: usize) -> &[u32] {
        &self.vt[self.offs[v] as usize..self.offs[v + 1] as usize]
    }

    /// Area-weighted vertex normal (the same as the full-mesh normals the view uses).
    pub fn normal(&self, p: &Part, v: usize) -> V3 {
        let mut n = [0.0f32; 3];
        for &t in self.tris_of(v) {
            let t = p.tris[t as usize];
            let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
            n = add(n, cross(sub(b, a), sub(c, a)));
        }
        normalize(n)
    }

    /// The vertices sharing a triangle with `v`.
    pub fn neighbours(&self, p: &Part, v: usize, out: &mut Vec<u32>) {
        out.clear();
        for &t in self.tris_of(v) {
            for &j in &p.tris[t as usize] {
                if j as usize != v && !out.contains(&j) {
                    out.push(j);
                }
            }
        }
    }
}

/// Closest ray hit (part index, point), on all cores.
pub fn raycast(model: &Model, origin: V3, dir: V3) -> Option<(usize, V3)> {
    let best = model
        .parts
        .par_iter()
        .enumerate()
        .filter(|(_, p)| p.visible)
        .filter_map(|(pi, part)| {
            part.tris
                .par_iter()
                .filter_map(|t| {
                    let a = part.positions[t[0] as usize];
                    let e1 = sub(part.positions[t[1] as usize], a);
                    let e2 = sub(part.positions[t[2] as usize], a);
                    let pv = cross(dir, e2);
                    let det = dot(e1, pv);
                    if det.abs() < 1e-9 {
                        return None;
                    }
                    let inv = 1.0 / det;
                    let tv = sub(origin, a);
                    let u = dot(tv, pv) * inv;
                    if !(0.0..=1.0).contains(&u) {
                        return None;
                    }
                    let qv = cross(tv, e1);
                    let v = dot(dir, qv) * inv;
                    if v < 0.0 || u + v > 1.0 {
                        return None;
                    }
                    let dist = dot(e2, qv) * inv;
                    (dist > 0.0).then_some(dist)
                })
                .min_by(|a, b| a.total_cmp(b))
                .map(|d| (pi, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    best.map(|(pi, d)| (pi, add(origin, scale(dir, d))))
}

/// Brush falloff curve (how the strength fades toward the edge of the brush).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Falloff {
    #[default]
    Smooth,
    Sharp,
    Flat,
}

impl Falloff {
    pub const ALL: [Falloff; 3] = [Falloff::Smooth, Falloff::Sharp, Falloff::Flat];
    pub fn label(self) -> &'static str {
        match self {
            Falloff::Smooth => "Smooth",
            Falloff::Sharp => "Sharp",
            Falloff::Flat => "Flat",
        }
    }
    /// weight for `x` = 1 at the centre … 0 at the edge
    pub fn weight(self, x: f32) -> f32 {
        match self {
            Falloff::Smooth => x * x * (3.0 - 2.0 * x),
            Falloff::Sharp => x * x * x,
            Falloff::Flat => (x * 5.0).min(1.0),
        }
    }
}

/// The vertices within `radius` of `hit`, with a smoothstep falloff weight.
pub fn gather(p: &Part, hit: V3, radius: f32) -> Vec<(u32, f32)> {
    gather_with(p, hit, radius, Falloff::Smooth)
}

/// [`gather`] with a chosen falloff curve.
pub fn gather_with(p: &Part, hit: V3, radius: f32, falloff: Falloff) -> Vec<(u32, f32)> {
    let r2 = radius * radius;
    p.positions
        .par_iter()
        .enumerate()
        .filter_map(|(i, q)| {
            let d = sub(*q, hit);
            let d2 = dot(d, d);
            (d2 < r2).then(|| (i as u32, falloff.weight(1.0 - (d2 / r2).sqrt())))
        })
        .collect()
}

/// The moved vertices plus their one-ring (whose normals changed too).
pub fn ring_of(p: &Part, cache: &Cache, moved: &[u32]) -> Vec<u32> {
    let mut seen = std::collections::HashSet::with_capacity(moved.len() * 2);
    let mut nb = Vec::new();
    for &v in moved {
        seen.insert(v);
        cache.neighbours(p, v as usize, &mut nb);
        seen.extend(nb.iter().copied());
    }
    let mut out: Vec<u32> = seen.into_iter().collect();
    out.sort_unstable();
    out
}

/// One brush dab using only the vertices under the brush. Returns the moved vertices.
#[allow(dead_code)]
pub fn dab(p: &mut Part, cache: &Cache, hit: V3, brush: Brush, radius: f32, strength: f32, invert: bool) -> Vec<u32> {
    let affected = gather(p, hit, radius);
    dab_with(p, cache, hit, affected, brush, radius, strength, invert)
}

/// [`dab`] with the vertices under the brush already gathered.
#[allow(clippy::too_many_arguments)]
pub fn dab_with(p: &mut Part, cache: &Cache, hit: V3, affected: Vec<(u32, f32)>, brush: Brush, radius: f32, strength: f32, invert: bool) -> Vec<u32> {
    if affected.is_empty() {
        return Vec::new();
    }
    let normals: Vec<V3> = affected.par_iter().map(|&(i, _)| cache.normal(p, i as usize)).collect();
    let mut area_n = [0.0; 3];
    let mut area_c = [0.0; 3];
    let mut wsum = 0.0;
    for (k, &(i, w)) in affected.iter().enumerate() {
        area_n = add(area_n, scale(normals[k], w));
        area_c = add(area_c, scale(p.positions[i as usize], w));
        wsum += w;
    }
    let area_n = normalize(area_n);
    let area_c = scale(area_c, 1.0 / wsum.max(1e-6));
    let sign = if invert { -1.0 } else { 1.0 };
    let new: Vec<V3> = {
        let pr = &*p;
        affected
            .par_iter()
            .enumerate()
            .map(|(k, &(i, w))| {
                let i = i as usize;
                let q = pr.positions[i];
                match brush {
                    Brush::Smooth => {
                        let mut nb = Vec::with_capacity(8);
                        cache.neighbours(pr, i, &mut nb);
                        if nb.is_empty() {
                            return q;
                        }
                        let avg = scale(nb.iter().fold([0.0; 3], |a, &j| add(a, pr.positions[j as usize])), 1.0 / nb.len() as f32);
                        lerp(q, avg, (w * strength).min(1.0))
                    }
                    Brush::PushPull => add(q, scale(normals[k], sign * w * strength * radius * 0.12)),
                    Brush::Flatten => {
                        let dist = dot(sub(q, area_c), area_n);
                        sub(q, scale(area_n, dist * (w * strength).min(1.0)))
                    }
                    Brush::Crease => {
                        let to_c = sub(hit, q);
                        let tangential = sub(to_c, scale(area_n, dot(to_c, area_n)));
                        let moved = add(q, scale(tangential, w * strength * 0.25));
                        sub(moved, scale(area_n, sign * w * strength * radius * 0.06))
                    }
                    // Grab moves with the pointer (see `grab`); a plain dab does nothing
                    Brush::Grab => q,
                    Brush::Clay => {
                        // fill up toward a plane a little above the surface (never digs, unless inverted)
                        let target = add(area_c, scale(area_n, sign * radius * 0.08 * strength.sqrt()));
                        let dist = dot(sub(q, target), area_n);
                        if dist * sign < 0.0 {
                            sub(q, scale(area_n, dist * (w * strength).min(1.0) * 0.5))
                        } else {
                            q
                        }
                    }
                    Brush::Inflate => add(q, scale(normals[k], sign * w * strength * radius * 0.05)),
                    Brush::Pinch => {
                        let to_c = sub(hit, q);
                        let tangential = sub(to_c, scale(area_n, dot(to_c, area_n)));
                        add(q, scale(tangential, sign * w * strength * 0.3))
                    }
                    Brush::Scrape => {
                        let dist = dot(sub(q, area_c), area_n);
                        if dist * sign > 0.0 {
                            sub(q, scale(area_n, dist * (w * strength).min(1.0)))
                        } else {
                            q
                        }
                    }
                }
            })
            .collect()
    };
    for (k, &(i, _)) in affected.iter().enumerate() {
        p.positions[i as usize] = new[k];
    }
    affected.into_iter().map(|a| a.0).collect()
}

/// Grab brush: move the vertices picked at the start of the stroke by `delta` (world mm), each by
/// its falloff weight.
pub fn grab(p: &mut Part, picked: &[(u32, f32)], delta: V3, strength: f32) -> Vec<u32> {
    let k = strength.clamp(0.05, 1.0).sqrt();
    for &(i, w) in picked {
        let q = &mut p.positions[i as usize];
        *q = add(*q, scale(delta, w * k));
    }
    picked.iter().map(|a| a.0).collect()
}

/// A limb chosen for posing: which part, its vertices with blend weights, the pivot and the plane
/// normal pointing into the limb.
pub struct Limb {
    pub part: usize,
    pub verts: Vec<(u32, f32)>,
    pub pivot: V3,
    pub into: V3,
}

/// Pick the limb beyond a joint: everything connected to `seed` on the far side of the plane
/// through `pivot` (normal `into`), on the same side of the body's midline when `side != 0`.
/// Vertices within `band` of the plane get a smooth blend weight, so the joint bends smoothly
/// instead of shearing.
pub fn select_limb(model: &Model, caches: &mut std::collections::HashMap<usize, Cache>, pivot: V3, into: V3, seed: V3, side: i8, band: f32) -> Option<Limb> {
    let into = normalize(into);
    // the part and vertex nearest the seed
    let (part, start) = model
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && !p.positions.is_empty())
        .filter_map(|(pi, p)| {
            p.positions
                .par_iter()
                .enumerate()
                .map(|(i, q)| (i, length(sub(*q, seed))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, d)| (pi, i, d))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(pi, i, _)| (pi, i))?;
    let p = &model.parts[part];
    if !caches.get(&part).map(|c| c.valid_for(p)).unwrap_or(false) {
        caches.insert(part, Cache::build(p));
    }
    let cache = &caches[&part];
    let ok = |q: V3| dot(sub(q, pivot), into) > 0.0 && (side == 0 || q[0] * side as f32 > 0.0);
    if !ok(p.positions[start]) {
        return None;
    }
    let mut seen = vec![false; p.positions.len()];
    let mut stack = vec![start as u32];
    seen[start] = true;
    let mut verts = Vec::new();
    let mut nb = Vec::new();
    while let Some(v) = stack.pop() {
        let q = p.positions[v as usize];
        let d = dot(sub(q, pivot), into);
        let x = (d / band.max(1e-3)).clamp(0.0, 1.0);
        verts.push((v, x * x * (3.0 - 2.0 * x)));
        cache.neighbours(p, v as usize, &mut nb);
        for &j in &nb {
            if !seen[j as usize] && ok(p.positions[j as usize]) {
                seen[j as usize] = true;
                stack.push(j);
            }
        }
    }
    Some(Limb { part, verts, pivot, into })
}

/// Rotation matrix (rows) about unit `axis` by `ang` radians.
pub fn rot(axis: V3, ang: f32) -> [[f32; 3]; 3] {
    let a = normalize(axis);
    let (s, c) = ang.sin_cos();
    let t = 1.0 - c;
    [
        [t * a[0] * a[0] + c, t * a[0] * a[1] - s * a[2], t * a[0] * a[2] + s * a[1]],
        [t * a[0] * a[1] + s * a[2], t * a[1] * a[1] + c, t * a[1] * a[2] - s * a[0]],
        [t * a[0] * a[2] - s * a[1], t * a[1] * a[2] + s * a[0], t * a[2] * a[2] + c],
    ]
}

pub fn rotate_point(p: V3, pivot: V3, axis: V3, ang: f32) -> V3 {
    let r = rot(axis, ang);
    let v = sub(p, pivot);
    add(pivot, [dot(r[0], v), dot(r[1], v), dot(r[2], v)])
}

/// Swing the limb `ang` radians about `axis` through its pivot, blended across the joint.
pub fn pose_limb(model: &mut Model, limb: &Limb, axis: V3, ang: f32) {
    let Some(p) = model.parts.get_mut(limb.part) else { return };
    let moved: Vec<(u32, V3)> = limb.verts.par_iter().map(|&(i, w)| (i, rotate_point(p.positions[i as usize], limb.pivot, axis, ang * w))).collect();
    for (i, q) in moved {
        p.positions[i as usize] = q;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_dab_matches_the_full_brush() {
        let mut a = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 5.0, 5.0, 48);
        a.smooth_subdivide();
        let mut b = a.clone();
        let hit = [5.0, 20.0, 0.0];
        for brush in [Brush::PushPull, Brush::Flatten, Brush::Crease, Brush::Smooth] {
            apply_brush(&mut a, hit, brush, 4.0, 0.5, false);
            let cache = Cache::build(&b);
            let moved = dab(&mut b, &cache, hit, brush, 4.0, 0.5, false);
            assert!(!moved.is_empty());
            for (p, q) in a.positions.iter().zip(&b.positions) {
                assert!(length(sub(*p, *q)) < 1e-4, "{brush:?}: {p:?} vs {q:?}");
            }
        }
    }

    #[test]
    fn parallel_raycast_hits_the_front() {
        let cyl = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 5.0, 5.0, 48);
        let m = Model { name: "t".into(), parts: vec![cyl] };
        let (pi, p) = raycast(&m, [0.0, 20.0, 50.0], [0.0, 0.0, -1.0]).expect("hits");
        assert_eq!(pi, 0);
        assert!((p[2] - 5.0).abs() < 0.1, "{p:?}");
    }

    #[test]
    fn limb_pose_bends_only_the_limb() {
        // an L: a body column and an arm column beside it joined by a bridge at the top
        let body = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 4.0, 4.0, 32);
        let mut m = Model { name: "t".into(), parts: vec![body] };
        let mut caches = std::collections::HashMap::new();
        // pivot at y=20 on the column, limb = the top half
        let limb = select_limb(&m, &mut caches, [0.0, 20.0, 0.0], [0.0, 1.0, 0.0], [0.0, 38.0, 0.0], 0, 3.0).expect("limb");
        let before = m.parts[0].positions.clone();
        pose_limb(&mut m, &limb, [0.0, 0.0, 1.0], 20f32.to_radians());
        for (p, q) in before.iter().zip(&m.parts[0].positions) {
            if p[1] < 19.9 {
                assert!(length(sub(*p, *q)) < 1e-5, "below the joint stays put");
            }
        }
        let top = m.parts[0].positions.iter().zip(&before).filter(|(_, b)| b[1] > 39.0).map(|(q, b)| length(sub(*q, *b))).fold(0.0f32, f32::max);
        assert!(top > 5.0, "the far end swings ({top})");
    }
}
