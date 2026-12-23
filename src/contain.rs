//! Shoulder & Joint Geometry Containment: shoulder discs, sockets, clevises, balls and pin bosses
//! must stay inside the figure's outer skin, at least the print profile's minimum wall (1.5 mm resin,
//! 2.0 mm filament) away from it, through the joint's whole swing (0°–180° for shoulders).
//!
//! The check is a multi-ray surface clearance test: from every point on the joint hardware's outer
//! surface, 14 rays find the nearest *outer* wall (crossings are counted, so overlapping shells and
//! seam caps between separated parts are seen through). If a joint is too close or breaks through, it
//! is moved inwards (shoulders: towards the centre line and slightly down into the thicker chest /
//! armpit volume) and then made smaller until it fits. Re-exported from `anatomy`.

use crate::anatomy::{snap_to_center, Region, Suggestion};
use crate::mesh::*;
use crate::settings::JointKind;

/// Result of a containment check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Containment {
    /// Smallest distance from the joint hardware to the outer skin (mm). Negative = it breaks through.
    pub margin: f32,
    pub protrudes: bool,
    /// Where the tightest spot is.
    pub worst: V3,
    /// Whether the swing envelope was checked (false = rest pose only, the quick live check).
    pub swing: bool,
}

impl Containment {
    pub fn ok(&self, min_wall: f32) -> bool {
        !self.protrudes && self.margin >= min_wall - 1e-3
    }
}

const DIRS: [V3; 14] = {
    const D: f32 = 0.577_350_3;
    [
        [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0],
        [D, D, D], [D, D, -D], [D, -D, D], [D, -D, -D], [-D, D, D], [-D, D, -D], [-D, -D, D], [-D, -D, -D],
    ]
};

/// The figure's triangles near a joint, with their outward normals.
pub struct Patch {
    /// (corners, outward normal, lies on the joint's seam)
    tris: Vec<([V3; 3], V3, bool)>,
    /// AABB tree over `tris`, so each ray only tests the triangles it can hit
    bvh: Bvh,
}

/// A simple bounding-volume hierarchy (axis-aligned boxes, median splits, small leaves).
struct Bvh {
    /// (box min, box max, first, count or child): leaves hold `count` triangles from `order[first..]`;
    /// inner nodes have count 0, left child = this + 1, right child = `first`.
    nodes: Vec<(V3, V3, u32, u32)>,
    order: Vec<u32>,
}

impl Bvh {
    fn build(tris: &[([V3; 3], V3, bool)]) -> Bvh {
        let boxes: Vec<(V3, V3, V3)> = tris
            .iter()
            .map(|(v, _, _)| {
                let lo = [v[0][0].min(v[1][0]).min(v[2][0]), v[0][1].min(v[1][1]).min(v[2][1]), v[0][2].min(v[1][2]).min(v[2][2])];
                let hi = [v[0][0].max(v[1][0]).max(v[2][0]), v[0][1].max(v[1][1]).max(v[2][1]), v[0][2].max(v[1][2]).max(v[2][2])];
                (lo, hi, scale(add(lo, hi), 0.5))
            })
            .collect();
        let mut order: Vec<u32> = (0..tris.len() as u32).collect();
        let mut nodes = Vec::with_capacity(tris.len() / 2 + 1);
        fn rec(boxes: &[(V3, V3, V3)], order: &mut [u32], first: usize, nodes: &mut Vec<(V3, V3, u32, u32)>) {
            let mut lo = [f32::MAX; 3];
            let mut hi = [f32::MIN; 3];
            for &i in order.iter() {
                let b = &boxes[i as usize];
                for k in 0..3 {
                    lo[k] = lo[k].min(b.0[k]);
                    hi[k] = hi[k].max(b.1[k]);
                }
            }
            let me = nodes.len();
            if order.len() <= 8 {
                nodes.push((lo, hi, first as u32, order.len() as u32));
                return;
            }
            nodes.push((lo, hi, 0, 0));
            let ext = sub(hi, lo);
            let ax = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
            let mid = order.len() / 2;
            order.select_nth_unstable_by(mid, |a, b| boxes[*a as usize].2[ax].partial_cmp(&boxes[*b as usize].2[ax]).unwrap_or(std::cmp::Ordering::Equal));
            let (l, r) = order.split_at_mut(mid);
            rec(boxes, l, first, nodes);
            let right = nodes.len();
            rec(boxes, r, first + mid, nodes);
            nodes[me].2 = right as u32;
        }
        if !order.is_empty() {
            rec(&boxes, &mut order, 0, &mut nodes);
        }
        Bvh { nodes, order }
    }

