//! Built-in joint building (no Blender), with retaining joint designs ported from
//! **NunnBreakable Figure Joints 1.1.150** ("Retention Fix", GPL-3.0-or-later, a Blender add-on):
//!
//! * **Captive Ball Peg** (neck, shoulders, hips, wrists, ankles): the ball and its stem are fused to
//!   the body (parent) part; the limb (child) gets a concentric spherical socket whose mouth is
//!   *smaller* than the ball by a computed radial capture (8.5% of the ball radius, 0.28–0.75 mm),
//!   with four flex slits so the mouth can spread and snap over the ball. The body gets a shallow
//!   relief round the stem so the limb can tilt. Sizes follow the add-on's `solve_ball_center`.
//! * **Three-knuckle pin hinge** (elbows, knees; the add-on's Knee Pin / Diego hinge): a centre
//!   barrel on the body, two side barrels on the limb, one pin through all three — a press fit in the
//!   body, free-turning in the limb — with bend notches on both sides so the limb really folds.
//! * Fail closed: when a joint can't keep its retention (too thin for the clearance), it says so and
//!   falls back to a plain friction peg instead of silently making a socket that can't hold.
//!
//! Every step runs through the Manifold kernel, so the parts stay closed, printable solids. A snap
//! undercut is a geometric feature, not proof of a good material fit: print one joint first.

use crate::anatomy::Suggestion;
use crate::mesh::*;
use crate::settings::{JointKind, PrintSettings};

/// Character Options 5" "Silurian" preset (knee block, disc-and-peg hub, double-peg ball, ankle peg).
#[cfg(feature = "manifold")]
#[path = "silurian.rs"]
pub mod silurian;

/// What happened to one joint.
#[derive(Clone, Debug)]
pub struct JointReport {
    pub name: String,
    pub ok: bool,
    pub note: String,
    /// hardware radius (ball / barrel / peg), its socket radius, how far the hardware reaches past the
    /// seam, and the fit gap (mm)
    pub sizes: [f32; 4],
    /// the seam point, the direction the hardware points (from the part carrying it into the other
    /// part) and the hinge axis (zero for ball / peg joints) — for the preview overlay
    pub at: V3,
    pub dir: V3,
    pub hinge: V3,
    /// the limb part (the marker follows it when posed)
    pub child: String,
    /// the part that carries the hardware (ball, barrel or peg)
    pub host: String,
    /// which design was built
    pub design: &'static str,
}

#[cfg(feature = "manifold")]
fn to_m(p: &Part) -> Option<manifold_csg::Manifold> {
    let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
    let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
    let m = manifold_csg::Manifold::from_mesh_f32(&verts, 3, &tris).ok()?;
    (!m.is_empty() && m.status().is_ok()).then_some(m)
}

/// A part the kernel can take: as it is, or after a repair (near-duplicate points merged, doubled
/// faces and slivers removed, small holes filled from their rim). Parts from the older flat cut tools
/// can have a few open edges; this lets the joints still be built on them.
#[cfg(feature = "manifold")]
fn to_m_repaired(p: &Part) -> Option<(manifold_csg::Manifold, bool)> {
    if let Some(m) = to_m(p) {
        return Some((m, false));
    }
    let mut q = p.clone();
    q.weld(1e-3);
    q.remove_twin_faces();
    q.tris.retain(|t| {
        let (a, b, c) = (q.positions[t[0] as usize], q.positions[t[1] as usize], q.positions[t[2] as usize]);
        length(cross(sub(b, a), sub(c, a))) > 1e-10
    });
    fill_holes(&mut q);
    to_m(&q).map(|m| (m, true))
}

/// `fill_holes` for the limb-first workflow (limbs.rs repairs parts the same way before a Boolean).
pub fn fill_holes_pub(p: &mut Part) {
    fill_holes(p)
}

/// Close every open boundary loop with a fan from its centre (keeps the winding of the rim).
fn fill_holes(p: &mut Part) {
    use std::collections::HashMap;
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for t in &p.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    // boundary edges in the direction their triangle runs; a hole is walked the opposite way
    let mut next: HashMap<u32, u32> = HashMap::new();
    for t in &p.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if count.get(&(a.min(b), a.max(b))) == Some(&1) {
                next.insert(b, a);
            }
        }
    }
    let mut used = std::collections::HashSet::new();
    let starts: Vec<u32> = next.keys().copied().collect();
    for s in starts {
        if used.contains(&s) {
            continue;
        }
        let mut lp = vec![s];
        used.insert(s);
        let mut cur = s;
        while let Some(&n) = next.get(&cur) {
            if n == s || used.contains(&n) || lp.len() > 100_000 {
                break;
            }
            used.insert(n);
            lp.push(n);
            cur = n;
        }
        if lp.len() < 3 || next.get(&cur) != Some(&s) {
            continue;
        }
        let c = scale(lp.iter().fold([0.0; 3], |a, &i| add(a, p.positions[i as usize])), 1.0 / lp.len() as f32);
        let ci = p.positions.len() as u32;
        p.positions.push(c);
        for i in 0..lp.len() {
            p.tris.push([lp[i], lp[(i + 1) % lp.len()], ci]);
        }
    }
}

#[cfg(feature = "manifold")]
fn from_m(m: &manifold_csg::Manifold, like: &Part) -> Part {
    let (vp, np, tv) = m.to_mesh_f32();
    let np = np.max(3);
    let mut out = like.clone();
    out.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
    out.tris = tv.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    out
}

