//! **Anatomy & Neck-Collar Scanner.** Before cutting, find the head, an optional collar (a raised
//! or stepped rim round the base of the neck: tunic collars, armour ruffs, cowls) and the neck
//! core on the imported figure, plus hair that hangs down past the neck seam.
//!
//! The figure stands on Y and faces +Z. The central column (head, neck, upper chest) is sliced
//! along Y; each slice's width (X) and depth (Z) around the neck axis give a profile:
//! * **neck** — the narrowest slice between the jaw and the shoulders (`neck_d_min`);
//! * **head** — everything above it, with its widest (jaw / ear) slice;
//! * **collar** — a sudden jump in depth *and* width a little below the neck (shoulders widen
//!   the figure sideways only, a collar widens it all round);
//! * **hair overhang** — just below the neck the back sticks out much further than the front.
//!
//! Each zone gets a confidence (0–1) so the UI can show how sure the scan is, and the cut uses the
//! neck plane and collar band it found (or the user's override).

use crate::mesh::*;
use rayon::prelude::*;

#[derive(Clone, Debug, Default)]
pub struct NeckScan {
    pub head_top: f32,
    /// widest slice above the neck (the jaw / ear plane)
    pub jaw_y: f32,
    pub head_w: f32,
    /// the neck: narrowest slice, its width (X), depth (Z), centre axis (x, z)
    pub neck_y: f32,
    pub neck_w: f32,
    pub neck_d: f32,
    pub neck_axis: (f32, f32),
    pub neck_conf: f32,
    /// a collar: (top of the rim, bottom), how much it steps out, confidence
    pub collar: Option<(f32, f32)>,
    pub collar_step: f32,
    pub collar_conf: f32,
    /// hair hanging past the neck seam: how far below the neck plane it reaches, confidence
    pub hair_below: f32,
    pub hair_conf: f32,
    /// the profile (y, width, depth) — for the UI graph
    pub profile: Vec<(f32, f32, f32)>,
}

impl NeckScan {
    pub fn neck_d_min(&self) -> f32 {
        self.neck_w.min(self.neck_d)
    }
    pub fn has_collar(&self) -> bool {
        self.collar.is_some() && self.collar_conf >= 0.35
    }
    pub fn has_hair(&self) -> bool {
        self.hair_below > 0.6 && self.hair_conf >= 0.35
    }
    pub fn summary(&self) -> String {
        let mut s = format!("Neck at {:.1} mm: {:.1} × {:.1} mm (min {:.1} mm, {:.0}% sure); head {:.1} mm tall, {:.1} mm wide at the jaw", self.neck_y, self.neck_w, self.neck_d, self.neck_d_min(), self.neck_conf * 100.0, self.head_top - self.neck_y, self.head_w);
        match self.collar {
            Some((t, b)) if self.has_collar() => s += &format!("; collar {:.1}–{:.1} mm, steps out {:.0}% ({:.0}% sure)", b, t, self.collar_step * 100.0, self.collar_conf * 100.0),
            _ => s += "; no collar",
        }
        if self.has_hair() {
            s += &format!("; hair hangs {:.1} mm below the neck seam ({:.0}% sure)", self.hair_below, self.hair_conf * 100.0);
        }
        s
    }
}

