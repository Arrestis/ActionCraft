//! **Character Options 5-inch "Silurian" preset**: the hardware set seen in exploded views of
//! 5.5" figures, built with Manifold booleans on the cut parts.
//!
//! * **Silurian three-stage knee block** (knees, elbows): a rounded hinge tongue (Ø6.0 × 3.0 mm)
//!   fused to the top of the shin sits in a **slotted U-clevis** in the thigh, a Ø6.2 × 3.2 mm
//!   pocket whose ceiling is a true cylinder on the pivot axis (0.1 mm all round), a Ø1.6 mm pin
//!   channel through both, and a 45° rear relief bevel on the thigh's lower lip and the shin's top
//!   so the leg folds about 90–110°.
//! * **Disc-and-peg swivel-hinge hub** (shoulders, hips): a separate hub part — a flat disc with a
//!   lateral pin hole riding in a clevis slot in the limb, and a collared peg from its edge swivelling
//!   in a socket in the body (Ø3.1 × 6 mm, 0.11 mm; hips Ø2.8 mm, 0.15 mm, 0.5 mm root fillet).
//! * **Double-peg ball** (neck, waist): a separate Ø4.9 mm ball with opposing Ø2.8 mm posts; one post
//!   swivels snug in the body, the other in a flared bore so the next part can tilt as well.
//! * **Flanged ankle peg** (ankle / sock-top swivels): a Ø2.2 × 4.5 mm split peg with a 45° chamfered
//!   tip and a retaining flange on the bottom of the knee block, snapping into a socket in the foot.
//!
//! Every size is in millimetres and editable (the Joint Map's "Silurian preset" panel); a seam that's
//! too small for the full size gets the whole joint scaled down evenly, and says so.

use super::{Frame, Info};
use crate::anatomy::{Region, Suggestion};
use crate::mesh::*;
use manifold_csg::Manifold;
use std::sync::RwLock;

/// Every editable size of the preset (mm, degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilurianParams {
    pub enabled: bool,
    /// knee / elbow hinge tongue
    pub tongue_d: f32,
    pub tongue_w: f32,
    pub segments: u32,
    /// the circular clevis pocket cut in the thigh
    pub pocket_d: f32,
    pub pocket_w: f32,
    /// pin channel and the dowel that goes in it
    pub pin_hole_d: f32,
    pub dowel_d: f32,
    /// rear relief bevel angle (each side; the bend is about twice this)
    pub relief_deg: f32,
    pub pin_caps: bool,
    /// ankle / sock-top flanged peg
    pub ankle_peg: bool,
    pub ankle_peg_d: f32,
    pub ankle_peg_len: f32,
    pub ankle_clr: f32,
    /// shoulder disc-and-peg hub
    pub hub_peg_d: f32,
    pub hub_peg_len: f32,
    pub hub_clr: f32,
    pub hub_disc_w: f32,
    /// double-peg ball and the retaining-collar hip / waist pegs
    pub ball_d: f32,
    pub collar_peg_d: f32,
    pub collar_clr: f32,
    pub fillet_r: f32,
}

impl SilurianParams {
    pub const DEFAULT: Self = Self {
        enabled: true,
        tongue_d: 6.0,
        tongue_w: 3.0,
        segments: 48,
        pocket_d: 6.2,
        pocket_w: 3.2,
        pin_hole_d: 1.6,
        dowel_d: 1.5,
        relief_deg: 50.0,
        pin_caps: false,
        ankle_peg: true,
        ankle_peg_d: 2.2,
        ankle_peg_len: 4.5,
        ankle_clr: 0.10,
        hub_peg_d: 3.1,
        hub_peg_len: 6.0,
        hub_clr: 0.11,
        hub_disc_w: 3.0,
        ball_d: 4.9,
        collar_peg_d: 2.8,
        collar_clr: 0.15,
        fillet_r: 0.5,
    };
    fn segs(&self) -> i32 {
        self.segments.max(32) as i32
    }
}

