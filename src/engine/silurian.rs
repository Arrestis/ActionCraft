//! **Character Options 5-inch joint articulation ruleset** (the "Silurian" preset), built with
//! Manifold booleans on the cut parts.
//!
//! * **Knee / elbow block**: a rounded hinge tongue fused to the lower part sits in a slotted
//!   U-clevis in the upper part whose ceiling is a true cylinder on the pivot axis, a pin channel
//!   through both, and a rear relief bevel on the upper housing's lower lip so it folds 90–110°.
//! * **Slotted ball shoulder** (default): a ball trapped in a spherical torso socket (with a 0.2 mm
//!   equator relief groove), with a circular U-slot cut into it; a disc-and-peg hub rides in the slot
//!   on a centre securing pin, and its peg swivels in the upper arm.
//! * **Disc-and-peg hub** (hips; shoulders as an option): the disc rides in a clevis slot in the
//!   limb on a pin, its collared peg swivels in the body.
//! * **Trapped collar swivel** (neck, waist): a collar disc on a post under the head (or pelvis)
//!   turns in a chamber in the torso behind a retaining lip (trapped when the clamshell closes).
//! * **Double-peg ball** (neck option): a separate ball with opposing posts and root fillets.
//! * **Flanged swivel peg** (wrists, biceps, thigh / sock swivels, ankles): a split peg with a 45°
//!   chamfered tip and a retaining flange that snaps into a grooved socket.
//!
//! **Auto-sizing** (on by default): every joint's core size comes from the cross-section measured at
//! its cut (`local_width` across the hinge axis, `local_depth` front to back, `d_min`), e.g. disc
//! Ø = 0.70 × depth, disc width = 0.38 × width, peg Ø = 0.42 × d_min, ball Ø = 0.62 × d_min. Then a
//! **0.8 mm wall guard** shrinks the core in 0.1 mm steps until every wall is ≥ 0.8 mm, and the pin
//! steps down 1.5 → 1.2 → 1.0 mm when the ring round its hole would drop under 0.7 mm. Only then are
//! the **fixed print clearances** added (they're about the printer, never scaled): +0.10 mm radial
//! and per-cheek on hinges, pin holes +0.10 mm over the pin, +0.10 mm Ø on pegs, +0.15 mm on balls
//! and trapped collars.

use super::{Frame, Info};
use crate::anatomy::{Region, Suggestion};
use crate::mesh::*;
use manifold_csg::Manifold;
use std::sync::{Mutex, RwLock};

/// Every editable size of the preset (mm, degrees) and its options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilurianParams {
    pub enabled: bool,
    /// size every joint from the cross-section at its cut (else the fixed sizes below)
    pub auto_size: bool,
    /// shoulders: 0 slotted ball (default), 1 standalone disc-and-peg hub
    pub shoulder_mode: u8,
    /// wrists: 0 cut swivel peg, 1 mini ball, 2 hinge
    pub wrist_mode: u8,
    /// neck: 0 trapped collar swivel, 1 double-peg ball
    pub neck_mode: u8,
    /// trim exposed disc edges to the figure's own surface
    pub contour: bool,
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
    /// flanged swivel pegs (ankles, wrists, biceps); clearance on the diameter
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
    /// the user's joint size (1.0 = the auto size): every core size starts this much bigger or
    /// smaller, then the 0.8 mm wall guard still shrinks it if a wall would get too thin
    pub size_scale: f32,
    /// a smaller insert pin chosen by the user (mm, 0 = automatic): only the pin and its hole
    /// shrink — the joint keeps its size — with `pin_clr` over the pin for the hole
    pub pin_override: f32,
    pub pin_clr: f32,
}

impl SilurianParams {
    pub const DEFAULT: Self = Self {
        enabled: true,
        auto_size: true,
        shoulder_mode: 0,
        wrist_mode: 0,
        neck_mode: 0,
        contour: true,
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
        ball_d: 5.0,
        collar_peg_d: 2.8,
        collar_clr: 0.15,
        fillet_r: 0.5,
        size_scale: 1.0,
        pin_override: 0.0,
        pin_clr: 0.10,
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

/// Body symmetry for the joints: 0 off, −1 the right side is the source (left ← right), +1 the left.
pub static SYM_SOURCE: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(0);

/// The pins the last joint build used (joint, pin Ø) — for the export note.
pub static LAST_PINS: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());

pub const KNEE: &str = "Silurian Knee Block";
pub const HUB: &str = "Disc-and-Peg Hub";
pub const BALL: &str = "Double-Peg Ball";
pub const ANKLE: &str = "Flanged Swivel Peg";
pub const SHOULDER_BALL: &str = "Slotted Ball Shoulder";
pub const COLLAR: &str = "Trapped Collar Swivel";
pub const DESIGNS: [&str; 6] = [KNEE, SHOULDER_BALL, HUB, COLLAR, BALL, ANKLE];

/// Which design a seam gets under the preset (None: the regular design is used).
pub fn design_for_region(region: Region, p: &SilurianParams) -> Option<&'static str> {
    if !p.enabled {
        return None;
    }
    match region {
        Region::Knee | Region::Elbow => Some(KNEE),
        Region::Shoulder => Some(if p.shoulder_mode == 0 { SHOULDER_BALL } else { HUB }),
        Region::Hip => Some(HUB),
        Region::Neck | Region::NeckBase => Some(if p.neck_mode == 0 { COLLAR } else { BALL }),
        Region::Waist | Region::Diaphragm => Some(COLLAR),
        Region::Wrist => match p.wrist_mode {
            0 => Some(ANKLE),
            1 => None, // mini ball: the captive ball peg, sized to the wrist
            _ => Some(KNEE),
        },
        Region::Ankle | Region::Boot | Region::Bicep | Region::Thigh if p.ankle_peg => Some(ANKLE),
        _ => None,
    }
}

/// The cross-section measured at a cut: across the hinge axis (width) and front to back (depth).
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub width: f32,
    pub depth: f32,
}

impl Section {
    pub fn round(section_r: f32) -> Self {
        Self { width: 2.0 * section_r, depth: 2.0 * section_r }
    }
    pub fn d_min(&self) -> f32 {
        self.width.min(self.depth)
    }
}

/// What a build returns: new body, new limb, extra loose parts (hub, ball, caps), the note, the
/// report info and the limb's pivot.
pub type SilBuilt = Result<(Manifold, Manifold, Vec<(String, Manifold)>, String, Info, V3), String>;