/// Scan the visible parts of `model` (best on the uncut figure).
pub fn scan(model: &Model) -> Option<NeckScan> {
    let (lo, hi) = model.bounds();
    let h = hi[1] - lo[1];
    if h < 10.0 {
        return None;
    }
    // the central column: points near the midline (the arms hang further out at neck height)
    let cx = 0.5 * (lo[0] + hi[0]);
    let half = 0.13 * h;
    let keep = |q: &V3| q[1] > lo[1] + 0.55 * h && (q[0] - cx).abs() < half;
    // the vertices, plus points along long edges (coarse meshes have few vertices per slice)
    let step = 0.45 * h / 160.0;
    let pts: Vec<V3> = model
        .parts
        .par_iter()
        .filter(|p| p.visible)
        .flat_map_iter(|p| {
            let mut v: Vec<V3> = p.positions.iter().copied().filter(keep).collect();
            for t in &p.tris {
                for k in 0..3 {
                    let (a, b) = (p.positions[t[k] as usize], p.positions[t[(k + 1) % 3] as usize]);
                    let n = (length(sub(b, a)) / step) as usize;
                    if n >= 2 && (keep(&a) || keep(&b)) {
                        for i in 1..n {
                            let q = lerp(a, b, i as f32 / n as f32);
                            if keep(&q) {
                                v.push(q);
                            }
                        }
                    }
                }
            }
            v
        })
        .collect();
    if pts.len() < 200 {
        return None;
    }
    let n = 160usize;
    let (y0, y1) = (lo[1] + 0.55 * h, hi[1]);
    let dy = (y1 - y0) / n as f32;
    // per slice: x min / max, z min / max
    let mut bins = vec![[f32::MAX, f32::MIN, f32::MAX, f32::MIN]; n];
    for q in &pts {
        let i = (((q[1] - y0) / dy) as usize).min(n - 1);
        let b = &mut bins[i];
        b[0] = b[0].min(q[0]);
        b[1] = b[1].max(q[0]);
        b[2] = b[2].min(q[2]);
        b[3] = b[3].max(q[2]);
    }
    let prof: Vec<(f32, f32, f32)> = bins.iter().enumerate().filter(|(_, b)| b[1] > b[0]).map(|(i, b)| (y0 + (i as f32 + 0.5) * dy, b[1] - b[0], b[3] - b[2])).collect();
    if prof.len() < 20 {
        return None;
    }
    let head_top = hi[1];
    // the neck: narrowest width in the band where a neck can be (below the head, above the chest)
    let band = |y: f32| y > lo[1] + 0.74 * h && y < lo[1] + 0.93 * h;
    let score = |p: &(f32, f32, f32)| p.1 + 0.3 * p.2;
    let best = prof.iter().filter(|p| band(p.0)).map(score).fold(f32::MAX, f32::min);
    if best == f32::MAX {
        return None;
    }
    // the middle of the longest run of slices within 3 % of the narrowest (an even neck is cut at its
    // middle, not at its very bottom)
    let (mut run, mut best_run) = ((0usize, 0usize), (0usize, 0usize));
    for (i, p) in prof.iter().enumerate() {
        if band(p.0) && score(p) <= best * 1.03 {
            if run.1 == 0 || run.0 + run.1 != i {
                run = (i, 0);
            }
            run.1 += 1;
            if run.1 > best_run.1 {
                best_run = run;
            }
        }
    }
    let ni = best_run.0 + best_run.1 / 2;
    let (neck_y, neck_w, neck_d) = prof[ni];
    // the head: widest slice above the neck
    let (jaw_y, head_w) = prof.iter().filter(|p| p.0 > neck_y).map(|p| (p.0, p.1)).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((neck_y, neck_w));
    // how clearly the neck pinches in: compared with the head above and the chest below
    let chest_w = prof.iter().filter(|p| p.0 < neck_y - 0.06 * h && p.0 > neck_y - 0.12 * h).map(|p| p.1).fold(0.0f32, f32::max);
    let pinch = 1.0 - neck_w / head_w.min(chest_w.max(neck_w)).max(1e-3);
    let neck_conf = (pinch / 0.25).clamp(0.0, 1.0);
    // neck axis: the middle of the neck slice
    let bi = bins.iter().enumerate().filter(|(_, b)| b[1] > b[0]).nth(ni).map(|(_, b)| *b).unwrap_or([0.0; 4]);
    let neck_axis = (0.5 * (bi[0] + bi[1]), 0.5 * (bi[2] + bi[3]));
    // collar: walking down from the neck, the first slice whose depth AND width jump by >15 %
    // over two slices, within 7 % of the height below the neck
    let mut collar = None;
    let mut collar_step = 0.0f32;
    let below: Vec<&(f32, f32, f32)> = prof.iter().filter(|p| p.0 < neck_y && p.0 > neck_y - 0.07 * h).rev().collect();
    for k in 2..below.len() {
        let (a, b) = (below[k - 2], below[k]);
        let dd = (b.2 - a.2) / a.2.max(1e-3);
        let dw = (b.1 - a.1) / a.1.max(1e-3);
        if dd > 0.15 && dw > 0.10 {
            // the rim top is where it jumps; its bottom where the depth stops growing quickly
            let top = a.0;
            let mut bottom = b.0;
            for w in below[k..].windows(2) {
                if (w[1].2 - w[0].2) / w[0].2.max(1e-3) < 0.02 {
                    bottom = w[0].0;
                    break;
                }
                bottom = w[1].0;
            }
            collar_step = dd.min(dw);
            collar = Some((top, bottom.min(top - dy)));
            break;
        }
    }
    let mut collar_conf = if collar.is_some() { (collar_step / 0.3).clamp(0.2, 1.0) } else { 0.0 };
    // a collar that flares gradually (a shirt collar) instead: it stands off the neck, so a slice
    // through it shows two walls — the neck inside, the collar outside, with a gap between — in a
    // good share of directions round the neck axis
    if collar.is_none() {
        let sectors = 16usize;
        let mut walled: Vec<(f32, f32)> = Vec::new(); // (y, share of sectors with two walls)
        let mut y = neck_y - dy;
        while y > neck_y - 0.07 * h {
            let mut rs: Vec<Vec<f32>> = vec![Vec::new(); sectors];
            for q in pts.iter().filter(|q| q[1] > y - dy * 0.5 && q[1] <= y + dy * 0.5) {
                let (dx, dz) = (q[0] - neck_axis.0, q[2] - neck_axis.1);
                let r = dx.hypot(dz);
                if r > 1.5 * neck_w.max(neck_d) {
                    continue;
                }
                let a = (dz.atan2(dx) + std::f32::consts::PI) / std::f32::consts::TAU;
                rs[((a * sectors as f32) as usize).min(sectors - 1)].push(r);
            }
            let mut two = 0;
            let mut seen = 0;
            for v in rs.iter_mut() {
                if v.len() < 4 {
                    continue;
                }
                seen += 1;
                v.sort_by(|a, b| a.total_cmp(b));
                // a radial gap of > 0.6 mm with surface on both sides
                if v.windows(2).any(|w| w[1] - w[0] > 0.6) {
                    two += 1;
                }
            }
            let share = if seen > 0 { two as f32 / seen as f32 } else { 0.0 };
            walled.push((y, share));
            y -= dy;
        }
        // the collar: the run of slices (from just under the neck) where ≥ 25 % of directions are two-walled
        let hits: Vec<&(f32, f32)> = walled.iter().filter(|w| w.1 >= 0.25).collect();
        if hits.len() >= 2 {
            let top = hits.iter().map(|w| w.0).fold(f32::MIN, f32::max);
            let bottom = hits.iter().map(|w| w.0).fold(f32::MAX, f32::min);
            let share = hits.iter().map(|w| w.1).sum::<f32>() / hits.len() as f32;
            collar = Some((top + dy * 0.5, bottom - dy * 0.5));
            collar_step = share;
            collar_conf = (share * 1.6).clamp(0.35, 1.0);
        }
    }
    // hair: just below the neck, how much further the back sticks out than the front, compared with
    // the neck itself
    let back_at = |y0: f32, y1: f32| pts.iter().filter(|q| q[1] > y0 && q[1] < y1 && (q[0] - neck_axis.0).abs() < neck_w * 0.6).map(|q| q[2]).fold(f32::MAX, f32::min);
    let front_at = |y0: f32, y1: f32| pts.iter().filter(|q| q[1] > y0 && q[1] < y1 && (q[0] - neck_axis.0).abs() < neck_w * 0.6).map(|q| q[2]).fold(f32::MIN, f32::max);
    let neck_back = back_at(neck_y - dy, neck_y + dy);
    let neck_front = front_at(neck_y - dy, neck_y + dy);
    let mut hair_below = 0.0f32;
    let mut hair_conf = 0.0f32;
    let stop = collar.map(|c| c.0).unwrap_or(neck_y - 0.06 * h);
    let mut y = neck_y - dy;
    while y > stop {
        let (b, f) = (back_at(y - dy, y), front_at(y - dy, y));
        if b == f32::MAX {
            break;
        }
        let back_out = neck_back - b;
        let front_out = f - neck_front;
        if back_out > 1.2 && back_out > 2.0 * front_out.max(0.0) {
            hair_below = neck_y - y;
            hair_conf = hair_conf.max((back_out / 3.0).clamp(0.3, 1.0));
        } else {
            break;
        }
        y -= dy;
    }
    Some(NeckScan { head_top, jaw_y, head_w, neck_y, neck_w, neck_d, neck_axis, neck_conf, collar, collar_step, collar_conf, hair_below, hair_conf, profile: prof })
}

