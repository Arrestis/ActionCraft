//! Anatomy scanner: finds neck, shoulders, biceps, elbows, wrists, waist, hips,
//! upper thighs, knees, boots and ankles on a standing figure, and turns them into
//! Character Options–style cut and joint suggestions.
//!
//! The built-in scanner slices the mesh into horizontal cross-sections and groups
//! each slice into separate blobs (torso, arms, legs). The offline Anatomical & Geometric
//! Auto-Segmentation Engine (bottom of this file) fuses those pinches with a surface-anatomy
//! knowledge base and outfit presets; the Blender solver and optional local vision helpers refine the
//! same landmarks. Nothing is ever downloaded.

use crate::mesh::*;
use crate::settings::JointKind;
use eframe::egui::Color32;

// The offline Anatomical & Geometric Auto-Segmentation Engine and its surface-anatomy knowledge base.
pub use crate::autoseg::*;

// Shoulder & joint geometry containment (zero protrusion).
pub use crate::contain::*;

// Kneecaps, joint architectures (Classic pinned / Hero Hack modular) and anatomical hard stops.
pub use crate::articulation::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Region {
    Neck,
    /// Where a separate neck part meets the torso.
    NeckBase,
    Shoulder,
    Bicep,
    Elbow,
    Wrist,
    Waist,
    Hip,
    Thigh,
    Knee,
    Boot,
    Ankle,
}

impl Region {
    /// Cut order: from the body outwards, so each cut lands on the right piece.
    pub const ORDER: [Region; 12] = [
        Region::NeckBase,
        Region::Neck,
        Region::Shoulder,
        Region::Bicep,
        Region::Elbow,
        Region::Wrist,
        Region::Waist,
        Region::Hip,
        Region::Thigh,
        Region::Knee,
        Region::Boot,
        Region::Ankle,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Region::Neck => "Neck / Head",
            Region::NeckBase => "Neck Base",
            Region::Shoulder => "Shoulder",
            Region::Bicep => "Bicep",
            Region::Elbow => "Elbow",
            Region::Wrist => "Wrist",
            Region::Waist => "Waist / Torso",
            Region::Hip => "Hip / Pelvis",
            Region::Thigh => "Upper Thigh",
            Region::Knee => "Knee",
            Region::Boot => "Boot",
            Region::Ankle => "Ankle",
        }
    }
    /// Character Options–style joint for each spot.
    pub fn joint(self) -> JointKind {
        match self {
            Region::Bicep | Region::Boot | Region::Waist | Region::Thigh | Region::NeckBase => JointKind::Peg,
            Region::Neck => JointKind::Ball,
            Region::Elbow | Region::Knee => JointKind::DoublePin,
            Region::Ankle => JointKind::Hinge,
            Region::Shoulder | Region::Wrist => JointKind::SwivelHinge,
            Region::Hip => JointKind::TBar,
        }
    }
    /// Outer joint diameter range (mm) for a 5.5-inch (140 mm) figure, from Character Options-style
    /// figures and printed articulated builds. Scaled by figure height for other sizes.
    pub fn size_cap(self) -> (f32, f32) {
        match self {
            Region::Wrist | Region::Ankle => (3.0, 4.5),
            Region::Elbow | Region::Knee => (4.5, 6.5),
            Region::Bicep | Region::Thigh | Region::Boot => (4.0, 6.0),
            Region::Shoulder | Region::Neck | Region::NeckBase => (5.5, 8.0),
            Region::Waist => (5.5, 8.0),
            Region::Hip => (6.5, 9.0),
        }
    }

    pub fn order(self) -> usize {
        Region::ORDER.iter().position(|r| *r == self).unwrap_or(0)
    }
}

pub fn joint_color(kind: JointKind) -> Color32 {
    match kind {
        JointKind::Peg => Color32::from_rgb(70, 210, 200),
        JointKind::Hinge => Color32::from_rgb(255, 150, 60),
        JointKind::SwivelHinge => Color32::from_rgb(180, 120, 255),
        JointKind::TBar => Color32::from_rgb(250, 220, 70),
        JointKind::Ball => Color32::from_rgb(255, 110, 170),
        JointKind::DoublePin => Color32::from_rgb(255, 95, 70),
    }
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub region: Region,
    /// -1 right, 0 centre, +1 left (figure's own left is +X)
    pub side: i8,
    pub kind: JointKind,
    pub point: V3,
    /// Points from the body towards the limb piece that will be cut off.
    pub normal: V3,
    pub diameter: f32,
    pub enabled: bool,
    pub source: &'static str,
    /// Kept as-is when the anatomy is scanned again or the print profile changes.
    pub locked: bool,
    /// Hinge (pin) axis spin around the joint direction, in degrees.
    pub hinge_deg: f32,
    /// Range of motion: bend angles about the hinge axis (degrees; for ball joints, the swing either way).
    pub rom: [f32; 2],
    /// Second range: twist about the joint direction (swivels, swivel hinges), side swing (ball joints)
    /// or leg spread (barbell hips), in degrees. [0, 0] = not checked.
    pub rom2: [f32; 2],
    /// Manual cut-plane override: shift along the joint direction (mm).
    pub cut_offset: f32,
    /// Measured by 'Snap to limb centre': (limb diameter, wall left around the socket).
    pub measured: Option<(f32, f32)>,
    /// A custom joint from 'My Templates' (template id) used instead of the built-in shape.
    pub template: Option<String>,
    /// Custom template sizing: exact 1:1 mm instead of auto-fit to the limb.
    pub template_exact: bool,
    /// Linked Cut-and-Joint Sync: the cut plane follows the joint pivot (true) or is placed on its own.
    pub linked: bool,
    /// The independent cut plane (point, normal) used when not linked.
    pub cut_free: Option<(V3, V3)>,
    /// How far the cut reaches from its centre (mm); 0 = automatic.
    pub cut_reach: f32,
    /// Exact Diameter / Depth (as set by hand) instead of auto-sizing from the local limb width.
    pub size_exact: bool,
    /// Joint Scale Multiplier (0.5x - 1.5x) applied to the auto size.
    pub scale_mult: f32,
    /// Socket / peg depth in mm (0 = automatic).
    pub depth: f32,
    /// The two separated body parts this joint links (parent, child), by name. Set = the figure is
    /// already in parts, so building the joint makes no new cut.
    pub parts: Option<(String, String)>,
    /// The host part's thickness along the insertion axis (mm, 0 = not measured): depth defaults to 1/5 of it.
    pub host_len: f32,
    /// This joint's pin choice (None = the print profile's setting): craft rod or 3D-printed pins.
    pub pin_source: Option<crate::settings::PinSource>,
    /// Garment-preserving recess: how far past the seam the outfit rim (collar, cuff, robe, boot top) is
    /// kept whole on its shell (mm, 0 = plain cut), the limb core plug diameter (0 = auto) and which
    /// side keeps the rim.
    pub garment_depth: f32,
    pub garment_core: f32,
    pub garment_on_child: bool,
    /// Suggested as a front/back clamshell cavity (armoured torsos and pelvises) instead of a plain cut.
    pub cavity: bool,
    /// Let this joint break through the outer wall (the containment check still reports it).
    pub contain_override: bool,
    /// Knee only: none, a sculpted floating kneecap, or a double-jointed clevis kneecap.
    pub kneecap: KneecapStyle,
    /// Keep a floating kneecap even under a robe / kilt / long coat (normally switched off there).
    pub kneecap_force: bool,
    /// This limb's own joint architecture (None = the character's).
    pub arch: Option<Architecture>,
    /// Build a physical stop (shelf / lug) at the range limits, not just a preview limit.
    pub hard_stop: bool,
    /// Third range: neck yaw (turning), ankle flex (up / down), in degrees. [0, 0] = none.
    pub rom3: [f32; 2],
    /// Pop-in (Hero Hack) socket: chamfered entry lip, no glue.
    pub snap_fit: bool,
}