impl Default for SilurianParams {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The preset the joint builder uses (edited in the UI).
pub static PARAMS: RwLock<SilurianParams> = RwLock::new(SilurianParams::DEFAULT);

pub fn params() -> SilurianParams {
    PARAMS.read().map(|p| *p).unwrap_or_default()
}

pub fn set_params(p: SilurianParams) {
    if let Ok(mut g) = PARAMS.write() {
        *g = p;
    }
}

pub const KNEE: &str = "Silurian Knee Block";
pub const HUB: &str = "Disc-and-Peg Hub";
pub const BALL: &str = "Double-Peg Ball";
pub const ANKLE: &str = "Flanged Ankle Peg";
pub const DESIGNS: [&str; 4] = [KNEE, HUB, BALL, ANKLE];

/// Which Silurian design a seam gets (None: the regular design is used).
pub fn design_for_region(region: Region, p: &SilurianParams) -> Option<&'static str> {
    if !p.enabled {
        return None;
    }
    match region {
        Region::Knee | Region::Elbow => Some(KNEE),
        Region::Shoulder | Region::Hip => Some(HUB),
        Region::Neck | Region::NeckBase | Region::Waist | Region::Diaphragm => Some(BALL),
        Region::Ankle | Region::Boot if p.ankle_peg => Some(ANKLE),
        _ => None,
    }
}

/// What a Silurian build returns: new body, new limb, extra loose parts (hub, ball, caps), the
/// note, the report info and the limb's pivot.
pub type SilBuilt = Result<(Manifold, Manifold, Vec<(String, Manifold)>, String, Info, V3), String>;

/// Plain print tip shown next to the preset and on export.
pub const PRINT_TIP: &str = "Resin (SLA/DLP): print loose hinge pins lying flat (horizontal), or use 1.5 mm steel dowels / brass rod instead. Mix 10–20% flexible resin (for example Siraya Tech Tenacious) into ABS-like resin so pegs and clevis cheeks don't snap.";

// ---- primitives --------------------------------------------------------------------------------

/// cylinder of radius `r` and length `len` along local x (`axis` 0) or z (2), centred at `c`
fn cyl(f: &Frame, r: f32, len: f32, c: [f32; 3], axis: usize, segs: i32) -> Manifold {
    let base = Manifold::cylinder(len.max(0.05) as f64, r as f64, r as f64, segs, true);
    let base = if axis == 0 { base.rotate(0.0, 90.0, 0.0) } else { base };
    f.place(base.translate(c[0] as f64, c[1] as f64, c[2] as f64))
}

/// cone / frustum along local z from `z0` (radius `r0`) to `z1` (radius `r1`)
fn cone(f: &Frame, r0: f32, r1: f32, z0: f32, z1: f32, segs: i32) -> Manifold {
    let (lo, hi, rlo, rhi) = if z0 <= z1 { (z0, z1, r0, r1) } else { (z1, z0, r1, r0) };
    let m = Manifold::cylinder((hi - lo).max(0.05) as f64, rlo.max(0.01) as f64, rhi.max(0.01) as f64, segs, false);
    f.place(m.translate(0.0, 0.0, lo as f64))
}

/// everything on the side of a plane (through local `(0, py, pz)`, normal `(0, ny, nz)` pointing into
/// the region), within a cube `size` across
fn half_space(f: &Frame, py: f32, pz: f32, ny: f32, nz: f32, size: f32) -> Manifold {
    let phi = (-ny).atan2(nz).to_degrees();
    let m = Manifold::cube(size as f64, size as f64, size as f64, true).translate(0.0, 0.0, 0.5 * size as f64).rotate(phi as f64, 0.0, 0.0).translate(0.0, py as f64, pz as f64);
    f.place(m)
}

/// Disc-and-peg swivel-hinge hub primitive (local frame: disc axis x, peg along -z from the disc's
/// edge). Returns the solid hub (pin hole drilled).
pub(super) fn disc_peg_hub(f: &Frame, disc_r: f32, disc_w: f32, disc_c: f32, peg_r: f32, peg_depth: f32, collar: (f32, f32), fillet: f32, pin_r: f32, segs: i32) -> Manifold {
    let disc = cyl(f, disc_r, disc_w, [0.0, 0.0, disc_c], 0, segs);
    let peg_top = disc_c - disc_r * 0.5;
    let peg = cyl(f, peg_r, peg_top + peg_depth, [0.0, 0.0, (peg_top - peg_depth) * 0.5], 2, segs);
    // 45° chamfered peg tip
    let ch = (peg_r * 0.3).min(0.4);
    let tip_cut = f.place(Manifold::cube((4.0 * peg_r) as f64, (4.0 * peg_r) as f64, ch as f64, true).translate(0.0, 0.0, (-peg_depth + ch * 0.5) as f64));
    let tip = cone(f, peg_r - ch, peg_r, -peg_depth, -peg_depth + ch, segs);
    let peg = peg.difference(&tip_cut).union(&tip);
    // the collar rides just outside the body; a root fillet blends it into the peg
    let (cr, ct) = collar;
    let mut hub = disc.union(&peg);
    if cr > peg_r + 0.1 && ct > 0.05 {
        hub = hub.union(&cyl(f, cr, ct, [0.0, 0.0, 0.05 + ct * 0.5], 2, segs));
        if fillet > 0.05 {
            hub = hub.union(&cone(f, peg_r, peg_r + fillet, -fillet + 0.05, 0.05, segs));
        }
    }
    hub.difference(&cyl(f, pin_r, disc_w + 2.0, [0.0, 0.0, disc_c], 0, segs))
}