// ------------------------------------------------------------------ head protection & collar bore

/// Where the head really ends, measured on the mesh: the underside of the chin (front) and of the
/// hair / skull (back), walking down from the jaw until the slice is just the neck again.
#[derive(Clone, Copy, Debug)]
pub struct HeadSeam {
    pub chin_low: f32,
    pub hair_low: f32,
    /// the lowest point of the head envelope (chin or hair, whichever hangs lower)
    pub head_low: f32,
    /// the seam may not go below this (the collar top, or the neck base when there is no collar)
    pub floor: f32,
    /// the seam height: at or below the head's lowest point, never through it
    pub y: f32,
    /// the head reaches down into the collar zone (no flat seam can clear it and the collar)
    pub overlap: bool,
}

/// How far below the head's lowest point the seam goes (joints trim up to 0.3 mm above the seam,
/// so this keeps every trim inside the neck stub, never on the head).
pub const HEAD_SEAM_MARGIN: f32 = 0.8;

/// The head seam for a figure (`pin_y`: the Neck / Head cut point's height — honoured when it is
/// lower, never when it would go through the head).
pub fn head_seam(part: &Part, s: &NeckScan, pin_y: f32, fig_h: f32) -> HeadSeam {
    let (ax, az) = s.neck_axis;
    let floor = match s.collar {
        Some((top, _)) if s.has_collar() => top + 0.3,
        _ => s.neck_y - 0.06 * fig_h,
    };
    let half = (0.5 * s.head_w).max(0.6 * s.neck_w);
    let top = s.jaw_y.max(s.neck_y + 1.0);
    let bottom = floor - 0.5;
    // the central column between the collar and the jaw: vertices plus points along long edges
    let step = 0.25f32;
    let keep = |q: &V3| q[1] >= bottom && q[1] <= top && (q[0] - ax).abs() < half && (q[2] - az).abs() < 0.3 * fig_h;
    let pts: Vec<V3> = part
        .tris
        .par_iter()
        .with_min_len(4096)
        .flat_map_iter(|t| {
            let mut v = Vec::new();
            for k in 0..3 {
                let (a, b) = (part.positions[t[k] as usize], part.positions[t[(k + 1) % 3] as usize]);
                if !(keep(&a) || keep(&b)) {
                    continue;
                }
                if keep(&a) {
                    v.push(a);
                }
                let n = (length(sub(b, a)) / step) as usize;
                for i in 1..n.min(64) {
                    let q = lerp(a, b, i as f32 / n as f32);
                    if keep(&q) {
                        v.push(q);
                    }
                }
            }
            v
        })
        .collect();
    let n = (((top - bottom) / step).ceil() as usize).max(1);
    let mut front = vec![f32::MIN; n];
    let mut back = vec![f32::MAX; n];
    for q in &pts {
        let i = (((q[1] - bottom) / step) as usize).min(n - 1);
        front[i] = front[i].max(q[2]);
        back[i] = back[i].min(q[2]);
    }
    let y_of = |i: usize| bottom + (i as f32 + 0.5) * step;
    // the plain neck: its front and back are the innermost front / back in the column
    let neck_front = front.iter().copied().filter(|f| *f > f32::MIN).fold(f32::MAX, f32::min);
    let neck_back = back.iter().copied().filter(|b| *b < f32::MAX).fold(f32::MIN, f32::max);
    let tol = (0.04 * s.neck_d).max(0.5);
    // walk down from the jaw while the slice still sticks out past the neck (chin in front, hair /
    // skull behind); the last such slice is the head's underside on that side
    let walk = |sticks: &dyn Fn(usize) -> Option<bool>| -> f32 {
        let mut low = top;
        for i in (0..n).rev() {
            match sticks(i) {
                Some(true) => low = y_of(i) - 0.5 * step,
                Some(false) => break,
                None => {}
            }
        }
        low
    };
    let chin_low = walk(&|i| (front[i] > f32::MIN).then(|| front[i] > neck_front + tol));
    let hair_low = walk(&|i| (back[i] < f32::MAX).then(|| back[i] < neck_back - tol));
    let mut head_low = chin_low.min(hair_low);
    if s.has_hair() {
        head_low = head_low.min(s.neck_y - s.hair_below);
    }
    let ceiling = head_low - HEAD_SEAM_MARGIN;
    let mut y = pin_y.min(ceiling);
    let mut overlap = false;
    if y < floor {
        // a pin down in the collar comes back up to the collar top — unless the head itself hangs
        // that low, then the seam stays under the head and only collar / torso is given back
        y = floor.min(ceiling);
        overlap = ceiling < floor;
    }
    HeadSeam { chin_low, hair_low, head_low, floor, y, overlap }
}