impl Suggestion {
    pub fn new(region: Region, side: i8, point: V3, normal: V3, diameter: f32, source: &'static str) -> Self {
        let mut s = Suggestion {
            region,
            side,
            kind: region.joint(),
            point,
            normal: normalize(normal),
            diameter,
            enabled: true,
            source,
            locked: false,
            hinge_deg: 0.0,
            rom: [0.0, 0.0],
            rom2: [0.0, 0.0],
            cut_offset: 0.0,
            measured: None,
            template: None,
            template_exact: false,
            linked: true,
            cut_free: None,
            cut_reach: 0.0,
            size_exact: false,
            scale_mult: 1.0,
            depth: 0.0,
            parts: None,
            host_len: 0.0,
            pin_source: None,
            garment_depth: 0.0,
            garment_core: 0.0,
            garment_on_child: false,
            cavity: false,
            contain_override: false,
            kneecap: KneecapStyle::None,
            kneecap_force: false,
            arch: None,
            hard_stop: true,
            rom3: [0.0, 0.0],
            snap_fit: false,
        };
        s.rom = s.default_rom();
        s.rom2 = s.default_rom2();
        s
    }

    /// Typical twist / side-swing / spread range for this joint type and body area ([0, 0] = none).
    pub fn default_rom2(&self) -> [f32; 2] {
        match self.kind {
            JointKind::Ball => [-30.0, 30.0],
            JointKind::SwivelHinge => match self.region {
                Region::Wrist => [-90.0, 90.0],
                _ => [-180.0, 180.0],
            },
            // round flat-plane swivels (biceps, thighs, boots) turn freely by shape, so their twist is only
            // checked when asked for; the waist twist is checked (chest armour, belts and coats catch there)
            JointKind::Peg => match self.region {
                Region::Waist => [-45.0, 45.0],
                _ => [0.0, 0.0],
            },
            JointKind::TBar => [-10.0, 60.0],
            JointKind::Hinge | JointKind::DoublePin => [0.0, 0.0],
        }
    }

    /// What the second range means for this joint type (None = hinges, which only bend).
    pub fn rom2_label(&self) -> Option<&'static str> {
        match self.kind {
            JointKind::Ball => Some("Side swing"),
            JointKind::Peg | JointKind::SwivelHinge => Some("Twist"),
            JointKind::TBar => Some("Spread"),
            JointKind::Hinge | JointKind::DoublePin => None,
        }
    }

    pub fn has_rom2(&self) -> bool {
        self.rom2_label().is_some() && self.rom2[1] - self.rom2[0] > 0.5
    }

    /// The second range's turning axis and whether it is a twist about the joint's own direction.
    pub fn rom2_axis(&self) -> (V3, bool) {
        let n = normalize(self.normal);
        match self.kind {
            JointKind::Peg | JointKind::SwivelHinge => (n, true),
            JointKind::TBar => {
                // spread: positive swings the leg out, away from the body's centre line
                let out = [if self.side < 0 { -1.0 } else { 1.0 }, 0.0, 0.0];
                let out = sub(out, scale(n, dot(out, n)));
                (normalize(cross(n, out)), false)
            }
            _ => (normalize(cross(n, self.hinge_axis())), false),
        }
    }

    pub fn name(&self) -> String {
        match self.side {
            1 => format!("{} L", self.region.label()),
            -1 => format!("{} R", self.region.label()),
            _ => self.region.label().to_string(),
        }
    }

    /// Typical action-figure ranges. Signs follow the right-hand rule about the hinge axis.
    pub fn default_rom(&self) -> [f32; 2] {
        let s = self.side as f32;
        match self.region {
            Region::Elbow => [-150.0, 5.0],
            Region::Knee => [-5.0, 150.0],
            Region::Ankle => [-30.0, 30.0],
            Region::Shoulder => if s >= 0.0 { [-10.0, 90.0] } else { [-90.0, 10.0] },
            Region::Wrist => [-60.0, 60.0],
            Region::Neck => [-30.0, 30.0],
            Region::Hip => [-90.0, 45.0],
            _ => [0.0, 0.0], // swivels just turn
        }
    }

    /// The pin / bend axis: perpendicular to the joint direction, spun by `hinge_deg`.
    pub fn hinge_axis(&self) -> V3 {
        let n = normalize(self.normal);
        let base = if dot(n, [1.0, 0.0, 0.0]).abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let x = normalize(sub(base, scale(n, dot(base, n))));
        rotate_axis(x, n, self.hinge_deg.to_radians())
    }

    /// Where the limb pivots: on the pin inside the parent for hinges, at the cut otherwise.
    pub fn pivot(&self) -> V3 {
        match self.kind {
            JointKind::Hinge | JointKind::DoublePin => sub(self.point, scale(self.normal, self.diameter * 0.55)),
            JointKind::SwivelHinge => add(self.point, scale(self.normal, self.diameter * 0.6)),
            // ball centre: one radius below the end of the socket
            JointKind::Ball => add(self.point, scale(normalize(self.normal), (self.effective_depth() - self.diameter / 2.0).max(0.0))),
            _ => self.point,
        }
    }

    pub fn has_rom(&self) -> bool {
        self.kind != JointKind::Peg && self.rom[1] - self.rom[0] > 0.5
    }

    /// The cut plane point (joint point, optionally shifted by the manual override).
    #[allow(dead_code)]
    pub fn cut_point(&self) -> V3 {
        self.cut_plane().0
    }

    /// The cut plane (point, normal): follows the joint when linked, otherwise its own placement.
    pub fn cut_plane(&self) -> (V3, V3) {
        match (self.linked, self.cut_free) {
            (false, Some((p, n))) => (p, normalize(n)),
            _ => (add(self.point, scale(normalize(self.normal), self.cut_offset)), normalize(self.normal)),
        }
    }
}

/// Fraction of the local limb width a joint aims for (inside the 50-60% band).
pub const FIT_FRACTION: f32 = 0.55;
/// Default insertion depth: this share (1/5) of the host part's thickness along the insertion axis.
pub const DEPTH_FRACTION: f32 = 0.2;

/// Auto joint size: 50-60% of the local limb width (aiming for 55%), held inside the 5.5-inch cap for
/// that body area (scaled to the figure's height), times the Joint Scale Multiplier, then shrunk if
/// needed so the socket keeps the minimum wall. Returns (diameter, wall left, note).
pub fn auto_diameter(region: Region, local_w: f32, mult: f32, min_wall: f32, clearance: f32, fig_scale: f32) -> (f32, f32, Option<String>) {
    let (lo, hi) = region.size_cap();
    let (lo, hi) = (lo * fig_scale, hi * fig_scale);
    let mut d = (FIT_FRACTION * local_w).clamp(lo, hi) * mult.clamp(0.5, 1.5);
    let mut note = None;
    let max_by_wall = local_w - 2.0 * (min_wall + clearance);
    if d > max_by_wall {
        d = max_by_wall;
        note = Some(format!("{:.1} mm limb: joint shrunk to {:.1} mm to keep {:.1} mm walls", local_w, d.max(2.0), min_wall));
    }
    let d = d.max(2.0);
    if note.is_none() && d < lo * mult.clamp(0.5, 1.5) - 1e-3 {
        note = Some(format!("below the usual {lo:.1}-{hi:.1} mm for this joint"));
    }
    (d, local_w / 2.0 - d / 2.0 - clearance, note)
}