/// Plain print tip shown next to the preset and on export.
pub const PRINT_TIP: &str = "Resin (SLA/DLP): print loose hinge pins lying flat (horizontal), or use matching steel dowels / brass rod instead. Mix 10–20% flexible resin (for example Siraya Tech Tenacious) into ABS-like resin so pegs and clevis cheeks don't snap.";

/// Standard pins: (pin Ø, hole Ø = pin + 0.10).
const PINS: [(f32, f32); 3] = [(1.5, 1.6), (1.2, 1.3), (1.0, 1.1)];

/// The biggest standard pin (no bigger than `wanted_hole`) whose hole leaves a ≥ 0.7 mm ring inside
/// a part of radius `ring_r`.
fn pick_pin(ring_r: f32, wanted_hole: f32, warn: &mut Vec<String>) -> (f32, f32) {
    let auto = pick_std_pin(ring_r, wanted_hole, warn);
    // a smaller pin asked for by the user: only the pin and its hole change (a smaller hole only
    // leaves more ring, so it always fits)
    let (o, clr) = PIN_PICK.with(|c| c.get());
    if o > 0.0 && o < auto.0 - 1e-3 {
        warn.push(format!("insert pin reduced to Ø{o:.2} mm by you (hole Ø{:.2} mm); the joint keeps its size", o + clr));
        return (o, o + clr);
    }
    auto
}

fn pick_std_pin(ring_r: f32, wanted_hole: f32, warn: &mut Vec<String>) -> (f32, f32) {
    for (d, h) in PINS {
        if h <= wanted_hole + 1e-3 && ring_r - h * 0.5 >= 0.7 {
            if h < wanted_hole - 1e-3 {
                warn.push(format!("pin stepped down to Ø{d:.1} mm to keep a 0.7 mm ring"));
            }
            return (d, h);
        }
    }
    warn.push("pin ring under 0.7 mm even with a Ø1.0 mm wire — print a test".into());
    PINS[2]
}

thread_local! {
    /// The joint size multiplier of the build running on this thread (see `size_scale`).
    static SIZE_K: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// The user's smaller insert pin for this build: (pin Ø, hole clearance), 0 = automatic.
    static PIN_PICK: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.10)) };
}

/// Shrink `v` in 0.1 mm steps (not below `min`) until `ok(v)`; notes when it had to. The start
/// size is scaled by the user's joint size first.
fn guard(v: f32, min: f32, what: &str, warn: &mut Vec<String>, ok: impl Fn(f32) -> bool) -> f32 {
    let k = SIZE_K.with(|c| c.get());
    let v = if (k - 1.0).abs() > 1e-3 { (v * k).max(min.min(v)) } else { v };
    let mut x = v;
    while !ok(x) && x - 0.1 >= min {
        x -= 0.1;
    }
    if x < v - 0.05 {
        warn.push(format!("{what} shrunk {v:.1} → {x:.1} mm for the 0.8 mm wall"));
    }
    x
}

fn warn_note(w: &[String]) -> String {
    if w.is_empty() {
        String::new()
    } else {
        format!(" ({})", w.join("; "))
    }
}

fn record_pin(name: &str, d: f32) {
    if let Ok(mut l) = LAST_PINS.lock() {
        l.push((name.to_string(), d));
    }
}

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

fn sphere(f: &Frame, r: f32, z: f32, segs: i32) -> Manifold {
    let c = f.at([0.0, 0.0, z]);
    Manifold::sphere(r as f64, segs.max(32)).translate(c[0] as f64, c[1] as f64, c[2] as f64)
}

/// everything on the side of a plane (through local `(0, py, pz)`, normal `(0, ny, nz)` pointing into
/// the region), within a cube `size` across
fn half_space(f: &Frame, py: f32, pz: f32, ny: f32, nz: f32, size: f32) -> Manifold {
    let phi = (-ny).atan2(nz).to_degrees();
    let m = Manifold::cube(size as f64, size as f64, size as f64, true).translate(0.0, 0.0, 0.5 * size as f64).rotate(phi as f64, 0.0, 0.0).translate(0.0, py as f64, pz as f64);
    f.place(m)
}

/// The figure's own surface around a joint (both parts, before any joint cuts), for trimming
/// exposed disc edges so they follow the sculpt.
fn local_skin(f: &Frame, a: &Manifold, b: &Manifold, size: f32, z: f32) -> Manifold {
    let bx = f.cuboid([size, size, size], [0.0, 0.0, z]);
    a.intersection(&bx).union(&b.intersection(&bx))
}

/// Disc-and-peg swivel-hinge hub primitive (local frame: disc axis x, peg along -z from the disc's
/// edge). Returns the solid hub (pin hole drilled).
#[allow(clippy::too_many_arguments)]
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

/// Circular clevis cutter: the pocket (true cylinder on the pivot) plus the U-slot to `open_to`.
pub(super) fn clevis_cutter(f: &Frame, pocket_r: f32, pocket_w: f32, pivot_z: f32, open_to: f32, slot_y: f32, segs: i32) -> Manifold {
    let pocket = cyl(f, pocket_r, pocket_w, [0.0, 0.0, pivot_z], 0, segs);
    let (z0, z1) = (pivot_z.min(open_to), pivot_z.max(open_to));
    let slot = f.cuboid([pocket_w, 2.0 * slot_y, (z1 - z0).max(0.05)], [0.0, 0.0, 0.5 * (z0 + z1)]);
    pocket.union(&slot)
}