/// A joint's own frame: `x` (hinge axis), `y`, `z` = into the limb, origin on the seam.
#[derive(Clone, Copy)]
struct Frame {
    x: V3,
    y: V3,
    z: V3,
    o: V3,
}

#[cfg(feature = "manifold")]
impl Frame {
    fn place(&self, m: manifold_csg::Manifold) -> manifold_csg::Manifold {
        let (x, y, z, o) = (self.x, self.y, self.z, self.o);
        m.transform(&[x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2], o[0], o[1], o[2]].map(|v| v as f64))
    }
    fn at(&self, p: [f32; 3]) -> V3 {
        add(self.o, add(add(scale(self.x, p[0]), scale(self.y, p[1])), scale(self.z, p[2])))
    }
    /// sphere of radius `r` at local `c`
    fn sphere(&self, r: f32, c: [f32; 3]) -> manifold_csg::Manifold {
        let segs = ((r * 14.0) as i32).clamp(32, 96);
        let p = self.at(c);
        manifold_csg::Manifold::sphere(r as f64, segs).translate(p[0] as f64, p[1] as f64, p[2] as f64)
    }
    /// cylinder of radius `r` along local `axis` (0 = x, 2 = z), `len` long, centred at local `c`
    fn cyl(&self, r: f32, len: f32, c: [f32; 3], axis: usize) -> manifold_csg::Manifold {
        let segs = ((r * 14.0) as i32).clamp(24, 80);
        let base = manifold_csg::Manifold::cylinder(len.max(0.05) as f64, r as f64, r as f64, segs, true);
        let base = if axis == 0 { base.rotate(0.0, 90.0, 0.0) } else { base };
        self.place(base.translate(c[0] as f64, c[1] as f64, c[2] as f64))
    }
    /// box `sx × sy × sz` centred at local `c`
    fn cuboid(&self, s: [f32; 3], c: [f32; 3]) -> manifold_csg::Manifold {
        let b = manifold_csg::Manifold::cube(s[0].max(0.05) as f64, s[1].max(0.05) as f64, s[2].max(0.05) as f64, true);
        self.place(b.translate(c[0] as f64, c[1] as f64, c[2] as f64))
    }
    /// box rotated `angle` about local z, its centre `r_mid` out from the axis (a radial slit)
    fn radial_box(&self, angle: f32, r_mid: f32, s: [f32; 3], z_mid: f32) -> manifold_csg::Manifold {
        let b = manifold_csg::Manifold::cube(s[0] as f64, s[1] as f64, s[2] as f64, true)
            .translate(r_mid as f64, 0.0, z_mid as f64)
            .rotate(0.0, 0.0, angle.to_degrees() as f64);
        self.place(b)
    }
}

/// Desired positive radial undercut at the exit of a captive ball socket (mm) — Figure Joints
/// `_capture_target`.
pub fn capture_target(ball_r: f32) -> f32 {
    (ball_r * 0.085).clamp(0.28, 0.75)
}

/// Captive ball sizes (Figure Joints `solve_ball_center`): the ball centre sits `depth` into the limb
/// so the socket sphere (ball + clearance) crosses the seam in a mouth `capture` smaller than the
/// ball. Returns (depth, mouth radius, ball radius at the seam, opening gap, embed) or why it can't.
pub fn solve_ball(ball_r: f32, clearance: f32) -> Result<(f32, f32, f32, f32, f32), String> {
    let socket_r = ball_r + clearance;
    let target = capture_target(ball_r) + 0.025;
    if target >= ball_r {
        return Err("the ball is too small for its capture".into());
    }
    let opening = ball_r - target;
    let depth = (socket_r * socket_r - opening * opening).max(0.0).sqrt();
    let ball_slice = (ball_r * ball_r - depth * depth).max(0.0).sqrt();
    let gap = opening - ball_slice;
    let embed = ball_r - depth;
    if depth <= 0.0 || depth >= ball_r * 0.84 || embed < (ball_r * 0.16).max(0.40) || gap < 0.08 {
        return Err(format!("a {:.2} mm ball can't combine snap retention and a {clearance:.2} mm fit gap — enlarge the ball or reduce clearance", ball_r));
    }
    Ok((depth, opening, ball_slice, gap, embed))
}