/// The collar's inner opening, measured on slices through its top opening and its middle.
#[derive(Clone, Copy, Debug)]
pub struct CollarBore {
    /// centre of the opening (x, z)
    pub center: (f32, f32),
    /// inner opening Ø (a solid collar fused to the neck: the largest pocket that keeps a 0.8 mm wall)
    pub inner_d: f32,
    /// the collar's outer perimeter: smallest Ø round the centre
    pub outer_d: f32,
    pub top: f32,
    pub bottom: f32,
    /// the collar stands off the neck (a real gap), rather than being fused to it
    pub open: bool,
}

/// Collar wall the neck pocket must keep, and the running gap round the neck.
pub const COLLAR_WALL: f32 = 0.8;
pub const NECK_GAP: f32 = 0.15;

fn point_in(poly: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut inside = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

fn dist_to(poly: &[[f32; 2]], p: [f32; 2]) -> f32 {
    let mut best = f32::MAX;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (dx * dx + dz * dz).max(1e-12);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l2).clamp(0.0, 1.0);
        let (qx, qz) = (a[0] + t * dx - p[0], a[1] + t * dz - p[1]);
        best = best.min((qx * qx + qz * qz).sqrt());
    }
    best
}

fn area(poly: &[[f32; 2]]) -> f32 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * s.abs()
}