/// Flanged, chamfered split peg on local +z from `z0` (length `len`), and its socket (with groove);
/// `clr` is the radial clearance.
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
#[allow(clippy::too_many_arguments)]
pub(super) fn double_peg_ball(f: &Frame, ball_r: f32, c: f32, post_r: f32, up: f32, down: f32, fillet: f32, segs: i32) -> Manifold {
    let ball = sphere(f, ball_r, c, segs);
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

/// A thin 0.2 mm relief groove round the equator of a ball socket (lets the mouth flex).
fn equator_groove(f: &Frame, socket_r: f32, z: f32, segs: i32) -> Manifold {
    cyl(f, socket_r + 0.2, 0.4, [0.0, 0.0, z], 2, segs)
}

/// which local y sign points to where the limb folds away from (the "rear" of the bend)
fn rear_sign(f: &Frame, region: Region) -> f32 {
    // the figure faces +Z: knees fold back (−Z), elbows and wrists fold forward (+Z)
    let back: V3 = if matches!(region, Region::Elbow | Region::Wrist) { [0.0, 0.0, 1.0] } else { [0.0, 0.0, -1.0] };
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

fn pct(v: f32, of: f32) -> String {
    format!("{:.0}%", 100.0 * v / of.max(1e-3))
}

// ---- the joints ----------------------------------------------------------------------------------

/// Knee / elbow block (also the hinge wrist): tongue on the lower part in a circular clevis in the
/// upper part, pin channel, rear relief; optional pin caps.
#[allow(clippy::too_many_arguments)]
pub(super) fn knee_block(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, thigh: &Manifold, shin: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let mut warn = Vec::new();
    let wrist = s.region == Region::Wrist;
    // core sizes: from the cross-section (auto) or the sliders (scaled down evenly if too big)
    let (tr, tw, pin_d, hole, clr_r, clr_w, k, sizing) = if p.auto_size {
        let dd0 = if wrist { 0.65 } else { 0.70 } * sec.depth;
        let dw0 = if wrist { 1.8 } else { 0.38 * sec.width };
        let dw = guard(dw0, 1.0, "disc width", &mut warn, |w| (sec.width - (w + 0.2)) * 0.5 >= 0.8);
        let dd = guard(dd0, 2.0, "disc Ø", &mut warn, |d| (sec.depth - (d + 0.2)) * 0.5 >= 0.8);
        let (pd, ph) = pick_pin(dd * 0.5, if wrist { 1.3 } else { p.pin_hole_d }, &mut warn);
        let sizing = format!(", auto-sized: disc Ø = {} of the {:.1} mm depth, width = {} of the {:.1} mm width", pct(dd, sec.depth), sec.depth, pct(dw, sec.width), sec.width);
        (dd * 0.5, dw, pd, ph, 0.10, 0.20, 1.0, sizing)
    } else {
        let k = fit_scale(p.pocket_w * 0.5 + 0.8, section_r).min(fit_scale(p.pocket_d * 0.5 + 0.8, section_r)).min(fit_scale(p.pocket_d + 1.0, lens.0.max(0.0) + p.tongue_d * 0.25));
        let tr = p.tongue_d * 0.5 * k;
        let hole = p.pin_hole_d.min(tr * 1.1);
        (tr, p.tongue_w * k, p.dowel_d.min(hole - 0.05), hole, (p.pocket_d - p.tongue_d).max(0.1) * 0.5, (p.pocket_w - p.tongue_w).max(0.1), k, String::new())
    };
    if tr < 1.0 || k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a knee block", 2.0 * section_r));
    }
    let (pr, pw) = (tr + clr_r, tw + clr_w);
    let pin_r = hole * 0.5;
    // pivot half a tongue-radius above the seam, inside the upper part: the tongue reaches below
    // the seam into the lower part (that's how it's joined), and the pocket stays in the upper
    let pz = 0.5 * tr;
    let gap = 0.30f32;
    let size = 6.0 * section_r + 40.0;
    let sb = rear_sign(f, s.region);
    let tan_a = p.relief_deg.clamp(20.0, 70.0).to_radians().tan();
    // the relief planes meet on the pin axis, so the bend opens a clean V of 2 × the relief angle;
    // the upper part's cheeks still wrap the pin by 180° + (90° − angle), so it can't drop out
    let n = (tan_a * tan_a + 1.0).sqrt();
    // contour-matched tongue: its exposed rim follows the figure's own surface
    let mut tongue = cyl(f, tr, tw, [0.0, 0.0, -pz], 0, segs);
    if p.contour {
        let skin = local_skin(f, thigh, shin, 4.0 * section_r + 4.0, -pz);
        let trimmed = tongue.intersection(&skin);
        if !trimmed.is_empty() {
            tongue = trimmed;
        }
    }
    // 1) the lower part: trim the movement gap, rear-top bevel, then fuse the tongue
    let z = f.z;
    let (kept, _) = shin.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + gap) as f64);
    if kept.is_empty() {
        return Err("trimming the knee gap left nothing of the lower part".into());
    }
    let shin_bevel = half_space(f, 0.0, -pz, sb * tan_a / n, -1.0 / n, size);
    let mut lower = kept.difference(&shin_bevel).union(&tongue);
    // 2) the upper part: circular clevis pocket and U-slot, then the rear relief on the lower lip
    //    (only behind the pin: the front keeps its full surface)
    let thigh_relief = half_space(f, 0.0, -pz, sb * tan_a / n, 1.0 / n, size).intersection(&half_space(f, 0.0, 0.0, sb, 0.0, size));
    let mut upper = thigh.difference(&clevis_cutter(f, pr, pw, -pz, 0.5, pr, segs)).difference(&thigh_relief);
    // 3) the pin channel through both
    let channel = cyl(f, pin_r, 2.0 * section_r * 1.8 + 4.0, [0.0, 0.0, -pz], 0, segs);
    upper = upper.difference(&channel);
    lower = lower.difference(&channel);
    if upper.is_empty() || lower.is_empty() {
        return Err("the knee block swallowed a part".into());
    }
    // 4) check the air gap and the fold
    let touch = upper.intersection(&tongue).volume();
    let pivot = f.at([0.0, 0.0, -pz]);
    let bend = max_clear_bend(&upper, &lower, pivot, f.x, sb, f);
    let mut extras = Vec::new();
    if p.pin_caps {
        // cover caps sized to the outer cheek
        let cap_r = (pin_r + 0.9).min((sec.depth * 0.5 - 0.3).max(pin_r + 0.5));
        let half_w = 0.5 * sec.width;
        for side in [-1.0f32, 1.0] {
            let x0 = side * (half_w + 1.5);
            let cap = cyl(f, cap_r, 0.8, [x0, 0.0, -pz], 0, segs).union(&cyl(f, pin_r - 0.04, 2.0, [x0 - side * 1.4, 0.0, -pz], 0, segs));
            extras.push((if side < 0.0 { "pin cap A" } else { "pin cap B" }.to_string(), cap));
        }
    }
    record_pin(&s.name(), pin_d);
    let note = format!(
        "{}: Ø{:.1} × {:.1} mm hinge tongue{} in a Ø{:.1} × {:.1} mm circular clevis ({:.2} mm radial, {:.2} mm each cheek), Ø{:.2} mm pin hole for a Ø{:.1} mm pin, {:.0}° rear relief — folds to about {:.0}°{}{}{}{}{}",
        if wrist { "Hinge wrist" } else { "Knee / Elbow Block" },
        2.0 * tr,
        tw,
        if p.contour { " (outer rim follows the surface)" } else { "" },
        2.0 * pr,
        pw,
        pr - tr,
        (pw - tw) * 0.5,
        hole,
        pin_d,
        p.relief_deg,
        bend,
        sizing,
        if touch > 1e-3 { format!(" — WARNING: {:.3} mm³ of the tongue touches the clevis", touch) } else { String::new() },
        if p.pin_caps { ", with 2 pin caps" } else { "" },
        scaled_note(k),
        warn_note(&warn)
    );
    Ok((upper, lower, extras, note, (KNEE, [tr, pr, tr, pr - tr], f.z, f.x, false), pivot))
}