    /// Every triangle a ray from `o` along `d` could hit.
    fn ray_candidates(&self, o: V3, d: V3, out: &mut Vec<u32>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let hit = |lo: V3, hi: V3| {
            let (mut t0, mut t1) = (0.0f32, f32::MAX);
            for k in 0..3 {
                if d[k].abs() < 1e-12 {
                    // parallel to this slab: inside it or not at all (avoids 0 × ∞)
                    if o[k] < lo[k] - 1e-6 || o[k] > hi[k] + 1e-6 {
                        return false;
                    }
                    continue;
                }
                let (a, b) = ((lo[k] - o[k]) * inv[k], (hi[k] - o[k]) * inv[k]);
                let (a, b) = if a < b { (a, b) } else { (b, a) };
                t0 = t0.max(a);
                t1 = t1.min(b);
                if t0 > t1 {
                    return false;
                }
            }
            true
        };
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let (lo, hi, a, n) = self.nodes[i];
            if !hit(lo, hi) {
                continue;
            }
            if n > 0 {
                out.extend_from_slice(&self.order[a as usize..(a + n) as usize]);
            } else {
                stack.push(i + 1);
                stack.push(a as usize);
            }
        }
    }
}

impl Patch {
    /// Every visible part's triangles within `r` of `c` (box test).
    #[allow(dead_code)]
    pub fn around(model: &Model, c: V3, r: f32) -> Patch {
        Self::build(model, c, r, None)
    }

    /// Like `around`, but the flat end faces lying on the joint's own seam (where two parts meet, or
    /// a gap between overlapping pieces) don't count as outer skin: the joint fills that seam.
    pub fn for_joint(model: &Model, s: &Suggestion, r: f32) -> Patch {
        // only separated parts have end faces on the seam; on a one-piece figure every face is skin
        if s.parts.is_none() {
            return Self::build(model, s.point, r, None);
        }
        let (p, n) = s.cut_plane();
        Self::build(model, s.point, r, Some((p, n, (0.3 * s.diameter).max(1.5))))
    }

    fn build(model: &Model, c: V3, r: f32, seam: Option<(V3, V3, f32)>) -> Patch {
        // the triangle gather runs on all cores (same triangles, same order as before)
        use rayon::prelude::*;
        let mut tris = Vec::new();
        for part in model.parts.iter().filter(|p| p.visible) {
            let (lo, hi) = part.bounds();
            if (0..3).any(|k| lo[k] > c[k] + r || hi[k] < c[k] - r) {
                continue;
            }
            let found: Vec<([V3; 3], V3, bool)> = part
                .tris
                .par_iter()
                .with_min_len(4096)
                .filter_map(|t| {
                    let v = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
                    if v.iter().all(|p| (0..3).any(|k| (p[k] - c[k]).abs() > r)) {
                        return None;
                    }
                    let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
                    if length(n) < 1e-12 {
                        return None;
                    }
                    let n = normalize(n);
                    let on_seam = seam
                        .map(|(sp, sn, tol)| {
                            let cen = scale(add(add(v[0], v[1]), v[2]), 1.0 / 3.0);
                            dot(n, sn).abs() > 0.85 && dot(sub(cen, sp), sn).abs() < tol
                        })
                        .unwrap_or(false);
                    Some((v, n, on_seam))
                })
                .collect();
            tris.extend(found);
        }
        let bvh = Bvh::build(&tris);
        Patch { tris, bvh }
    }

    pub fn len(&self) -> usize {
        self.tris.len()
    }

    /// How far the solid reaches from `p` along `d` before the outer skin (None = `p` isn't inside).
    pub fn exit_along(&self, p: V3, d: V3) -> Option<f32> {
        let d = normalize(d);
        let mut cand = Vec::new();
        self.bvh.ray_candidates(p, d, &mut cand);
        let mut hits: Vec<(f32, i32, bool)> = cand
            .iter()
            .filter_map(|&i| {
                let (v, n, seam) = &self.tris[i as usize];
                ray_tri(p, d, v).map(|t| (t, if dot(*n, d) > 0.0 { 1 } else { -1 }, *seam))
            })
            .collect();
        outer_exit(&mut hits)
    }