/// Build the joints. `joints` are seam joints (each with `parts = (parent, child)`). Returns the new
/// model and one report per joint.
#[cfg(feature = "manifold")]
pub fn build_joints(model: &Model, joints: &[Suggestion], st: &PrintSettings, rom_relief: bool) -> (Model, Vec<JointReport>) {
    let mut m = model.clone();
    let mut reports = Vec::new();
    // construction rules learned from real kit joints (the Joint Knowledge Base)
    let kb = crate::joint_kb::tuning();
    if let Ok(mut l) = silurian::LAST_PINS.lock() {
        l.clear();
    }
    // the cross-section at every cut, measured on the figure as it is now; with body symmetry on,
    // both sides of a left / right pair use the source side's measurement (identical joints)
    let mut sections: Vec<Option<silurian::Section>> = joints
        .iter()
        .map(|s| {
            // the neck is sized from the scanned neck (the cut face of a neck plug is much smaller)
            if matches!(s.region, crate::anatomy::Region::Neck | crate::anatomy::Region::NeckBase) {
                if let Some((w, d)) = crate::neck_ui::scanned_neck() {
                    // never wider than what fits inside the collar's opening
                    let cap = crate::neck_scan::bore().map(|b| b.max_neck_d()).unwrap_or(f32::MAX);
                    return Some(silurian::Section { width: w.min(cap), depth: d.min(cap) });
                }
            }
            measure_at(model, s)
        })
        .collect();
    let src = silurian::SYM_SOURCE.load(std::sync::atomic::Ordering::Relaxed);
    if src != 0 {
        for i in 0..joints.len() {
            if joints[i].side == -src {
                if let Some(j) = joints.iter().position(|o| o.region == joints[i].region && o.side == src) {
                    if let Some(sj) = sections[j] {
                        sections[i] = Some(sj);
                    }
                }
            }
        }
    }
    for (ji, s) in joints.iter().enumerate() {
        let name = s.name();
        let child_name = s.parts.as_ref().map(|p| p.1.clone()).unwrap_or_default();
        let fail = |note: String| JointReport {
            name: name.clone(),
            ok: false,
            note,
            sizes: [0.0; 4],
            at: s.point,
            dir: [0.0; 3],
            hinge: [0.0; 3],
            child: child_name.clone(),
            host: String::new(),
            design: "",
        };
        let Some((pname, cname)) = s.parts.clone() else {
            reports.push(fail("not on a seam between two cut parts (cut the figure first)".into()));
            continue;
        };
        let (Some(pi), Some(ci)) = (m.parts.iter().position(|p| p.name == pname), m.parts.iter().position(|p| p.name == cname)) else {
            reports.push(fail(format!("can't find the parts {pname} / {cname}")));
            continue;
        };
        let (Some((parent, rep_p)), Some((child, rep_c))) = (to_m_repaired(&m.parts[pi]), to_m_repaired(&m.parts[ci])) else {
            reports.push(fail(format!("{pname} or {cname} has holes that couldn't be repaired (re-cut with the red CUT button, which keeps every part watertight)")));
            continue;
        };
        let repaired_note = if rep_p || rep_c { " (open edges repaired first)" } else { "" };
        // frame: z from the body into the limb, x the hinge axis
        let mut z = normalize(s.normal);
        if dot(sub(m.parts[ci].centroid(), s.point), z) < 0.0 {
            z = scale(z, -1.0);
        }
        let h = s.hinge_axis();
        let x = normalize(sub(h, scale(z, dot(h, z))));
        let x = if length(x) < 0.5 { perpendicular(z) } else { x };
        // the neck's centreline goes through the middle of the collar opening, not the cut point
        let o = match (s.region, crate::neck_scan::bore()) {
            (crate::anatomy::Region::Neck | crate::anatomy::Region::NeckBase, Some(b)) => [b.center.0, s.point[1], b.center.1],
            _ => s.point,
        };
        let f = Frame { x, y: cross(z, x), z, o };
        let width = s.measured.map(|w| w.0).filter(|w| *w > 0.5).unwrap_or(s.diameter * 1.8);
        let section_r = 0.5 * width;
        // how far each piece runs from the seam: hardware must stay inside the piece it goes into
        // (measured near the joint's axis only, so a piece that flares out to one side doesn't count)
        let reach_of = |p: &Part, d: V3| {
            p.positions
                .iter()
                .filter(|q| {
                    let v = sub(**q, s.point);
                    length(sub(v, scale(z, dot(v, z)))) <= section_r * 0.8
                })
                .map(|q| dot(sub(*q, s.point), d))
                .fold(0.0f32, f32::max)
        };
        let lens = (reach_of(&m.parts[pi], scale(z, -1.0)), reach_of(&m.parts[ci], z));
        if std::env::var_os("ACTIONCRAFT_E2E_DIAG").is_some() {
            let (lo, hi) = m.parts[ci].bounds();
            eprintln!("joint diag {name}: point {:?} dir {:?} section r {section_r:.2} lens {:?}; {cname} box {:?}..{:?}", s.point, z, lens, lo, hi);
        }
        // the Character Options 5" "Silurian" preset, when it covers this seam
        let sp = silurian::params();
        let mut sil_note = String::new();
        if let Some(design) = silurian::design_for_region(s.region, &sp) {
            let sec = sections.get(ji).copied().flatten().unwrap_or_else(|| silurian::Section::round(section_r));
            match silurian::build(design, &f, section_r, lens, s, &parent, &child, &sp, sec) {
                Ok((pn, cn, extras, note, info, pivot)) if !pn.is_empty() && !cn.is_empty() => {
                    let mut pp = from_m(&pn, &m.parts[pi]);
                    let mut cp = from_m(&cn, &m.parts[ci]);
                    pp.name = pname.clone();
                    cp.name = cname.clone();
                    cp.pivot = pivot;
                    m.parts[pi] = pp;
                    m.parts[ci] = cp;
                    for (ename, em) in extras {
                        if em.is_empty() {
                            continue;
                        }
                        let mut ep = from_m(&em, &m.parts[ci]);
                        ep.name = format!("{cname} {ename}");
                        ep.color = [196, 188, 170];
                        ep.parent = Some(pi);
                        ep.pivot = pivot;
                        m.parts.push(ep);
                    }
                    let (design, sizes, dir, hinge, host) = info;
                    reports.push(JointReport { name: name.clone(), ok: true, note: format!("{note}{repaired_note}"), sizes, at: s.point, dir, hinge, child: cname.clone(), host: if host { pname.clone() } else { cname.clone() }, design });
                    continue;
                }
                Ok(_) => sil_note = format!(" ({design} not possible: it swallowed a part)"),
                Err(why) => sil_note = format!(" ({design} not possible: {why})"),
            }
        }
        use crate::anatomy::Region;
        // the joint type picked in the Joint Map decides the design (see `design_for`)
        let _ = Region::Bicep;
        let built = if design_for(s.kind) == "Mushroom Swivel Peg" {
            // swivels inside a limb: twist only, snapped in
            mushroom_swivel(&f, section_r, lens, &parent, &child, st, &kb).or_else(|why| plain_peg(&f, section_r, lens, s, &parent, &child, st, rom_relief).map(|r| (r.0, r.1, format!("{} (snap swivel not possible: {why})", r.2), r.3, r.4)))
        } else if design_for(s.kind) == "Knuckle Pin Hinge" {
            knuckle_hinge(&f, section_r, &parent, &child, st, &kb).or_else(|why| plain_peg(&f, section_r, lens, s, &parent, &child, st, rom_relief).map(|r| (r.0, r.1, format!("{} (knuckle hinge not possible: {why})", r.2), r.3, r.4)))
        } else {
            captive_ball(&f, section_r, lens, &m.parts[ci], &parent, &child, st).or_else(|why| plain_peg(&f, section_r, lens, s, &parent, &child, st, rom_relief).map(|r| (r.0, r.1, format!("{} (captive ball not possible: {why})", r.2), r.3, r.4)))
        };
        match built {
            Ok((pn, cn, note, info, pivot)) => {
                if pn.is_empty() || cn.is_empty() {
                    reports.push(fail("the joint geometry swallowed one of the parts".into()));
                    continue;
                }
                let mut pp = from_m(&pn, &m.parts[pi]);
                let mut cp = from_m(&cn, &m.parts[ci]);
                pp.name = pname.clone();
                cp.name = cname.clone();
                // the limb turns about the ball centre / the hinge pin
                cp.pivot = pivot;
                m.parts[pi] = pp;
                m.parts[ci] = cp;
                let (design, sizes, dir, hinge, host) = info;
                reports.push(JointReport { name: name.clone(), ok: true, note: format!("{note}{sil_note}{repaired_note}"), sizes, at: s.point, dir, hinge, child: cname.clone(), host: if host { pname.clone() } else { cname.clone() }, design });
            }
            Err(why) => reports.push(fail(format!("{why}{sil_note}"))),
        }
    }
    (m, reports)
}