/// Circular clevis cutter: the pocket (true cylinder on the pivot) plus the U-slot down to the seam.
pub(super) fn clevis_cutter(f: &Frame, pocket_r: f32, pocket_w: f32, pivot_z: f32, open_to: f32, slot_y: f32, segs: i32) -> Manifold {
    let pocket = cyl(f, pocket_r, pocket_w, [0.0, 0.0, pivot_z], 0, segs);
    let (z0, z1) = (pivot_z.min(open_to), pivot_z.max(open_to));
    let slot = f.cuboid([pocket_w, 2.0 * slot_y, (z1 - z0).max(0.05)], [0.0, 0.0, 0.5 * (z0 + z1)]);
    pocket.union(&slot)
}

/// Flanged, chamfered split peg on local +z from `z0` (length `len`), and its socket (with groove).
pub(super) fn flanged_peg(f: &Frame, r: f32, len: f32, z0: f32, clr: f32, segs: i32) -> (Manifold, Manifold) {
    let ch = (r * 0.35).min(0.45);
    let shaft = cyl(f, r, len - ch, [0.0, 0.0, z0 + (len - ch) * 0.5], 2, segs);
    let tip = cone(f, r, r - ch, z0 + len - ch, z0 + len, segs);
    // the retaining flange: a ramped ring (lead-in towards the tip, square shoulder behind)
    let fl_h = 0.55f32.min(len * 0.2);
    let fl_r = r + (r * 0.09).clamp(0.12, 0.22);
    let fz = z0 + len * 0.62;
    let flange = cone(f, fl_r, r, fz, fz + fl_h, segs);
    let slot_w = (r * 0.3).max(0.45);
    let slot_h = len * 0.55;
    let slot = f.cuboid([2.0 * fl_r + 1.0, slot_w, slot_h + 0.1], [0.0, 0.0, z0 + len - slot_h * 0.5 + 0.05]);
    let peg = shaft.union(&tip).union(&flange).difference(&slot);
    let bore = cyl(f, r + clr, len + clr + 0.3, [0.0, 0.0, z0 + (len + clr + 0.3) * 0.5 - 0.1], 2, segs);
    let groove = cyl(f, fl_r + clr, fl_h + 2.0 * clr, [0.0, 0.0, fz + fl_h * 0.5], 2, segs);
    (peg, bore.union(&groove))
}

/// Double-peg ball primitive: sphere at local z `c` with posts up and down, root fillets.
pub(super) fn double_peg_ball(f: &Frame, ball_r: f32, c: f32, post_r: f32, up: f32, down: f32, fillet: f32, segs: i32) -> Manifold {
    let p = f.at([0.0, 0.0, c]);
    let ball = Manifold::sphere(ball_r as f64, segs.max(32)).translate(p[0] as f64, p[1] as f64, p[2] as f64);
    let post_u = cyl(f, post_r, ball_r + up, [0.0, 0.0, c + (ball_r + up) * 0.5], 2, segs);
    let post_d = cyl(f, post_r, ball_r + down, [0.0, 0.0, c - (ball_r + down) * 0.5], 2, segs);
    let mut m = ball.union(&post_u).union(&post_d);
    if fillet > 0.05 {
        // where the post leaves the ball: a short cone blends the corner (stress relief)
        let s = (ball_r * ball_r - post_r * post_r).max(0.0).sqrt();
        m = m.union(&cone(f, post_r + fillet, post_r, c + s - 0.2, c + s + fillet, segs)).union(&cone(f, post_r + fillet, post_r, c - s + 0.2, c - s - fillet, segs));
    }
    m
}