/// The largest bend (5° steps up to 120°) the lower part can turn about the pin, towards the rear,
/// before it runs into the upper part (allowing 0.05 mm³ of contact for faceting).
fn max_clear_bend(upper: &Manifold, lower: &Manifold, pivot: V3, axis: V3, sb: f32, f: &Frame) -> f32 {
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

/// Disc-and-peg swivel-hinge hub between the body and a limb (hips; shoulders as an option).
#[allow(clippy::too_many_arguments)]
pub(super) fn hub_joint(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let hip = s.region == Region::Hip;
    let mut warn = Vec::new();
    // clearance on the peg's diameter: shoulders 0.10–0.12, hips (collared) 0.15
    let (clr_d, fillet) = if hip { (p.collar_clr, p.fillet_r) } else { (p.hub_clr, p.fillet_r * 0.6) };
    let clr = clr_d * 0.5;
    // a short limb piece gets a smaller disc rather than no hub
    let len_cap = ((lens.1 - 1.2 - (0.6 + 0.35)) / 1.95).max(2.2);
    let (disc_r, disc_w, peg_r, pin_d, hole, k, sizing) = if p.auto_size {
        let dw = guard(0.38 * sec.width, 1.0, "disc width", &mut warn, |w| (sec.width - (w + 0.2)) * 0.5 >= 0.8);
        let dd = guard((0.70 * sec.depth).min(2.0 * len_cap), 3.0, "disc Ø", &mut warn, |d| (sec.depth - (d + 0.2)) * 0.5 >= 0.8);
        let pr = guard(0.42 * dd * 0.5, 0.6, "peg Ø", &mut warn, |r| r + clr + 0.8 <= section_r.max(sec.d_min() * 0.5));
        let (pd, ph) = pick_pin(dd * 0.5, p.pin_hole_d, &mut warn);
        let sizing = format!(", auto-sized: disc Ø = {} of the {:.1} mm depth, width = {} of the {:.1} mm width, peg = 42% of the disc", pct(dd, sec.depth), sec.depth, pct(dw, sec.width), sec.width);
        (dd * 0.5, dw, pr, pd, ph, 1.0, sizing)
    } else {
        let peg_d = if hip { p.collar_peg_d } else { p.hub_peg_d };
        let k = fit_scale(p.hub_disc_w * 0.5 + 0.1 + 0.8, section_r).min(fit_scale(peg_d * 0.5 + clr + 1.0, section_r));
        let dr = (section_r * 0.62).clamp(2.2, 5.5).min(len_cap);
        let hole = (p.pin_hole_d).min(dr * 0.9);
        (dr, p.hub_disc_w * k, peg_d * 0.5 * k, p.dowel_d.min(hole - 0.05), hole, k, String::new())
    };
    if k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a disc-and-peg hub", 2.0 * section_r));
    }
    let depth = (p.hub_peg_len * k).min(lens.0 - clr - 1.5);
    if depth < 2.0 {
        return Err(format!("the body is only {:.1} mm deep here — too shallow for the hub peg", lens.0));
    }
    let (collar_r, collar_t) = (peg_r + 0.6, 0.6f32);
    let trim = collar_t + 0.35;
    let disc_c = trim + disc_r * 0.95;
    if disc_c + disc_r + 1.0 > lens.1 {
        return Err(format!("the limb is only {:.1} mm long — too short to carry the hub's clevis", lens.1));
    }
    let pin_r = hole * 0.5;
    let fillet = fillet.min(0.15 * 2.0 * peg_r).max(0.0);
    let mut hub = disc_peg_hub(f, disc_r, disc_w, disc_c, peg_r, depth, (collar_r, collar_t), fillet, pin_r, segs);
    if p.contour {
        // the exposed disc rim follows the limb / shoulder surface (the pivot core stays round)
        let skin = local_skin(f, body, limb, 4.0 * section_r + 4.0, disc_c);
        let pivot_core = cyl(f, pin_r + 1.0, disc_w, [0.0, 0.0, disc_c], 0, segs);
        let below = f.cuboid([disc_w + 1.0, 4.0 * section_r, disc_c + depth + 2.0], [0.0, 0.0, (disc_c - depth - 2.0) * 0.5]);
        let trimmed = hub.intersection(&skin.union(&below)).union(&hub.intersection(&pivot_core));
        if !trimmed.is_empty() {
            hub = trimmed;
        }
    }
    // body: the swivel socket for the peg, with a countersink for the root fillet
    let socket = cyl(f, peg_r + clr, depth + clr + 0.4, [0.0, 0.0, -(depth + clr + 0.4) * 0.5 + 0.2], 2, segs);
    let sink = cone(f, peg_r + clr, peg_r + clr + fillet + 0.05, -fillet - 0.1, 0.25, segs);
    let new_body = body.difference(&socket).difference(&sink);
    // limb: trim the collar's room, then the clevis slot (open front and back so it can swing)
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + trim) as f64);
    if kept.is_empty() {
        return Err("trimming the hub gap left nothing of the limb".into());
    }
    let pocket_w = disc_w + 0.2;
    let new_limb = kept.difference(&clevis_cutter(f, disc_r + 0.1, pocket_w, disc_c, -0.5, section_r * 2.2 + 2.0, segs)).difference(&cyl(f, pin_r, 2.0 * section_r * 1.8 + 4.0, [0.0, 0.0, disc_c], 0, segs));
    if new_limb.is_empty() || new_body.is_empty() || hub.is_empty() {
        return Err("the hub swallowed a part".into());
    }
    let touch = new_limb.intersection(&hub).volume() + new_body.intersection(&hub).volume();
    record_pin(&s.name(), pin_d);
    let note = format!(
        "Disc-and-Peg Hub: Ø{:.1} × {:.1} mm disc{} in a {:.1} mm wide circular clevis (0.10 mm each side), Ø{:.2} mm hole for a Ø{:.1} mm pin; Ø{:.1} mm collared peg {:.1} mm deep in a Ø{:.2} mm swivel socket (+{:.2} mm on Ø){}{}{}{} — the hub prints as its own part",
        2.0 * disc_r,
        disc_w,
        if p.contour { " (outer rim follows the surface)" } else { "" },
        pocket_w,
        hole,
        pin_d,
        2.0 * peg_r,
        depth,
        2.0 * (peg_r + clr),
        clr_d,
        if fillet > 0.05 { format!(", {:.1} mm root fillet", fillet) } else { String::new() },
        sizing,
        if touch > 1e-3 { format!(" — WARNING: the hub overlaps by {:.3} mm³", touch) } else { String::new() },
        warn_note(&warn)
    ) + &scaled_note(k);
    let pivot = f.at([0.0, 0.0, disc_c]);
    Ok((new_body, new_limb, vec![("hub".into(), hub)], note, (HUB, [disc_r, disc_r + 0.1, disc_c + disc_r, clr], f.z, f.x, false), pivot))
}