    /// Distance to the outer skin from `p` (negative = `p` is outside the figure).
    pub fn clearance(&self, p: V3) -> f32 {
        let mut escapes = 0;
        let mut best = f32::MAX;
        let mut nearest_any = f32::MAX;
        let mut hits: Vec<(f32, i32, bool)> = Vec::with_capacity(16);
        let mut cand: Vec<u32> = Vec::new();
        for d in DIRS {
            hits.clear();
            self.bvh.ray_candidates(p, d, &mut cand);
            for &i in &cand {
                let (v, n, seam) = &self.tris[i as usize];
                if let Some(t) = ray_tri(p, d, v) {
                    // leaving a solid (+1) or entering one (-1), from the outward normal
                    hits.push((t, if dot(*n, d) > 0.0 { 1 } else { -1 }, *seam));
                }
            }
            if let Some(f) = hits.iter().filter(|h| !h.2).map(|h| h.0).reduce(f32::min) {
                nearest_any = nearest_any.min(f);
            }
            match outer_exit(&mut hits) {
                Some(t) => best = best.min(t),
                None => escapes += 1,
            }
        }
        if escapes * 2 > DIRS.len() || best == f32::MAX {
            -(nearest_any.min(50.0))
        } else {
            best
        }
    }
}

/// Walk the crossings along a ray from a point: how many solids hold it is the sum of leaves minus
/// enters; the outer skin is where that count first reaches zero on a face that isn't the joint's own
/// seam. None = the point isn't inside anything this way.
fn outer_exit(hits: &mut [(f32, i32, bool)]) -> Option<f32> {
    let k: i32 = hits.iter().map(|h| h.1).sum();
    if k <= 0 {
        return None;
    }
    hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut depth = k;
    for (t, sgn, seam) in hits.iter() {
        depth -= sgn;
        if depth <= 0 && !seam {
            return Some(*t);
        }
    }
    None
}