/// which local y sign points to where the limb folds away from (the "rear" of the bend)
fn rear_sign(f: &Frame, region: Region) -> f32 {
    // the figure faces +Z: knees fold back (−Z), elbows fold forward (+Z)
    let back: V3 = if region == Region::Elbow { [0.0, 0.0, 1.0] } else { [0.0, 0.0, -1.0] };
    if dot(f.y, back) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// a scale so the full-size hardware fits the seam (1 = full size)
fn fit_scale(need: f32, have: f32) -> f32 {
    if need <= have {
        1.0
    } else {
        (have / need).max(0.0)
    }
}

fn scaled_note(k: f32) -> String {
    if k < 0.999 {
        format!(" — scaled to {:.0}% to fit this seam", k * 100.0)
    } else {
        String::new()
    }
}

// ---- the four joints ---------------------------------------------------------------------------

/// Silurian knee block: tongue on the shin in a circular clevis in the thigh, pin channel, rear
/// relief; optional pin caps.
pub(super) fn knee_block(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, thigh: &Manifold, shin: &Manifold, p: &SilurianParams) -> SilBuilt {
    let segs = p.segs();
    // keep ≥0.8 mm cheeks either side and ≥0.8 mm wall in front of the pocket
    let k = fit_scale(p.pocket_w * 0.5 + 0.8, section_r).min(fit_scale(p.pocket_d * 0.5 + 0.8, section_r)).min(fit_scale(p.pocket_d + 1.0, lens.0.max(0.0) + p.tongue_d * 0.25));
    if k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a Silurian knee block", 2.0 * section_r));
    }
    let (tr, tw) = (p.tongue_d * 0.5 * k, p.tongue_w * k);
    // the clearances stay full size when the parts are scaled (they're about the printer, not the figure)
    let pr = tr + (p.pocket_d - p.tongue_d).max(0.1) * 0.5;
    let pw = tw + (p.pocket_w - p.tongue_w).max(0.1);
    let pin_r = (p.pin_hole_d * 0.5).min(tr * 0.55);
    // pivot half a tongue-radius above the seam, inside the thigh: the tongue reaches below the
    // seam into the shin (that's how it's joined), and the pocket stays inside the thigh
    let pz = 0.5 * tr;
    let gap = 0.30f32;
    let size = 6.0 * section_r + 40.0;
    let sb = rear_sign(f, s.region);
    let tan_a = p.relief_deg.clamp(20.0, 70.0).to_radians().tan();
    // the relief planes meet on the pin axis, so the bend opens a clean V of 2 × the relief angle;
    // the thigh's cheeks still wrap the pin by 180° + (90° − angle), so it can't drop out
    let e = 0.0f32;
    // 1) the shin: trim the movement gap, rear-top bevel, then fuse the tongue
    let z = f.z;
    let (kept, _) = shin.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + gap) as f64);
    if kept.is_empty() {
        return Err("trimming the knee gap left nothing of the shin".into());
    }
    let n = (tan_a * tan_a + 1.0).sqrt();
    let shin_bevel = half_space(f, sb * e, -pz, sb * tan_a / n, -1.0 / n, size);
    let tongue = cyl(f, tr, tw, [0.0, 0.0, -pz], 0, segs);
    let mut lower = kept.difference(&shin_bevel).union(&tongue);
    // 2) the thigh: the circular clevis pocket and U-slot, then the 45° rear relief on the lower lip
    // (only behind the pin: the front of the knee keeps its full surface)
    let thigh_relief = half_space(f, sb * e, -pz, sb * tan_a / n, 1.0 / n, size).intersection(&half_space(f, 0.0, 0.0, sb, 0.0, size));
    let mut upper = thigh.difference(&clevis_cutter(f, pr, pw, -pz, 0.5, pr, segs)).difference(&thigh_relief);
    // 3) the pin channel through both
    let channel = cyl(f, pin_r, 2.0 * section_r * 1.8 + 4.0, [0.0, 0.0, -pz], 0, segs);
    upper = upper.difference(&channel);
    lower = lower.difference(&channel);
    if upper.is_empty() || lower.is_empty() {
        return Err("the knee block swallowed a part".into());
    }
    // 4) check the air gap and the fold: the tongue must not touch the thigh, and the shin turned
    //    about the pin must stay clear of the thigh to at least 85°
    let touch = upper.intersection(&tongue).volume();
    let pivot = f.at([0.0, 0.0, -pz]);
    let bend = max_clear_bend(&upper, &lower, pivot, f.x, sb, f);
    let mut extras = Vec::new();
    if p.pin_caps {
        let cap_r = pin_r + 0.9;
        for side in [-1.0f32, 1.0] {
            let x0 = side * (section_r + 1.5);
            let cap = cyl(f, cap_r, 0.8, [x0, 0.0, -pz], 0, segs).union(&cyl(f, pin_r - 0.04, 2.0, [x0 - side * 1.4, 0.0, -pz], 0, segs));
            extras.push((if side < 0.0 { "pin cap A" } else { "pin cap B" }.to_string(), cap));
        }
    }
    let note = format!(
        "Silurian Knee Block: Ø{:.1} × {:.1} mm hinge tongue on the lower part in a Ø{:.1} × {:.1} mm circular clevis pocket ({:.2} mm radial, {:.2} mm each cheek), Ø{:.1} mm pin channel for a Ø{:.1} mm dowel ({:.2} mm fit gap), {:.0}° rear relief — folds to about {:.0}°{}{}{}",
        2.0 * tr,
        tw,
        2.0 * pr,
        pw,
        pr - tr,
        (pw - tw) * 0.5,
        2.0 * pin_r,
        p.dowel_d,
        2.0 * pin_r - p.dowel_d,
        p.relief_deg,
        bend,
        if touch > 1e-3 { format!(" — WARNING: {:.3} mm³ of the tongue touches the clevis", touch) } else { String::new() },
        if p.pin_caps { ", with 2 pin caps" } else { "" },
        scaled_note(k)
    );
    Ok((upper, lower, extras, note, (KNEE, [tr, pr, tr, pr - tr], f.z, f.x, false), pivot))
}