/// The limb's outline where the joint plane slices it: every triangle crossing the plane gives a
/// segment, the segments are chained into loops, and the biggest loop around the point is the limb
/// (overlapping shells give several loops; the outer one wins). Returns (loop in the plane, plane basis).
pub(crate) fn limb_outline(part: &Part, point: V3, normal: V3) -> Option<(Vec<[f32; 2]>, V3, V3)> {
    let n = normalize(normal);
    let u = perpendicular(n);
    let v = cross(n, u);
    let mut segs: Vec<(V3, V3)> = Vec::new();
    for t in &part.tris {
        let p = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
        let d = p.map(|q| dot(sub(q, point), n));
        let mut pts = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if (d[a] < 0.0) != (d[b] < 0.0) {
                // same edge, same answer from both triangles: interpolate from the lower index
                let (i, j) = if t[a] < t[b] { (a, b) } else { (b, a) };
                pts.push(lerp(p[i], p[j], d[i] / (d[i] - d[j])));
            }
        }
        if pts.len() == 2 {
            segs.push((pts[0], pts[1]));
        }
    }
    if segs.len() < 3 {
        return None;
    }
    let to2 = |q: V3| [dot(sub(q, point), u), dot(sub(q, point), v)];
    let loops: Vec<Vec<[f32; 2]>> = chain_loops(&segs).into_iter().filter(|l| l.len() >= 3).map(|l| l.into_iter().map(to2).collect()).collect();
    let area = |l: &Vec<[f32; 2]>| {
        let mut a = 0.0;
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            a += p[0] * q[1] - q[0] * p[1];
        }
        (a * 0.5).abs()
    };
    let inside = |l: &Vec<[f32; 2]>| {
        let mut c = false;
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a[1] > 0.0) != (b[1] > 0.0) && 0.0 < a[0] + (0.0 - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    let around: Vec<&Vec<[f32; 2]>> = loops.iter().filter(|l| inside(l)).collect();
    let best = if around.is_empty() {
        loops.iter().min_by(|a, b| {
            let da = a.iter().map(|p| p[0] * p[0] + p[1] * p[1]).fold(f32::MAX, f32::min);
            let db = b.iter().map(|p| p[0] * p[0] + p[1] * p[1]).fold(f32::MAX, f32::min);
            da.partial_cmp(&db).unwrap()
        })?
    } else {
        *around.iter().max_by(|a, b| area(a).partial_cmp(&area(b)).unwrap())?
    };
    Some((best.clone(), u, v))
}

/// Area-weighted centre of a closed 2D loop.
pub(crate) fn outline_centre(l: &[[f32; 2]]) -> [f32; 2] {
    let (mut a, mut cx, mut cy) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..l.len() {
        let (p, q) = (l[i], l[(i + 1) % l.len()]);
        let cr = p[0] * q[1] - q[0] * p[1];
        a += cr;
        cx += (p[0] + q[0]) * cr;
        cy += (p[1] + q[1]) * cr;
    }
    if a.abs() < 1e-9 {
        let n = l.len() as f32;
        return [l.iter().map(|p| p[0]).sum::<f32>() / n, l.iter().map(|p| p[1]).sum::<f32>() / n];
    }
    [cx / (3.0 * a), cy / (3.0 * a)]
}

/// Widths of the outline through `c` in 12 directions: (narrowest, widest).
fn outline_widths(l: &[[f32; 2]], c: [f32; 2]) -> (f32, f32) {
    let mut narrow = f32::MAX;
    let mut wide = 0.0f32;
    for k in 0..12 {
        let a = std::f32::consts::PI * k as f32 / 12.0;
        let d = [a.cos(), a.sin()];
        let (mut tmin, mut tmax) = (f32::MAX, f32::MIN);
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            let e = [q[0] - p[0], q[1] - p[1]];
            let den = d[0] * e[1] - d[1] * e[0];
            if den.abs() < 1e-9 {
                continue;
            }
            let w = [p[0] - c[0], p[1] - c[1]];
            let t = (w[0] * e[1] - w[1] * e[0]) / den;
            let s = (w[0] * d[1] - w[1] * d[0]) / den;
            if (0.0..=1.0).contains(&s) {
                tmin = tmin.min(t);
                tmax = tmax.max(t);
            }
        }
        if tmax > tmin {
            narrow = narrow.min(tmax - tmin);
            wide = wide.max(tmax - tmin);
        }
    }
    (narrow, wide)
}

/// Local limb width across the joint plane (perpendicular to the joint direction): (narrowest, widest),
/// measured across the limb's own cross-section outline through its centre line.
pub fn measure_width(part: &Part, point: V3, normal: V3, _guess_d: f32) -> Option<(f32, f32)> {
    let (l, _, _) = limb_outline(part, point, normal)?;
    let (n, w) = outline_widths(&l, outline_centre(&l));
    (n < f32::MAX && n > 0.0).then_some((n, w))
}

/// Center in Limb: move the point to the centre of the limb's cross-section in the joint plane
/// (the limb's centre line) and measure it there. Returns (centre, narrowest width, widest width).
pub fn snap_to_center(part: &Part, point: V3, normal: V3, _guess_d: f32) -> Option<(V3, f32, f32)> {
    let (l, u, v) = limb_outline(part, point, normal)?;
    let c2 = outline_centre(&l);
    let (n, w) = outline_widths(&l, c2);
    if !(n < f32::MAX && n > 0.0) {
        return None;
    }
    Some((add(point, add(scale(u, c2[0]), scale(v, c2[1]))), n, w))
}

/// A part's centre, main (longest) axis and length along it, from its vertices (principal axis).
pub fn part_axis(part: &Part) -> (V3, V3, f32) {
    // weighted by surface area (a cut face packs many vertices into one spot, which would drag a plain
    // vertex average towards it)
    let tris: Vec<(V3, f32)> = part
        .tris
        .iter()
        .map(|t| {
            let (a, b, c) = (part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]);
            (scale(add(add(a, b), c), 1.0 / 3.0), 0.5 * length(cross(sub(b, a), sub(c, a))))
        })
        .collect();
    let total: f32 = tris.iter().map(|t| t.1).sum::<f32>().max(1e-9);
    let c = scale(tris.iter().fold([0.0; 3], |acc, (m, w)| add(acc, scale(*m, *w))), 1.0 / total);
    let mut cov = [[0.0f32; 3]; 3];
    for (m, w) in &tris {
        let d = sub(*m, c);
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += w * d[i] * d[j];
            }
        }
    }
    // power iteration for the biggest eigenvector
    let mut v = [0.0f32, 1.0, 0.0];
    for _ in 0..40 {
        let w = [dot(cov[0], v), dot(cov[1], v), dot(cov[2], v)];
        if length(w) < 1e-12 {
            break;
        }
        v = normalize(w);
    }
    let (lo, hi) = part.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
        let t = dot(sub(*p, c), v);
        (lo.min(t), hi.max(t))
    });
    (c, v, (hi - lo).max(0.0))
}

/// A part's local thickness: the narrowest width of its cross-section through the middle, across
/// its main axis (falls back to the smallest box side).
pub fn part_thickness(part: &Part) -> f32 {
    if part.tris.is_empty() {
        return 0.0;
    }
    let (c, axis, _) = part_axis(part);
    if let Some((_, narrow, _)) = snap_to_center(part, c, axis, 0.0) {
        return narrow;
    }
    let (lo, hi) = part.bounds();
    (0..3).map(|k| hi[k] - lo[k]).fold(f32::MAX, f32::min)
}