#[cfg(feature = "manifold")]
/// The cross-section at a seam joint's cut, on the limb side: its extent across the hinge axis
/// (width) and front to back (depth), from the limb's points within ~1 mm of the cut.
fn measure_at(model: &Model, s: &Suggestion) -> Option<silurian::Section> {
    let (_, cname) = s.parts.as_ref()?;
    let limb = model.parts.iter().find(|p| &p.name == cname)?;
    let mut z = normalize(s.normal);
    if dot(sub(limb.centroid(), s.point), z) < 0.0 {
        z = scale(z, -1.0);
    }
    let h = s.hinge_axis();
    let x = normalize(sub(h, scale(z, dot(h, z))));
    let x = if length(x) < 0.5 { perpendicular(z) } else { x };
    let y = cross(z, x);
    let width = s.measured.map(|w| w.0).filter(|w| *w > 0.5).unwrap_or(s.diameter * 1.8);
    let reach = (0.9 * width).max(3.0);
    let (mut xl, mut xh, mut yl, mut yh, mut n) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN, 0usize);
    for q in &limb.positions {
        let v = sub(*q, s.point);
        let dz = dot(v, z);
        if !(-0.3..=1.2).contains(&dz) {
            continue;
        }
        let (a, b) = (dot(v, x), dot(v, y));
        if a * a + b * b > reach * reach {
            continue;
        }
        xl = xl.min(a);
        xh = xh.max(a);
        yl = yl.min(b);
        yh = yh.max(b);
        n += 1;
    }
    (n >= 12 && xh - xl > 0.5 && yh - yl > 0.5).then_some(silurian::Section { width: xh - xl, depth: yh - yl })
}