/// The largest bend (5° steps up to 120°) the lower part can turn about the pin, towards the rear,
/// before it runs into the upper part (allowing 0.05 mm³ of contact for faceting).
fn max_clear_bend(upper: &Manifold, lower: &Manifold, pivot: V3, axis: V3, sb: f32, f: &Frame) -> f32 {
    // the lower part's +z swings towards the rear (sb·y); that's a rotation about x by the sign below
    let sign = if dot(cross(f.z, scale(f.y, sb)), axis) >= 0.0 { 1.0 } else { -1.0 };
    let mut ok = 0.0;
    let mut deg = 5.0f32;
    while deg <= 120.0 {
        let r = rot_about(axis, sign * deg.to_radians());
        let t = sub(pivot, mat_apply(&r, pivot));
        let moved = lower.transform(&[r[0][0], r[1][0], r[2][0], r[0][1], r[1][1], r[2][1], r[0][2], r[1][2], r[2][2], t[0], t[1], t[2]].map(|v| v as f64));
        if upper.intersection(&moved).volume() > 0.05 {
            break;
        }
        ok = deg;
        deg += 5.0;
    }
    ok
}

/// rotation matrix (rows) about unit `a` by `ang`
fn rot_about(a: V3, ang: f32) -> [[f32; 3]; 3] {
    let a = normalize(a);
    let (s, c) = ang.sin_cos();
    let t = 1.0 - c;
    [
        [t * a[0] * a[0] + c, t * a[0] * a[1] - s * a[2], t * a[0] * a[2] + s * a[1]],
        [t * a[0] * a[1] + s * a[2], t * a[1] * a[1] + c, t * a[1] * a[2] - s * a[0]],
        [t * a[0] * a[2] - s * a[1], t * a[1] * a[2] + s * a[0], t * a[2] * a[2] + c],
    ]
}

fn mat_apply(m: &[[f32; 3]; 3], v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}

