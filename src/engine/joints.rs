//! Built-in joint building (no Blender): on every chosen seam between two cut body parts it adds
//!
//! * a **peg** on the limb (child) part, reaching into the body (parent) part,
//! * a **socket** in the body part, the peg's size plus the print profile's clearance all round and
//!   a little deeper,
//! * a **movement gap** at the seam (the limb's end face is trimmed back by the clearance; hinges get a
//!   wider gap so they can bend),
//! * a **pin hole** straight through body and peg for hinges (elbows, knees), sized for the 1.5 mm
//!   craft rod / printed pin.
//!
//! Every step runs through the Manifold kernel, so the parts stay closed, printable solids. A part
//! the kernel can't take (not watertight) is reported, never silently skipped. The peg is shrunk
//! to keep the minimum wall around the socket; a seam too thin for that is reported.

use crate::anatomy::Suggestion;
use crate::mesh::*;
use crate::settings::{JointKind, PrintSettings};

/// What happened to one joint.
#[derive(Clone, Debug)]
pub struct JointReport {
    pub name: String,
    pub ok: bool,
    pub note: String,
    /// peg radius, socket radius, insertion depth, seam gap (mm)
    pub sizes: [f32; 4],
    /// where the peg starts (on the seam), its direction into the body and the hinge axis (zero for
    /// swivels) — for the preview overlay
    pub at: V3,
    pub dir: V3,
    pub hinge: V3,
    /// the limb part the peg is on (the marker follows it when posed)
    pub child: String,
}

#[cfg(feature = "manifold")]
fn to_m(p: &Part) -> Option<manifold_csg::Manifold> {
    let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
    let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
    let m = manifold_csg::Manifold::from_mesh_f32(&verts, 3, &tris).ok()?;
    (!m.is_empty() && m.status().is_ok()).then_some(m)
}

#[cfg(feature = "manifold")]
fn from_m(m: &manifold_csg::Manifold, like: &Part) -> Part {
    let (vp, np, tv) = m.to_mesh_f32();
    let np = np.max(3);
    let mut out = like.clone();
    out.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
    out.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
    out
}

/// A cylinder of radius `r` from `a` to `b`.
#[cfg(feature = "manifold")]
fn rod(a: V3, b: V3, r: f32) -> manifold_csg::Manifold {
    let d = sub(b, a);
    let len = length(d).max(0.01);
    let z = scale(d, 1.0 / len);
    let x = perpendicular(z);
    let y = cross(z, x);
    let segs = ((r * 12.0) as i32).clamp(24, 72);
    manifold_csg::Manifold::cylinder(len as f64, r as f64, r as f64, segs, false)
        .transform(&[x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2], a[0], a[1], a[2]].map(|v| v as f64))
}