/// (design, sizes, hardware direction, hinge axis, hardware on the parent?)
type Info = (&'static str, [f32; 4], V3, V3, bool);
#[cfg(feature = "manifold")]
type Built = Result<(manifold_csg::Manifold, manifold_csg::Manifold, String, Info, V3), String>;

/// Captive Ball Peg (Figure Joints `ball_peg` / `_ball_family`, connected ball and stem).
#[cfg(feature = "manifold")]
fn captive_ball(f: &Frame, section_r: f32, lens: (f32, f32), limb_part: &Part, parent: &manifold_csg::Manifold, child: &manifold_csg::Manifold, st: &PrintSettings) -> Built {
    let clr = st.swivel.max(0.12);
    let limit = section_r - clr - 1.05;
    if limit < 1.3 {
        return Err(format!("the seam is only {:.1} mm across — too thin for a captive ball with {clr:.2} mm clearance", 2.0 * section_r));
    }
    // the ball sits `depth` into the limb piece: shrink it until the socket and a wall fit inside a
    // short piece (so it never pokes through into the next one)
    let mut ball_r = (section_r * 0.64).min(limit);
    let (depth, mouth, ball_slice, gap, embed0) = loop {
        match solve_ball(ball_r, clr) {
            Ok(v) if v.0 + ball_r + clr + 0.8 <= lens.1 && socket_fits(f, limb_part, v.0, ball_r + clr + 0.6) => break v,
            Ok(_) | Err(_) if ball_r > 1.35 => ball_r -= 0.1,
            Ok(_) => return Err(format!("the limb piece is only {:.1} mm long — too short to hold a captive ball", lens.1)),
            Err(e) => return Err(e),
        }
    };
    let socket_r = ball_r + clr;
    let capture = ball_r - mouth;
    let neck_r = (ball_r * 0.38).max(0.8).min(ball_slice * 0.62);
    // the stem anchors in the body piece, never right through it
    let embed = embed0.max(ball_r * 0.55).max(2.4).min((lens.0 - 0.6).max(embed0));
    // body: a shallow tilt relief round the stem, then the stem and the ball, fused
    let funnel_r = (neck_r * 2.6).max(neck_r + 1.3).min(section_r * 0.90);
    let mut body = parent.clone();
    if funnel_r > neck_r + 1.6 {
        let fd = (ball_r * 0.34).max(1.6).min(section_r * 0.42);
        body = body.difference(&f.cyl(funnel_r, fd + 0.45, [0.0, 0.0, -fd * 0.5 + 0.2], 2));
    }
    let stem_len = embed + depth + ball_r * 0.15;
    let stem = f.cyl(neck_r, stem_len, [0.0, 0.0, (-embed + depth + ball_r * 0.15) * 0.5], 2);
    let ball = f.sphere(ball_r, [0.0, 0.0, depth]);
    body = body.union(&stem).union(&ball);
    // limb: the concentric socket (undersized mouth = the capture) and four flex slits
    let mut limb = child.difference(&f.sphere(socket_r, [0.0, 0.0, depth]));
    let slit_w = 0.85f32.min((ball_r * 0.15).max(0.30));
    let (r_in, r_out) = (socket_r * 0.45, section_r * 1.05);
    let (z0, z1) = (-0.15f32, (depth * 0.78).max(0.8));
    for i in 0..4 {
        let a = i as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_4;
        limb = limb.difference(&f.radial_box(a, 0.5 * (r_in + r_out), [r_out - r_in, slit_w, (z1 - z0).max(0.4)], 0.5 * (z0 + z1)));
    }
    let note = format!(
        "Captive Ball Peg: Ø{:.1} mm ball on a Ø{:.1} mm stem fused to the body, socket Ø{:.1} mm, mouth Ø{:.1} mm ({:.2} mm snap capture, {:.2} mm opening gap), 4 flex slits {:.2} mm",
        2.0 * ball_r,
        2.0 * neck_r,
        2.0 * socket_r,
        2.0 * mouth,
        capture,
        gap,
        slit_w
    );
    let pivot = f.at([0.0, 0.0, depth]);
    Ok((body, limb, note, ("Captive Ball Peg", [ball_r, socket_r, depth + ball_r, clr], f.z, [0.0; 3], true), pivot))
}

/// Does a socket sphere (radius `r`, centre `depth` into the limb) stay inside the limb piece away
/// from the seam? 160 points on its far side are tested; a short piece (an upper arm cut just below
/// the shoulder) fails, so the ball is made smaller instead of poking into the next piece.
fn socket_fits(f: &Frame, limb: &Part, depth: f32, r: f32) -> bool {
    use rayon::prelude::*;
    let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    let n = 160;
    let pts: Vec<V3> = (0..n)
        .filter_map(|i| {
            let zz = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
            let rr = (1.0 - zz * zz).max(0.0).sqrt();
            let a = golden * i as f32;
            let local = [r * rr * a.cos(), r * rr * a.sin(), depth + r * zz];
            // the far half and the sides of the socket (round the mouth an angled cut face may open it)
            (local[2] > (depth - 0.25 * r).max(0.4)).then(|| f.at(local))
        })
        .collect();
    let outside = pts.par_iter().filter(|p| !crate::app::point_inside(&limb.positions, &limb.tris, **p)).count();
    outside * 50 <= pts.len()
}

/// Three-knuckle pin hinge (Figure Joints `knee_hinge` barrels with the `hinge_peg` bend notches).
#[cfg(feature = "manifold")]
fn knuckle_hinge(f: &Frame, section_r: f32, parent: &manifold_csg::Manifold, child: &manifold_csg::Manifold, st: &PrintSettings, kb: &crate::joint_kb::KbTuning) -> Built {
    let clr = st.hinge.max(0.08);
    let span = section_r * 2.0 * 0.76;
    let mut barrel_r = (section_r * 0.46).min(section_r - 1.2);
    if barrel_r < 1.3 {
        return Err(format!("the limb is {:.1} mm across — too small for a knuckle hinge", 2.0 * section_r));
    }
    // the pin: the 1.5 mm craft rod (or printed pin) hole from the print profile
    let pin_r = (0.5 * st.hole_mm.max(st.pin_hole)).min(barrel_r * 0.62).max(0.4);
    // learned from the kit joints: knuckles about 4× the bore across (stronger barrels where the limb
    // has room), and the pin holes the kits use — a snug snap fit in the body, a running fit in the
    // limb (a little looser when printing filament)
    if let Some(r) = kb.od_over_hole {
        barrel_r = barrel_r.max((pin_r * r).min(section_r * 0.55).min(section_r - 1.0));
    }
    let filament = st.clearance_min >= 0.24;
    let rod_r = 0.5 * st.rod_mm.max(0.6);
    let (body_hole_r, limb_hole_r, fit_src) = match (kb.snap_radial, kb.running_radial) {
        (Some(snap), Some(run)) => (rod_r + snap + if filament { 0.08 } else { 0.0 }, rod_r + run.max(0.08) + if filament { 0.10 } else { 0.0 }, true),
        _ => ((pin_r - 0.05f32.min(pin_r * 0.035)).max(0.4), pin_r + clr, false),
    };
    let mut gap = clr;
    let center_w = span * 0.40;
    let mut side_w = (span - center_w - 2.0 * gap) / 2.0;
    if side_w < 0.9 {
        gap = (clr * 0.5).max(0.08);
        side_w = (span - center_w - 2.0 * gap) / 2.0;
    }
    if side_w < 0.7 {
        return Err("not enough room across the limb for three knuckles and their clearance".into());
    }
    let side_x = center_w * 0.5 + gap + side_w * 0.5;
    let embed = (section_r * 0.62).max(barrel_r * 1.15).max(2.6);

    // bend notches: the ends next to the seam are cleared on both sides so the limb folds instead of
    // stopping on a flat face; the knuckles are added back afterwards
    let notch = |ysign: f32, zsign: f32| f.cuboid([section_r * 2.6, section_r * 1.35, section_r * 0.85], [0.0, ysign * section_r * 0.42, zsign * section_r * 0.12]);
    let mut body = parent.difference(&notch(1.0, -1.0)).difference(&notch(-1.0, -1.0));
    let mut limb = child.difference(&notch(1.0, 1.0)).difference(&notch(-1.0, 1.0));
    // pockets so each side's barrels have room in the other part
    for sx in [-1.0f32, 1.0] {
        body = body.difference(&f.cyl(barrel_r + clr, side_w + clr, [sx * side_x, 0.0, 0.0], 0));
    }
    limb = limb.difference(&f.cyl(barrel_r + clr, center_w + clr, [0.0, 0.0, 0.0], 0));
    // body: the centre barrel on a stem; limb: two side barrels on stems
    body = body.union(&f.cyl(barrel_r, center_w, [0.0, 0.0, 0.0], 0)).union(&f.cuboid([center_w * 0.70, barrel_r * 0.80, embed], [0.0, 0.0, -embed * 0.5]));
    for sx in [-1.0f32, 1.0] {
        limb = limb.union(&f.cyl(barrel_r, side_w, [sx * side_x, 0.0, 0.0], 0)).union(&f.cuboid([side_w * 0.72, barrel_r * 0.80, embed], [sx * side_x, 0.0, embed * 0.5]));
    }
    // one pin through all three: a light press fit in the body, free-turning in the limb
    body = body.difference(&f.cyl(body_hole_r.max(0.4), span * 1.35, [0.0, 0.0, 0.0], 0));
    limb = limb.difference(&f.cyl(limb_hole_r, span * 1.35, [0.0, 0.0, 0.0], 0));
    let wall = barrel_r - limb_hole_r;
    let note = format!(
        "Knuckle Pin Hinge: Ø{:.1} mm barrels ({:.1} mm centre on the body, 2 × {:.1} mm on the limb), Ø{:.2} mm rod in a Ø{:.2} mm snug hole in the body and a Ø{:.2} mm free hole in the limb ({}), {:.2} mm collar wall{}, {:.2} mm knuckle gap, bend notches",
        2.0 * barrel_r,
        center_w,
        side_w,
        2.0 * rod_r,
        2.0 * body_hole_r,
        2.0 * limb_hole_r,
        if fit_src { format!("fits learned from {} kit joints", kb.samples) } else { "print-profile fits".to_string() },
        wall,
        if wall < 0.5 { " — thinner than any kit collar, print a test" } else { "" },
        gap
    );
    Ok((body, limb, note, ("Knuckle Pin Hinge", [barrel_r, barrel_r + clr, barrel_r, gap], f.z, f.x, true), f.o))
}

/// Mushroom swivel peg (bicep, lower thigh, sock-top swivels): a split peg on the limb with a
/// tapered bead at its tip that snaps past a lip in the body's bore into a wider chamber, so the
/// limb twists but doesn't pull out. The bead overhangs the bore by at least 0.15 mm after clearance.
#[cfg(feature = "manifold")]
fn mushroom_swivel(f: &Frame, section_r: f32, lens: (f32, f32), parent: &manifold_csg::Manifold, child: &manifold_csg::Manifold, st: &PrintSettings, kb: &crate::joint_kb::KbTuning) -> Built {
    let clr = st.swivel.max(0.12);
    let wall = st.min_wall.min(1.2);
    let mut r = (section_r * 0.42).max(0.9);
    let cap0 = (r * 0.18).clamp(0.22, 0.45).max(clr + 0.15);
    r = r.min(section_r - wall - clr - cap0);
    if r < 0.8 {
        return Err(format!("the limb is {:.1} mm across — too thin for a snap swivel peg", 2.0 * section_r));
    }
    let cap = (r * 0.18).clamp(0.22, 0.45).max(clr + 0.15);
    // the peg goes into the body piece: keep a wall at the bottom of the chamber
    // peg length from the kit swivel pegs (length over diameter), else 1.1 × the limb radius
    let len = kb.peg_len_over_d.map(|k| (2.0 * r * k).max(section_r * 0.9)).unwrap_or(section_r * 1.1).clamp(2.5, 8.0).min(lens.0 - 1.0 - clr);
    if len < 2.0 {
        return Err(format!("the piece it plugs into is only {:.1} mm long — too short for a snap swivel", lens.0));
    }
    let bead_h = (r * 0.6).max(0.8);
    let gap = clr;
    // limb: trim the movement gap, then the peg, its tapered bead and the flex slot
    let z = f.z;
    let (kept, _) = child.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + gap) as f64);
    if kept.is_empty() {
        return Err("trimming the movement gap left nothing of the limb".into());
    }
    let top = gap + 1.2;
    let shaft = f.cyl(r, top + len - bead_h, [0.0, 0.0, (top - len + bead_h) * 0.5], 2);
    // bead: narrow at the tip (an insertion lead), full size where it meets the shaft (the shoulder)
    let tip = f.at([0.0, 0.0, -len]);
    let bead = manifold_csg::Manifold::cylinder(bead_h as f64, (r * 0.85) as f64, (r + cap) as f64, ((r * 14.0) as i32).clamp(24, 64), false);
    let (bx, by, bz) = (f.x, f.y, f.z);
    let bead = bead.transform(&[bx[0], bx[1], bx[2], by[0], by[1], by[2], bz[0], bz[1], bz[2], tip[0], tip[1], tip[2]].map(|v| v as f64));
    let slot_w = (r * 0.35).max(0.5);
    let slot_h = len * 0.7;
    let slot = f.cuboid([2.0 * (r + cap) + 1.0, slot_w, slot_h + 0.2], [0.0, 0.0, -len + slot_h * 0.5 - 0.1]);
    let limb = kept.union(&shaft.union(&bead).difference(&slot));
    // body: a bore the shaft turns in, and a wider chamber the bead clicks into
    let bore = f.cyl(r + clr, len + 0.6, [0.0, 0.0, (0.6 - len) * 0.5], 2);
    let ch_h = bead_h + 2.0 * clr + 0.3;
    let chamber = f.cyl(r + cap + clr, ch_h, [0.0, 0.0, -len - clr - 0.3 + ch_h * 0.5], 2);
    let body = parent.difference(&bore.union(&chamber));
    let note = format!(
        "Mushroom Swivel Peg: Ø{:.1} mm split peg, {:.1} mm deep, Ø{:.1} mm bead snaps past a Ø{:.1} mm lip ({:.2} mm hold after clearance), {:.2} mm twist gap",
        2.0 * r,
        len,
        2.0 * (r + cap),
        2.0 * (r + clr),
        cap - clr,
        gap
    );
    Ok((body, limb, note, ("Mushroom Swivel Peg", [r, r + clr, len, gap], scale(z, -1.0), [0.0; 3], false), f.o))
}