/// Disc-and-peg swivel-hinge hub between the body and a limb (shoulders, hips).
pub(super) fn hub_joint(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams) -> SilBuilt {
    let segs = p.segs();
    let hip = s.region == Region::Hip;
    let (peg_d, clr, fillet) = if hip { (p.collar_peg_d, p.collar_clr, p.fillet_r) } else { (p.hub_peg_d, p.hub_clr, p.fillet_r * 0.6) };
    let k = fit_scale(p.hub_disc_w * 0.5 + 0.1 + 0.8, section_r).min(fit_scale(peg_d * 0.5 + clr + 1.0, section_r));
    if k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a disc-and-peg hub", 2.0 * section_r));
    }
    let disc_w = p.hub_disc_w * k;
    // a short limb piece gets a smaller disc rather than no hub
    let disc_r = (section_r * 0.62).clamp(2.2, 5.5).min((lens.1 - 1.2 - (0.6 + 0.35)) / 1.95).max(2.2);
    let peg_r = peg_d * 0.5 * k;
    let depth = (p.hub_peg_len * k).min(lens.0 - clr - 1.0);
    if depth < 2.0 {
        return Err(format!("the body is only {:.1} mm deep here — too shallow for the hub peg", lens.0));
    }
    let (collar_r, collar_t) = (peg_r + 0.6, 0.6f32);
    let trim = collar_t + 0.35;
    let disc_c = trim + disc_r * 0.95;
    if disc_c + disc_r + 1.0 > lens.1 {
        return Err(format!("the limb is only {:.1} mm long — too short to carry the hub's clevis", lens.1));
    }
    let pin_r = (p.pin_hole_d * 0.5).min(disc_r * 0.45);
    let hub = disc_peg_hub(f, disc_r, disc_w, disc_c, peg_r, depth, (collar_r, collar_t), fillet, pin_r, segs);
    // body: the swivel socket for the peg
    let socket = cyl(f, peg_r + clr, depth + clr + 0.4, [0.0, 0.0, -(depth + clr + 0.4) * 0.5 + 0.2], 2, segs);
    // a countersink for the peg's root fillet
    let sink = cone(f, peg_r + clr, peg_r + clr + fillet + 0.05, -fillet - 0.1, 0.25, segs);
    let new_body = body.difference(&socket).difference(&sink);
    // limb: trim the collar's room, then the clevis slot (open front and back so it can swing)
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + trim) as f64);
    if kept.is_empty() {
        return Err("trimming the hub gap left nothing of the limb".into());
    }
    let pocket_w = disc_w + 0.2;
    let new_limb = kept
        .difference(&clevis_cutter(f, disc_r + 0.1, pocket_w, disc_c, -0.5, section_r * 2.2 + 2.0, segs))
        .difference(&cyl(f, pin_r, 2.0 * section_r * 1.8 + 4.0, [0.0, 0.0, disc_c], 0, segs));
    if new_limb.is_empty() || new_body.is_empty() || hub.is_empty() {
        return Err("the hub swallowed a part".into());
    }
    let touch = new_limb.intersection(&hub).volume() + new_body.intersection(&hub).volume();
    let note = format!(
        "Disc-and-Peg Hub: Ø{:.1} × {:.1} mm disc in a {:.1} mm clevis slot (0.10 mm each side), Ø{:.1} mm pin hole; Ø{:.1} mm collared peg {:.1} mm deep in a Ø{:.2} mm swivel socket ({:.2} mm){}{} — the hub prints as its own part",
        2.0 * disc_r,
        disc_w,
        pocket_w,
        2.0 * pin_r,
        2.0 * peg_r,
        depth,
        2.0 * (peg_r + clr),
        clr,
        if fillet > 0.05 { format!(", {:.1} mm root fillet", fillet) } else { String::new() },
        if touch > 1e-3 { format!(" — WARNING: the hub overlaps by {:.3} mm³", touch) } else { String::new() }
    ) + &scaled_note(k);
    let pivot = f.at([0.0, 0.0, disc_c]);
    Ok((new_body, new_limb, vec![("hub".into(), hub)], note, (HUB, [disc_r, disc_r + 0.1, disc_c + disc_r, clr], f.z, f.x, false), pivot))
}