/// Build the joints. `joints` are seam joints (each with `parts = (parent, child)`). Returns the new
/// model and one report per joint.
#[cfg(feature = "manifold")]
pub fn build_joints(model: &Model, joints: &[Suggestion], st: &PrintSettings, rom_relief: bool) -> (Model, Vec<JointReport>) {
    let mut m = model.clone();
    let mut reports = Vec::new();
    for s in joints {
        let name = s.name();
        let child_name = s.parts.as_ref().map(|p| p.1.clone()).unwrap_or_default();
        let fail = |note: String| JointReport { name: name.clone(), ok: false, note, sizes: [0.0; 4], at: s.point, dir: [0.0; 3], hinge: [0.0; 3], child: child_name.clone() };
        let Some((pname, cname)) = s.parts.clone() else {
            reports.push(fail("not on a seam between two cut parts (cut the figure first)".into()));
            continue;
        };
        let (Some(pi), Some(ci)) = (m.parts.iter().position(|p| p.name == pname), m.parts.iter().position(|p| p.name == cname)) else {
            reports.push(fail(format!("can't find the parts {pname} / {cname}")));
            continue;
        };
        let (Some(parent), Some(child)) = (to_m(&m.parts[pi]), to_m(&m.parts[ci])) else {
            reports.push(fail(format!("{pname} or {cname} isn't a closed solid (cut it with the red button so every part is watertight)")));
            continue;
        };
        // direction from the body into the limb; the peg runs the other way, into the body
        let mut n = normalize(s.normal);
        let cc = m.parts[ci].centroid();
        if dot(sub(cc, s.point), n) < 0.0 {
            n = scale(n, -1.0);
        }
        let p = s.point;
        let hinge = s.kind.is_hinge();
        let clr = if hinge { st.hinge } else { st.swivel };
        // size: the measured seam width keeps the minimum wall round the socket
        let width = s.measured.map(|w| w.0).filter(|w| *w > 0.5).unwrap_or(s.diameter * 1.8);
        let max_r = 0.5 * width - st.min_wall - clr;
        let mut r = (0.5 * s.diameter).min(max_r);
        if r < 0.75 {
            // a thin limb: fall back to the smallest peg that still prints
            if 0.5 * width - clr - 0.8 >= 0.75 {
                r = 0.75;
            } else {
                reports.push(fail(format!("the seam is only {width:.1} mm across — too thin for a peg with a {:.1} mm wall", st.min_wall)));
                continue;
            }
        }
        let depth = s.effective_depth().clamp(2.0, 12.0);
        // movement gap at the seam: the clearance for swivels; hinges get room to bend
        let gap = if hinge && rom_relief { (0.12 * width).clamp(clr, 1.5) } else { clr };
        // 1. trim the limb's end face back by the gap
        let off = dot(n, p) + gap;
        let (child_kept, _) = child.split_by_plane([n[0] as f64, n[1] as f64, n[2] as f64], off as f64);
        if child_kept.is_empty() {
            reports.push(fail("trimming the movement gap left nothing of the limb".into()));
            continue;
        }
        // 2. the peg: from inside the limb, across the gap, into the body
        let peg = rod(add(p, scale(n, gap + 1.2)), sub(p, scale(n, depth)), r);
        let mut child_new = child_kept.union(&peg);
        // 3. the socket in the body: peg size + clearance all round, a little deeper
        let socket = rod(add(p, scale(n, 0.6)), sub(p, scale(n, depth + clr + 0.3)), r + clr);
        let mut parent_new = parent.difference(&socket);
        // 4. hinges: a pin hole across through body and peg (craft rod / printed pin)
        let mut axis = [0.0; 3];
        if hinge {
            axis = normalize(s.hinge_axis());
            let mid = sub(p, scale(n, 0.5 * depth));
            let half = 0.75 * width + 2.0;
            let hole_r = 0.5 * st.hole_mm.max(st.pin_hole);
            let hole = rod(sub(mid, scale(axis, half)), add(mid, scale(axis, half)), hole_r);
            parent_new = parent_new.difference(&hole);
            child_new = child_new.difference(&hole);
        }
        if parent_new.is_empty() || child_new.is_empty() {
            reports.push(fail("the joint geometry swallowed one of the parts".into()));
            continue;
        }
        let pn = from_m(&parent_new, &m.parts[pi]);
        let cn = from_m(&child_new, &m.parts[ci]);
        m.parts[pi] = pn;
        m.parts[ci] = cn;
        reports.push(JointReport {
            name: name.clone(),
            ok: true,
            note: format!(
                "{} peg Ø{:.1} mm into a Ø{:.1} mm socket, {:.1} mm deep, {:.2} mm gap{}",
                s.kind.label(),
                2.0 * r,
                2.0 * (r + clr),
                depth,
                gap,
                if hinge { format!(", Ø{:.2} mm pin hole", st.hole_mm.max(st.pin_hole)) } else { String::new() }
            ),
            sizes: [r, r + clr, depth, gap],
            at: p,
            dir: scale(n, -1.0),
            hinge: axis,
            child: cname.clone(),
        });
    }
    (m, reports)
}

/// Built-in joint kinds the limits of a stance are checked against (by the limb's name).
pub fn kind_for(name: &str) -> JointKind {
    crate::anatomy::seam_region(name).map(|(_, k)| k).unwrap_or(JointKind::Peg)
}