/// The fallback: a straight friction peg on the limb into a clearance socket in the body, with a
/// movement gap at the seam (no snap retention).
#[cfg(feature = "manifold")]
fn plain_peg(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, parent: &manifold_csg::Manifold, child: &manifold_csg::Manifold, st: &PrintSettings, rom_relief: bool) -> Built {
    let hinge = s.kind.is_hinge();
    let clr = if hinge { st.hinge } else { st.swivel };
    let max_r = section_r - st.min_wall - clr;
    let mut r = (0.5 * s.diameter).min(max_r);
    if r < 0.75 {
        if section_r - clr - 0.8 >= 0.75 {
            r = 0.75;
        } else {
            return Err(format!("the seam is only {:.1} mm across — too thin for a peg with a {:.1} mm wall", 2.0 * section_r, st.min_wall));
        }
    }
    let depth = s.effective_depth().clamp(2.0, 12.0).min((lens.0 - 0.8 - clr).max(1.0));
    let _ = lens.1;
    let gap = if hinge && rom_relief { (0.24 * section_r).clamp(clr, 1.5) } else { clr };
    let z = f.z;
    let off = dot(z, f.o) + gap;
    let (kept, _) = child.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], off as f64);
    if kept.is_empty() {
        return Err("trimming the movement gap left nothing of the limb".into());
    }
    let peg_len = depth + gap + 1.2;
    let limb = kept.union(&f.cyl(r, peg_len, [0.0, 0.0, (gap + 1.2 - depth) * 0.5], 2));
    let sock_len = depth + clr + 0.3 + 0.6;
    let body = parent.difference(&f.cyl(r + clr, sock_len, [0.0, 0.0, (0.6 - depth - clr - 0.3) * 0.5], 2));
    let note = format!("Friction peg: Ø{:.1} mm peg into a Ø{:.1} mm socket, {:.1} mm deep, {:.2} mm gap", 2.0 * r, 2.0 * (r + clr), depth, gap);
    Ok((body, limb, note, ("Friction peg", [r, r + clr, depth, gap], scale(z, -1.0), [0.0; 3], false), f.o))
}