/// Slotted ball shoulder: a ball trapped in a spherical torso socket, with a circular U-slot in
/// which a disc-and-peg hub turns on a centre securing pin; the hub's peg swivels in the upper arm.
#[allow(clippy::too_many_arguments)]
pub(super) fn shoulder_ball(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let mut warn = Vec::new();
    let bd0 = if p.auto_size { 0.62 * sec.d_min() } else { 6.0 };
    // the arm end clears the ball cap by 0.3 mm and still keeps a 0.8 mm wall
    let bd = guard(bd0, 3.0, "ball Ø", &mut warn, |d| d * 0.5 + 0.3 + 0.8 <= section_r.max(sec.d_min() * 0.5));
    let br = bd * 0.5;
    // the ball sits a quarter of its radius inside the torso, so the torso holds it past its equator
    let c = -0.25 * br;
    let dw = guard(0.38 * bd, 1.0, "disc width", &mut warn, |w| br - (w + 0.2) * 0.5 >= 0.8);
    let dd = (0.70 * bd).min(bd - 1.8).max(1.6);
    let disc_r = dd * 0.5;
    let (pin_d, hole) = pick_pin(disc_r, p.pin_hole_d, &mut warn);
    let pin_r = hole * 0.5;
    let peg_r = (0.21 * dd).max(0.6);
    let arm_start = c + br + 0.3;
    let peg_in = 4.5f32.min(lens.1 - arm_start - 1.5);
    if peg_in < 2.0 {
        return Err(format!("the upper arm is only {:.1} mm long — too short for the shoulder hub peg", lens.1));
    }
    if lens.0 < br - c + 1.0 {
        return Err(format!("the torso is only {:.1} mm deep here — too shallow for a Ø{bd:.1} mm shoulder ball", lens.0));
    }
    // the ball, slotted and drilled
    let slot = clevis_cutter(f, disc_r + 0.1, dw + 0.2, c, c + br + 1.0, disc_r + 0.1, segs);
    let channel = cyl(f, pin_r, 2.0 * br + 1.0, [0.0, 0.0, c], 0, segs);
    let ball = sphere(f, br, c, segs).difference(&slot).difference(&channel);
    // the hub: disc on the pin, peg out through the slot into the arm (45° tip)
    let top = arm_start + peg_in;
    let ch = (peg_r * 0.3).min(0.4);
    let peg = cyl(f, peg_r, top - ch - (c + disc_r * 0.5), [0.0, 0.0, 0.5 * (top - ch + c + disc_r * 0.5)], 2, segs).union(&cone(f, peg_r, peg_r - ch, top - ch, top, segs));
    let hub = cyl(f, disc_r, dw, [0.0, 0.0, c], 0, segs).union(&peg).difference(&channel);
    // torso: spherical socket (+0.15 mm), 0.2 mm equator relief groove
    let new_body = body.difference(&sphere(f, br + 0.15, c, segs)).difference(&equator_groove(f, br + 0.15, c, segs));
    // arm: trim, clear the ball cap, and the swivel socket for the peg (+0.10 mm on Ø)
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + 0.3) as f64);
    if kept.is_empty() {
        return Err("trimming the shoulder gap left nothing of the arm".into());
    }
    let socket = cyl(f, peg_r + 0.05, top + 0.3 - (c + br), [0.0, 0.0, 0.5 * (top + 0.3 + c + br)], 2, segs);
    let new_limb = kept.difference(&sphere(f, br + 0.3, c, segs)).difference(&socket);
    if new_body.is_empty() || new_limb.is_empty() || ball.is_empty() || hub.is_empty() {
        return Err("the shoulder ball swallowed a part".into());
    }
    let touch = new_body.intersection(&ball).volume() + new_limb.intersection(&ball).volume() + ball.intersection(&hub).volume() + new_limb.intersection(&hub).volume();
    record_pin(&s.name(), pin_d);
    let note = format!(
        "Slotted Ball Shoulder: Ø{:.1} mm ball in a Ø{:.2} mm torso socket (+0.15 mm, 0.2 mm equator relief groove), circular U-slot Ø{:.1} × {:.1} mm holding a Ø{:.1} × {:.1} mm disc on a Ø{:.1} mm centre pin (Ø{:.2} mm hole through the ball cheeks and disc); Ø{:.1} mm hub peg {:.1} mm into the arm (+0.10 mm on Ø){} — ball and hub print as their own parts; close the torso clamshell round the ball{}{}",
        bd,
        bd + 0.3,
        dd + 0.2,
        dw + 0.2,
        dd,
        dw,
        pin_d,
        hole,
        2.0 * peg_r,
        peg_in,
        if p.auto_size { format!(", auto-sized: ball Ø = 62% of the {:.1} mm d_min", sec.d_min()) } else { String::new() },
        if touch > 1e-3 { format!(" — WARNING: parts overlap by {:.3} mm³", touch) } else { String::new() },
        warn_note(&warn)
    );
    let pivot = f.at([0.0, 0.0, c]);
    Ok((new_body, new_limb, vec![("shoulder ball".into(), ball), ("shoulder hub".into(), hub)], note, (SHOULDER_BALL, [br, br + 0.15, top, 0.15], f.z, f.x, false), pivot))
}