/// Measure the collar's inner opening (see `CollarBore`). None when the scan found no collar.
pub fn measure_collar_bore(part: &Part, s: &NeckScan, fig_h: f32) -> Option<CollarBore> {
    let (top, bottom) = s.collar.filter(|_| s.has_collar())?;
    let c0 = [s.neck_axis.0, s.neck_axis.1];
    let pin = [c0[0], top, c0[1]];
    let patch = crate::anatomy::local_patch(part, pin, 0.16 * fig_h);
    // per height: (outer loop, collar inner wall when the collar stands off the neck)
    let mut levels: Vec<(Vec<[f32; 2]>, Option<Vec<[f32; 2]>>)> = Vec::new();
    for y in [top - 0.3, 0.5 * (top + bottom)] {
        let rings = crate::separate_ui::slice_rings(&patch, [c0[0], y, c0[1]], [0.0, 1.0, 0.0]);
        let mut around: Vec<Vec<[f32; 2]>> = rings.into_iter().map(|r| r.iter().map(|q| [q[0], q[2]]).collect::<Vec<_>>()).filter(|r: &Vec<[f32; 2]>| point_in(r, c0)).collect();
        if around.is_empty() {
            continue;
        }
        around.sort_by(|a, b| area(b).total_cmp(&area(a)));
        if std::env::var_os("ACTIONCRAFT_E2E_DIAG").is_some() {
            eprintln!("collar bore diag: y {y:.2}, axis ({:.2}, {:.2}), neck {:.2}×{:.2} at {:.2}, collar {top:.2}..{bottom:.2}", c0[0], c0[1], s.neck_w, s.neck_d, s.neck_y);
            for r in &around {
                let (mut a, mut b) = ([f32::MAX; 2], [f32::MIN; 2]);
                for q in r {
                    a = [a[0].min(q[0]), a[1].min(q[1])];
                    b = [b[0].max(q[0]), b[1].max(q[1])];
                }
                eprintln!("  loop area {:.2}, x {:.2}..{:.2}, z {:.2}..{:.2}, dist {:.2}", area(r), a[0], b[0], a[1], b[1], dist_to(r, c0));
            }
        }
        // the next loop in (a hole) is the collar's inner wall: the opening; a single loop means the
        // collar is fused to the neck
        levels.push((around[0].clone(), around.get(1).cloned()));
    }
    if levels.is_empty() {
        return None;
    }
    let open = levels.iter().all(|l| l.1.is_some());
    // room for a pocket centred at c at one height: inside the opening (open collar) and a collar wall
    // inside the outer surface (both)
    let room = |c: [f32; 2], l: &(Vec<[f32; 2]>, Option<Vec<[f32; 2]>>)| -> (f32, f32) {
        if !point_in(&l.0, c) {
            return (-1.0, -1.0);
        }
        let outer = dist_to(&l.0, c);
        let inner = match &l.1 {
            Some(b) if point_in(b, c) => dist_to(b, c),
            Some(_) => -1.0,
            None => outer - COLLAR_WALL,
        };
        (inner, outer)
    };
    // the collar's interior centre: the point with the most room at every height (the centre of the
    // largest circle that fits the opening all the way down), searched round the neck axis
    let span = 0.5 * s.neck_w.max(s.neck_d).max(4.0);
    let mut best = (c0, f32::MIN);
    let steps = 40;
    for i in 0..=steps {
        for j in 0..=steps {
            let c = [c0[0] - span + 2.0 * span * i as f32 / steps as f32, c0[1] - span + 2.0 * span * j as f32 / steps as f32];
            let score = levels.iter().map(|l| room(c, l).0).fold(f32::MAX, f32::min);
            if score > best.1 {
                best = (c, score);
            }
        }
    }
    let c = best.0;
    let inner_r = levels.iter().map(|l| room(c, l).0).fold(f32::MAX, f32::min);
    let outer_r = levels.iter().map(|l| room(c, l).1).fold(f32::MAX, f32::min);
    if inner_r <= 0.0 {
        return None;
    }
    Some(CollarBore { center: (c[0], c[1]), inner_d: 2.0 * inner_r, outer_d: 2.0 * outer_r, top, bottom, open })
}