/// Which design a joint type builds (what the Joint Map's type picker means).
pub fn design_for(kind: JointKind) -> &'static str {
    match kind {
        JointKind::Peg => "Mushroom Swivel Peg",
        JointKind::Hinge | JointKind::DoublePin => "Knuckle Pin Hinge",
        JointKind::Ball | JointKind::SwivelHinge | JointKind::TBar => "Captive Ball Peg",
    }
}

/// The design a joint will really get: the Silurian preset's (when on and it covers the region),
/// else the one its type builds.
pub fn design_for_joint(region: crate::anatomy::Region, kind: JointKind) -> &'static str {
    #[cfg(feature = "manifold")]
    if let Some(d) = silurian::design_for_region(region, &silurian::params()) {
        return d;
    }
    let _ = region;
    design_for(kind)
}

/// A small cut-away demo of a joint design for the type picker: two short limb cylinders with the
/// real joint built between them, pulled a little apart and sliced down the middle so the ball,
/// socket, pin or peg shows.
#[cfg(feature = "manifold")]
pub fn demo_joint(design: &str) -> Option<Model> {
    use manifold_csg::Manifold;
    let r = 5.0f32;
    let cyl = |y0: f32, y1: f32| Manifold::cylinder((y1 - y0) as f64, r as f64, r as f64, 64, false).rotate(-90.0, 0.0, 0.0).translate(0.0, y0 as f64, 0.0);
    let parent = cyl(-12.0, 0.0);
    let child = cyl(0.0, 12.0);
    let f = Frame { x: [1.0, 0.0, 0.0], y: [0.0, 0.0, -1.0], z: [0.0, 1.0, 0.0], o: [0.0, 0.0, 0.0] };
    let st = PrintSettings::resin();
    let kb = crate::joint_kb::tuning();
    let mut s = Suggestion::new(crate::anatomy::Region::Bicep, 1, [0.0; 3], [0.0, 1.0, 0.0], 5.0, "demo");
    s.measured = Some((2.0 * r, 0.0));
    let (b0, l0, extras): (Manifold, Manifold, Vec<Manifold>) = if silurian::DESIGNS.contains(&design) {
        use crate::anatomy::Region;
        s.region = match design {
            silurian::KNEE => Region::Knee,
            silurian::HUB => Region::Hip,
            silurian::SHOULDER_BALL => Region::Shoulder,
            silurian::COLLAR => Region::Waist,
            silurian::BALL => Region::Neck,
            _ => Region::Ankle,
        };
        let mut sp = silurian::params();
        sp.pin_caps = false;
        let b = silurian::build(design, &f, r, (12.0, 12.0), &s, &parent, &child, &sp, silurian::Section::round(r)).ok()?;
        (b.0, b.1, b.2.into_iter().map(|e| e.1).collect())
    } else {
        let built = match design {
            "Captive Ball Peg" => captive_ball(&f, r, (12.0, 12.0), &demo_part(&child), &parent, &child, &st),
            "Knuckle Pin Hinge" => knuckle_hinge(&f, r, &parent, &child, &st, &kb),
            "Mushroom Swivel Peg" => mushroom_swivel(&f, r, (12.0, 12.0), &parent, &child, &st, &kb),
            _ => plain_peg(&f, r, (12.0, 12.0), &s, &parent, &child, &st, false),
        }
        .ok()?;
        (built.0, built.1, Vec::new())
    };
    // pull the limb up a little, slice both down the middle (keep the back half: its cut face looks
    // at the camera); loose hardware (hub, ball) sits between them
    let body = b0.split_by_plane([0.0, 0.0, 1.0], 0.0).1;
    let limb = l0.translate(0.0, 2.5, 0.0).split_by_plane([0.0, 0.0, 1.0], 0.0).1;
    let mut parts = vec![Part::new("body", [150, 160, 180]), Part::new("limb", [210, 180, 150])];
    let mut meshes = vec![body, limb];
    for e in extras {
        parts.push(Part::new("hardware", [230, 205, 120]));
        meshes.push(e.translate(0.0, 1.2, 0.0).split_by_plane([0.0, 0.0, 1.0], 0.0).1);
    }
    for (p, mm) in parts.iter_mut().zip(meshes.iter()) {
        let (vp, np, tv) = mm.to_mesh_f32();
        let np = np.max(3);
        p.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
        p.tris = tv.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    }
    Some(Model { name: design.into(), parts })
}