/// Double-peg ball at the neck / waist.
pub(super) fn ball_joint(f: &Frame, section_r: f32, lens: (f32, f32), body: &Manifold, limb: &Manifold, p: &SilurianParams) -> SilBuilt {
    let segs = p.segs();
    let k = fit_scale(p.ball_d * 0.5 + p.collar_clr + 1.0, section_r);
    if k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a double-peg ball", 2.0 * section_r));
    }
    let ball_r = p.ball_d * 0.5 * k;
    let post_r = (p.collar_peg_d * 0.5 * k).min(ball_r * 0.7);
    let clr = p.collar_clr;
    let up = (ball_r * 1.1 + 1.5).min(lens.1 - ball_r - clr - 1.0);
    let down = (ball_r * 1.1 + 1.5).min(lens.0 - ball_r - clr - 1.0);
    if up < 1.2 || down < 1.2 {
        return Err(format!("the parts are too short here ({:.1} / {:.1} mm) for the ball's posts", lens.0, lens.1));
    }
    let ball = double_peg_ball(f, ball_r, 0.0, post_r, up, down, p.fillet_r * k, segs);
    let cup = |r: f32| {
        let c = f.at([0.0, 0.0, 0.0]);
        Manifold::sphere(r as f64, segs.max(32)).translate(c[0] as f64, c[1] as f64, c[2] as f64)
    };
    // body: a snug cup and post bore (it swivels); limb: cup and a flared bore so it also tilts ~15°
    let body_bore = cyl(f, post_r + clr, ball_r + down + clr + 0.3, [0.0, 0.0, -(ball_r + down + clr + 0.3) * 0.5], 2, segs);
    // room for the post's root fillet (same cone as on the ball, plus the clearance)
    let fil = p.fillet_r * k;
    let s_root = (ball_r * ball_r - post_r * post_r).max(0.0).sqrt();
    let body_fillet = cone(f, post_r + fil + clr, post_r + clr, -(s_root - 0.2 - clr), -(s_root + fil + clr + 0.1), segs);
    let new_body = body.difference(&cup(ball_r + clr)).difference(&body_bore).difference(&body_fillet);
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + 0.3) as f64);
    if kept.is_empty() {
        return Err("trimming the gap left nothing of the upper part".into());
    }
    let far = ball_r + up + clr + 0.3;
    let flare = cone(f, post_r + clr + 15f32.to_radians().tan() * far, post_r + clr, 0.0, far, segs);
    let new_limb = kept.difference(&cup(ball_r + clr)).difference(&flare);
    if new_limb.is_empty() || new_body.is_empty() {
        return Err("the ball swallowed a part".into());
    }
    let note = format!(
        "Double-Peg Ball: Ø{:.1} mm ball with Ø{:.1} mm posts ({:.1} / {:.1} mm, {:.1} mm root fillets) in cups and bores with {:.2} mm clearance; one side swivels snug, the other has a 15° flared bore for tilt — the ball prints as its own part{}",
        2.0 * ball_r,
        2.0 * post_r,
        down,
        up,
        p.fillet_r * k,
        clr,
        scaled_note(k)
    );
    Ok((new_body, new_limb, vec![("ball".into(), ball)], note, (BALL, [ball_r, ball_r + clr, ball_r + up, clr], f.z, [0.0; 3], false), f.o))
}

/// Flanged ankle peg: on the bottom of the knee block (the body side of an ankle seam), into the foot.
pub(super) fn ankle_peg(f: &Frame, section_r: f32, lens: (f32, f32), body: &Manifold, limb: &Manifold, p: &SilurianParams) -> SilBuilt {
    let segs = p.segs();
    let k = fit_scale(p.ankle_peg_d * 0.5 + p.ankle_clr + 0.8, section_r);
    if k < 0.5 {
        return Err(format!("the ankle is only {:.1} mm across — too thin for the flanged peg", 2.0 * section_r));
    }
    let r = p.ankle_peg_d.clamp(1.6, 3.0) * 0.5 * k;
    let clr = p.ankle_clr;
    let gap = clr.max(0.1);
    let len = p.ankle_peg_len.min(lens.1 - gap - clr - 0.8);
    if len < 2.0 {
        return Err(format!("the foot is only {:.1} mm deep here — too shallow for the ankle peg", lens.1));
    }
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + gap) as f64);
    if kept.is_empty() {
        return Err("trimming the ankle gap left nothing of the foot".into());
    }
    let (peg, socket) = flanged_peg(f, r, len, gap, clr, segs);
    // the peg's root runs 1 mm back into the knee block so it's fused, not glued
    let root = cyl(f, r, gap + 1.0, [0.0, 0.0, (gap - 1.0) * 0.5], 2, segs);
    let new_body = body.union(&peg).union(&root);
    let new_limb = kept.difference(&socket);
    if new_limb.is_empty() {
        return Err("the ankle socket swallowed the foot".into());
    }
    let note = format!("Flanged Ankle Peg: Ø{:.1} mm split peg, {:.1} mm long, 45° chamfered tip and retaining flange, in a Ø{:.2} mm socket ({:.2} mm) with a snap groove{}", 2.0 * r, len, 2.0 * (r + clr), clr, scaled_note(k));
    let _ = lens.0;
    Ok((new_body, new_limb, Vec::new(), note, (ANKLE, [r, r + clr, len, gap], f.z, [0.0; 3], true), f.o))
}