/// How far the part reaches from `point` along `n` close to that line (within `radius`): the host
/// part's thickness along the insertion axis, for the 1/5 insertion-depth rule.
pub fn extent_along(part: &Part, point: V3, n: V3, radius: f32) -> f32 {
    let n = normalize(n);
    // cast a ray along the axis through the part's triangles: the farthest crossing is where it exits
    let mut far = 0.0f32;
    for t in &part.tris {
        let (a, b, c) = (part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]);
        let (e1, e2) = (sub(b, a), sub(c, a));
        let h = cross(n, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-12 {
            continue;
        }
        let f = 1.0 / det;
        let s = sub(point, a);
        let u = f * dot(s, h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = cross(s, e1);
        let v = f * dot(n, q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let dist = f * dot(e2, q);
        if dist > far {
            far = dist;
        }
    }
    if far > 0.0 {
        return far;
    }
    // the ray missed (point outside the part): use the vertices close to the line instead
    let r2 = radius * radius;
    part.positions
        .iter()
        .filter_map(|p| {
            let d = sub(*p, point);
            let t = dot(d, n);
            let off = sub(d, scale(n, t));
            (t > 0.0 && dot(off, off) <= r2).then_some(t)
        })
        .fold(0.0, f32::max)
}

/// Centre a joint on a seam between two separated parts: slice the child just inside its cut face,
/// find the middle of that cross-section and put it back on the seam plane. Returns (centre, narrowest
/// width, widest width).
pub fn seam_center(child: &Part, point: V3, n: V3) -> Option<(V3, f32, f32)> {
    let n = normalize(n);
    for inset in [0.4f32, 1.0, 2.0] {
        if let Some((c, narrow, wide)) = snap_to_center(child, add(point, scale(n, inset)), n, 0.0) {
            let c = sub(c, scale(n, inset));
            // a slice along a whole limb (a shoulder cut through a hanging arm) has its middle far
            // from the joint: then the seam's own pivot is the better centre
            if length(sub(c, point)) > 0.5 * narrow {
                return Some((point, narrow, wide));
            }
            return Some((c, narrow, wide));
        }
    }
    None
}

/// The joint type and body area for the seam above a separated part, from the part's name
/// (Head, Neck, Torso/Pelvis, Upper Arm, Forearm, Hand, Thigh, Shin, Foot).
pub fn seam_region(child_name: &str) -> Option<(Region, JointKind)> {
    let n = child_name.to_lowercase();
    let has = |w: &str| n.contains(w);
    Some(if has("head") {
        (Region::Neck, JointKind::Ball)
    } else if has("neck") {
        (Region::NeckBase, JointKind::Peg)
    } else if has("upper arm") || has("upper_arm") || has("shoulder") {
        (Region::Shoulder, Region::Shoulder.joint())
    } else if has("forearm") || has("elbow") {
        (Region::Elbow, Region::Elbow.joint())
    } else if has("hand") || has("wrist") {
        (Region::Wrist, Region::Wrist.joint())
    } else if has("thigh") || has("hip") {
        (Region::Hip, Region::Hip.joint())
    } else if has("shin") || has("knee") || has("calf") {
        (Region::Knee, Region::Knee.joint())
    } else if has("foot") || has("ankle") || has("boot") {
        (Region::Ankle, Region::Ankle.joint())
    } else if has("torso") || has("pelvis") || has("waist") || has("chest") {
        (Region::Waist, Region::Waist.joint())
    } else {
        return None;
    })
}

/// Which side a part is on: from a trailing " L" / " R" in its name, or from where its pivot sits.
pub fn part_side(name: &str, pivot: V3) -> i8 {
    let n = name.trim_end();
    if n.ends_with(" L") || n.ends_with("_L") || n.to_lowercase().contains("left") {
        1
    } else if n.ends_with(" R") || n.ends_with("_R") || n.to_lowercase().contains("right") {
        -1
    } else if pivot[0].abs() > 2.0 {
        if pivot[0] > 0.0 { 1 } else { -1 }
    } else {
        0
    }
}

/// Insertion depth by the 1/5 rule: 20% of the host part's thickness along the insertion axis
/// (never shallower than 1.5 mm, so a peg still holds).
pub fn fifth_depth(host_len: f32) -> f32 {
    (DEPTH_FRACTION * host_len).max(1.5)
}

/// A joint proxy on the seam above separated part `ci` (between it and its parent part): centred in
/// the child's own cross-section, 50-60% of that width inside the 5.5" caps with the minimum wall,
/// inserted 1/5 of the child's thickness along the joint axis.
pub fn seam_joint(model: &Model, ci: usize, min_wall: f32, clearance: f32, fig_scale: f32) -> Option<Suggestion> {
    let child = model.parts.get(ci)?;
    let parent = model.parts.get(child.parent?)?;
    let (region, kind) = seam_region(&child.name)?;
    let side = part_side(&child.name, child.pivot);
    let toward_child = normalize(sub(child.centroid(), child.pivot));
    let s_f = if side < 0 { -1.0 } else { 1.0 };
    // the joint axis carries on along the parent limb (an ankle follows the shin, not the middle of
    // the foot), unless the parent runs across the way to the child (a wide pelvis under the torso)
    let (_, p_axis, p_len) = part_axis(parent);
    let along_parent = if dot(p_axis, toward_child) < 0.0 { scale(p_axis, -1.0) } else { p_axis };
    // only a long, thin parent (shin, forearm, upper arm) has an axis worth following
    let elongated = p_len > 2.0 * part_thickness(parent);
    let normal = match region {
        Region::Shoulder => [s_f, 0.0, 0.0],
        Region::Hip => normalize([s_f * 0.55, -0.83, 0.0]),
        _ if elongated && length(toward_child) > 0.5 && dot(along_parent, toward_child) > 0.5 => along_parent,
        _ if length(toward_child) > 0.5 => toward_child,
        _ => [0.0, -1.0, 0.0],
    };
    let mut s = Suggestion::new(region, side, child.pivot, normal, 5.0, "seam");
    s.kind = kind;
    s.rom = s.default_rom();
    s.rom2 = s.default_rom2();
    s.parts = Some((parent.name.clone(), child.name.clone()));
    fit_on_seam(child, parent, &mut s, min_wall, clearance, fig_scale);
    Some(s)
}

/// Snap to Part Center for a joint between two separated parts: centre it on the narrower part's
/// own cross-section at the seam, size it from the child (a ball or shoulder disc where it sits
/// deeper), measure the child's thickness along the joint axis and keep the 1/5 insertion depth
/// (unless the depth was set by hand). Returns how far the joint moved.
pub fn fit_on_seam(child: &Part, parent: &Part, s: &mut Suggestion, min_wall: f32, clearance: f32, fig_scale: f32) -> f32 {
    let normal = normalize(s.normal);
    let seam = s.point;
    let in_child = seam_center(child, seam, normal);
    let in_parent = seam_center(parent, seam, scale(normal, -1.0));
    let point = match (in_child, in_parent) {
        (Some((cc, nc, _)), Some((cp, np, _))) => if np < nc { cp } else { cc },
        (Some((cc, _, _)), None) => cc,
        (None, Some((cp, _, _))) => cp,
        (None, None) => seam,
    };
    let mut narrow = match (in_child, in_parent) {
        (Some((_, nc, _)), _) => nc,
        (None, Some((_, np, _))) => np,
        _ => part_thickness(child),
    };
    if matches!(s.kind, JointKind::Ball | JointKind::SwivelHinge) {
        let reach = extent_along(child, point, normal, (narrow * 0.3).max(1.0));
        let at = add(point, scale(normal, (0.3 * reach).clamp(1.0, 8.0)));
        if let Some((_, deep, _)) = snap_to_center(child, at, normal, 0.0) {
            narrow = narrow.max(deep);
        }
    }
    let auto_depth = s.depth <= 0.0 || (s.depth - fifth_depth(s.host_len)).abs() < 1e-3;
    s.point = point;
    s.measured = Some((narrow, 0.0));
    s.resize_from_width(min_wall, clearance, fig_scale);
    s.host_len = extent_along(child, point, normal, (narrow * 0.3).max(1.0));
    if auto_depth {
        s.depth = fifth_depth(s.host_len);
    }
    length(sub(point, seam))
}

/// Align to Limb Axis: point the joint along the child part's main axis (away from the parent).
pub fn limb_axis_toward(child: &Part, from: V3) -> V3 {
    let (c, axis, _) = part_axis(child);
    if dot(axis, sub(c, from)) < 0.0 { scale(axis, -1.0) } else { axis }
}
/// Joint proxies on every seam of a separated figure (each part that has a parent part).
pub fn seam_joints(model: &Model, min_wall: f32, clearance: f32, fig_scale: f32) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = (0..model.parts.len()).filter_map(|i| seam_joint(model, i, min_wall, clearance, fig_scale)).collect();
    out.sort_by_key(|s| (s.region.order(), -s.side));
    out
}

impl Suggestion {
    /// Garment recess limb-core plug diameter: as set, or big enough to hold the joint with its wall.
    pub fn garment_core_d(&self, min_wall: f32, clearance: f32) -> f32 {
        if self.garment_core > 0.0 {
            self.garment_core
        } else {
            self.diameter + 2.0 * (min_wall + clearance)
        }
    }

    /// Socket / peg depth actually used (mm).
    pub fn effective_depth(&self) -> f32 {
        if self.depth > 0.0 {
            self.depth
        } else {
            (self.diameter * 1.2).clamp(3.0, 10.0)
        }
    }

    /// What Blender needs to size this joint the same way (caps scaled to the figure).
    pub fn size_rule_json(&self, fig_scale: f32) -> serde_json::Value {
        let (lo, hi) = self.region.size_cap();
        serde_json::json!({
            "exact": self.size_exact,
            "fraction": FIT_FRACTION,
            "cap": [lo * fig_scale, hi * fig_scale],
            "mult": self.scale_mult.clamp(0.5, 1.5),
        })
    }

    /// Re-size from the measured local width (unless the size was set exactly by hand).
    /// Extra ring the socket needs around the joint on top of the clearance (a ball's flexing cup wall).
    pub fn socket_extra(&self) -> f32 {
        if self.kind == JointKind::Ball { 1.0 } else { 0.0 }
    }

    pub fn resize_from_width(&mut self, min_wall: f32, clearance: f32, fig_scale: f32) -> Option<String> {
        let clearance = clearance + self.socket_extra();
        let w = self.measured.map(|m| m.0)?;
        let (d, wall, note) = auto_diameter(self.region, w, self.scale_mult, min_wall, clearance, fig_scale);
        if !self.size_exact {
            self.diameter = d;
        }
        let wall = if self.size_exact { w / 2.0 - self.diameter / 2.0 - clearance } else { wall };
        self.measured = Some((w, wall));
        note
    }
}


#[derive(Clone, Copy, Debug)]
struct Blob {
    x0: f32,
    x1: f32,
    xc: f32,
    zc: f32,
}

impl Blob {
    fn width(&self) -> f32 {
        self.x1 - self.x0
    }
}

pub struct ScanResult {
    pub suggestions: Vec<Suggestion>,
    pub pose: &'static str,
    #[allow(dead_code)]
    pub height: f32,
}

/// Built-in geometric scan of all visible parts (rest pose).
pub fn scan_geometric(model: &Model) -> Result<ScanResult, String> {
    let mut pts: Vec<V3> = Vec::new();
    for p in model.parts.iter().filter(|p| p.visible) {
        pts.extend_from_slice(&p.positions);
    }
    if pts.len() < 50 {
        return Err("The model is too simple to scan.".into());
    }
    if pts.len() > 250_000 {
        let step = pts.len() / 250_000 + 1;
        pts = pts.into_iter().step_by(step).collect();
    }
    let (lo, hi) = model.bounds();
    let h = hi[1] - lo[1];
    // Sample the surface evenly so long, low-poly limbs still show up in every slice.
    if pts.len() < 150_000 {
        let s = (h / 260.0).max(1e-3);
        for p in model.parts.iter().filter(|p| p.visible) {
            for t in &p.tris {
                let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
                let k = ((length(sub(b, a)).max(length(sub(c, a))).max(length(sub(c, b)))) / s).ceil().clamp(1.0, 60.0) as usize;
                for i in 0..=k {
                    for j in 0..=(k - i) {
                        let (u, v) = (i as f32 / k as f32, j as f32 / k as f32);
                        pts.push(add(a, add(scale(sub(b, a), u), scale(sub(c, a), v))));
                    }
                }
            }
        }
    }
    if h < 1e-3 {
        return Err("The model has no height.".into());
    }
    let wide = hi[0] - lo[0];
    let deep = hi[2] - lo[2];
    if wide > h * 1.6 || deep > h * 1.2 {
        return Err("The model doesn't look upright. Use 'Resize & Orient' to stand it up facing front, then scan again.".into());
    }
        let band_h = h / N as f32;
    let mut bands: Vec<Vec<(f32, f32)>> = vec![Vec::new(); N];
    for p in &pts {
        let i = (((p[1] - lo[1]) / band_h) as usize).min(N - 1);
        bands[i].push((p[0], p[2]));
    }
    let gap = 0.008 * h;
    let blobs: Vec<Vec<Blob>> = bands
        .iter_mut()
        .map(|b| {
            b.sort_by(|a, c| a.0.partial_cmp(&c.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut out: Vec<Blob> = Vec::new();
            let mut start = 0;
            for i in 0..=b.len() {
                if i == b.len() || (i > start && b[i].0 - b[i - 1].0 > gap) {
                    if i > start {
                        let slice = &b[start..i];
                        let zc = slice.iter().map(|q| q.1).sum::<f32>() / slice.len() as f32;
                        let x0 = slice[0].0;
                        let x1 = slice[slice.len() - 1].0;
                        out.push(Blob { x0, x1, xc: (x0 + x1) * 0.5, zc });
                    }
                    start = i;
                }
            }
            out
        })
        .collect();
    analyze(blobs, lo, hi, &pts)
}

/// Number of horizontal slices used by both the built-in and the Blender scanner.
pub const N: usize = 140;

/// Turn slice blobs into landmarks (shared by the built-in and the Blender scanner).
fn analyze(blobs: Vec<Vec<Blob>>, lo: V3, hi: V3, pts: &[V3]) -> Result<ScanResult, String> {
    let h = hi[1] - lo[1];
    let cx = (lo[0] + hi[0]) * 0.5;
    let wide = hi[0] - lo[0];
    let band_h = h / N as f32;
    let gap = 0.008 * h;
    let y_of = |i: usize| lo[1] + (i as f32 + 0.5) * band_h;
    let band = |y: f32| (((y - lo[1]) / band_h) as usize).min(N - 1);
    let central = |i: usize| -> Option<Blob> {
        blobs[i].iter().copied().filter(|b| b.x0 <= cx + gap && b.x1 >= cx - gap).max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
    };
    // Leg blob on a side (+1 = +X) in band i: the blob nearest the centre line on that side.
    let leg_blob = |i: usize, side: f32| -> Option<Blob> {
        blobs[i]
            .iter()
            .copied()
            .filter(|b| (b.xc - cx) * side > 0.0 && (b.xc - cx).abs() < 0.16 * h)
            .filter(|b| !(b.x0 <= cx && b.x1 >= cx))
            .min_by(|a, b| (a.xc - cx).abs().partial_cmp(&(b.xc - cx).abs()).unwrap())
    };

    // ---- legs: highest band (in the lower 65%) where the legs are apart
    let mut crotch = None;
    for i in (N / 10..(N * 65 / 100)).rev() {
        if central(i).is_none() && leg_blob(i, 1.0).is_some() && leg_blob(i, -1.0).is_some() {
            crotch = Some(i);
            break;
        }
    }
    let crotch = crotch.ok_or("Couldn't find two separate legs. Stand the model upright facing front (feet on the ground), then scan again.")?;
    let crotch_y = y_of(crotch);
    let hip_y = (crotch_y + 0.03 * h).clamp(lo[1] + 0.42 * h, lo[1] + 0.56 * h);
    let ankle_y = lo[1] + 0.055 * h;
    let boot_y = lo[1] + 0.17 * h;
    let knee_y = ankle_y + 0.48 * (hip_y - ankle_y);
    // thigh swivel: a flat cut just below the hip
    let thigh_y = hip_y - 0.20 * (hip_y - knee_y);
    let leg_at = |y: f32, side: f32| -> Blob {
        let i = band(y);
        for d in 0..6 {
            for j in [i.saturating_sub(d), (i + d).min(N - 1)] {
                if let Some(b) = leg_blob(j, side) {
                    return b;
                }
            }
        }
        Blob { x0: cx + side * 0.02 * h, x1: cx + side * 0.08 * h, xc: cx + side * 0.05 * h, zc: (lo[2] + hi[2]) * 0.5 }
    };

    // ---- neck: narrowest central blob in the top part
    let mut neck_i = None;
    let mut best = f32::MAX;
    for i in (N * 70 / 100)..(N * 93 / 100) {
        if let Some(b) = central(i) {
            if b.width() < best {
                best = b.width();
                neck_i = Some(i);
            }
        }
    }
    let mut neck_i = neck_i.ok_or("Couldn't find the neck.")?;
    // the neck is the middle of the run of slices that are about as narrow as the narrowest
    let narrow = |i: usize| central(i).map(|b| b.width() <= best * 1.2 + 0.004 * h).unwrap_or(false);
    let (mut a, mut b) = (neck_i, neck_i);
    while a > 0 && narrow(a - 1) {
        a -= 1;
    }
    while b + 1 < N && narrow(b + 1) {
        b += 1;
    }
    neck_i = (a + b) / 2;
    let neck_y = y_of(neck_i);
    let neck_blob = central(neck_i).unwrap();
    // the head joint sits at the top of the neck (skull base) so the head tilts and turns there
    let skull_base_y = y_of(b) - 0.005 * h;
    let skull_blob = central(b).unwrap_or(neck_blob);
    let shoulder_y = neck_y - 0.06 * h;
    let chest_y = neck_y - 0.12 * h;
    let chest = central(band(chest_y)).ok_or("Couldn't find the chest.")?;
    let chest_half = (chest.x1 - cx).max(cx - chest.x0);
    // shoulder cut at the torso edge; the disc-and-peg insert then sits recessed inside the deltoid cap
    let shoulder_x = chest_half + 0.025 * h;
    let shoulder_span = central(band(shoulder_y)).map(|b| b.width()).unwrap_or(0.0);
    let t_pose = shoulder_span > 0.62 * h || wide > 0.85 * h;

    // ---- waist: narrowest torso between hips and chest
    let mut waist_y = hip_y + 0.08 * h;
    let mut wbest = f32::MAX;
    let (wa, wb) = (band(hip_y + 0.04 * h), band(chest_y - 0.04 * h));
    for i in wa..wb.max(wa + 1) {
        if let Some(b) = central(i) {
            if b.width() < wbest {
                wbest = b.width();
                waist_y = y_of(i);
            }
        }
    }
    let waist = central(band(waist_y)).unwrap_or(chest);

    let mut out: Vec<Suggestion> = Vec::new();
    let mut push = |region: Region, side: i8, point: V3, normal: V3, width: f32| {
        let (dflt, _) = region.joint().defaults();
        let d = (width * 0.45).clamp(2.5, dflt.max(3.0) * 1.3);
        out.push(Suggestion::new(region, side, point, normal, d, "built-in"));
    };
    push(Region::Neck, 0, [neck_blob.xc, neck_y, neck_blob.zc], [0.0, 1.0, 0.0], neck_blob.width());
    push(Region::Waist, 0, [cx, waist_y, waist.zc], [0.0, -1.0, 0.0], waist.width());

    for side in [1.0f32, -1.0] {
        let s = side as i8;
        // arms
        let shoulder = [cx + side * shoulder_x, shoulder_y, chest.zc];
        if t_pose {
            let tip = pts.iter().filter(|p| (p[0] - cx) * side > 0.0).map(|p| (p[0] - cx).abs()).fold(0.0f32, f32::max);
            let len = (tip - shoulder_x).max(0.05 * h);
            let at = |f: f32| -> V3 {
                let x = cx + side * (shoulder_x + f * len);
                let near: Vec<&V3> = pts.iter().filter(|p| (p[0] - x).abs() < 0.01 * h && p[1] > hip_y).collect();
                if near.is_empty() {
                    return [x, shoulder_y, chest.zc];
                }
                let y = near.iter().map(|p| p[1]).sum::<f32>() / near.len() as f32;
                let z = near.iter().map(|p| p[2]).sum::<f32>() / near.len() as f32;
                [x, y, z]
            };
            let w = 0.06 * h;
            push(Region::Shoulder, s, shoulder, [side, 0.0, 0.0], w);
            push(Region::Bicep, s, at(0.18), [side, 0.0, 0.0], w);
            push(Region::Elbow, s, at(0.47), [side, 0.0, 0.0], w * 0.9);
            push(Region::Wrist, s, at(0.83), [side, 0.0, 0.0], w * 0.7);
        } else {
            // arm blobs: outside the chest, below the shoulder
            let arm_blob = |i: usize| -> Option<Blob> {
                blobs[i].iter().copied().filter(|b| (b.xc - cx) * side > chest_half * 0.85 && !(b.x0 <= cx && b.x1 >= cx)).max_by(|a, b| ((a.xc - cx) * side).partial_cmp(&((b.xc - cx) * side)).unwrap())
            };
            let mut bottom = None;
            for i in band(hip_y - 0.2 * h)..band(shoulder_y) {
                if arm_blob(i).is_some() {
                    bottom = Some(i);
                    break;
                }
            }
            let hand_bottom = bottom.map(y_of).unwrap_or(hip_y - 0.05 * h);
            let wrist_y = hand_bottom + 0.085 * h; // just above the hand, in the forearm
            let at = |y: f32| -> (V3, f32) {
                let i = band(y);
                for d in 0..5 {
                    for j in [i.saturating_sub(d), (i + d).min(N - 1)] {
                        if let Some(b) = arm_blob(j) {
                            return ([b.xc, y, b.zc], b.width());
                        }
                    }
                }
                ([cx + side * (shoulder_x + 0.03 * h), y, chest.zc], 0.05 * h)
            };
            let (wrist, ww) = at(wrist_y);
            let (elbow, ew) = at(shoulder_y - 0.45 * (shoulder_y - wrist_y));
            // bicep swivel: a flat (horizontal) cut just below the deltoid
            let (bicep, bw) = at(shoulder_y - 0.18 * (shoulder_y - wrist_y));
            let arm_dir = normalize(sub(wrist, shoulder));
            push(Region::Shoulder, s, shoulder, [side, 0.0, 0.0], bw * 1.1);
            push(Region::Bicep, s, bicep, [0.0, -1.0, 0.0], bw);
            push(Region::Elbow, s, elbow, arm_dir, ew);
            push(Region::Wrist, s, wrist, arm_dir, ww);
        }
        // legs
        let hb = leg_at(crotch_y - 0.02 * h, side);
        push(Region::Hip, s, [hb.xc, hip_y - 0.01 * h, hb.zc], [side * 0.55, -0.83, 0.0], hb.width());
        let tb = leg_at(thigh_y, side);
        push(Region::Thigh, s, [tb.xc, thigh_y, tb.zc], [0.0, -1.0, 0.0], tb.width());
        let kb = leg_at(knee_y, side);
        push(Region::Knee, s, [kb.xc, knee_y, kb.zc], [0.0, -1.0, 0.0], kb.width());
        let bb = leg_at(boot_y, side);
        push(Region::Boot, s, [bb.xc, boot_y, bb.zc], [0.0, -1.0, 0.0], bb.width());
        let ab = leg_at(ankle_y + 0.02 * h, side);
        push(Region::Ankle, s, [ab.xc, ankle_y, ab.zc], [0.0, -1.0, 0.0], ab.width());
    }
    // ankles are rocker hinges: the pin runs front-to-back so the foot rocks side to side;
    // elbows and knees keep the left-right flexion axis
    for s in out.iter_mut().filter(|s| s.region == Region::Ankle) {
        s.hinge_deg = 90.0;
    }
    // the neck cut stays mid-neck (solid on both sides) and its socket runs up so the ball centre -
    // the head's pivot - sits at the skull base
    let _ = skull_blob;
    for n in out.iter_mut().filter(|s| s.region == Region::Neck) {
        n.depth = ((skull_base_y - neck_y) + 0.03 * h).clamp(3.0, 0.1 * h);
    }
    out.sort_by_key(|s| (s.region.order(), -s.side));
    Ok(ScanResult { suggestions: out, pose: if t_pose { "T-pose (arms out)" } else { "arms down / A-pose" }, height: h })
}

/// Move each suggestion to the nearest AI-found joint of the same kind of spot.
/// `points` are (region hint or None, position). Returns how many were moved.
pub fn refine(sugg: &mut [Suggestion], points: &[(Option<Region>, V3)], max_dist: f32, source: &'static str) -> usize {
    let mut moved = 0;
    for s in sugg.iter_mut().filter(|s| !s.locked) {
        let best = points
            .iter()
            .filter(|(r, _)| r.map(|r| r == s.region).unwrap_or(true))
            .map(|(_, p)| (*p, length(sub(*p, s.point))))
            .filter(|(_, d)| *d < max_dist)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        if let Some((p, _)) = best {
            // keep the side: never snap across the centre line
            if s.side == 0 || p[0].signum() == s.point[0].signum() || s.point[0].abs() < 1.0 {
                s.point = p;
                s.source = source;
                moved += 1;
            }
        }
    }
    moved
}

/// Render a front (looking along -Z) orthographic shaded picture for 2D keypoint AIs.
/// Returns the image and the mapping (x0, y_top, mm per pixel).
pub fn render_front(model: &Model, size: u32) -> (image::RgbImage, (f32, f32, f32)) {
    let (lo, hi) = model.bounds();
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]) * 1.15;
    let mpp = span / size as f32;
    let cx = (lo[0] + hi[0]) * 0.5;
    let cy = (lo[1] + hi[1]) * 0.5;
    let x0 = cx - span * 0.5;
    let ytop = cy + span * 0.5;
    let mut img = image::RgbImage::from_pixel(size, size, image::Rgb([255, 255, 255]));
    let mut zbuf = vec![f32::MIN; (size * size) as usize];
    let light = normalize([0.3, 0.5, 1.0]);
    for part in model.parts.iter().filter(|p| p.visible) {
        for t in &part.tris {
            let v = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
            let n = normalize(cross(sub(v[1], v[0]), sub(v[2], v[0])));
            if n[2] <= 0.0 {
                continue;
            }
            let shade = (60.0 + 170.0 * dot(n, light).max(0.0)) as u8;
            let sp: Vec<(f32, f32, f32)> = v.iter().map(|p| ((p[0] - x0) / mpp, (ytop - p[1]) / mpp, p[2])).collect();
            let minx = sp.iter().map(|p| p.0).fold(f32::MAX, f32::min).max(0.0) as i32;
            let maxx = sp.iter().map(|p| p.0).fold(f32::MIN, f32::max).min(size as f32 - 1.0) as i32;
            let miny = sp.iter().map(|p| p.1).fold(f32::MAX, f32::min).max(0.0) as i32;
            let maxy = sp.iter().map(|p| p.1).fold(f32::MIN, f32::max).min(size as f32 - 1.0) as i32;
            let area = (sp[1].0 - sp[0].0) * (sp[2].1 - sp[0].1) - (sp[2].0 - sp[0].0) * (sp[1].1 - sp[0].1);
            if area.abs() < 1e-6 {
                continue;
            }
            for py in miny..=maxy {
                for px in minx..=maxx {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((sp[1].0 - x) * (sp[2].1 - y) - (sp[2].0 - x) * (sp[1].1 - y)) / area;
                    let w1 = ((sp[2].0 - x) * (sp[0].1 - y) - (sp[0].0 - x) * (sp[2].1 - y)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * sp[0].2 + w1 * sp[1].2 + w2 * sp[2].2;
                    let k = (py as u32 * size + px as u32) as usize;
                    if z > zbuf[k] {
                        zbuf[k] = z;
                        img.put_pixel(px as u32, py as u32, image::Rgb([shade, shade, shade.saturating_add(8)]));
                    }
                }
            }
        }
    }
    (img, (x0, ytop, mpp))
}

/// Turn a 2D keypoint (0..1 image coordinates) into a 3D point inside the limb.
pub fn keypoint_to_3d(model: &Model, map: (f32, f32, f32), size: u32, u: f32, v: f32) -> Option<V3> {
    let x = map.0 + u * size as f32 * map.2;
    let y = map.1 - v * size as f32 * map.2;
    let (lo, hi) = model.bounds();
    let far = (hi[2] - lo[2]).abs() + 100.0;
    let front = raycast(model, [x, y, hi[2] + far], [0.0, 0.0, -1.0]).map(|h| h.1);
    let back = raycast(model, [x, y, lo[2] - far], [0.0, 0.0, 1.0]).map(|h| h.1);
    match (front, back) {
        (Some(f), Some(b)) => Some([x, y, (f[2] + b[2]) * 0.5]),
        (Some(f), None) => Some([x, y, f[2] - 3.0]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seam_joints_are_centred_sized_and_one_fifth_deep() {
        // the Test Figure is already separated into named parts with parents and pivots
        let fig = crate::mesh::test_figure();
        let joints = seam_joints(&fig, 1.5, 0.2, 1.0);
        assert_eq!(joints.len(), 15, "{:?}", joints.iter().map(|s| s.name()).collect::<Vec<_>>());
        for s in &joints {
            let (pa, pc) = s.parts.clone().expect("parts");
            let child = fig.parts.iter().find(|p| p.name == pc).unwrap();
            assert!(fig.parts.iter().any(|p| p.name == pa));
            let (w, wall) = s.measured.unwrap();
            let (lo, hi) = s.region.size_cap();
            // 50-60% of the local width inside the caps, or shrunk only to keep the wall
            let thin = s.diameter <= 2.0 + 1e-3; // a limb too thin for any joint is flagged, not overfilled
            assert!(s.diameter <= hi + 1e-3 && (s.diameter >= lo - 1e-3 || wall >= 1.5 - 1e-3 || thin), "{} {:.2} mm in {w:.1}", s.name(), s.diameter);
            assert!(s.diameter <= 0.6 * w + 1e-3 || s.diameter <= lo + 1e-3, "{} {:.2} mm in {w:.1}", s.name(), s.diameter);
            // 1/5 of the host (child) part's thickness along the insertion axis
            assert!(s.host_len > 1.0 && (s.depth - fifth_depth(s.host_len)).abs() < 1e-4, "{} host {}", s.name(), s.host_len);
            // centred inside the child's cross-section, just inside the seam
            // (the Test Figure's limbs are overlapping shells, so check with the limb's own slice)
            let p = add(s.point, scale(s.normal, 0.6));
            let (lo, hi) = child.bounds();
            let in_box = (0..3).all(|k| p[k] >= lo[k] - 1e-3 && p[k] <= hi[k] + 1e-3);
            let parent = fig.parts.iter().find(|p| p.name == pa).unwrap();
            let off = |part: &Part, at: V3, n: V3| {
                limb_outline(part, at, n).map(|(l, u, v)| {
                    let c2 = outline_centre(&l);
                    let (nw, _) = outline_widths(&l, c2);
                    (length(add(scale(u, c2[0]), scale(v, c2[1]))), nw)
                })
            };
            // centred on the narrower part's own centre line at the seam
            let oc = off(child, p, s.normal);
            let op = off(parent, sub(s.point, scale(s.normal, 0.6)), scale(s.normal, -1.0));
            let ok = [oc, op].iter().flatten().any(|(o, nw)| *o < 0.5 * nw);
            assert!(in_box && (ok || s.region == Region::Shoulder), "{} centre {:?} not centred ({oc:?} / {op:?})", s.name(), s.point);
            println!("{:<16} {:<12} d {:4.2} in {:4.1} mm  depth {:4.2} = 1/5 of {:5.1}  {:?}", s.name(), pc, s.diameter, w, s.depth, s.host_len, s.kind);
        }
        // a forearm joint sits on the forearm's own centre line (x = 22..23 at the elbow), not the figure's
        let e = joints.iter().find(|s| s.name() == "Elbow L").unwrap();
        assert!((e.point[0] - 22.0).abs() < 0.6 && e.point[2].abs() < 0.3, "{:?}", e.point);
        assert_eq!(part_side("Upper Arm R", [0.0; 3]), -1);
        assert!(part_thickness(fig.parts.iter().find(|p| p.name == "Forearm L").unwrap()) > 5.5);
    }

    #[test]
    fn finds_landmarks_on_test_figure() {
        let fig = test_figure();
        let r = scan_geometric(&fig).expect("scan");
        assert_eq!(r.suggestions.len(), 20);
        let get = |reg: Region, side: i8| r.suggestions.iter().find(|s| s.region == reg && s.side == side).unwrap().point;
        let near = |a: f32, b: f32, tol: f32| (a - b).abs() < tol;
        // neck cut mid-neck (the neck runs 110-119 mm on the test figure)
        assert!(near(get(Region::Neck, 0)[1], 113.0, 6.0), "neck {:?}", get(Region::Neck, 0));
        // ...with the socket running up so the ball centre (head pivot) is at the skull base (~119 mm)
        let neck = r.suggestions.iter().find(|s| s.region == Region::Neck).unwrap();
        assert!(near(neck.point[1] + neck.depth, 119.0 + 0.03 * 140.0, 3.0), "neck depth {}", neck.depth);
        assert!(near(get(Region::Elbow, 1)[1], 84.0, 6.0), "elbow {:?}", get(Region::Elbow, 1));
        assert!(near(get(Region::Elbow, 1)[0], 22.0, 4.0), "elbow x {:?}", get(Region::Elbow, 1));
        assert!(near(get(Region::Knee, -1)[1], 38.0, 6.0), "knee {:?}", get(Region::Knee, -1));
        assert!(near(get(Region::Knee, -1)[0], -6.0, 3.0), "knee x {:?}", get(Region::Knee, -1));
        assert!(near(get(Region::Wrist, -1)[1], 63.0, 6.0), "wrist {:?}", get(Region::Wrist, -1));
        assert!(near(get(Region::Shoulder, 1)[0], 17.5, 5.0), "shoulder {:?}", get(Region::Shoulder, 1));
    }
}

/// Scan using the cross-sections Blender measured (op "anatomy"); Blender is Z-up.
pub fn scan_from_blender(report: &serde_json::Value, model: &Model) -> Result<ScanResult, String> {
    let slices = report.get("slices").and_then(|v| v.as_array()).ok_or("Blender sent no slices")?;
    if slices.len() != N {
        return Err(format!("Blender sent {} slices, expected {N}", slices.len()));
    }
    let b = report.get("bounds").and_then(|v| v.as_array()).ok_or("Blender sent no bounds")?;
    let f = |v: &serde_json::Value, i: usize| v.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let (blo, bhi) = (&b[0], &b[1]);
    // Blender (x, y, z) -> viewport (x, z, -y)
    let lo = [f(blo, 0), f(blo, 2), -f(bhi, 1)];
    let hi = [f(bhi, 0), f(bhi, 2), -f(blo, 1)];
    let blobs: Vec<Vec<Blob>> = slices
        .iter()
        .map(|s| {
            s.get("blobs")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|bl| Blob { x0: f(bl, 0), x1: f(bl, 1), xc: (f(bl, 0) + f(bl, 1)) * 0.5, zc: -f(bl, 2) }).collect())
                .unwrap_or_default()
        })
        .collect();
    let pts: Vec<V3> = model.parts.iter().filter(|p| p.visible).flat_map(|p| p.positions.iter().copied()).collect();
    let mut r = analyze(blobs, lo, hi, &pts)?;
    for s in &mut r.suggestions {
        s.source = "Blender cross-sections";
    }
    Ok(r)
}

#[cfg(test)]
mod more_tests {
    use super::*;

    #[test]
    fn scans_one_piece_figure_and_cuts_it() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let r = scan_geometric(&fig).expect("scan one piece");
        assert_eq!(r.suggestions.len(), 20);
        let mut model = fig.clone();
        let mut cuts = 0;
        let mut order = r.suggestions.clone();
        order.sort_by_key(|s| s.region.order());
        for s in order {
            let ti = model
                .parts
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    let (lo, hi) = p.bounds();
                    (0..3).all(|k| s.point[k] >= lo[k] - 3.0 && s.point[k] <= hi[k] + 3.0)
                })
                .map(|(i, p)| (i, p.positions.iter().map(|q| length(sub(*q, s.point))).fold(f32::MAX, f32::min)))
                .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                .map(|x| x.0);
            if let Some(ti) = ti {
                if crate::app::cut_into(&mut model, ti, s.point, s.normal, 5.0).is_some() {
                    cuts += 1;
                }
            }
        }
        assert!(cuts >= 14, "only {cuts} cuts landed");
        for p in &model.parts { let m = Model { name: String::new(), parts: vec![p.clone()] }; let r = m.manifold_report(); if !r.is_watertight() { eprintln!("BAD {} {:?} tris {}", p.name, r.summary(), p.tris.len()); let mut e: std::collections::HashMap<(u32,u32),u32> = Default::default(); for t in &p.tris { for k in 0..3 { let (a,b)=(t[k],t[(k+1)%3]); *e.entry(if a<b {(a,b)} else {(b,a)}).or_insert(0)+=1; } } for ((a,b),c) in e.iter().filter(|x| *x.1>2).take(3) { eprintln!("  edge {:?} {:?} x{}", p.positions[*a as usize], p.positions[*b as usize], c); } let (lo,hi)=p.bounds(); eprintln!("  bounds {:?} {:?}", lo, hi); } }
        assert!(model.manifold_report().is_watertight(), "{}", model.manifold_report().summary());
    }
}