/// The bore measured at the last cut (the neck joint reads it to centre and size itself).
static BORE: std::sync::Mutex<Option<CollarBore>> = std::sync::Mutex::new(None);

pub fn set_bore(b: Option<CollarBore>) {
    if let Ok(mut g) = BORE.lock() {
        *g = b;
    }
}

pub fn bore() -> Option<CollarBore> {
    BORE.lock().ok().and_then(|g| *g)
}

impl CollarBore {
    /// Largest neck / peg Ø that sits inside the opening with the running gap and keeps the collar wall.
    pub fn max_neck_d(&self) -> f32 {
        (self.inner_d - 2.0 * NECK_GAP).min(self.outer_d - 2.0 * (COLLAR_WALL + NECK_GAP))
    }
    /// Shrink `d` in 0.1 mm steps until it fits (None if it can't get down to `min_d`).
    pub fn fit(&self, d: f32, min_d: f32) -> Option<f32> {
        let mut d = d;
        while d > self.max_neck_d() + 1e-4 {
            d -= 0.1;
            if d < min_d {
                return None;
            }
        }
        Some(d)
    }
}

/// The figure's head as it was when it was cut: every vertex above the seam, for the export guard.
pub struct HeadRef {
    pub keys: std::collections::HashSet<[i64; 3]>,
}

static HEAD_REF: std::sync::Mutex<Option<HeadRef>> = std::sync::Mutex::new(None);

pub fn vkey(q: &V3) -> [i64; 3] {
    [(q[0] as f64 * 1e4).round() as i64, (q[1] as f64 * 1e4).round() as i64, (q[2] as f64 * 1e4).round() as i64]
}

/// Remember the source head (vertices above `seam` + 0.05 mm inside the head's footprint).
pub fn set_head_ref(source: &Part, seam: f32, center: (f32, f32), half: f32) -> usize {
    let keys: std::collections::HashSet<[i64; 3]> = source.positions.iter().filter(|q| q[1] > seam + 0.05 && (q[0] - center.0).abs() < half && (q[2] - center.1).abs() < half).map(vkey).collect();
    let n = keys.len();
    if let Ok(mut g) = HEAD_REF.lock() {
        *g = Some(HeadRef { keys });
    }
    n
}