/// Trapped collar swivel (neck, waist): a collar disc on a post fused to the limb (head / pelvis)
/// turns in a chamber in the torso behind a retaining lip.
#[allow(clippy::too_many_arguments)]
pub(super) fn collar_joint(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let mut warn = Vec::new();
    let waist = matches!(s.region, Region::Waist | Region::Diaphragm);
    let cd0 = if p.auto_size {
        if waist {
            0.55 * sec.width
        } else {
            0.62 * sec.d_min()
        }
    } else if waist {
        9.0
    } else {
        p.ball_d
    };
    let lip_t = 0.8f32;
    // the chamber (collar + 0.20 mm on Ø, 1.05 × collar deep) must fit in the torso with a wall
    let mut cd = guard(cd0, 2.4, "collar Ø", &mut warn, |d| lip_t + 1.05 * d + 0.8 <= lens.0 && d * 0.5 + 0.1 + 0.8 <= (section_r * 1.6).max(d * 0.5 + 0.9));
    // the neck's chamber goes down into the collar: it must sit inside the collar opening with the
    // running gap and keep the collar wall — shrink in 0.1 mm steps, or refuse
    let mut contained = String::new();
    if !waist {
        if let Some(b) = crate::neck_scan::bore() {
            match b.fit(cd + 0.2, 2.6) {
                Some(ch) => {
                    if ch + 1e-4 < cd + 0.2 {
                        warn.push(format!("collar Ø shrunk from {:.1} to {:.1} mm to sit inside the collar", cd, ch - 0.2));
                    }
                    cd = ch - 0.2;
                    contained = format!(", seated inside the Ø{:.2} mm collar opening ({:.2} mm collar wall)", b.inner_d, 0.5 * (b.outer_d - ch) - crate::neck_scan::NECK_GAP);
                }
                None => return Err(format!("the collar opening is only Ø{:.1} mm — too small for a trapped neck collar that stays inside it", b.inner_d)),
            }
        }
    }
    let cd = cd;
    let cr = cd * 0.5;
    let lip_in = (0.4f32).min(cr * 0.2);
    let open_r = cr + 0.1 - lip_in;
    let post_r = open_r - 0.15;
    if post_r < 0.7 {
        return Err(format!("the neck is only {:.1} mm across — too thin for a trapped collar", sec.d_min()));
    }
    let ct = (0.3 * cd).max(1.2);
    let ch_depth = 1.05 * cd;
    let disc_top = -lip_t - 0.15;
    let post_top = 3.0f32.min(lens.1 - 1.0).max(1.0);
    let post = cyl(f, post_r, post_top - (disc_top - ct), [0.0, 0.0, 0.5 * (post_top + disc_top - ct)], 2, segs);
    let disc = cyl(f, cr, ct, [0.0, 0.0, disc_top - ct * 0.5], 2, segs);
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + 0.10) as f64);
    if kept.is_empty() {
        return Err("trimming the swivel gap left nothing of the upper part".into());
    }
    let new_limb = kept.union(&post).union(&disc);
    let chamber = cyl(f, cr + 0.1, ch_depth, [0.0, 0.0, -lip_t - ch_depth * 0.5], 2, segs);
    let opening = cyl(f, post_r + 0.15, lip_t + 0.6, [0.0, 0.0, -lip_t * 0.5 + 0.3], 2, segs);
    let new_body = body.difference(&chamber).difference(&opening);
    if new_body.is_empty() || new_limb.is_empty() {
        return Err("the collar swallowed a part".into());
    }
    let touch = new_body.intersection(&new_limb).volume();
    let note = format!(
        "Trapped Collar Swivel: Ø{:.1} mm collar ({:.1} mm thick) on a Ø{:.1} mm post, turning in a Ø{:.1} × {:.1} mm torso chamber (+0.10 mm radial) behind a {:.1} mm retaining lip{}{} — trapped when the torso clamshell closes{}{}",
        cd,
        ct,
        2.0 * post_r,
        cd + 0.2,
        ch_depth,
        lip_in,
        contained,
        if p.auto_size { format!(", auto-sized: collar Ø = {} of the {:.1} mm {}", if waist { "55%" } else { "62%" }, if waist { sec.width } else { sec.d_min() }, if waist { "waist width" } else { "neck d_min" }) } else { String::new() },
        if touch > 1e-3 { format!(" — WARNING: {:.3} mm³ overlap", touch) } else { String::new() },
        warn_note(&warn)
    );
    Ok((new_body, new_limb, Vec::new(), note, (COLLAR, [cr, cr + 0.1, post_top, 0.1], f.z, [0.0; 3], false), f.o))
}