fn ray_tri(o: V3, d: V3, v: &[V3; 3]) -> Option<f32> {
    let e1 = sub(v[1], v[0]);
    let e2 = sub(v[2], v[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, v[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let w = dot(d, q) * inv;
    if w < 0.0 || u + w > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv;
    (t > 1e-5).then_some(t)
}

/// Points on the outer surface of the joint's hardware (socket / peg body, shoulder disc, clevis pin
/// bosses, ball), each marked with whether it swings with the limb.
pub fn hardware_points(s: &Suggestion, clearance: f32) -> Vec<(V3, bool)> {
    let n = normalize(s.normal);
    let u = perpendicular(n);
    let v = cross(n, u);
    let d = s.diameter.max(0.5);
    let r = d * 0.5 + clearance + s.socket_extra();
    let depth = s.effective_depth();
    let mut out = Vec::new();
    let ring = |c: V3, a: V3, b: V3, rr: f32, k: usize, moves: bool, out: &mut Vec<(V3, bool)>| {
        for i in 0..k {
            let t = i as f32 / k as f32 * std::f32::consts::TAU;
            out.push((add(c, add(scale(a, rr * t.cos()), scale(b, rr * t.sin()))), moves));
        }
    };
    // socket / peg body along the joint direction (into the body and into the limb); the limb half
    // turns together with the limb, so it is checked where it sits (not swept against the still body)
    for t in [-depth, -0.5 * depth, 0.0, 0.5 * depth, depth] {
        ring(add(s.point, scale(n, t)), u, v, r, 8, false, &mut out);
    }
    out.push((add(s.point, scale(n, -depth - 0.3)), false));
    out.push((add(s.point, scale(n, depth + 0.3)), false));
    let piv = s.pivot();
    let h = s.hinge_axis();
    let hu = perpendicular(h);
    let hv = cross(h, hu);
    match s.kind {
        // shoulder / wrist disc: a round plate turning about the hinge axis
        JointKind::SwivelHinge => {
            for off in [-0.2 * d, 0.2 * d] {
                ring(add(piv, scale(h, off)), hu, hv, 0.65 * d + clearance, 12, true, &mut out);
            }
        }
        // clevis cheeks and the pin bosses at both ends of the pin
        JointKind::Hinge | JointKind::DoublePin => {
            for side in [-1.0f32, 1.0] {
                let boss = add(piv, scale(h, side * 0.5 * d));
                ring(boss, hu, hv, 0.4 * d + clearance, 8, false, &mut out);
            }
            // the knuckle swinging inside the clevis pocket
            ring(piv, hu, hv, 0.5 * d + clearance, 10, true, &mut out);
        }
        JointKind::Ball => {
            for dd in DIRS {
                out.push((add(piv, scale(dd, r)), true));
            }
        }
        JointKind::Peg | JointKind::TBar => {}
    }
    out
}

/// The angles to check the joint through: 0°–180° for shoulders, the joint's own range otherwise.
pub fn swing_angles(s: &Suggestion) -> Vec<f32> {
    let (lo, hi) = if s.region == Region::Shoulder { (0.0, 180.0) } else if s.has_rom() { (s.rom[0], s.rom[1]) } else { (0.0, 0.0) };
    if hi - lo < 1.0 {
        return vec![0.0];
    }
    let n = ((hi - lo) / 30.0).ceil().max(1.0) as usize;
    (0..=n).map(|k| lo + (hi - lo) * k as f32 / n as f32).collect()
}

/// Check one joint. `swing`: also through its swing envelope (slower; the live check uses rest only).
pub fn check_containment(model: &Model, s: &Suggestion, clearance: f32, swing: bool) -> Containment {
    let pts = hardware_points(s, clearance);
    let reach = pts.iter().map(|(p, _)| length(sub(*p, s.point))).fold(0.0, f32::max) + 30.0;
    let patch = Patch::for_joint(model, s, reach);
    check_with(&patch, s, &pts, swing)
}

fn check_with(patch: &Patch, s: &Suggestion, pts: &[(V3, bool)], swing: bool) -> Containment {
    let mut res = Containment { margin: f32::MAX, protrudes: false, worst: s.point, swing };
    if patch.len() == 0 {
        return Containment { margin: -1.0, protrudes: true, ..res };
    }
    use rayon::prelude::*;
    let angles = if swing { swing_angles(s) } else { vec![0.0] };
    let piv = s.pivot();
    let axis = s.hinge_axis();
    // still points once, swinging points at every angle; all checked in parallel
    let mut qs: Vec<V3> = pts.iter().map(|(p, _)| *p).collect();
    for a in angles.iter().filter(|a| **a != 0.0) {
        qs.extend(pts.iter().filter(|(_, m)| *m).map(|(p, _)| add(piv, rotate_axis(sub(*p, piv), axis, a.to_radians()))));
    }
    if let Some((c, q)) = qs.par_iter().map(|q| (patch.clearance(*q), *q)).min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)) {
        res.margin = c;
        res.worst = q;
    }
    res.protrudes = res.margin < 0.0;
    res
}

/// Whether re-centring a joint to `to` keeps it in its own limb. With arms hanging down (or hands
/// resting on the thighs, sleeves brushing a jacket or kilt) the slice through the arm merges with the
/// torso or leg into one outline, and that outline's centre lies in the body: moving there always
/// "gains wall" but puts the arm joint in the chest. So a side joint may only move a short way (about
/// its own radius) and must stay on its own side, no closer to the centre line than half its distance.
pub(crate) fn stays_in_limb(s: &Suggestion, to: V3) -> bool {
    let shift = length(sub(to, s.point));
    if shift > (0.6 * s.diameter).max(2.5) {
        return false;
    }
    stays_on_side(s, to)
}

/// The side half of `stays_in_limb`: a left/right joint may not move into the body's middle (no closer
/// to the centre line than half its distance, never across it).
pub(crate) fn stays_on_side(s: &Suggestion, to: V3) -> bool {
    if s.side != 0 {
        let x0 = s.point[0] * s.side as f32;
        let x1 = to[0] * s.side as f32;
        if x1 < 0.5 * x0 || x1 < 0.0 {
            return false;
        }
    }
    true
}

/// Make a joint fit inside the figure: clamp its depth to the solid on each side, centre it in the
/// limb (shoulders instead search medially — towards the centre line — and inferiorly, down into the
/// thicker chest / armpit), and clamp its diameter, disc and clevis size until every hardware point
/// keeps `min_wall` through the whole swing. For each size, from the current one down to 2 mm, the
/// nearest spots with enough room are tried. Overridden joints are only checked. Returns the final
/// check and what was changed (plain words; None if nothing needed changing).
pub fn contain_joint(model: &Model, s: &mut Suggestion, min_wall: f32, clearance: f32, _fig_scale: f32) -> (Containment, Option<String>) {
    let pts = hardware_points(s, clearance);
    let reach = pts.iter().map(|(p, _)| length(sub(*p, s.point))).fold(0.0, f32::max) + 30.0;
    let patch = Patch::for_joint(model, s, reach);
    let mut c = check_with(&patch, s, &pts, true);
    if c.ok(min_wall) || s.contain_override {
        return (c, None);
    }
    let start = (s.point, s.diameter, s.depth);
    let before = c.margin;
    let check = |t: &Suggestion| check_with(&patch, t, &hardware_points(t, clearance), true);
    let n = normalize(s.normal);
    // the peg / socket may only go as deep as the solid reaches on each side, less the wall
    if let Some(r) = [n, scale(n, -1.0)].iter().map(|d| patch.exit_along(s.point, *d)).collect::<Option<Vec<f32>>>() {
        let room = (r.into_iter().fold(f32::MAX, f32::min) - min_wall - clearance).max(2.0);
        if s.effective_depth() > room {
            s.depth = room;
            c = check(s);
        }
    }
    if !c.ok(min_wall) && s.region != Region::Shoulder {
        if let Some(ti) = crate::scan_ui::find_target(model, s.point, s.diameter.max(4.0)) {
            if let Some((cc, _, _)) = snap_to_center(&model.parts[ti], s.point, s.normal, s.diameter).filter(|(cc, _, _)| stays_in_limb(s, *cc)) {
                let mut t = s.clone();
                t.point = cc;
                let ct = check(&t);
                if ct.margin > c.margin {
                    *s = t;
                    c = ct;
                }
            }
        }
    }
    if !c.ok(min_wall) {
        // room around the pivot at spots the joint may move to
        let side = if s.side != 0 { s.side as f32 } else if s.point[0] >= 0.0 { 1.0 } else { -1.0 };
        let piv0 = s.pivot();
        let step = 1.5f32;
        let mut grid: Vec<(f32, V3, f32)> = Vec::new(); // (distance, spot, room)
        let (xs, ys, zs): (Vec<i32>, Vec<i32>, Vec<i32>) = if s.region == Region::Shoulder {
            // medially and/or inferiorly only (a hair of slack the other way)
            // (at most 6 mm inwards and 10.5 mm down, so the arm still hangs from its shoulder; past
            // that the joint is shrunk instead)
            ((-4..=1).collect(), (-7..=1).collect(), (-3..=3).collect())
        } else {
            ((-3..=3).collect(), (-3..=3).collect(), (-3..=3).collect())
        };
        for &i in &xs {
            for &j in &ys {
                for &k in &zs {
                    let o3 = [side * i as f32 * step, j as f32 * step, k as f32 * step];
                    let q = add(piv0, o3);
                    grid.push((length(o3), q, patch.clearance(q)));
                }
            }
        }
        grid.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut best = (s.clone(), c);
        let mut d = s.diameter;
        let min_d = 2.0f32.min(s.diameter);
        'sizes: loop {
            let mut t = s.clone();
            if (d - s.diameter).abs() > 1e-4 {
                t.diameter = d;
                t.size_exact = true;
            }
            let ct = check(&t);
            if ct.margin > best.1.margin {
                best = (t.clone(), ct);
            }
            if ct.ok(min_wall) {
                break;
            }
            let r_hw = if t.kind == JointKind::SwivelHinge { 0.65 * d } else { 0.5 * d } + clearance;
            let off = sub(t.pivot(), t.point);
            for (_, q, _) in grid.iter().filter(|g| g.2 >= r_hw + min_wall).take(8) {
                let mut u = t.clone();
                u.point = sub(*q, off);
                let cu = check(&u);
                if cu.margin > best.1.margin {
                    best = (u, cu);
                }
                if cu.ok(min_wall) {
                    break 'sizes;
                }
            }
            if d <= min_d + 1e-3 {
                break;
            }
            d = (d * 0.9).max(min_d);
        }
        *s = best.0;
        c = best.1;
    }
    while !c.ok(min_wall) && s.effective_depth() > 2.5 {
        s.depth = (s.effective_depth() * 0.85).max(2.5);
        c = check(s);
    }
    // the shoulder joint moves inwards / down for room, but the cut stays on the arm's seam (the line
    // from the top of the shoulder to the armpit): only the disc and peg move
    if s.region == Region::Shoulder && s.cut_free.is_none() {
        s.cut_offset += dot(sub(start.0, s.point), n);
    }
    let mut what = Vec::new();
    let shift = length(sub(s.point, start.0));
    if shift > 0.05 {
        what.push(if s.region == Region::Shoulder { format!("moved {shift:.1} mm inwards / down") } else { format!("moved {shift:.1} mm into thicker material") });
    }
    if s.diameter < start.1 - 1e-3 {
        what.push(format!("{:.1} → {:.1} mm across", start.1, s.diameter));
    }
    if (s.depth - start.2).abs() > 1e-3 {
        what.push(format!("{:.1} mm deep", s.effective_depth()));
    }
    let msg = format!(
        "{}: wall {before:.2} → {:.2} mm ({}){}",
        s.name(),
        c.margin,
        what.join(", "),
        if c.ok(min_wall) { "" } else { " — still too close; check this joint by hand" }
    );
    (c, Some(msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearance_sees_through_seams_and_overlapping_shells() {
        // a 10 mm radius cylinder with a second shell pushed inside it
        let mut part = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 10.0, 10.0, 48);
        part.append(&make_cylinder([0.0, 10.0, 0.0], [0.0, 30.0, 0.0], 5.0, 5.0, 24));
        let model = Model { name: "t".into(), parts: vec![part] };
        let patch = Patch::around(&model, [0.0, 20.0, 0.0], 40.0);
        let c = patch.clearance([0.0, 20.0, 0.0]);
        assert!((c - 9.9).abs() < 0.3, "centre sees the outer wall, not the inner shell: {c}");
        assert!((patch.clearance([7.0, 20.0, 0.0]) - 3.0).abs() < 0.3);
        assert!(patch.clearance([12.0, 20.0, 0.0]) < 0.0, "outside is negative");
    }

    #[test]
    fn a_shoulder_dragged_into_the_deltoid_skin_is_pulled_back_inside() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let seg = crate::anatomy::auto_detect(&fig, crate::anatomy::OutfitPreset::Standard).unwrap();
        let mut s = seg.suggestions.iter().find(|s| s.region == Region::Shoulder && s.side == 1).unwrap().clone();
        crate::scan_ui::measure_and_size(&fig, &mut s, 1.5, 0.2, 1.0);
        // dragged up and out, through the top of the shoulder
        s.point = add(s.point, [1.5, 2.0, 0.0]);
        s.diameter = 7.0;
        let before = check_containment(&fig, &s, 0.2, true);
        assert!(!before.ok(1.5), "{before:?}");
        let (after, msg) = contain_joint(&fig, &mut s, 1.5, 0.2, 1.0);
        println!("{msg:?} {after:?}");
        assert!(!after.protrudes && after.margin > before.margin + 1.0, "{msg:?} {after:?}");
        // an overridden joint is reported but left alone
        let mut o = s.clone();
        o.point = add(o.point, [3.0, 6.0, 0.0]);
        o.contain_override = true;
        let at = o.point;
        let (c, m) = contain_joint(&fig, &mut o, 1.5, 0.2, 1.0);
        assert!(m.is_none() && !c.ok(1.5) && o.point == at);
    }

    #[test]
    fn auto_split_joints_all_fit_inside_the_figure() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let mut seg = crate::anatomy::auto_detect(&fig, crate::anatomy::OutfitPreset::Standard).unwrap();
        let mut bad = Vec::new();
        for s in seg.suggestions.iter_mut() {
            crate::scan_ui::measure_and_size(&fig, s, 1.5, 0.2, 1.0);
            let (c, msg) = contain_joint(&fig, s, 1.5, 0.2, 1.0);
            if c.protrudes {
                // whatever can't be fixed is flagged for the user, never passed silently
                assert!(msg.as_deref().unwrap_or("").contains("check this joint by hand"), "{msg:?}");
                bad.push(format!("{} {:.2}", s.name(), c.margin));
            }
        }
        // the sample figure's neck and head are separate shapes with a 1 mm air gap between them, so
        // the neck ball can touch air there; every other joint must fit inside
        assert!(bad.len() <= 1 && bad.iter().all(|b| b.starts_with("Neck")), "joints still breaking through: {bad:?}");
    }
}