#[cfg(feature = "manifold")]
fn demo_part(m: &manifold_csg::Manifold) -> Part {
    let mut p = Part::new("demo", [200, 200, 200]);
    let (vp, np, tv) = m.to_mesh_f32();
    let np = np.max(3);
    p.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
    p.tris = tv.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    p
}

/// Built-in joint kinds the limits of a stance are checked against (by the limb's name).
pub fn kind_for(name: &str) -> JointKind {
    crate::anatomy::seam_region(name).map(|(_, k)| k).unwrap_or(JointKind::Peg)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Figure Joints' regression idea: across limb radii and clearances, a captive ball either keeps a
    /// positive capture (mouth smaller than the ball) or refuses — it never builds a socket that can't
    /// hold.
    #[test]
    fn captive_ball_always_retains_or_refuses() {
        for section_r in [2.5f32, 3.0, 4.0, 5.0, 6.5, 8.0, 10.0] {
            for clr in [0.15f32, 0.20, 0.25, 0.30] {
                let limit = section_r - clr - 1.05;
                if limit < 1.3 {
                    continue;
                }
                let ball_r = (section_r * 0.64).min(limit);
                if let Ok((depth, mouth, _slice, gap, embed)) = solve_ball(ball_r, clr) {
                    assert!(ball_r - mouth >= capture_target(ball_r), "r {section_r} c {clr}: capture {:.3}", ball_r - mouth);
                    assert!(gap >= 0.08 && depth > 0.0 && embed > 0.0);
                    // the socket sphere really crosses the seam at the mouth
                    let at_seam = ((ball_r + clr).powi(2) - depth * depth).sqrt();
                    assert!((at_seam - mouth).abs() < 1e-3);
                }
            }
        }
        assert!((capture_target(2.0) - 0.28).abs() < 1e-6 && (capture_target(20.0) - 0.75).abs() < 1e-6);
    }
}