/// Double-peg ball at the neck (option).
#[allow(clippy::too_many_arguments)]
pub(super) fn ball_joint(f: &Frame, section_r: f32, lens: (f32, f32), body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let mut warn = Vec::new();
    let clr = p.collar_clr;
    let (ball_r, post_r, k) = if p.auto_size {
        let bd = guard(0.62 * sec.d_min(), 2.4, "ball Ø", &mut warn, |d| d * 0.5 + clr + 0.8 <= section_r.max(sec.d_min() * 0.5));
        (bd * 0.5, 0.45 * bd * 0.5, 1.0)
    } else {
        let k = fit_scale(p.ball_d * 0.5 + clr + 1.0, section_r);
        (p.ball_d * 0.5 * k, (p.collar_peg_d * 0.5 * k).min(p.ball_d * 0.35 * k), k)
    };
    if k < 0.45 {
        return Err(format!("the seam is only {:.1} mm across — too small for a double-peg ball", 2.0 * section_r));
    }
    // (the neck option) the ball's cup goes into the collar: keep it inside the opening, 0.1 mm steps
    let (ball_r, post_r) = match crate::neck_scan::bore() {
        Some(b) => match b.fit(2.0 * (ball_r + clr), 2.4 + 2.0 * clr) {
            Some(d) => {
                let nr = 0.5 * d - clr;
                if nr + 1e-4 < ball_r {
                    warn.push(format!("ball Ø shrunk from {:.1} to {:.1} mm to sit inside the collar", 2.0 * ball_r, 2.0 * nr));
                }
                (nr, post_r.min(0.45 * nr))
            }
            None => return Err(format!("the collar opening is only Ø{:.1} mm — too small for a neck ball that stays inside it", b.inner_d)),
        },
        None => (ball_r, post_r),
    };
    let up = 4.5f32.min(lens.1 - ball_r - clr - 1.0);
    let down = 4.5f32.min(lens.0 - ball_r - clr - 1.0);
    if up < 1.2 || down < 1.2 {
        return Err(format!("the parts are too short here ({:.1} / {:.1} mm) for the ball's posts", lens.0, lens.1));
    }
    let fil = (p.fillet_r * k).min(0.15 * 2.0 * post_r);
    let ball = double_peg_ball(f, ball_r, 0.0, post_r, up, down, fil, segs);
    // body: a snug cup and post bore (it swivels); limb: cup and a flared bore so it also tilts ~15°;
    // both cups get the 0.2 mm equator relief groove
    let body_bore = cyl(f, post_r + clr, ball_r + down + clr + 0.3, [0.0, 0.0, -(ball_r + down + clr + 0.3) * 0.5], 2, segs);
    let s_root = (ball_r * ball_r - post_r * post_r).max(0.0).sqrt();
    let body_fillet = cone(f, post_r + fil + clr, post_r + clr, -(s_root - 0.2 - clr), -(s_root + fil + clr + 0.1), segs);
    let new_body = body.difference(&sphere(f, ball_r + clr, 0.0, segs)).difference(&body_bore).difference(&body_fillet).difference(&equator_groove(f, ball_r + clr, 0.0, segs));
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + 0.3) as f64);
    if kept.is_empty() {
        return Err("trimming the gap left nothing of the upper part".into());
    }
    let far = ball_r + up + clr + 0.3;
    let flare = cone(f, post_r + clr + 15f32.to_radians().tan() * far, post_r + clr, 0.0, far, segs);
    let new_limb = kept.difference(&sphere(f, ball_r + clr, 0.0, segs)).difference(&flare);
    if new_limb.is_empty() || new_body.is_empty() {
        return Err("the ball swallowed a part".into());
    }
    let note = format!(
        "Double-Peg Ball: Ø{:.1} mm ball with Ø{:.1} mm posts ({:.1} / {:.1} mm, {:.1} mm root fillets) in cups and bores with {:.2} mm clearance and a 0.2 mm equator relief groove; one side swivels snug, the other has a 15° flared bore for tilt — the ball prints as its own part{}{}",
        2.0 * ball_r,
        2.0 * post_r,
        down,
        up,
        fil,
        clr,
        scaled_note(k),
        warn_note(&warn)
    );
    Ok((new_body, new_limb, vec![("ball".into(), ball)], note, (BALL, [ball_r, ball_r + clr, ball_r + up, clr], f.z, [0.0; 3], false), f.o))
}

/// Flanged swivel peg (wrists, biceps, thigh / sock swivels, ankles): on the body side of the seam,
/// into a grooved socket in the limb.
#[allow(clippy::too_many_arguments)]
pub(super) fn ankle_peg(f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    let segs = p.segs();
    let mut warn = Vec::new();
    // clearance on the diameter (+0.10 mm by default)
    let clr = p.ankle_clr * 0.5;
    let (r, k) = if p.auto_size {
        let d = guard((0.42 * sec.d_min()).clamp(1.6, 3.2), 1.4, "peg Ø", &mut warn, |d| d * 0.5 + clr + 0.8 <= section_r.max(sec.d_min() * 0.5));
        (d * 0.5, 1.0)
    } else {
        let k = fit_scale(p.ankle_peg_d * 0.5 + clr + 0.8, section_r);
        (p.ankle_peg_d.clamp(1.6, 3.2) * 0.5 * k, k)
    };
    if k < 0.5 || r < 0.6 {
        return Err(format!("the seam is only {:.1} mm across — too thin for a flanged peg", 2.0 * section_r));
    }
    let gap = 0.1f32;
    let len = p.ankle_peg_len.min(lens.1 - gap - clr - 1.5);
    if len < 2.0 {
        return Err(format!("the lower piece is only {:.1} mm deep here — too shallow for the peg", lens.1));
    }
    let z = f.z;
    let (kept, _) = limb.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], (dot(z, f.o) + gap) as f64);
    if kept.is_empty() {
        return Err("trimming the swivel gap left nothing of the lower piece".into());
    }
    let (peg, socket) = flanged_peg(f, r, len, gap, clr, segs);
    // the peg's root runs 1 mm back into the body side so it's fused, not glued, with a root fillet
    let root = cyl(f, r, gap + 1.0, [0.0, 0.0, (gap - 1.0) * 0.5], 2, segs);
    let fil = (p.fillet_r).min(0.15 * 2.0 * r);
    let fillet = cone(f, r + fil, r, -0.05, fil.max(0.06), segs);
    let new_body = body.union(&peg).union(&root).union(&fillet);
    let new_limb = kept.difference(&socket).difference(&cone(f, r + fil + clr, r + clr, gap - 0.05, gap + fil + 0.06, segs));
    if new_limb.is_empty() {
        return Err("the socket swallowed the lower piece".into());
    }
    let note = format!(
        "Flanged Swivel Peg: Ø{:.1} mm split peg, {:.1} mm long, 45° chamfered tip and retaining flange, {:.2} mm root fillet, in a Ø{:.2} mm socket (+{:.2} mm on Ø) with a snap groove{}{}{}",
        2.0 * r,
        len,
        fil,
        2.0 * (r + clr),
        2.0 * clr,
        if p.auto_size { format!(", auto-sized: peg Ø = {} of the {:.1} mm d_min", pct(2.0 * r, sec.d_min()), sec.d_min()) } else { String::new() },
        scaled_note(k),
        warn_note(&warn)
    );
    let _ = (lens.0, s);
    Ok((new_body, new_limb, Vec::new(), note, (ANKLE, [r, r + clr, len, gap], f.z, [0.0; 3], true), f.o))
}