/// Guard: how many of the source head's vertices are still exactly in `head` — (kept, total).
pub fn head_guard(head: &Part) -> Option<(usize, usize)> {
    let g = HEAD_REF.lock().ok()?;
    let r = g.as_ref()?;
    let have: std::collections::HashSet<[i64; 3]> = head.positions.par_iter().map(vkey).collect::<Vec<_>>().into_iter().collect();
    let kept = r.keys.par_iter().filter(|k| have.contains(*k)).count();
    Some((kept, r.keys.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test column: chest, collar ring, neck, head (and optional hair hanging at the back).
    fn figure(collar: bool, hair: bool) -> Model {
        let mut parts = vec![
            make_cylinder([0.0, 0.0, 0.0], [0.0, 110.0, 0.0], 14.0, 14.0, 48),
            make_cylinder([0.0, 110.0, 0.0], [0.0, 121.0, 0.0], 4.5, 4.5, 48),
            make_cylinder([0.0, 121.0, 0.0], [0.0, 140.0, 0.0], 8.5, 8.5, 48),
        ];
        if collar {
            parts.push(make_cylinder([0.0, 108.0, 0.0], [0.0, 113.0, 0.0], 7.5, 7.5, 48));
        }
        if hair {
            parts.push(make_cylinder([0.0, 114.0, -5.5], [0.0, 125.0, -5.5], 3.0, 3.0, 24));
        }
        Model { name: "t".into(), parts }
    }

    fn one_piece(m: &Model) -> Part {
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &m.parts {
            one.append(p);
        }
        one
    }

    /// The seam never goes through the head: it sits under the head's lowest point (the head bottom,
    /// or the hair hanging lower), even when the cut point was put higher up on the face.
    #[test]
    fn head_seam_stays_under_the_chin_and_hair() {
        let plain = figure(false, false);
        let s = scan(&plain).expect("scan");
        let hs = head_seam(&one_piece(&plain), &s, 125.0, 140.0);
        assert!(hs.y <= 121.0 - HEAD_SEAM_MARGIN + 0.3, "seam {:?}", hs);
        assert!(hs.y > 110.0, "seam fell into the chest: {:?}", hs);
        let haired = figure(false, true);
        let s = scan(&haired).expect("scan");
        let hs = head_seam(&one_piece(&haired), &s, 125.0, 140.0);
        assert!(hs.head_low <= 114.6, "hair bottom missed: {:?}", hs);
        assert!(hs.y <= hs.head_low - HEAD_SEAM_MARGIN + 1e-3, "seam cuts the hair: {:?}", hs);
    }

    /// A neck that is too wide for the collar shrinks in 0.1 mm steps until it fits with the gap and wall.
    #[test]
    fn neck_fits_inside_the_collar() {
        let b = CollarBore { center: (0.0, 0.0), inner_d: 8.0, outer_d: 10.0, top: 113.0, bottom: 108.0, open: false };
        let d = b.fit(9.0, 2.0).expect("fits");
        assert!(d <= 8.0 - 2.0 * NECK_GAP + 1e-4 && d <= 10.0 - 2.0 * (COLLAR_WALL + NECK_GAP) + 1e-4, "d {d}");
        assert!(d > b.max_neck_d() - 0.1, "shrank too far: {d}");
        assert!(b.fit(9.0, 7.8).is_none(), "should refuse when it can't fit");
    }

    #[test]
    fn finds_neck_collar_and_hair() {
        let s = scan(&figure(false, false)).expect("scan");
        assert!(s.neck_y > 113.0 && s.neck_y < 121.0, "{}", s.summary());
        assert!((s.neck_d_min() - 9.0).abs() < 1.0, "{}", s.summary());
        assert!(!s.has_hair(), "{}", s.summary());
        let c = scan(&figure(true, false)).expect("scan");
        assert!(c.has_collar(), "collar missed: {}", c.summary());
        let hcase = scan(&figure(false, true)).expect("scan");
        assert!(hcase.neck_y > 110.0, "{}", hcase.summary());
    }
}