/// Build the Silurian design for this seam, if the preset covers it.
pub(super) fn build(design: &str, f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams) -> SilBuilt {
    match design {
        KNEE => knee_block(f, section_r, lens, s, body, limb, p),
        HUB => hub_joint(f, section_r, lens, s, body, limb, p),
        BALL => ball_joint(f, section_r, lens, body, limb, p),
        _ => ankle_peg(f, section_r, lens, body, limb, p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(y0: f32, y1: f32, r: f32) -> Manifold {
        Manifold::cylinder((y1 - y0) as f64, r as f64, r as f64, 64, false).rotate(-90.0, 0.0, 0.0).translate(0.0, y0 as f64, 0.0)
    }

    /// A downward leg (thigh above, shin below), lateral hinge axis, figure facing +Z.
    fn knee_frame() -> Frame {
        let z = [0.0, -1.0, 0.0];
        let x = [1.0, 0.0, 0.0];
        Frame { x, y: cross(z, x), z, o: [0.0; 3] }
    }

    fn knee_sugg() -> Suggestion {
        Suggestion::new(Region::Knee, 1, [0.0; 3], [0.0, -1.0, 0.0], 6.0, "test")
    }

    #[test]
    fn knee_block_is_watertight_with_clearance_and_folds() {
        let p = SilurianParams::DEFAULT;
        let thigh = leg(0.0, 20.0, 6.0);
        let shin = leg(-20.0, 0.0, 6.0);
        let f = knee_frame();
        let (upper, lower, extras, note, info, _pivot) = knee_block(&f, 6.0, (20.0, 20.0), &knee_sugg(), &thigh, &shin, &p).expect("builds");
        assert!(upper.status().is_ok() && lower.status().is_ok() && !upper.is_empty() && !lower.is_empty(), "{note}");
        assert_eq!(upper.decompose().len(), 1, "thigh stays one piece");
        assert_eq!(lower.decompose().len(), 1, "shin stays one piece");
        assert!(extras.is_empty());
        // 0.1 mm radial gap between the tongue and the clevis pocket, 0.1 mm each cheek
        assert!((info.1[1] - info.1[0] - 0.1).abs() < 1e-4, "{:?}", info.1);
        assert!(upper.intersection(&lower).volume() < 1e-3, "the parts don't overlap: {note}");
        // the rear relief lets the knee fold to at least 90°
        assert!(note.contains("folds to about"), "{note}");
        let deg: f32 = note.split("folds to about ").nth(1).and_then(|s| s.split('°').next()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
        assert!(deg >= 90.0, "folds only {deg}°: {note}");
    }

    #[test]
    fn hub_ball_and_ankle_build_watertight() {
        let p = SilurianParams::DEFAULT;
        let body = leg(0.0, 20.0, 6.0);
        let limb = leg(-20.0, 0.0, 6.0);
        let f = knee_frame();
        let mut s = knee_sugg();
        for region in [Region::Shoulder, Region::Hip] {
            s.region = region;
            let (b, l, extras, note, ..) = hub_joint(&f, 6.0, (20.0, 20.0), &s, &body, &limb, &p).expect("hub");
            assert!(b.status().is_ok() && l.status().is_ok() && extras.len() == 1 && extras[0].1.status().is_ok(), "{note}");
            assert!(!note.contains("WARNING"), "{note}");
            assert!(l.intersection(&extras[0].1).volume() < 1e-3 && b.intersection(&extras[0].1).volume() < 1e-3);
        }
        let (b, l, extras, note, ..) = ball_joint(&f, 6.0, (20.0, 20.0), &body, &limb, &p).expect("ball");
        assert!(b.status().is_ok() && l.status().is_ok() && extras.len() == 1, "{note}");
        assert!(b.intersection(&extras[0].1).volume() < 1e-3 && l.intersection(&extras[0].1).volume() < 1e-3, "{note}");
        let (b, l, _, note, ..) = ankle_peg(&f, 6.0, (20.0, 20.0), &body, &limb, &p).expect("ankle");
        assert!(b.status().is_ok() && l.status().is_ok() && b.intersection(&l).volume() < 1e-3, "{note}");
    }
}