/// Build the design for this seam.
#[allow(clippy::too_many_arguments)]
pub(super) fn build(design: &str, f: &Frame, section_r: f32, lens: (f32, f32), s: &Suggestion, body: &Manifold, limb: &Manifold, p: &SilurianParams, sec: Section) -> SilBuilt {
    SIZE_K.with(|c| c.set(p.size_scale.clamp(0.3, 3.0)));
    PIN_PICK.with(|c| c.set((p.pin_override.max(0.0), p.pin_clr.clamp(0.02, 0.4))));
    match design {
        KNEE => knee_block(f, section_r, lens, s, body, limb, p, sec),
        HUB => hub_joint(f, section_r, lens, s, body, limb, p, sec),
        SHOULDER_BALL => shoulder_ball(f, section_r, lens, s, body, limb, p, sec),
        COLLAR => collar_joint(f, section_r, lens, s, body, limb, p, sec),
        BALL => ball_joint(f, section_r, lens, body, limb, p, sec),
        _ => ankle_peg(f, section_r, lens, s, body, limb, p, sec),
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

    fn sugg(region: Region) -> Suggestion {
        Suggestion::new(region, 1, [0.0; 3], [0.0, -1.0, 0.0], 6.0, "test")
    }

    fn fold_of(note: &str) -> f32 {
        note.split("folds to about ").nth(1).and_then(|s| s.split('°').next()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0)
    }

    #[test]
    fn knee_block_is_watertight_with_clearance_and_folds() {
        for auto in [false, true] {
            let p = SilurianParams { auto_size: auto, ..SilurianParams::DEFAULT };
            let thigh = leg(0.0, 20.0, 6.0);
            let shin = leg(-20.0, 0.0, 6.0);
            let f = knee_frame();
            let (upper, lower, extras, note, info, _pivot) = knee_block(&f, 6.0, (20.0, 20.0), &sugg(Region::Knee), &thigh, &shin, &p, Section::round(6.0)).expect("builds");
            assert!(upper.status().is_ok() && lower.status().is_ok() && !upper.is_empty() && !lower.is_empty(), "{note}");
            assert_eq!(upper.decompose().len(), 1, "thigh stays one piece");
            assert_eq!(lower.decompose().len(), 1, "shin stays one piece");
            assert!(extras.is_empty());
            // fixed 0.1 mm radial gap between the tongue and the clevis pocket
            assert!((info.1[1] - info.1[0] - 0.1).abs() < 1e-4, "{:?}", info.1);
            assert!(upper.intersection(&lower).volume() < 1e-3, "the parts don't overlap: {note}");
            assert!(fold_of(&note) >= 90.0, "folds only {}°: {note}", fold_of(&note));
            if auto {
                // 0.70 × the 12 mm depth = 8.4 mm disc, 0.38 × 12 = 4.56 mm wide
                assert!((2.0 * info.1[0] - 8.4).abs() < 0.05, "{note}");
            }
        }
    }

    #[test]
    fn wall_guard_shrinks_and_steps_the_pin() {
        let mut warn = Vec::new();
        // a 3 mm wide limb can't keep 0.8 mm cheeks round a 1.14 mm disc + 0.2 mm
        let w = guard(0.38 * 3.0 + 0.6, 0.5, "disc width", &mut warn, |w| (3.0 - (w + 0.2)) * 0.5 >= 0.8);
        assert!((3.0 - (w + 0.2)) * 0.5 >= 0.8 - 1e-4 && !warn.is_empty());
        let mut warn = Vec::new();
        assert_eq!(pick_pin(3.0, 1.6, &mut warn), (1.5, 1.6));
        assert_eq!(pick_pin(1.4, 1.6, &mut warn), (1.2, 1.3));
        assert_eq!(pick_pin(1.25, 1.6, &mut warn), (1.0, 1.1));
    }

    #[test]
    fn every_design_builds_watertight_without_overlap() {
        let body = leg(0.0, 20.0, 6.0);
        let limb = leg(-20.0, 0.0, 6.0);
        let f = knee_frame();
        for auto in [false, true] {
            let p = SilurianParams { auto_size: auto, ..SilurianParams::DEFAULT };
            let sec = Section::round(6.0);
            for (region, design) in [(Region::Shoulder, HUB), (Region::Hip, HUB), (Region::Shoulder, SHOULDER_BALL), (Region::Neck, COLLAR), (Region::Waist, COLLAR), (Region::Neck, BALL), (Region::Ankle, ANKLE), (Region::Wrist, ANKLE), (Region::Wrist, KNEE)] {
                let s = sugg(region);
                let (b, l, extras, note, ..) = build(design, &f, 6.0, (20.0, 20.0), &s, &body, &limb, &p, sec).unwrap_or_else(|e| panic!("{design} at {region:?}: {e}"));
                assert!(b.status().is_ok() && l.status().is_ok() && !b.is_empty() && !l.is_empty(), "{note}");
                assert!(!note.contains("WARNING"), "{design}: {note}");
                assert!(b.intersection(&l).volume() < 1e-3, "{design}: body and limb overlap: {note}");
                for (n, e) in &extras {
                    assert!(e.status().is_ok() && !e.is_empty(), "{design} {n}");
                    assert!(b.intersection(e).volume() < 1e-3 && l.intersection(e).volume() < 1e-3, "{design}: {n} overlaps: {note}");
                }
            }
        }
    }

    #[test]
    fn shoulder_ball_pin_runs_through_ball_and_disc() {
        let body = leg(0.0, 20.0, 6.0);
        let limb = leg(-20.0, 0.0, 6.0);
        let f = knee_frame();
        let p = SilurianParams::DEFAULT;
        let (_, _, extras, note, _, pivot) = shoulder_ball(&f, 6.0, (20.0, 20.0), &sugg(Region::Shoulder), &body, &limb, &p, Section::round(6.0)).expect("builds");
        let (ball, hub) = (&extras[0].1, &extras[1].1);
        // a pin along the hinge axis through the pivot misses both (it's the hole) …
        let pin = Manifold::cylinder(20.0, 0.7, 0.7, 32, true).rotate(0.0, 90.0, 0.0).translate(pivot[0] as f64, pivot[1] as f64, pivot[2] as f64);
        assert!(ball.intersection(&pin).volume() < 1e-3 && hub.intersection(&pin).volume() < 1e-3, "{note}");
        // … but a slightly bigger one hits both: the holes line up on the same axis
        let fat = Manifold::cylinder(20.0, 1.0, 1.0, 32, true).rotate(0.0, 90.0, 0.0).translate(pivot[0] as f64, pivot[1] as f64, pivot[2] as f64);
        assert!(ball.intersection(&fat).volume() > 1e-3 && hub.intersection(&fat).volume() > 1e-3, "{note}");
    }
}
