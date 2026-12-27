//! The limb-first workflow (v0.24): the figure is first separated into **five whole assemblies**
//! (`Core_Assembly`, `Left_Arm`, `Right_Arm`, `Left_Leg`, `Right_Leg`, cut only at the shoulder and
//! hip sockets, hands and feet left on), each assembly gets its own page and isolated 3D view, joints
//! are picked from a large visual palette, placed with a ghost preview that only moves a 4x4
//! transform while it is dragged, and committed with one watertight `manifold` Boolean that is
//! verified (non-empty, watertight, geometry really changed) before anything says "created".
//!
//! This file holds the data, the joint geometry (the same procedural solids feed the ghost preview,
//! the card thumbnails and the real cut, so what you see is what is cut), Stage 1, the Boolean commit
//! and a small cached BVH for hover / click ray casts. The pages themselves are in `limbs_ui.rs`.

use crate::mesh::*;
use crate::render::Xf;
use std::collections::HashMap;

/// Thinnest resin wall left round a socket (mm) before the guard warns or shrinks the joint.
pub const MIN_WALL: f32 = 0.8;
/// Angular bins used for section and wall measurements.
const BINS: usize = 24;

// ------------------------------------------------------------------ assemblies & spots

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Asm {
    Core,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

impl Asm {
    pub const ALL: [Asm; 5] = [Asm::Core, Asm::LeftArm, Asm::RightArm, Asm::LeftLeg, Asm::RightLeg];
    pub const LIMBS: [Asm; 4] = [Asm::LeftArm, Asm::RightArm, Asm::LeftLeg, Asm::RightLeg];
    pub fn label(self) -> &'static str {
        match self {
            Asm::Core => "Torso / Head / Hips",
            Asm::LeftArm => "Left Arm",
            Asm::RightArm => "Right Arm",
            Asm::LeftLeg => "Left Leg",
            Asm::RightLeg => "Right Leg",
        }
    }
    /// The whole piece Stage 1 makes for this assembly.
    pub fn piece(self) -> &'static str {
        match self {
            Asm::Core => "Core_Assembly",
            Asm::LeftArm => "Left_Arm",
            Asm::RightArm => "Right_Arm",
            Asm::LeftLeg => "Left_Leg",
            Asm::RightLeg => "Right_Leg",
        }
    }
    pub fn what(self) -> &'static str {
        match self {
            Asm::Core => "torso, head and hips together",
            Asm::LeftArm | Asm::RightArm => "the whole arm with its hand",
            Asm::LeftLeg | Asm::RightLeg => "the whole leg with its foot",
        }
    }
    /// The figure's own left is +X.
    pub fn side(self) -> f32 {
        match self {
            Asm::LeftArm | Asm::LeftLeg => 1.0,
            Asm::RightArm | Asm::RightLeg => -1.0,
            Asm::Core => 0.0,
        }
    }
    pub fn suffix(self) -> &'static str {
        match self {
            Asm::LeftArm | Asm::LeftLeg => " L",
            Asm::RightArm | Asm::RightLeg => " R",
            Asm::Core => "",
        }
    }
    pub fn mirror(self) -> Option<Asm> {
        match self {
            Asm::LeftArm => Some(Asm::RightArm),
            Asm::RightArm => Some(Asm::LeftArm),
            Asm::LeftLeg => Some(Asm::RightLeg),
            Asm::RightLeg => Some(Asm::LeftLeg),
            Asm::Core => None,
        }
    }
    pub fn is_arm(self) -> bool {
        matches!(self, Asm::LeftArm | Asm::RightArm)
    }
}

/// Where on an assembly a joint goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Neck,
    Waist,
    Shoulder,
    Bicep,
    Elbow,
    Wrist,
    Hip,
    Knee,
    Ankle,
}

impl Spot {
    pub fn label(self) -> &'static str {
        match self {
            Spot::Neck => "Neck / Head",
            Spot::Waist => "Waist & Hips",
            Spot::Shoulder => "Shoulder",
            Spot::Bicep => "Bicep swivel",
            Spot::Elbow => "Elbow",
            Spot::Wrist => "Wrist",
            Spot::Hip => "Hip socket",
            Spot::Knee => "Knee",
            Spot::Ankle => "Ankle / Foot",
        }
    }
    /// Name of the piece that comes off on the far side of this joint.
    pub fn child_label(self) -> &'static str {
        match self {
            Spot::Neck => "Head",
            Spot::Waist => "Pelvis",
            Spot::Shoulder => "Upper Arm",
            Spot::Bicep => "Lower Arm",
            Spot::Elbow => "Forearm",
            Spot::Wrist => "Hand",
            Spot::Hip => "Thigh",
            Spot::Knee => "Shin",
            Spot::Ankle => "Foot",
        }
    }
    /// Joints that sit on a Stage 1 seam (they join a limb to the core: no split needed).
    pub fn on_seam(self) -> bool {
        matches!(self, Spot::Shoulder | Spot::Hip)
    }
    /// How far down the limb (0 = the seam, 1 = the tip) the joint sits by default.
    pub fn along(self) -> f32 {
        match self {
            Spot::Bicep => 0.22,
            Spot::Elbow => 0.44,
            Spot::Wrist => 0.79,
            Spot::Knee => 0.50,
            Spot::Ankle => 0.88,
            _ => 0.0,
        }
    }
    /// World direction the hinge pin should lie along (projected square to the joint axis).
    pub fn hinge_hint(self) -> V3 {
        match self {
            // the shoulder hub swings the arm out to the side: pin front-to-back
            Spot::Shoulder => [0.0, 0.0, 1.0],
            _ => [1.0, 0.0, 0.0],
        }
    }
    /// World side that gets the rear relief bevel (the side the limb folds towards).
    pub fn relief_world(self) -> V3 {
        match self {
            Spot::Knee => [0.0, 0.0, -1.0],
            Spot::Shoulder => [0.0, 1.0, 0.0],
            _ => [0.0, 0.0, 1.0],
        }
    }
}


// ------------------------------------------------------------------ the joint palette

/// Geometry family behind a card.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fam {
    /// Peg with a snap rib (and an optional collar) in a matching bore.
    Swivel { collar: bool },
    /// Ball on a stem in a capturing socket; `slot` adds the nested disc fin and the centre pin.
    Ball { slot: bool, mini: bool },
    /// Separate hardware: a peg into the host and a ball into the receiver's socket.
    DoubleBall,
    /// Tongue on the host in a U-clevis slot of the receiver, one pin.
    Hinge,
    /// Separate hardware: a swivel peg into the host and a disc tongue pinned in the receiver's clevis.
    SwivelHinge,
    /// Separate knee block with two pins, a clevis in each limb.
    Knee3,
}

pub struct Card {
    pub id: &'static str,
    pub spot: Spot,
    pub title: &'static str,
    pub badge: &'static str,
    pub summary: &'static str,
    pub fam: Fam,
    pub default: bool,
    /// The hardware sits on (or plugs into) the child piece; the cut goes into the parent.
    pub host_child: bool,
    /// Default radial / socket clearance (mm).
    pub radial: f32,
    /// Built by the joint library's Silurian builder for this body region (the card's family is
    /// then only the preview shape).
    pub lib: Option<crate::anatomy::Region>,
}

pub const CARDS: &[Card] = &[
    // ---- the joint library's Silurian designs (preferred: the defaults wherever the library has one)
    Card { id: "lib_neck_collar", spot: Spot::Neck, title: "Silurian Trapped Collar Swivel", badge: "Silurian", summary: "Library: collared neck peg trapped in the collar, 360° turn", fam: Fam::Swivel { collar: true }, default: true, host_child: true, radial: 0.15, lib: Some(crate::anatomy::Region::Neck) },
    Card { id: "lib_waist_collar", spot: Spot::Waist, title: "Silurian Collared Waist Swivel", badge: "Silurian", summary: "Library: collared swivel between pelvis and torso", fam: Fam::Swivel { collar: true }, default: true, host_child: true, radial: 0.15, lib: Some(crate::anatomy::Region::Waist) },
    Card { id: "lib_shoulder_ball", spot: Spot::Shoulder, title: "Silurian Slotted Ball Shoulder (library)", badge: "Silurian", summary: "Library: slotted ball, pinned disc core, socket in the arm", fam: Fam::Ball { slot: true, mini: false }, default: false, host_child: false, radial: 0.15, lib: Some(crate::anatomy::Region::Shoulder) },
    Card { id: "lib_shoulder_hub", spot: Spot::Shoulder, title: "Silurian Disc-and-Peg Shoulder Hub", badge: "Silurian", summary: "Library: separate hub, swivel peg in the torso, pinned disc in the arm", fam: Fam::SwivelHinge, default: false, host_child: false, radial: 0.10, lib: Some(crate::anatomy::Region::Shoulder) },
    Card { id: "lib_bicep_peg", spot: Spot::Bicep, title: "Silurian Flanged Swivel Peg", badge: "Silurian", summary: "Library: flanged peg, the arm twists 360°", fam: Fam::Swivel { collar: false }, default: true, host_child: false, radial: 0.10, lib: Some(crate::anatomy::Region::Bicep) },
    Card { id: "lib_elbow_block", spot: Spot::Elbow, title: "Silurian Knee-Block Elbow", badge: "Silurian", summary: "Library: double-pinned block, clevis in both segments, deep bend", fam: Fam::Knee3, default: true, host_child: true, radial: 0.10, lib: Some(crate::anatomy::Region::Elbow) },
    Card { id: "lib_wrist_peg", spot: Spot::Wrist, title: "Silurian Flanged Wrist Peg", badge: "Silurian", summary: "Library: flanged swivel peg between forearm and hand", fam: Fam::Swivel { collar: false }, default: true, host_child: true, radial: 0.10, lib: Some(crate::anatomy::Region::Wrist) },
    Card { id: "lib_hip_hub", spot: Spot::Hip, title: "Silurian Hip — Collared Disc-and-Peg", badge: "Silurian", summary: "Library Silurian hip: collared peg swivels in the pelvis, its disc is pinned in a side clevis in the thigh", fam: Fam::SwivelHinge, default: true, host_child: false, radial: 0.10, lib: Some(crate::anatomy::Region::Hip) },
    Card { id: "lib_knee_block", spot: Spot::Knee, title: "Silurian 3-Stage Knee Block", badge: "Silurian", summary: "Library: separate block, two pins, folds past 140°", fam: Fam::Knee3, default: true, host_child: true, radial: 0.10, lib: Some(crate::anatomy::Region::Knee) },
    Card { id: "lib_ankle_peg", spot: Spot::Ankle, title: "Silurian Flanged Ankle Peg", badge: "Silurian", summary: "Library: flanged swivel peg between shin and foot", fam: Fam::Swivel { collar: false }, default: true, host_child: true, radial: 0.10, lib: Some(crate::anatomy::Region::Ankle) },
    Card { id: "neck_collar", spot: Spot::Neck, title: "Trapped Collar Swivel", badge: "Classic", summary: "Collared neck peg on the head, socket in the collar: turns 360°", fam: Fam::Swivel { collar: true }, default: false, host_child: true, radial: 0.15, lib: None },
    Card { id: "neck_ball", spot: Spot::Neck, title: "Internal Ball-and-Socket", badge: "Ball-Slot", summary: "Ball on the neck stem, captured inside the collar", fam: Fam::Ball { slot: false, mini: false }, default: false, host_child: true, radial: 0.15, lib: None },
    Card { id: "waist_swivel", spot: Spot::Waist, title: "Collared Waist Swivel + Pelvis T-Bar", badge: "Classic", summary: "Collared swivel peg from the pelvis up into the torso", fam: Fam::Swivel { collar: true }, default: false, host_child: true, radial: 0.15, lib: None },
    Card { id: "sh_slotted_ball", spot: Spot::Shoulder, title: "Silurian Integrated Shoulder Ball", badge: "Silurian", summary: "Slotted ball + centre pin fused onto the arm; its socket is cut into the torso", fam: Fam::Ball { slot: true, mini: false }, default: true, host_child: true, radial: 0.15, lib: None },
    Card { id: "sh_disc_hub", spot: Spot::Shoulder, title: "Standalone Disc-and-Peg Hub", badge: "Silurian", summary: "Separate hub: swivel peg in the torso, pinned disc in the arm", fam: Fam::SwivelHinge, default: false, host_child: false, radial: 0.10, lib: None },
    Card { id: "sh_double_peg", spot: Spot::Shoulder, title: "Double-Peg Ball Joint", badge: "Ball-Slot", summary: "Separate peg-and-ball: peg in the torso, ball in the arm", fam: Fam::DoubleBall, default: false, host_child: false, radial: 0.15, lib: None },
    Card { id: "bicep_swivel", spot: Spot::Bicep, title: "Cut Swivel Peg", badge: "Classic", summary: "Cut Swivel Peg with a snap rib: the arm twists 360°", fam: Fam::Swivel { collar: false }, default: false, host_child: false, radial: 0.10, lib: None },
    Card { id: "elbow_silurian", spot: Spot::Elbow, title: "Silurian-Style Swivel-Hinge", badge: "Silurian", summary: "Clevis in the upper arm; pinned disc + swivel peg the forearm seats on", fam: Fam::SwivelHinge, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "elbow_single", spot: Spot::Elbow, title: "Basic Single-Hinge Elbow", badge: "Classic", summary: "Forearm tongue in a U-clevis, one 1.5 mm pin", fam: Fam::Hinge, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "wrist_swivel", spot: Spot::Wrist, title: "Cut Swivel", badge: "Classic", summary: "Cut Swivel Peg on the hand into the forearm", fam: Fam::Swivel { collar: false }, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "wrist_ball", spot: Spot::Wrist, title: "Mini Ball Joint", badge: "Ball-Slot", summary: "Small ball on the hand, captured in the forearm", fam: Fam::Ball { slot: false, mini: true }, default: false, host_child: true, radial: 0.15, lib: None },
    Card { id: "wrist_hinge_swivel", spot: Spot::Wrist, title: "Hinge-and-Swivel Wrist", badge: "Silurian", summary: "Swivel peg in the hand + pinned clevis in the forearm", fam: Fam::SwivelHinge, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "hip_clevis", spot: Spot::Hip, title: "Side-Slotted Thigh Clevis + Collared Hip Peg", badge: "Classic", summary: "Hip peg swivels in the pelvis; its disc is pinned in the thigh slot", fam: Fam::SwivelHinge, default: false, host_child: false, radial: 0.10, lib: None },
    Card { id: "knee_3stage", spot: Spot::Knee, title: "3-Stage Knee Block", badge: "Silurian", summary: "Separate knee block, two pins (optional pin caps)", fam: Fam::Knee3, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "ankle_swivel", spot: Spot::Ankle, title: "Cut Swivel", badge: "Classic", summary: "Cut Swivel Peg on the foot into the shin", fam: Fam::Swivel { collar: false }, default: false, host_child: true, radial: 0.10, lib: None },
    Card { id: "ankle_pivot", spot: Spot::Ankle, title: "Ankle Pivot", badge: "Hinge", summary: "Foot tongue pinned in a shin clevis: toes up and down", fam: Fam::Hinge, default: false, host_child: true, radial: 0.10, lib: None },
];

pub fn card(id: &str) -> Option<&'static Card> {
    CARDS.iter().find(|c| c.id == id)
}

pub fn cards_for(spot: Spot) -> impl Iterator<Item = &'static Card> {
    CARDS.iter().filter(move |c| c.spot == spot)
}

/// Movement clearances (all in mm, the bevel in degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    /// Radial / socket gap: pegs, discs, balls, collars.
    pub radial: f32,
    /// Axial gap per clevis cheek.
    pub axial: f32,
    /// Extra over the pin diameter in the part that turns on the pin.
    pub pin: f32,
    /// Insert pin diameter (0.60 – 1.50 mm): a smaller pin only shrinks the pin and its hole,
    /// never the joint.
    pub pin_d: f32,
    /// Rear relief bevel angle.
    pub relief_deg: f32,
    /// Outer disc contour setback.
    pub setback: f32,
    /// Pin cap recesses on the knee block's cheeks.
    pub caps: bool,
}

impl Default for Clear {
    fn default() -> Self {
        Clear { radial: 0.10, axial: 0.10, pin: 0.09, pin_d: 1.5, relief_deg: 45.0, setback: 0.08, caps: false }
    }
}

impl Clear {
    /// Keep every value inside its slider range.
    pub fn clamped(mut self) -> Self {
        self.radial = self.radial.clamp(0.05, 0.40);
        self.axial = self.axial.clamp(0.05, 0.35);
        self.pin = self.pin.clamp(0.04, 0.25);
        self.pin_d = self.pin_d.clamp(0.6, 1.5);
        self.relief_deg = self.relief_deg.clamp(30.0, 65.0);
        self.setback = self.setback.clamp(0.05, 0.15);
        self
    }
    fn hash(&self, h: &mut u64) {
        for v in [self.radial, self.axial, self.pin, self.pin_d, self.relief_deg, self.setback, if self.caps { 1.0 } else { 0.0 }] {
            mix(h, v.to_bits() as u64);
        }
    }
}

fn mix(h: &mut u64, v: u64) {
    *h = (*h ^ v).wrapping_mul(0x100_0000_01b3);
}

// ------------------------------------------------------------------ joint frame

/// A joint's frame in the world. `z` runs from the host (the piece carrying / holding the hardware)
/// into the receiver (the piece the socket or slot is cut into); `x` is the hinge pin axis.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl Frame {
    /// From the pivot, the parent->child axis, which side hosts, the pin hint and the
    /// pitch / yaw / roll offsets (degrees).
    pub fn new(pivot: V3, axis: V3, host_child: bool, hint: V3, rot: [f32; 3]) -> Frame {
        let mut z = normalize(axis);
        if host_child {
            z = scale(z, -1.0);
        }
        let mut x = sub(hint, scale(z, dot(hint, z)));
        if length(x) < 0.3 {
            x = perpendicular(z);
        }
        let mut x = normalize(x);
        let mut y = cross(z, x);
        // roll about z, pitch about x, yaw about y (each about the frame's own axes)
        let (r, p, w) = (rot[2].to_radians(), rot[0].to_radians(), rot[1].to_radians());
        if r != 0.0 {
            x = rotate_axis(x, z, r);
            y = rotate_axis(y, z, r);
        }
        if p != 0.0 {
            y = rotate_axis(y, x, p);
            z = rotate_axis(z, x, p);
        }
        if w != 0.0 {
            x = rotate_axis(x, y, w);
            z = rotate_axis(z, y, w);
        }
        Frame { o: pivot, x, y, z }
    }
    pub fn apply(&self, p: V3) -> V3 {
        add(self.o, self.rot(p))
    }
    pub fn rot(&self, v: V3) -> V3 {
        add(add(scale(self.x, v[0]), scale(self.y, v[1])), scale(self.z, v[2]))
    }
    pub fn local(&self, p: V3) -> V3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }
    #[cfg(feature = "manifold")]
    fn matrix(&self) -> [f64; 12] {
        let (x, y, z, o) = (self.x, self.y, self.z, self.o);
        [x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2], o[0], o[1], o[2]].map(|v| v as f64)
    }
}

// ------------------------------------------------------------------ joint geometry (Manifold)

#[cfg(feature = "manifold")]
type M = manifold_csg::Manifold;

#[cfg(feature = "manifold")]
fn segs(r: f32) -> i32 {
    ((r * 12.0) as i32).clamp(20, 64)
}

#[cfg(feature = "manifold")]
fn cyl_z(r0: f32, r1: f32, z0: f32, z1: f32) -> M {
    let h = (z1 - z0).max(0.05);
    M::cylinder(h as f64, r0.max(0.05) as f64, r1.max(0.05) as f64, segs(r0.max(r1)), false).translate(0.0, 0.0, z0 as f64)
}

#[cfg(feature = "manifold")]
fn cyl_x(r: f32, len: f32, c: V3) -> M {
    M::cylinder(len.max(0.05) as f64, r.max(0.05) as f64, r.max(0.05) as f64, segs(r), true).rotate(0.0, 90.0, 0.0).translate(c[0] as f64, c[1] as f64, c[2] as f64)
}

#[cfg(feature = "manifold")]
fn sph(r: f32, c: V3) -> M {
    M::sphere(r.max(0.05) as f64, segs(r)).translate(c[0] as f64, c[1] as f64, c[2] as f64)
}

#[cfg(feature = "manifold")]
fn cube_c(s: V3, c: V3) -> M {
    M::cube(s[0].max(0.05) as f64, s[1].max(0.05) as f64, s[2].max(0.05) as f64, true).translate(c[0] as f64, c[1] as f64, c[2] as f64)
}

#[cfg(feature = "manifold")]
fn union_all(v: &[M]) -> M {
    match v.len() {
        0 => M::empty(),
        1 => v[0].clone(),
        _ => M::batch_union(v),
    }
}

/// (union of `add` minus union of `sub`) plus union of `then`
#[cfg(feature = "manifold")]
#[derive(Default)]
pub struct Solid {
    add: Vec<M>,
    sub: Vec<M>,
    then: Vec<M>,
    /// the parts of a cutter that must stay inside the skin (sockets, slots), for the wall guard;
    /// relief bevels and pin exits are meant to break out and are not listed
    inner: Vec<M>,
}

#[cfg(feature = "manifold")]
impl Solid {
    fn eval(&self) -> M {
        let mut m = union_all(&self.add);
        if !self.sub.is_empty() {
            m = m.difference(&union_all(&self.sub));
        }
        if !self.then.is_empty() {
            m = m.union(&union_all(&self.then));
        }
        m
    }
    fn is_empty(&self) -> bool {
        self.add.is_empty() && self.then.is_empty()
    }
    fn add_in(&mut self, m: M) {
        self.inner.push(m.clone());
        self.add.push(m);
    }
}

/// Everything one joint adds and removes, in its own frame (see [`Frame`]).
#[cfg(feature = "manifold")]
#[derive(Default)]
pub struct Geo {
    /// fused onto the host
    male: Solid,
    /// cut out of the host (sockets for separate hardware)
    host_cut: Solid,
    /// cut out of the receiver
    recv_cut: Solid,
    /// separate printed hardware
    hardware: Vec<(&'static str, Solid)>,
}

/// The joint's size from the section radius at the pivot (mm) and the user's scale.
pub fn joint_r(section_r: f32, scale_k: f32) -> f32 {
    (section_r * scale_k).clamp(1.6, 14.0)
}

/// The geometry of a card for a section radius `r`, in the joint frame. `bend` is the local-y side
/// (+1 / -1) that gets the relief bevel; `cap` = (counterbore radius, seal depth) for pin caps.
#[cfg(feature = "manifold")]
pub fn build_geo(card: &Card, r: f32, cl: &Clear, bend: f32, cap: (f32, f32)) -> Geo {
    let cl = cl.clamped();
    let (rad, ax) = (cl.radial, cl.axial);
    let pin_r = cl.pin_d * 0.5;
    let embed = (0.8 * r).max(1.5);
    let mut g = Geo::default();
    // rear relief bevel: removes the receiver's corner at the seam on the bend side, rising at the
    // relief angle from the seam plane
    let wedge = |rd: f32| -> M {
        let big = 4.0 * r + 4.0;
        let corner = M::cube(2.0 * big as f64, big as f64, big as f64, false).translate(-big as f64, 0.0, -big as f64);
        let w = corner.rotate(cl.relief_deg as f64, 0.0, 0.0);
        let w = if bend < 0.0 { w.mirror([0.0, 1.0, 0.0]) } else { w };
        let y0 = bend.signum() * (rd * 0.55 + 0.4);
        w.translate(0.0, y0 as f64, 0.0)
    };
    // clevis slot (receiver side, +z): circular ceiling round the pin at z = d, open to the seam
    let slot = |s: &mut Solid, rd: f32, t: f32, d: f32| {
        s.add_in(cyl_x(rd + rad, t + 2.0 * ax, [0.0, 0.0, d]));
        s.add_in(cube_c([t + 2.0 * ax, 2.0 * (rd + rad), d + 0.04], [0.0, 0.0, (d - 0.04) * 0.5]));
        let reach = d + rd * 0.7;
        let side = bend.signum();
        let clip = cube_c([2.0 * r + 1.0, r + 1.0, reach], [0.0, side * (r + 1.0) * 0.5, reach * 0.5]);
        s.add.push(wedge(rd).intersection(&clip));
        // the pin is a press fit in the cheeks and runs out through both sides
        s.then.push(cyl_x(pin_r, 2.0 * r + 8.0, [0.0, 0.0, d]));
    };
    let hinge_sizes = || {
        let rd = (0.62 * r).clamp(1.5, 9.0);
        let t = (2.0 * r - 2.0 * (MIN_WALL + ax)).min(0.8 * r).max(1.0);
        (rd, t, rd)
    };
    match card.fam {
        Fam::Swivel { collar } => {
            let rp = (0.45 * r).clamp(0.9, 6.0);
            let len = (1.15 * r).max(2.5);
            let rib = 0.22f32.min(rp * 0.2);
            let zr = 0.7 * len;
            g.male.add.push(cyl_z(rp, rp, -embed, len));
            g.male.add.push(cyl_z(rp + rib, rp + rib, zr - 0.3, zr + 0.3));
            g.recv_cut.add_in(cyl_z(rp + rad, rp + rad, -0.02, len + ax));
            g.recv_cut.add_in(cyl_z(rp + rib + rad, rp + rib + rad, zr - 0.3 - ax, zr + 0.3 + ax));
            if collar {
                let rc = rp + (0.3 * r).max(0.6);
                let tc = (0.18 * r).max(0.8);
                g.male.add.push(cyl_z(rc, rc, -0.5, tc));
                g.recv_cut.add_in(cyl_z(rc + rad, rc + rad, -0.02, tc + ax));
            }
        }
        Fam::Ball { slot: slotted, mini } => {
            let rb = ((if mini { 0.42 } else { 0.55 }) * r).clamp(1.2, 8.0);
            let c = rb * 0.9;
            let rs = (0.5 * rb).max(0.8);
            g.male.add.push(sph(rb, [0.0, 0.0, c]));
            g.male.add.push(cyl_z(rs, rs, -embed, c));
            g.recv_cut.add_in(sph(rb + rad, [0.0, 0.0, c]));
            // 0.2 mm relief groove round the socket's equator, so it snaps over the ball without
            // cracking resin
            g.recv_cut.add_in(cyl_z(rb + rad + 0.2, rb + rad + 0.2, c - 0.25, c + 0.25));
            let mouth = (rs + rad + c * (cl.relief_deg * 0.5).to_radians().tan()).min(rb * 0.88).max(rs + rad);
            g.recv_cut.add_in(cyl_z(mouth, rs + rad, -0.02, c));
            if slotted {
                let w = (0.32 * rb).max(0.9);
                let zc = c + rb * 0.45;
                g.male.sub.push(cube_c([w + 2.0 * ax, 2.0 * rb + 2.0, rb * 1.3], [0.0, 0.0, zc]));
                // the nested disc: a fin of the arm left standing inside the socket, in the ball's slot
                g.recv_cut.sub.push(cube_c([w, 2.0 * (rb + rad) + 2.0, rb * 1.3], [0.0, 0.0, zc]));
                if rb > pin_r * 2.2 {
                    g.male.sub.push(cyl_x(pin_r + cl.pin, 2.0 * rb + 2.0, [0.0, 0.0, c]));
                    g.recv_cut.then.push(cyl_x(pin_r, 2.0 * r + 8.0, [0.0, 0.0, c]));
                }
            }
        }
        Fam::DoubleBall => {
            let rp = (0.38 * r).clamp(0.9, 5.0);
            let lp = r.max(2.5);
            let rb = (0.5 * r).clamp(1.2, 7.0);
            let c = rb * 0.9;
            let mut hw = Solid::default();
            hw.add.push(cyl_z(rp, rp, -lp, c));
            hw.add.push(sph(rb, [0.0, 0.0, c]));
            g.hardware.push(("Double-Peg Ball", hw));
            g.host_cut.add_in(cyl_z(rp + rad, rp + rad, -lp - ax, 0.02));
            g.recv_cut.add_in(sph(rb + rad, [0.0, 0.0, c]));
            let mouth = (rp + rad + c * (cl.relief_deg * 0.5).to_radians().tan()).min(rb * 0.88).max(rp + rad);
            g.recv_cut.add_in(cyl_z(mouth, rp + rad, -0.02, c));
        }
        Fam::Hinge => {
            let (rd, t, d) = hinge_sizes();
            let rt = rd - cl.setback;
            g.male.add.push(cyl_x(rt, t, [0.0, 0.0, d]));
            g.male.add.push(cube_c([t, 2.0 * rt, d + embed], [0.0, 0.0, (d - embed) * 0.5]));
            g.male.sub.push(cyl_x(pin_r + cl.pin, t + 1.0, [0.0, 0.0, d]));
            slot(&mut g.recv_cut, rd, t, d);
        }
        Fam::SwivelHinge => {
            let (rd, t, d) = hinge_sizes();
            let rt = rd - cl.setback;
            let rp = (0.4 * r).clamp(0.9, 5.0);
            let lp = r.max(2.5);
            let rib = 0.2f32.min(rp * 0.2);
            let zr = -0.6 * lp;
            let mut hw = Solid::default();
            hw.add.push(cyl_z(rp, rp, -lp, 0.2));
            hw.add.push(cyl_z(rp + rib, rp + rib, zr - 0.3, zr + 0.3));
            hw.add.push(cube_c([t, 2.0 * rt, d], [0.0, 0.0, d * 0.5]));
            hw.add.push(cyl_x(rt, t, [0.0, 0.0, d]));
            hw.sub.push(cyl_x(pin_r + cl.pin, t + 1.0, [0.0, 0.0, d]));
            g.hardware.push(("Disc-and-Peg Hub", hw));
            g.host_cut.add_in(cyl_z(rp + rad, rp + rad, -lp - ax, 0.02));
            g.host_cut.add_in(cyl_z(rp + rib + rad, rp + rib + rad, zr - 0.3 - ax, zr + 0.3 + ax));
            slot(&mut g.recv_cut, rd, t, d);
        }
        Fam::Knee3 => {
            let (rd, t, d) = hinge_sizes();
            let rt = rd - cl.setback;
            let mut hw = Solid::default();
            hw.add.push(cyl_x(rt, t, [0.0, 0.0, d]));
            hw.add.push(cyl_x(rt, t, [0.0, 0.0, -d]));
            hw.add.push(cube_c([t, 2.0 * rt, 2.0 * d], [0.0, 0.0, 0.0]));
            hw.sub.push(cyl_x(pin_r + cl.pin, t + 1.0, [0.0, 0.0, d]));
            hw.sub.push(cyl_x(pin_r + cl.pin, t + 1.0, [0.0, 0.0, -d]));
            g.hardware.push(("Knee Block", hw));
            slot(&mut g.recv_cut, rd, t, d);
            let mut lower = Solid::default();
            slot(&mut lower, rd, t, d);
            let flip = |m: &M| m.mirror([0.0, 0.0, 1.0]);
            g.host_cut.add.extend(lower.add.iter().map(flip));
            g.host_cut.then.extend(lower.then.iter().map(flip));
            g.host_cut.inner.extend(lower.inner.iter().map(flip));
            if cl.caps && cap.0 > pin_r {
                // seal-cap recesses on the outside of both cheeks, round each pin end
                for zz in [d, -d] {
                    for sx in [1.0f32, -1.0] {
                        let cb = cyl_x(cap.0, 2.0 * (2.0 + cap.1), [sx * (r + 2.0), 0.0, zz]);
                        if zz > 0.0 {
                            g.recv_cut.then.push(cb);
                        } else {
                            g.host_cut.then.push(cb);
                        }
                    }
                }
            }
        }
    }
    g
}

// ------------------------------------------------------------------ the ghost (preview) mesh

/// The preview of one joint in its own frame: the hardware as solid triangles, the cutters as
/// outline edges, and how far the cutters reach round the axis (for the wall guard).
#[derive(Clone, Default)]
pub struct Ghost {
    pub key: u64,
    pub male: Vec<[V3; 3]>,
    pub cut_edges: Vec<(V3, V3)>,
    /// receiver cutter reach per angle bin (local xy) and its z range
    pub recv_bins: [f32; BINS],
    pub recv_z: (f32, f32),
    pub host_bins: [f32; BINS],
    pub host_z: (f32, f32),
}

pub fn ghost_key(card: &Card, r: f32, cl: &Clear, bend: f32) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in card.id.bytes() {
        mix(&mut h, b as u64);
    }
    mix(&mut h, ((r * 100.0).round() as i64) as u64);
    mix(&mut h, if bend < 0.0 { 1 } else { 2 });
    cl.hash(&mut h);
    h
}

#[cfg(feature = "manifold")]
fn mesh_of(m: &M) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (vp, np, tv) = m.to_mesh_f32();
    let np = np.max(3);
    (vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect(), tv.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}

/// Outline edges of a closed mesh: creases sharper than ~25 degrees (and open edges).
#[cfg_attr(not(feature = "manifold"), allow(dead_code))]
fn feature_edges(pos: &[V3], tris: &[[u32; 3]], out: &mut Vec<(V3, V3)>) {
    let fnorm: Vec<V3> = tris.iter().map(|t| normalize(cross(sub(pos[t[1] as usize], pos[t[0] as usize]), sub(pos[t[2] as usize], pos[t[0] as usize])))).collect();
    let mut seen: HashMap<(u32, u32), usize> = HashMap::new();
    for (fi, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let key = (a.min(b), a.max(b));
            match seen.remove(&key) {
                Some(other) => {
                    if dot(fnorm[fi], fnorm[other]) < 0.906 {
                        out.push((pos[a as usize], pos[b as usize]));
                    }
                }
                None => {
                    seen.insert(key, fi);
                }
            }
        }
    }
    for ((a, b), _) in seen {
        out.push((pos[a as usize], pos[b as usize]));
    }
}

#[cfg_attr(not(feature = "manifold"), allow(dead_code))]
fn reach_bins(pos: &[V3]) -> ([f32; BINS], (f32, f32)) {
    let mut bins = [0.0f32; BINS];
    let (mut z0, mut z1) = (f32::MAX, f32::MIN);
    for p in pos {
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        let b = bin_of(p[0], p[1]);
        bins[b] = bins[b].max(r);
        z0 = z0.min(p[2]);
        z1 = z1.max(p[2]);
    }
    if z0 > z1 {
        (z0, z1) = (0.0, 0.0);
    }
    (bins, (z0, z1))
}

fn bin_of(x: f32, y: f32) -> usize {
    let a = y.atan2(x) + std::f32::consts::PI;
    ((a / std::f32::consts::TAU * BINS as f32) as usize).min(BINS - 1)
}

/// Build the ghost for a card (no figure geometry involved: only the joint's own primitives).
#[cfg(feature = "manifold")]
pub fn build_ghost(card: &Card, r: f32, cl: &Clear, bend: f32, cap: (f32, f32)) -> Ghost {
    let g = build_geo(card, r, cl, bend, cap);
    let mut out = Ghost { key: ghost_key(card, r, cl, bend), ..Default::default() };
    let mut solids: Vec<M> = Vec::new();
    if !g.male.is_empty() {
        solids.push(g.male.eval());
    }
    for (_, s) in &g.hardware {
        solids.push(s.eval());
    }
    for m in &solids {
        let (p, t) = mesh_of(m);
        out.male.extend(t.iter().map(|t| [p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]]));
    }
    // walls are measured round the sockets / slots only (on each piece's own side of the seam)
    let inner_pts = |s: &Solid, recv: bool| -> Vec<V3> { s.inner.iter().flat_map(|m| mesh_of(m).0).filter(|q| if recv { q[2] >= -0.01 } else { q[2] <= 0.01 }).collect() };
    if !g.recv_cut.is_empty() {
        let (p, t) = mesh_of(&g.recv_cut.eval());
        feature_edges(&p, &t, &mut out.cut_edges);
        (out.recv_bins, out.recv_z) = reach_bins(&inner_pts(&g.recv_cut, true));
    }
    if !g.host_cut.is_empty() {
        let (p, t) = mesh_of(&g.host_cut.eval());
        feature_edges(&p, &t, &mut out.cut_edges);
        (out.host_bins, out.host_z) = reach_bins(&inner_pts(&g.host_cut, false));
    }
    out
}

#[cfg(not(feature = "manifold"))]
pub fn build_ghost(card: &Card, r: f32, cl: &Clear, bend: f32, _cap: (f32, f32)) -> Ghost {
    Ghost { key: ghost_key(card, r, cl, bend), ..Default::default() }
}

// ------------------------------------------------------------------ sections & measurements

/// Points where the plane through `o` facing `n` crosses `part`'s surface, within `max_d` of `o`.
pub fn plane_points(part: &Part, o: V3, n: V3, max_d: f32, out: &mut Vec<V3>) {
    let n = normalize(n);
    for t in &part.tris {
        let v = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
        if length(sub(v[0], o)) > max_d + 30.0 {
            continue;
        }
        let s = [dot(sub(v[0], o), n), dot(sub(v[1], o), n), dot(sub(v[2], o), n)];
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if (s[a] < 0.0) != (s[b] < 0.0) {
                let f = s[a] / (s[a] - s[b]);
                let q = lerp(v[a], v[b], f);
                if length(sub(q, o)) <= max_d {
                    out.push(q);
                }
            }
        }
    }
}

/// Cross-section of the solid round `c` on the plane facing `axis`: (centre, inscribed radius,
/// mean radius). Per angle bin the nearest crossing is the limb's own skin (a torso further out is
/// ignored). None when the plane misses.
pub fn section(parts: &[&Part], c: V3, axis: V3, max_d: f32) -> Option<(V3, f32, f32)> {
    let axis = normalize(axis);
    let u = perpendicular(axis);
    let v = cross(axis, u);
    let mut pts = Vec::new();
    for p in parts {
        plane_points(p, c, axis, max_d, &mut pts);
    }
    if pts.len() < 6 {
        return None;
    }
    let mut centre = c;
    let mut result = None;
    for _ in 0..3 {
        let mut near = [f32::MAX; BINS];
        let mut at = [[0.0f32; 3]; BINS];
        for q in &pts {
            let d = sub(*q, centre);
            let (a, b) = (dot(d, u), dot(d, v));
            let r = (a * a + b * b).sqrt();
            let k = bin_of(a, b);
            if r < near[k] {
                near[k] = r;
                at[k] = *q;
            }
        }
        let filled: Vec<usize> = (0..BINS).filter(|&k| near[k] < f32::MAX).collect();
        if filled.len() < 6 {
            return result;
        }
        let mean = filled.iter().map(|&k| near[k]).sum::<f32>() / filled.len() as f32;
        let r_in = filled.iter().map(|&k| near[k]).fold(f32::MAX, f32::min);
        let mid = scale(filled.iter().fold([0.0; 3], |s, &k| add(s, at[k])), 1.0 / filled.len() as f32);
        // keep the centre on the plane
        let mid = sub(mid, scale(axis, dot(sub(mid, c), axis)));
        result = Some((mid, r_in, mean));
        centre = mid;
    }
    result
}

/// The limb's axis near `c`: the direction with the smallest cross-section (a limb is thinnest
/// square to its length). Searched round `guess` first, then refined.
pub fn best_axis(parts: &[&Part], c: V3, guess: V3, max_d: f32) -> V3 {
    let guess = normalize(guess);
    let mut best = (guess, section(parts, c, guess, max_d).map(|s| s.2).unwrap_or(f32::MAX));
    for (spread, steps) in [(0.9f32, 10usize), (0.35, 8), (0.12, 8)] {
        let base = best.0;
        let u = perpendicular(base);
        let v = cross(base, u);
        for ring in 1..=2 {
            let tilt = spread * ring as f32 * 0.5;
            for k in 0..steps {
                let a = k as f32 / steps as f32 * std::f32::consts::TAU;
                let d = normalize(add(base, add(scale(u, tilt * a.cos()), scale(v, tilt * a.sin()))));
                if let Some((_, _, mean)) = section(parts, c, d, max_d) {
                    if mean < best.1 * 0.985 {
                        best = (d, mean);
                    }
                }
            }
        }
    }
    best.0
}

/// Thinnest wall left round the ghost's cutters (mm): per angle bin the skin's nearest crossing minus
/// the cutter's reach, at a few heights along the cutter. The receiver's socket is measured against
/// the receiver's pieces only and the host's against the host's (an integrated shoulder ball sits
/// inside the arm's own shape as well as the body's). None when it can't be measured.
pub fn wall_left(recv: &[&Part], host: &[&Part], f: &Frame, g: &Ghost) -> Option<f32> {
    let mut worst: Option<f32> = None;
    for (bins, z, parts) in [(&g.recv_bins, g.recv_z, recv), (&g.host_bins, g.host_z, host)] {
        if z.1 - z.0 < 0.05 || bins.iter().all(|b| *b == 0.0) {
            continue;
        }
        for k in 0..3 {
            let zz = z.0 + (z.1 - z.0) * (0.15 + 0.35 * k as f32);
            let o = f.apply([0.0, 0.0, zz]);
            let mut pts = Vec::new();
            for p in parts {
                plane_points(p, o, f.z, 40.0, &mut pts);
            }
            // per angle bin: the first skin crossing beyond the cutter's reach is the wall that is
            // left (crossings inside the reach — a pocket already there — are cut away anyway); if
            // every crossing lies inside the reach, the cutter breaks out (negative wall)
            let mut beyond = [f32::MAX; BINS];
            let mut farthest = [f32::MIN; BINS];
            for q in &pts {
                let l = f.local(*q);
                let r = (l[0] * l[0] + l[1] * l[1]).sqrt();
                let b = bin_of(l[0], l[1]);
                farthest[b] = farthest[b].max(r);
                if r > bins[b] {
                    beyond[b] = beyond[b].min(r);
                }
            }
            for b in 0..BINS {
                if bins[b] <= 0.0 || farthest[b] == f32::MIN {
                    continue;
                }
                let w = if beyond[b] < f32::MAX { beyond[b] - bins[b] } else { farthest[b] - bins[b] };
                worst = Some(worst.map_or(w, |x: f32| x.min(w)));
            }
        }
    }
    worst
}

// ------------------------------------------------------------------ BVH for hover / click

#[derive(Clone, Copy)]
struct BNode {
    lo: V3,
    hi: V3,
    start: u32,
    count: u32,
    right: u32,
}

/// A bounding-volume tree over the triangles of the parts shown on a page (built once per page /
/// commit, never while dragging). An inner node's left child is stored right after it.
pub struct Bvh {
    tris: Vec<[V3; 3]>,
    part: Vec<u32>,
    nodes: Vec<BNode>,
}

impl Bvh {
    pub fn build(model: &Model, xfs: &[Xf], show: impl Fn(usize) -> bool) -> Bvh {
        let mut tris = Vec::new();
        let mut part = Vec::new();
        for (pi, p) in model.parts.iter().enumerate() {
            if !show(pi) {
                continue;
            }
            let xf = xfs.get(pi).copied().unwrap_or(Xf::ID);
            for t in &p.tris {
                tris.push([xf.apply(p.positions[t[0] as usize]), xf.apply(p.positions[t[1] as usize]), xf.apply(p.positions[t[2] as usize])]);
                part.push(pi as u32);
            }
        }
        let cent: Vec<V3> = tris.iter().map(|t| scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0)).collect();
        let mut idx: Vec<u32> = (0..tris.len() as u32).collect();
        let mut nodes = Vec::with_capacity(tris.len() / 4 + 1);
        if !idx.is_empty() {
            Self::split(&mut nodes, &mut idx, 0, &cent, &tris);
        }
        let tris2 = idx.iter().map(|&i| tris[i as usize]).collect();
        let part2 = idx.iter().map(|&i| part[i as usize]).collect();
        Bvh { tris: tris2, part: part2, nodes }
    }

    fn split(nodes: &mut Vec<BNode>, idx: &mut [u32], start: usize, cent: &[V3], tris: &[[V3; 3]]) -> usize {
        let ni = nodes.len();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let (mut clo, mut chi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for &i in idx.iter() {
            for v in &tris[i as usize] {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            let c = cent[i as usize];
            for k in 0..3 {
                clo[k] = clo[k].min(c[k]);
                chi[k] = chi[k].max(c[k]);
            }
        }
        nodes.push(BNode { lo, hi, start: start as u32, count: idx.len() as u32, right: 0 });
        if idx.len() <= 8 {
            return ni;
        }
        let ext = sub(chi, clo);
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        let mid = idx.len() / 2;
        idx.select_nth_unstable_by(mid, |a, b| cent[*a as usize][axis].partial_cmp(&cent[*b as usize][axis]).unwrap_or(std::cmp::Ordering::Equal));
        let (l, r) = idx.split_at_mut(mid);
        Self::split(nodes, l, start, cent, tris);
        let right = Self::split(nodes, r, start + mid, cent, tris);
        nodes[ni].count = 0;
        nodes[ni].right = right as u32;
        ni
    }

    /// Every hit along the ray, nearest first: (distance, part index). `out` is reused (no
    /// allocation once it has grown).
    pub fn hits(&self, o: V3, d: V3, out: &mut Vec<(f32, usize)>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut stack = [0u32; 128];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let ni = stack[sp] as usize;
            let n = self.nodes[ni];
            if !ray_box(o, inv, n.lo, n.hi) {
                continue;
            }
            if n.count > 0 {
                for k in n.start..n.start + n.count {
                    if let Some(t) = ray_tri(o, d, &self.tris[k as usize]) {
                        out.push((t, self.part[k as usize] as usize));
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = (ni + 1) as u32;
                stack[sp + 1] = n.right;
                sp += 2;
            }
        }
        out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    }
}

fn ray_box(o: V3, inv: V3, lo: V3, hi: V3) -> bool {
    let (mut t0, mut t1) = (0.0f32, f32::MAX);
    for k in 0..3 {
        let a = (lo[k] - o[k]) * inv[k];
        let b = (hi[k] - o[k]) * inv[k];
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

fn ray_tri(o: V3, d: V3, t: &[V3; 3]) -> Option<f32> {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    // a hair of tolerance so a ray through an edge or a vertex still hits one of its triangles
    const E: f32 = 1e-5;
    let u = dot(s, p) * inv;
    if !(-E..=1.0 + E).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -E || u + v > 1.0 + E {
        return None;
    }
    let tt = dot(e2, q) * inv;
    (tt > 1e-4).then_some(tt)
}

// ------------------------------------------------------------------ Stage 1: five whole assemblies

/// A Stage 1 seam: where a limb was cut from the core (point, direction from the core into the limb).
#[derive(Clone, Copy, Debug)]
pub struct Seam {
    pub asm: Asm,
    pub point: V3,
    pub normal: V3,
    /// a curved (Silurian-style) hip seam: `point` is the hip joint centre inside the thigh's rounded
    /// top, where the hip joint goes
    pub curved: bool,
}

pub struct Stage1Out {
    pub model: Model,
    pub assign: HashMap<String, Asm>,
    pub seams: Vec<Seam>,
    pub note: String,
}

/// Which assembly a named part belongs to (None = core).
pub fn classify(name: &str, centroid_x: f32, mid_x: f32) -> Option<Asm> {
    let n = format!(" {} ", name.to_lowercase().replace(['_', '-', '.'], " "));
    let side = if n.contains(" l ") || n.contains("left") {
        1.0
    } else if n.contains(" r ") || n.contains("right") {
        -1.0
    } else if centroid_x >= mid_x {
        1.0
    } else {
        -1.0
    };
    let arm = ["arm", "hand", "elbow", "wrist", "bicep", "shoulder", "fist", "finger", "glove"].iter().any(|k| n.contains(k));
    let leg = ["thigh", "shin", "leg", "foot", "feet", "knee", "ankle", "boot", "calf", "toe", "shoe"].iter().any(|k| n.contains(k));
    match (arm, leg) {
        (true, _) => Some(if side > 0.0 { Asm::LeftArm } else { Asm::RightArm }),
        (false, true) => Some(if side > 0.0 { Asm::LeftLeg } else { Asm::RightLeg }),
        _ => None,
    }
}

pub fn is_head(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("head") && !n.starts_with("hw ")
}

/// The chin line (mm, world Y): Head Protection Lock blocks cuts above it.
pub fn chin_y(model: &Model) -> f32 {
    if let Some(h) = model.parts.iter().find(|p| is_head(&p.name)) {
        let (lo, hi) = h.bounds();
        return lo[1] + (hi[1] - lo[1]) * 0.12;
    }
    let (lo, hi) = model.bounds();
    let h = hi[1] - lo[1];
    // the 7.5-head canon: the chin one head-height below the crown
    hi[1] - h / 7.5
}

#[cfg(feature = "manifold")]
fn to_m(p: &Part) -> Option<M> {
    let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
    let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
    let m = M::from_mesh_f32(&verts, 3, &tris).ok()?;
    (!m.is_empty() && m.status().is_ok()).then_some(m)
}

/// A part as a kernel solid, repaired if needed (welded, doubled faces dropped, holes filled).
#[cfg(feature = "manifold")]
fn solid_of(p: &Part) -> Option<M> {
    // zero-area triangles can send a Boolean into a very long search: such parts go through the
    // repair (weld, drop degenerate faces, fill the holes) before the kernel sees them
    if degenerate_tris(p) == 0 {
        if let Some(m) = to_m(p) {
            return Some(m);
        }
    }
    let mut q = p.clone();
    q.weld(1e-3);
    q.remove_twin_faces();
    q.tris.retain(|t| {
        let (a, b, c) = (q.positions[t[0] as usize], q.positions[t[1] as usize], q.positions[t[2] as usize]);
        length(cross(sub(b, a), sub(c, a))) > 1e-10
    });
    crate::engine::joints::fill_holes_pub(&mut q);
    to_m(&q)
}

/// Triangles with (almost) no area.
pub fn degenerate_tris(p: &Part) -> usize {
    p.tris
        .iter()
        .filter(|t| {
            let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
            length(cross(sub(b, a), sub(c, a))) <= 1e-10
        })
        .count()
}

/// Parts above this many triangles get a warning before a Boolean (it may take a while).
pub const SAFE_TRIS: usize = 150_000;

/// How much two sets of parts overlap (mm³): an assembled limb should sit in its socket with a
/// gap, so anything over a hair means interference. Only pairs whose boxes meet are tested.
#[cfg(feature = "manifold")]
pub fn interference(a: &[Part], b: &[Part]) -> f64 {
    let boxes = |s: &[Part]| s.iter().map(|p| p.bounds()).collect::<Vec<_>>();
    let (ba, bb) = (boxes(a), boxes(b));
    let mut vol = 0.0;
    for (i, pa) in a.iter().enumerate() {
        for (j, pb) in b.iter().enumerate() {
            let ((alo, ahi), (blo, bhi)) = (ba[i], bb[j]);
            if !(0..3).all(|k| alo[k] <= bhi[k] && blo[k] <= ahi[k]) {
                continue;
            }
            if let (Some(ma), Some(mb)) = (solid_of(pa), solid_of(pb)) {
                vol += ma.intersection(&mb).volume();
            }
        }
    }
    vol
}

#[cfg(not(feature = "manifold"))]
pub fn interference(_a: &[Part], _b: &[Part]) -> f64 {
    0.0
}

/// Overlapping shells inside one part (a test figure's cylinder + ball) joined into one solid.
#[cfg(feature = "manifold")]
fn merged(m: &M) -> M {
    let shells = m.decompose();
    if shells.len() <= 1 {
        return m.clone();
    }
    M::batch_union(&shells)
}

#[cfg(feature = "manifold")]
fn part_of(m: &M, like: &Part, name: &str) -> Part {
    let (p, t) = mesh_of(m);
    let mut out = Part::new(name, like.color);
    out.positions = p;
    out.tris = t;
    out.pivot = like.pivot;
    out.parent = like.parent;
    out.visible = true;
    out
}

fn min_dist(m_pos: &[V3], p: V3) -> f32 {
    m_pos.iter().map(|q| length(sub(*q, p))).fold(f32::MAX, f32::min)
}

/// How far a solid's centre sits on the `n` side of the plane through `p` (the kernel's order of
/// the two halves isn't relied on).
#[cfg(feature = "manifold")]
fn plus_side(m: &M, p: V3, n: V3) -> f32 {
    let (pos, _) = mesh_of(m);
    if pos.is_empty() {
        return f32::MIN;
    }
    let c = scale(pos.iter().fold([0.0; 3], |s, q| add(s, *q)), 1.0 / pos.len() as f32);
    dot(sub(c, p), n)
}

#[cfg(feature = "manifold")]
fn nearest_piece(pieces: &[M], near: V3) -> Option<usize> {
    let d: Vec<f32> = pieces.iter().map(|m| min_dist(&mesh_of(m).0, near)).collect();
    (0..pieces.len()).min_by(|&i, &j| d[i].partial_cmp(&d[j]).unwrap_or(std::cmp::Ordering::Equal))
}

/// Two point sets come within `eps` of each other (only points inside the other's padded box are
/// compared, so it stays quick).
fn touches(a: &[V3], b: &[V3], eps: f32) -> bool {
    let bounds = |s: &[V3]| s.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(mut lo, mut hi), p| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        (lo, hi)
    });
    let (alo, ahi) = bounds(a);
    let (blo, bhi) = bounds(b);
    if !(0..3).all(|k| alo[k] <= bhi[k] + eps && blo[k] <= ahi[k] + eps) {
        return false;
    }
    let near_b: Vec<V3> = b.iter().copied().filter(|p| (0..3).all(|k| p[k] >= alo[k] - eps && p[k] <= ahi[k] + eps)).take(40_000).collect();
    a.iter().filter(|p| (0..3).all(|k| p[k] >= blo[k] - eps && p[k] <= bhi[k] + eps)).take(6_000).any(|p| near_b.iter().any(|q| length(sub(*p, *q)) <= eps))
}

/// The chosen piece plus every other piece that touches it (a hand resting against the end of the
/// forearm, a boot sole against the shin); the rest are returned separately.
#[cfg(feature = "manifold")]
fn gather_touching(mut piece: M, mut others: Vec<M>) -> (M, Vec<M>) {
    let mut pos = mesh_of(&piece).0;
    while let Some(j) = others.iter().position(|q| touches(&mesh_of(q).0, &pos, 0.35)) {
        let q = others.remove(j);
        piece = piece.union(&q);
        pos = mesh_of(&piece).0;
    }
    (piece, others)
}

/// Enclosed volume of a closed part (mm³), from its triangles.
pub fn volume(p: &Part) -> f64 {
    p.tris
        .iter()
        .map(|t| {
            let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
            dot(a, cross(b, c)) as f64
        })
        .sum::<f64>()
        / 6.0
}

/// A part's shape really changed: its enclosed volume moved (re-meshing alone, which renumbers and
/// reorders triangles, does not count).
pub fn shape_changed(before: &Part, after: &Part) -> bool {
    let (a, b) = (volume(before), volume(after));
    (a - b).abs() > (1e-3f64).max(a.abs() * 1e-7)
}

/// Split a solid with a plane and take the piece on the `n` side nearest `near` (with whatever
/// touches it); every other piece stays with the rest. Returns (rest, piece).
#[cfg(feature = "manifold")]
fn split_take(body: &M, p: V3, n: V3, near: V3) -> Option<(M, M)> {
    let n = normalize(n);
    let (a, b) = body.split_by_plane([n[0] as f64, n[1] as f64, n[2] as f64], dot(n, p) as f64);
    let (plus, minus) = if plus_side(&a, p, n) >= plus_side(&b, p, n) { (a, b) } else { (b, a) };
    if plus.is_empty() {
        return None;
    }
    let mut pieces = plus.decompose();
    let best = nearest_piece(&pieces, near)?;
    let first = pieces.remove(best);
    let (piece, pieces) = gather_touching(first, pieces);
    let mut rest = vec![minus];
    rest.extend(pieces);
    let rest = M::batch_union(&rest);
    if rest.is_empty() || piece.is_empty() {
        return None;
    }
    Some((rest, piece))
}

/// The crotch height of a one-piece figure: the lowest point where the mid-line plane x = cx still
/// crosses the body (between the legs nothing does).
#[cfg_attr(not(feature = "manifold"), allow(dead_code))]
pub fn crotch_y(body: &Part, cx: f32, lo: V3, h: f32) -> f32 {
    let mut pts = Vec::new();
    for t in &body.tris {
        let v = [body.positions[t[0] as usize], body.positions[t[1] as usize], body.positions[t[2] as usize]];
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if (a[0] < cx) != (b[0] < cx) {
                let f = (cx - a[0]) / (b[0] - a[0]);
                pts.push(lerp(a, b, f)[1]);
            }
        }
    }
    let floor = lo[1] + 0.25 * h;
    let ceil = lo[1] + 0.62 * h;
    let y = pts.iter().copied().filter(|y| *y > floor && *y < ceil).fold(f32::MAX, f32::min);
    if y == f32::MAX || y < lo[1] + 0.36 * h {
        lo[1] + 0.465 * h
    } else {
        y
    }
}

/// The hip fit on one side of a one-piece figure: the hip joint centre, the radius of the curved
/// cut round it (wide enough to take the whole thigh, so no bits of leg stay on the pelvis), and the
/// x of the leg's inner face (the crotch between the legs stays on the pelvis). The leg is the
/// cross-section next to the mid-line a little below the crotch (an arm hanging alongside is
/// ignored); the height sits a little above the crotch, inside the canon's hip-ball band (48–53 %).
#[derive(Clone, Copy, Debug)]
pub struct HipFit {
    pub centre: V3,
    pub radius: f32,
    pub inner_x: f32,
}

pub fn hip_centre(body: &Part, side: f32, cx: f32, crotch: f32, lo: V3, h: f32) -> HipFit {
    let probe_y = crotch - 0.04 * h;
    let zc = (lo[2] + body.bounds().1[2]) * 0.5;
    let mut pts = Vec::new();
    plane_points(body, [cx + side * 0.05 * h, probe_y, zc], [0.0, 1.0, 0.0], 0.5 * h, &mut pts);
    // only the leg next to the mid-line (an arm hanging alongside the thigh is further out)
    let side_pts: Vec<V3> = pts.into_iter().filter(|q| (q[0] - cx) * side > 0.003 * h).collect();
    let inner = side_pts.iter().map(|q| (q[0] - cx) * side).fold(f32::MAX, f32::min);
    let mine: Vec<V3> = side_pts.into_iter().filter(|q| (q[0] - cx) * side <= inner + 0.11 * h).collect();
    let (x, z, half, inner_x) = if mine.len() >= 6 {
        let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in &mine {
            x0 = x0.min(q[0]);
            x1 = x1.max(q[0]);
            z0 = z0.min(q[2]);
            z1 = z1.max(q[2]);
        }
        let inner_x = if side > 0.0 { x0 } else { x1 };
        ((x0 + x1) * 0.5, (z0 + z1) * 0.5, 0.5 * (x1 - x0).max(z1 - z0), inner_x)
    } else {
        (cx + side * 0.046 * h, zc, 0.045 * h, cx + side * 0.004 * h)
    };
    let y = (crotch + 0.045 * h).clamp(lo[1] + 0.48 * h, lo[1] + 0.53 * h);
    let centre = [x, y, z];
    let to_crotch = length(sub(centre, [cx, crotch, z]));
    let radius = to_crotch.max(1.15 * half).clamp(0.045 * h, 0.09 * h);
    HipFit { centre, radius, inner_x }
}

/// Cut one leg off along the curved hip: a rounded dome over the hip joint, straight sides down to
/// the crotch wide enough for the whole thigh (a capsule, only on the leg's side of its inner face),
/// joined to everything below the crotch on that side. The piece nearest `near` (with whatever
/// touches it on that side) is the leg. Returns (rest, leg).
#[cfg(feature = "manifold")]
#[allow(clippy::too_many_arguments)]
fn curved_hip_take(body: &M, side: f32, cx: f32, crotch: f32, fit: HipFit, lo: V3, hi: V3, near: V3) -> Option<(M, M)> {
    let big = 2.0 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]).max(10.0);
    let gap = 0.002 * (hi[1] - lo[1]);
    let (hip, radius) = (fit.centre, fit.radius);
    let half_from = |x0: f32| if side > 0.0 { cube_c([big, big * 2.0, big * 2.0], [x0 + big * 0.5, crotch, hip[2]]) } else { cube_c([big, big * 2.0, big * 2.0], [x0 - big * 0.5, crotch, hip[2]]) };
    // the crotch between the legs stays on the pelvis: the dome and its sides start at the leg's
    // inner face; below the crotch the legs are apart, so there the mid-line is the limit
    let leg_side = half_from(fit.inner_x - side * gap);
    let segs = ((radius * 6.0) as i32).clamp(32, 64);
    let dome = M::sphere(radius as f64, segs).scale(1.0, 0.85, 1.0).translate(hip[0] as f64, hip[1] as f64, hip[2] as f64);
    let sides = M::cylinder((hip[1] - crotch + 1.0).max(0.5) as f64, radius as f64, radius as f64, segs, false).rotate(-90.0, 0.0, 0.0).translate(hip[0] as f64, (crotch - 1.0) as f64, hip[2] as f64);
    let capsule = dome.union(&sides).intersection(&leg_side);
    let x0 = cx + side * gap;
    let below = cube_c([big, (crotch - lo[1]) + 10.0, big * 2.0], [x0 + side * big * 0.5, (crotch + lo[1] - 10.0) * 0.5, hip[2]]);
    let cutter = capsule.union(&below);
    let (inside, outside) = body.split(&cutter);
    if inside.is_empty() {
        return None;
    }
    let mut pieces = inside.decompose();
    let best = nearest_piece(&pieces, near)?;
    let first = pieces.remove(best);
    // only pieces on the leg's own side may join it
    let (mine, others): (Vec<M>, Vec<M>) = pieces.into_iter().partition(|p| {
        let (pos, _) = mesh_of(p);
        let c = pos.iter().fold(0.0f32, |a, q| a + q[0]) / pos.len().max(1) as f32;
        (c - cx) * side > 0.0
    });
    let (leg, left_over) = gather_touching(first, mine);
    let mut rest = vec![outside];
    rest.extend(left_over);
    rest.extend(others);
    let rest = M::batch_union(&rest);
    (!rest.is_empty() && !leg.is_empty()).then_some((rest, leg))
}

/// Cut one arm off a one-piece figure. From the armpit up the shoulder plane decides; below the
/// armpit only what lies beyond the arm's gap (the emptiest vertical slice between the thigh and the
/// hanging arm, found by scanning) goes with the arm, so the shoulder plane never runs on down into
/// the leg. The piece nearest `near`, whatever touches it and any loose piece fully beyond the gap
/// (a hand that only touches its wrist) is the arm. Returns (rest, arm, gap x).
#[cfg(feature = "manifold")]
#[allow(clippy::too_many_arguments)]
fn arm_take(body: &M, side: f32, p: V3, n: V3, cx: f32, lo: V3, hi: V3, near: V3) -> Option<(M, M, f32)> {
    let h = (hi[1] - lo[1]).max(1.0);
    let big = 2.0 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]).max(10.0);
    let zc = (lo[2] + hi[2]) * 0.5;
    let mut band_top = p[1] - 0.12 * h;
    let band_lo = lo[1] + 0.25 * h;
    // above the hands, up to the armpit: (from y, to y, gap x) strips
    let mut steps: Vec<(f32, f32, f32)> = Vec::new();
    let gap_x = if band_top > band_lo + 1.0 {
        let band = body.intersection(&cube_c([big, band_top - band_lo, big], [cx, (band_top + band_lo) * 0.5, zc]));
        let ext = band.bounding_box().map(|b| if side > 0.0 { b.max()[0] as f32 } else { b.min()[0] as f32 }).unwrap_or(cx + side * 0.2 * h);
        let step = (0.004 * h).max(0.2);
        let from = 0.05 * h;
        let to = (ext - cx) * side - 1.5 * step;
        let mut occ: Vec<(f32, f64)> = Vec::new();
        let mut d = from;
        while d < to {
            let x = cx + side * (d + step * 0.5);
            occ.push((d, band.intersection(&cube_c([step, band_top - band_lo + 2.0, big], [x, (band_top + band_lo) * 0.5, zc])).volume()));
            d += step;
        }
        if occ.is_empty() {
            cx + side * ((ext - cx) * side).max(from)
        } else {
            let min = occ.iter().map(|o| o.1).fold(f64::MAX, f64::min);
            let ok = |v: f64| v <= min * 1.05 + 1e-3;
            // the longest run of the emptiest slices; its middle is the gap
            let (mut best, mut run) = ((0usize, 0usize), None::<usize>);
            for i in 0..=occ.len() {
                match (i < occ.len() && ok(occ[i].1), run) {
                    (true, None) => run = Some(i),
                    (false, Some(r)) => {
                        if i - r > best.1 - best.0 {
                            best = (r, i);
                        }
                        run = None;
                    }
                    _ => {}
                }
            }
            let mid = (occ[best.0].0 + occ[best.1 - 1].0 + step) * 0.5;
            let gx = cx + side * mid;
            // the armpit: above the hands the gap runs on up between the chest and the upper arm
            // (often further in), strip by strip, until the arm meets the body; below it the chest
            // side stays on the torso, only the shoulder above it goes with the arm
            let dy = (0.01 * h).max(0.3);
            let top_y = p[1] - 0.02 * h;
            let mut y = band_top;
            if n[0].abs() > 0.3 && top_y > band_top + dy {
                let upper = body.intersection(&cube_c([big, top_y - band_top + 1.0, big], [cx, (top_y + band_top) * 0.5, zc]));
                while y + dy < top_y {
                    let ym = y + dy * 0.5;
                    // where the shoulder plane crosses this height: the arm's inner limit above the armpit
                    let plane_d = ((p[0] - (n[1] * (ym - p[1]) + n[2] * (zc - p[2])) / n[0]) - cx) * side;
                    let strip = upper.intersection(&cube_c([big, dy, big], [cx, ym, zc]));
                    let (d0, d1) = (plane_d.max(from), mid.max(plane_d.max(from) + step));
                    let mut socc: Vec<(f32, f64)> = Vec::new();
                    let mut d = d0;
                    while d < d1 {
                        socc.push((d, strip.intersection(&cube_c([step, dy + 0.2, big], [cx + side * (d + step * 0.5), ym, zc])).volume()));
                        d += step;
                    }
                    let smin = socc.iter().map(|o| o.1).fold(f64::MAX, f64::min);
                    // more than half a millimetre of material across every slice: the armpit
                    if socc.is_empty() || smin > 0.5 * (step * dy) as f64 {
                        break;
                    }
                    let mut run = (0usize, 0usize);
                    let mut i = 0;
                    while i < socc.len() {
                        if socc[i].1 <= smin * 1.05 + 1e-3 {
                            let j = (i..socc.len()).find(|&j| socc[j].1 > smin * 1.05 + 1e-3).unwrap_or(socc.len());
                            if j - i > run.1 - run.0 {
                                run = (i, j);
                            }
                            i = j;
                        } else {
                            i += 1;
                        }
                    }
                    let sx = cx + side * (socc[run.0].0 + socc[run.1 - 1].0 + step) * 0.5;
                    steps.push((y, y + dy, sx));
                    y += dy;
                }
            }
            if std::env::var_os("ACTIONCRAFT_SPLIT_DIAG").is_some() {
                eprintln!("arm gap side {side}: occ {:?}", occ.iter().map(|o| format!("{:.1}:{:.2}", o.0, o.1)).collect::<Vec<_>>());
                eprintln!("arm gap side {side}: gap x {gx:.2} band {band_lo:.1}..{band_top:.1} armpit {y:.1} steps {:?}", steps.iter().map(|s| format!("{:.1}@{:.2}", s.0, s.2)).collect::<Vec<_>>());
            }
            band_top = y;
            gx
        }
    } else {
        cx + side * 0.2 * h
    };
    let n = normalize(n);
    let (a, b) = body.split_by_plane([n[0] as f64, n[1] as f64, n[2] as f64], dot(n, p) as f64);
    let (plus, minus) = if plus_side(&a, p, n) >= plus_side(&b, p, n) { (a, b) } else { (b, a) };
    if plus.is_empty() {
        return None;
    }
    // below the armpit only what is beyond the gap
    let inside_of = |x: f32, y0: f32, y1: f32| cube_c([big, y1 - y0, big * 2.0], [x - side * big * 0.5, (y0 + y1) * 0.5, zc]);
    let first_y = steps.first().map(|s| s.0).unwrap_or(band_top);
    let mut boxes = vec![inside_of(gap_x, first_y - big, first_y + 0.01)];
    for &(y0, y1, x) in &steps {
        boxes.push(inside_of(x, y0 - 0.01, y1 + 0.01));
    }
    let low_inner = M::batch_union(&boxes);
    let (inner, candidate) = plus.split(&low_inner);
    let mut pieces = candidate.decompose();
    let best = nearest_piece(&pieces, near)?;
    let first = pieces.remove(best);
    let (mut arm, pieces) = gather_touching(first, pieces);
    let mut rest = vec![minus, inner];
    for q in pieces {
        // (feet splayed out past the gap are the legs', not the arm's)
        let beyond = q.bounding_box().map(|b| (if side > 0.0 { b.min()[0] as f32 >= gap_x - 0.01 } else { b.max()[0] as f32 <= gap_x + 0.01 }) && b.min()[1] as f32 >= band_lo).unwrap_or(false);
        if beyond {
            arm = arm.union(&q);
        } else {
            rest.push(q);
        }
    }
    // loose pieces of the body beyond the gap below the armpit (a hand that only touches the end
    // of its forearm, so it's an island of its own) belong to the arm too
    let rest = M::batch_union(&rest);
    let mut keep = Vec::new();
    for q in rest.decompose() {
        let beyond = q.bounding_box().map(|b| (if side > 0.0 { b.min()[0] as f32 >= gap_x - 0.01 } else { b.max()[0] as f32 <= gap_x + 0.01 }) && (b.max()[1] as f32) < band_top && b.min()[1] as f32 >= band_lo).unwrap_or(false);
        if beyond {
            arm = arm.union(&q);
        } else {
            keep.push(q);
        }
    }
    let rest = M::batch_union(&keep);
    (!rest.is_empty() && !arm.is_empty()).then_some((rest, arm, gap_x))
}

/// Stage 1. A figure already cut into named parts is grouped (and each limb's parts joined into one
/// piece); a one-piece figure is cut at the shoulder sockets and below the hip sockets. The head is
/// never cut or changed (Head Protection Lock).
#[cfg(feature = "manifold")]
pub fn stage1(model: &Model, guides: &[crate::anatomy::Suggestion]) -> Result<Stage1Out, String> {
    if model.parts.is_empty() {
        return Err("Nothing to cut: load a figure first.".into());
    }
    let (lo, hi) = model.bounds();
    let mid_x = (lo[0] + hi[0]) * 0.5;
    let h = (hi[1] - lo[1]).max(1.0);
    let groups: Vec<Option<Asm>> = model.parts.iter().map(|p| classify(&p.name, p.centroid()[0], mid_x)).collect();
    let named = Asm::LIMBS.iter().all(|a| groups.contains(&Some(*a)));
    let mut out = Model { name: model.name.clone(), parts: Vec::new() };
    let mut assign = HashMap::new();
    let mut seams = Vec::new();
    let mut notes = Vec::new();
    if named {
        // ---- group named parts; join each limb (and the core minus the head) into one solid
        let core_parts: Vec<usize> = (0..model.parts.len()).filter(|&i| groups[i].is_none() && !is_head(&model.parts[i].name)).collect();
        let heads: Vec<usize> = (0..model.parts.len()).filter(|&i| groups[i].is_none() && is_head(&model.parts[i].name)).collect();
        let join = |idx: &[usize], name: &str| -> Result<Part, String> {
            let mut ms = Vec::new();
            for &i in idx {
                let m = solid_of(&model.parts[i]).ok_or_else(|| format!("{} has holes that couldn't be repaired", model.parts[i].name))?;
                ms.extend(merged(&m).decompose());
            }
            let u = M::batch_union(&ms);
            if u.is_empty() {
                return Err(format!("joining {name} gave nothing"));
            }
            Ok(part_of(&u, &model.parts[idx[0]], name))
        };
        if core_parts.is_empty() {
            return Err("No torso found among the parts.".into());
        }
        let mut core = join(&core_parts, Asm::Core.piece())?;
        core.parent = None;
        core.pivot = model.parts[core_parts[0]].pivot;
        assign.insert(core.name.clone(), Asm::Core);
        out.parts.push(core);
        for &hi_ in &heads {
            let mut head = model.parts[hi_].clone();
            head.parent = Some(0);
            assign.insert(head.name.clone(), Asm::Core);
            out.parts.push(head);
        }
        if !heads.is_empty() {
            notes.push("the Head stays its own untouched piece inside the core (Head Protection Lock)".to_string());
        }
        for a in Asm::LIMBS {
            let idx: Vec<usize> = (0..model.parts.len()).filter(|&i| groups[i] == Some(a)).collect();
            let mut piece = join(&idx, a.piece())?;
            // the seam: the joint point of the limb's top part (the one whose parent isn't in the limb)
            let top = idx.iter().copied().find(|&i| model.parts[i].parent.map(|p| !idx.contains(&p)).unwrap_or(true)).unwrap_or(idx[0]);
            let pivot = model.parts[top].pivot;
            let c = piece.centroid();
            let normal = if a.is_arm() { normalize([a.side(), -0.18, 0.0]) } else { normalize(sub(c, pivot)) };
            piece.pivot = pivot;
            piece.parent = Some(0);
            seams.push(Seam { asm: a, point: pivot, normal, curved: false });
            assign.insert(piece.name.clone(), a);
            out.parts.push(piece);
        }
        // shapes that overlapped in the source (an arm ball sunk into the torso) would collide when
        // assembled: the core gives up the limbs' volume there (the head is a separate piece and
        // is never touched)
        if let Some(mut core_m) = solid_of(&out.parts[0]) {
            let before = core_m.volume();
            for p in out.parts.iter().skip(1) {
                if assign.get(&p.name).map(|a| *a != Asm::Core).unwrap_or(false) {
                    if let Some(lm) = solid_of(p) {
                        core_m = core_m.difference(&lm);
                    }
                }
            }
            let carved = before - core_m.volume();
            if carved > 1e-3 && !core_m.is_empty() {
                let like = out.parts[0].clone();
                let mut c = part_of(&core_m, &like, &like.name);
                c.color = like.color;
                c.parent = None;
                out.parts[0] = c;
                notes.push(format!("{carved:.1} mm³ of overlap between the limbs and the core removed from the core"));
            }
        }
        notes.insert(0, format!("grouped {} named parts into 5 assemblies", model.parts.len()));
    } else {
        // ---- one piece: the biggest part is the body
        let bi = (0..model.parts.len()).max_by_key(|&i| model.parts[i].tris.len()).unwrap_or(0);
        let body_part = &model.parts[bi];
        let s = h / 140.0;
        let cz = (lo[2] + hi[2]) * 0.5;
        let mut limbs: Vec<(Asm, M)> = Vec::new();
        // ---- arms: the shoulder plane from the armpit up (so the shoulder goes with the arm); below
        // the armpit the arm only goes as far in as the empty gap between it and the thigh, so a
        // hand hanging by the leg comes off whole and takes no leg with it
        let guide = |region: crate::anatomy::Region, side: i8, p: V3, n: V3| guides.iter().find(|g| g.region == region && g.side == side).map(|g| (g.point, normalize(g.normal))).unwrap_or((p, n));
        let mut body = merged(&solid_of(body_part).ok_or_else(|| format!("{} isn't a closed solid and couldn't be repaired (run Repair in Sculpt & Fix first)", body_part.name))?);
        for a in [Asm::LeftArm, Asm::RightArm] {
            let (p, n) = guide(crate::anatomy::Region::Shoulder, a.side() as i8, [mid_x + a.side() * 17.0 * s, lo[1] + 114.8 * s, cz], normalize([a.side() * 0.985, -0.18, 0.0]));
            let near = add(p, scale(n, 3.0 * s));
            let (rest, arm, gap_x) = arm_take(&body, a.side(), p, n, mid_x, lo, hi, near).ok_or_else(|| format!("the {} shoulder cut missed the figure", a.label()))?;
            body = rest;
            seams.push(Seam { asm: a, point: p, normal: n, curved: false });
            limbs.push((a, arm));
            notes.push(format!("{}: shoulder cut, arm freed from the body below the armpit at {:.1} mm from the middle", a.label(), (gap_x - mid_x).abs()));
        }
        let bp = part_of(&body, &body_part, "body");
        let crotch = crotch_y(&bp, mid_x, lo, h);
        for a in [Asm::LeftLeg, Asm::RightLeg] {
            // Silurian-style hips: the leg comes off with a rounded top round the hip joint and straight
            // sides down to the crotch wide enough for the whole thigh, plus all of the leg below — no
            // bits of leg stay on the pelvis, and the crotch between the legs stays on the pelvis
            let fit = hip_centre(&bp, a.side(), mid_x, crotch, lo, h);
            let near = [fit.centre[0], crotch - 0.03 * h, fit.centre[2]];
            let (rest, leg) = curved_hip_take(&body, a.side(), mid_x, crotch, fit, lo, hi, near).ok_or_else(|| format!("the {} hip cut missed the figure", a.label()))?;
            body = rest;
            seams.push(Seam { asm: a, point: fit.centre, normal: [0.0, -1.0, 0.0], curved: true });
            limbs.push((a, leg));
            notes.push(format!("{}: curved hip round the hip joint at {:.1} mm height, radius {:.1} mm", a.label(), fit.centre[1] - lo[1], fit.radius));
        }
        let mut core = part_of(&body, &body_part, Asm::Core.piece());
        core.parent = None;
        assign.insert(core.name.clone(), Asm::Core);
        out.parts.push(core);
        for (a, m) in limbs {
            let mut piece = part_of(&m, &body_part, a.piece());
            piece.color = if a.is_arm() { [120, 165, 225] } else { [110, 120, 150] };
            piece.parent = Some(0);
            piece.pivot = seams.iter().find(|s| s.asm == a).map(|s| s.point).unwrap_or(piece.pivot);
            assign.insert(piece.name.clone(), a);
            out.parts.push(piece);
        }
        // any other loose parts go with whichever assembly their name / side says
        for (i, p) in model.parts.iter().enumerate() {
            if i == bi {
                continue;
            }
            let a = groups[i].unwrap_or(Asm::Core);
            let mut q = p.clone();
            q.parent = Some(0);
            assign.insert(q.name.clone(), a);
            out.parts.push(q);
        }
        notes.insert(0, "cut the one-piece figure at both shoulder sockets and below both hip sockets".to_string());
    }
    // every piece must be closed
    for p in &out.parts {
        let r = Model { name: String::new(), parts: vec![p.clone()] }.manifold_report();
        if !r.is_watertight() {
            return Err(format!("{} is not watertight after Stage 1 ({})", p.name, r.summary()));
        }
    }
    Ok(Stage1Out { model: out, assign, seams, note: notes.join("; ") })
}

#[cfg(not(feature = "manifold"))]
pub fn stage1(_model: &Model, _guides: &[crate::anatomy::Suggestion]) -> Result<Stage1Out, String> {
    Err("Cut Whole Limbs needs the Manifold kernel (build with the default features).".into())
}

// ------------------------------------------------------------------ the Boolean commit

/// One joint ready to cut.
#[derive(Clone, Debug)]
pub struct JointJob {
    pub asm: Asm,
    pub card: &'static str,
    pub pivot: V3,
    /// parent -> child
    pub axis: V3,
    pub rot: [f32; 3],
    pub r: f32,
    pub clear: Clear,
    pub cap: (f32, f32),
    pub chin_y: f32,
    /// (parent, child) segments already cut apart at this spot: the joint goes between them
    pub pair: Option<(String, String)>,
    /// the user's joint size (1.0 = auto size); `r` already includes it for the own designs, the
    /// library's Silurian builder gets it as its size multiplier
    pub scale: f32,
    /// the rotate gizmo's turn of the whole joint (orientation columns; identity = none): the joint
    /// frame, its cut plane and its hardware all turn with it
    pub orient: [V3; 3],
}

/// A committed joint (for the Combine page, the mirror button and the report).
#[derive(Clone, Debug)]
pub struct JointRec {
    pub job: JointJob,
    pub name: String,
    pub host: String,
    pub recv: String,
    pub hardware: Vec<String>,
    /// triangles before -> after for host and receiver
    pub tris: [(usize, usize); 2],
}

pub struct ApplyOut {
    pub model: Model,
    /// new part names and their assembly (the windows keep every part of their own)
    #[cfg_attr(not(test), allow(dead_code))]
    pub assign: Vec<(String, Asm)>,
    pub rec: JointRec,
    pub note: String,
}

/// A job's joint frame: from its pivot, axis and pitch / yaw / roll, then turned by the gizmo.
pub fn joint_frame(job: &JointJob, card: &Card) -> Frame {
    let mut f = Frame::new(job.pivot, job.axis, card.host_child, card.spot.hinge_hint(), job.rot);
    f.x = normalize(crate::gizmo3d::rot(&job.orient, f.x));
    f.y = normalize(crate::gizmo3d::rot(&job.orient, f.y));
    f.z = normalize(crate::gizmo3d::rot(&job.orient, f.z));
    f
}

/// The bend side in the joint frame's y for this spot.
pub fn bend_sign(f: &Frame, spot: Spot) -> f32 {
    if dot(f.y, spot.relief_world()) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// Which pieces a joint at `pivot` works on: (parent, child, needs a split). Seam joints use the
/// core piece and the limb piece on either side of the Stage 1 seam; neck joints use a separate head.
pub fn pick_parts(model: &Model, assign: &HashMap<String, Asm>, asm: Asm, spot: Spot, pivot: V3) -> Option<(usize, usize, bool)> {
    let of = |a: Asm| -> Vec<usize> { (0..model.parts.len()).filter(|&i| assign.get(&model.parts[i].name) == Some(&a) && !model.parts[i].name.starts_with("HW ")).collect() };
    let nearest = |idx: &[usize]| idx.iter().copied().min_by(|&a, &b| min_dist(&model.parts[a].positions, pivot).partial_cmp(&min_dist(&model.parts[b].positions, pivot)).unwrap_or(std::cmp::Ordering::Equal));
    if spot.on_seam() {
        if asm == Asm::Core {
            return None;
        }
        let core: Vec<usize> = of(Asm::Core).into_iter().filter(|&i| !is_head(&model.parts[i].name)).collect();
        return Some((nearest(&core)?, nearest(&of(asm))?, false));
    }
    if spot == Spot::Neck {
        if let Some(h) = (0..model.parts.len()).find(|&i| is_head(&model.parts[i].name) && assign.get(&model.parts[i].name) == Some(&Asm::Core)) {
            let core: Vec<usize> = of(Asm::Core).into_iter().filter(|&i| i != h).collect();
            return Some((nearest(&core)?, h, false));
        }
    }
    let piece = nearest(&of(asm))?;
    Some((piece, piece, true))
}


/// Split (if needed), fuse the hardware, cut the sockets and verify, in memory. Nothing is
/// committed unless every result is non-empty, watertight and actually different from before.
#[cfg(feature = "manifold")]
pub fn apply_joint(model: &Model, assign: &HashMap<String, Asm>, job: &JointJob) -> Result<ApplyOut, String> {
    let card = card(job.card).ok_or("unknown joint card")?;
    // the joint's axis after the rotate gizmo's turn
    let axis = crate::gizmo3d::rot(&job.orient, job.axis);
    let spot = card.spot;
    let jname = format!("{}{}", spot.label(), job.asm.suffix());
    // two segments already cut apart at this spot are used as they are (no second slice)
    let (pi, ci, split) = match &job.pair {
        Some((pn, cn)) => match (model.parts.iter().position(|p| &p.name == pn), model.parts.iter().position(|p| &p.name == cn)) {
            (Some(a), Some(b)) => (a, b, false),
            _ => return Err(format!("{jname}: the segments {pn} / {cn} aren't there any more - cut again or place the joint anew")),
        },
        None => pick_parts(model, assign, job.asm, spot, job.pivot).ok_or_else(|| format!("{jname}: no piece of {} found - split the figure first", job.asm.label()))?,
    };
    // Head Protection Lock: nothing is placed or cut above the chin
    if job.asm == Asm::Core && spot != Spot::Neck && job.pivot[1] > job.chin_y {
        return Err(format!("{jname}: Head Protection Lock - the joint sits above the chin line ({:.1} mm)", job.chin_y));
    }
    if spot == Spot::Neck && job.pivot[1] > job.chin_y + 0.5 {
        return Err(format!("{jname}: Head Protection Lock - the neck joint must sit below the chin line ({:.1} mm); move it down", job.chin_y));
    }
    let mut m = model.clone();
    let mut new_assign = Vec::new();
    let whole_tris = model.parts[pi].tris.len();
    // the joint must sit on (in) the piece it works on
    let reach = 2.0 * job.r + 3.0;
    if min_dist(&model.parts[pi].positions, job.pivot) > reach && section(&[&model.parts[pi]], job.pivot, axis, reach).is_none() {
        return Err(format!("{jname}: the joint isn't on {} - click the part to place it there", model.parts[pi].name));
    }
    let (parent_i, child_i) = if split {
        let child = format!("{}{}", cut_child_label(model, spot), job.asm.suffix());
        let ci = split_piece(&mut m, pi, job.pivot, axis, &child, None).map_err(|e| format!("{jname}: {e}"))?;
        new_assign.push((m.parts[ci].name.clone(), job.asm));
        (pi, ci)
    } else {
        (pi, ci)
    };
    if let Some(region) = card.lib {
        return library_joint(m, new_assign, parent_i, child_i, job, card, region, &jname, model);
    }
    let (hi, ri) = if card.host_child { (child_i, parent_i) } else { (parent_i, child_i) };
    let f = joint_frame(job, card);
    let bend = bend_sign(&f, spot);
    let geo = build_geo(card, job.r, &job.clear, bend, job.cap);
    let mat = f.matrix();
    let place = |s: &Solid| s.eval().transform(&mat);
    // Head Protection Lock on the cutters themselves
    for (idx, cut) in [(ri, &geo.recv_cut), (hi, &geo.host_cut)] {
        if cut.is_empty() || !is_head(&m.parts[idx].name) {
            continue;
        }
        let w = place(cut);
        let top = mesh_of(&w).0.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
        if top > job.chin_y {
            return Err(format!("{jname}: Head Protection Lock - the cut would reach {:.1} mm into the head above the chin ({:.1} mm). Pick a card that puts the hardware on the head (Trapped Collar Swivel) or move it down", top - job.chin_y, job.chin_y));
        }
    }
    // counted after the split, so the numbers show what the Boolean itself added and removed
    let tris_before = [m.parts[hi].tris.len(), m.parts[ri].tris.len()];
    let split_note = if split { format!(" (split from {} at {whole_tris} tris)", model.parts[pi].name) } else { String::new() };
    let host_m = solid_of(&m.parts[hi]).ok_or_else(|| format!("{jname}: {} has holes that couldn't be repaired", m.parts[hi].name))?;
    let recv_m = solid_of(&m.parts[ri]).ok_or_else(|| format!("{jname}: {} has holes that couldn't be repaired", m.parts[ri].name))?;
    let (host_vol, recv_vol, host_shells) = (host_m.volume(), recv_m.volume(), host_m.decompose().len());
    let mut host_new = host_m;
    if !geo.male.is_empty() {
        host_new = host_new.union(&place(&geo.male));
    }
    if !geo.host_cut.is_empty() {
        host_new = host_new.difference(&place(&geo.host_cut));
    }
    let recv_new = if geo.recv_cut.is_empty() { recv_m } else { recv_m.difference(&place(&geo.recv_cut)) };
    if host_new.is_empty() {
        return Err(format!("{jname}: the Boolean left nothing of {}", m.parts[hi].name));
    }
    if recv_new.is_empty() {
        return Err(format!("{jname}: the Boolean left nothing of {}", m.parts[ri].name));
    }
    let host_like = m.parts[hi].clone();
    let recv_like = m.parts[ri].clone();
    let mut host_p = part_of(&host_new, &host_like, &host_like.name);
    host_p.color = host_like.color;
    host_p.pose = host_like.pose;
    let mut recv_p = part_of(&recv_new, &recv_like, &recv_like.name);
    recv_p.color = recv_like.color;
    recv_p.pose = recv_like.pose;
    // proof, not a promise: watertight, and the geometry really changed
    for p in [&host_p, &recv_p] {
        let r = Model { name: String::new(), parts: vec![p.clone()] }.manifold_report();
        if p.tris.is_empty() || !r.is_watertight() {
            return Err(format!("{jname}: {} came out of the Boolean not watertight ({}) - nothing was changed", p.name, r.summary()));
        }
    }
    // the measured volume must move: the socket removes material, the hardware adds or removes it
    let eps = |v: f64| (1e-3f64).max(v.abs() * 1e-7);
    if recv_vol - recv_new.volume() <= eps(recv_vol) {
        return Err(format!("{jname}: the socket cut made no change to {} (the cutter missed it) - nothing was changed. Move the joint onto the part", recv_p.name));
    }
    if (!geo.male.is_empty() || !geo.host_cut.is_empty()) && (host_new.volume() - host_vol).abs() <= eps(host_vol) {
        return Err(format!("{jname}: the hardware made no change to {} - nothing was changed", host_p.name));
    }
    if !geo.male.is_empty() && host_new.decompose().len() > host_shells {
        return Err(format!("{jname}: the hardware would float free of {} instead of joining it - nothing was changed. Move the joint onto the part", host_p.name));
    }
    let tris_after = [host_p.tris.len(), recv_p.tris.len()];
    let (host_name, recv_name) = (host_p.name.clone(), recv_p.name.clone());
    m.parts[hi] = host_p;
    m.parts[ri] = recv_p;
    // a shoulder / hip socket is cut into every core piece it reaches (a torso split front / back)
    let mut also = Vec::new();
    if spot.on_seam() && !geo.recv_cut.is_empty() {
        let cut = place(&geo.recv_cut);
        if let Some(cb) = cut.bounding_box() {
            let (clo, chi) = (cb.min(), cb.max());
            for k in 0..m.parts.len() {
                let q = &m.parts[k];
                if k == hi || k == ri || q.name.starts_with("HW ") || is_head(&q.name) || assign.get(&q.name) != Some(&Asm::Core) {
                    continue;
                }
                let (lo, hi_b) = q.bounds();
                if !(0..3).all(|a| lo[a] as f64 <= chi[a] && clo[a] <= hi_b[a] as f64) {
                    continue;
                }
                let Some(qm) = solid_of(q) else { continue };
                let before = qm.volume();
                let after = qm.difference(&cut);
                if after.is_empty() || before - after.volume() <= eps(before) {
                    continue;
                }
                let mut np = part_of(&after, q, &q.name);
                np.color = q.color;
                np.pose = q.pose;
                if (Model { name: String::new(), parts: vec![np.clone()] }).manifold_report().is_watertight() {
                    also.push(np.name.clone());
                    m.parts[k] = np;
                }
            }
        }
    }
    // separate hardware, each its own closed part
    let mut hw_names = Vec::new();
    for (label, s) in &geo.hardware {
        let w = place(s);
        if w.is_empty() {
            return Err(format!("{jname}: the {label} came out empty"));
        }
        let like = Part::new("hw", [205, 196, 170]);
        let base = format!("HW {} {label}{}", spot.label(), job.asm.suffix());
        let mut name = base.clone();
        let mut k = 2;
        while m.parts.iter().any(|p| p.name == name) {
            name = format!("{base} {k}");
            k += 1;
        }
        let mut hp = part_of(&w, &like, &name);
        hp.color = [205, 196, 170];
        hp.parent = Some(ri);
        hp.pivot = job.pivot;
        let r = Model { name: String::new(), parts: vec![hp.clone()] }.manifold_report();
        if !r.is_watertight() {
            return Err(format!("{jname}: the {label} isn't watertight ({})", r.summary()));
        }
        new_assign.push((name.clone(), job.asm));
        hw_names.push(name);
        m.parts.push(hp);
    }
    let note = format!(
        "{jname}: {} cut{split_note} - {host_name} {}->{} tris, {recv_name} {}->{} tris{}{}, all watertight",
        card.title,
        tris_before[0],
        tris_after[0],
        tris_before[1],
        tris_after[1],
        if hw_names.is_empty() { String::new() } else { format!(", + {}", hw_names.join(", ")) },
        if also.is_empty() { String::new() } else { format!(", socket also cut into {}", also.join(", ")) }
    );
    let rec = JointRec { job: job.clone(), name: jname, host: host_name, recv: recv_name, hardware: hw_names, tris: [(tris_before[0], tris_after[0]), (tris_before[1], tris_after[1])] };
    Ok(ApplyOut { model: m, assign: new_assign, rec, note })
}

#[cfg(not(feature = "manifold"))]
pub fn apply_joint(_model: &Model, _assign: &HashMap<String, Asm>, _job: &JointJob) -> Result<ApplyOut, String> {
    Err("Apply Boolean Cut needs the Manifold kernel (build with the default features).".into())
}

/// One joint built by the joint library's Silurian builder (`engine::joints::build_joints`), between
/// the two pieces already chosen (split / existing cut / socket seam). Its clearances follow the
/// window's radial slider (scaled from the library's own fixed print clearances), and the result
/// is held to the same proof as every other joint: the builder must report success, the pieces must
/// change volume, everything must be watertight, and the head above the chin must be untouched.
#[cfg(feature = "manifold")]
#[allow(clippy::too_many_arguments)]
fn library_joint(mut m: Model, mut new_assign: Vec<(String, Asm)>, parent_i: usize, child_i: usize, job: &JointJob, card: &Card, region: crate::anatomy::Region, jname: &str, orig: &Model) -> Result<ApplyOut, String> {
    use crate::engine::joints::silurian;
    // the library reads its parameters globally: one library build at a time (worker threads only)
    static LIB: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LIB.lock().unwrap_or_else(|e| e.into_inner());
    let saved = silurian::params();
    let mut p = saved;
    p.enabled = true;
    let k = (job.clear.radial / card.radial.max(0.01)).clamp(0.3, 4.0);
    p.hub_clr *= k;
    p.ankle_clr *= k;
    p.collar_clr *= k;
    p.size_scale = job.scale.clamp(0.3, 3.0);
    // the insert pin: smaller than the library's standard one if the user asked (the joint itself
    // keeps its size)
    p.pin_override = if job.clear.pin_d < 1.5 - 1e-3 { job.clear.pin_d } else { 0.0 };
    p.pin_clr = job.clear.pin;
    match card.id {
        "lib_shoulder_hub" => p.shoulder_mode = 1,
        "lib_shoulder_ball" => p.shoulder_mode = 0,
        "lib_neck_collar" => p.neck_mode = 0,
        "lib_wrist_peg" => p.wrist_mode = 0,
        "lib_ankle_peg" | "lib_bicep_peg" => p.ankle_peg = true,
        _ => {}
    }
    silurian::set_params(p);
    let side = if job.asm.side() > 0.0 { 1 } else if job.asm.side() < 0.0 { -1 } else { 0 };
    let axis = normalize(crate::gizmo3d::rot(&job.orient, job.axis));
    let mut sug = crate::anatomy::Suggestion::new(region, side, job.pivot, axis, 2.0 * job.r, "part window");
    // the hinge pin follows the gizmo's turn too
    let xf = joint_frame(job, card).x;
    let x0 = sug.hinge_axis();
    sug.hinge_deg = dot(cross(x0, xf), axis).atan2(dot(x0, xf)).to_degrees();
    sug.parts = Some((m.parts[parent_i].name.clone(), m.parts[child_i].name.clone()));
    sug.kind = match card.fam {
        Fam::Knee3 | Fam::Hinge => crate::settings::JointKind::Hinge,
        Fam::SwivelHinge => crate::settings::JointKind::SwivelHinge,
        Fam::Ball { .. } | Fam::DoubleBall => crate::settings::JointKind::Ball,
        Fam::Swivel { .. } => crate::settings::JointKind::Peg,
    };
    let mut st = crate::settings::PrintSettings::resin();
    st.swivel = job.clear.radial;
    st.hinge = job.clear.radial;
    let n_before = m.parts.len();
    let vol_before = [volume(&m.parts[parent_i]), volume(&m.parts[child_i])];
    let tris_before = [m.parts[parent_i].tris.len(), m.parts[child_i].tris.len()];
    let (mut out, reports) = crate::engine::joints::build_joints(&m, &[sug], &st, false);
    silurian::set_params(saved);
    let r = reports.into_iter().next().ok_or_else(|| format!("{jname}: the library returned nothing"))?;
    if !r.ok {
        return Err(format!("{jname}: {} (library) not built - {}", card.title, r.note));
    }
    let changed = [shape_changed_vol(vol_before[0], volume(&out.parts[parent_i])), shape_changed_vol(vol_before[1], volume(&out.parts[child_i]))];
    if !changed[0] && !changed[1] {
        return Err(format!("{jname}: the library reported the joint but neither piece changed shape - nothing was changed"));
    }
    for p in &out.parts {
        let rep = Model { name: String::new(), parts: vec![p.clone()] }.manifold_report();
        if !rep.is_watertight() {
            return Err(format!("{jname}: {} came out of the library build not watertight ({}) - nothing was changed", p.name, rep.summary()));
        }
    }
    // Head Protection Lock: nothing above the chin may move
    let chin = job.chin_y;
    let key = |q: &V3| [(q[0] * 1e3).round() as i64, (q[1] * 1e3).round() as i64, (q[2] * 1e3).round() as i64];
    for (a, b) in orig.parts.iter().zip(out.parts.iter()).filter(|(a, _)| is_head(&a.name)) {
        let above = |p: &Part| p.positions.iter().filter(|q| q[1] > chin).map(key).collect::<std::collections::HashSet<_>>();
        if above(a) != above(b) {
            return Err(format!("{jname}: Head Protection Lock - the library joint would change the head above the chin; nothing was changed"));
        }
    }
    // the library's separate pieces (block, hub, ball) are named as joint hardware of this window
    let mut hw = Vec::new();
    for k in n_before..out.parts.len() {
        let base = out.parts[k].name.clone();
        let tail = base.rsplit(' ').next().unwrap_or("Part").to_string();
        let label = r.design;
        let mut name = format!("HW {} {label}{}", card.spot.label(), job.asm.suffix());
        let mut n = 2;
        while out.parts.iter().any(|p| p.name == name) {
            name = format!("HW {} {label} {tail} {n}{}", card.spot.label(), job.asm.suffix());
            n += 1;
        }
        out.parts[k].name = name.clone();
        new_assign.push((name.clone(), job.asm));
        hw.push(name);
    }
    let (pn, cn) = (out.parts[parent_i].name.clone(), out.parts[child_i].name.clone());
    let tris_after = [out.parts[parent_i].tris.len(), out.parts[child_i].tris.len()];
    let (host, recv) = if r.host == pn { ((pn.clone(), tris_before[0], tris_after[0]), (cn.clone(), tris_before[1], tris_after[1])) } else { ((cn.clone(), tris_before[1], tris_after[1]), (pn.clone(), tris_before[0], tris_after[0])) };
    let note = format!(
        "{jname}: {} (library) - {} {}->{} tris, {} {}->{} tris{}, all watertight. {}",
        r.design,
        host.0,
        host.1,
        host.2,
        recv.0,
        recv.1,
        recv.2,
        if hw.is_empty() { String::new() } else { format!(", + {}", hw.join(", ")) },
        r.note
    );
    m = out;
    let rec = JointRec { job: job.clone(), name: jname.to_string(), host: host.0, recv: recv.0, hardware: hw, tris: [(host.1, host.2), (recv.1, recv.2)] };
    Ok(ApplyOut { model: m, assign: new_assign, rec, note })
}

#[cfg(feature = "manifold")]
fn shape_changed_vol(a: f64, b: f64) -> bool {
    (a - b).abs() > (1e-3f64).max(a.abs() * 1e-7)
}

/// The curved Silurian hip cut on one part (see `curved_hip_take`): (body, leg), both closed.
#[cfg(feature = "manifold")]
#[allow(clippy::too_many_arguments)]
pub fn curved_hip_cut(part: &Part, side: f32, cx: f32, crotch: f32, fit: HipFit, lo: V3, hi: V3) -> Option<(Part, Part)> {
    let solid = merged(&solid_of(part)?);
    let near = [fit.centre[0], crotch - 0.03 * (hi[1] - lo[1]), fit.centre[2]];
    let (rest, leg) = curved_hip_take(&solid, side, cx, crotch, fit, lo, hi, near)?;
    Some((part_of(&rest, part, &part.name), part_of(&leg, part, &part.name)))
}

/// Cut `part` exactly along the plane through `p` facing `n`: the piece on the `n` side nearest
/// `p` (with whatever touches it) comes off; everything else stays. Both closed. (body, piece)
#[cfg(feature = "manifold")]
pub fn plane_take(part: &Part, p: V3, n: V3) -> Option<(Part, Part)> {
    let solid = solid_of(part)?;
    let (rest, piece) = split_take(&merged(&solid), p, n, p)?;
    let body = part_of(&rest, part, &part.name);
    let child = part_of(&piece, part, &part.name);
    (!body.tris.is_empty() && !child.tris.is_empty()).then_some((body, child))
}

/// The name of the piece that comes off at a cut spot ("Neck" when the head is already its own
/// piece, so the head itself is never what gets cut).
pub fn cut_child_label(model: &Model, spot: Spot) -> &'static str {
    if spot == Spot::Neck && model.parts.iter().any(|p| is_head(&p.name)) {
        "Neck"
    } else {
        spot.child_label()
    }
}

/// Split part `pi` with a capped, watertight plane cut. The piece on the `axis` side touching the
/// pivot (plus whatever touches it) becomes a new part called `child`; the rest stays as part `pi`
/// (renamed to `parent_name` if given). Returns the new part's index.
#[cfg(feature = "manifold")]
fn split_piece(m: &mut Model, pi: usize, pivot: V3, axis: V3, child: &str, parent_name: Option<&str>) -> Result<usize, String> {
    let piece = m.parts[pi].clone();
    if is_head(&piece.name) {
        return Err("Head Protection Lock - the head is never split".into());
    }
    let solid = solid_of(&piece).ok_or_else(|| format!("{} has holes that couldn't be repaired", piece.name))?;
    let z = normalize(axis);
    let (a, b) = solid.split_by_plane([z[0] as f64, z[1] as f64, z[2] as f64], dot(z, pivot) as f64);
    if a.is_empty() || b.is_empty() {
        return Err(format!("the plane doesn't cross {} - move it onto the part", piece.name));
    }
    let (plus, minus) = if plus_side(&a, pivot, z) >= plus_side(&b, pivot, z) { (a, b) } else { (b, a) };
    let mut pieces = plus.decompose();
    let best = nearest_piece(&pieces, pivot).ok_or("split failed")?;
    let first = pieces.remove(best);
    let (child_m, pieces) = gather_touching(first, pieces);
    let mut rest = vec![minus];
    rest.extend(pieces);
    let parent_m = M::batch_union(&rest);
    let mut parent = part_of(&parent_m, &piece, parent_name.unwrap_or(&piece.name));
    parent.pose = piece.pose;
    let mut name = child.to_string();
    let mut k = 2;
    while m.parts.iter().any(|p| p.name == name) {
        name = format!("{child} {k}");
        k += 1;
    }
    let mut c = part_of(&child_m, &piece, &name);
    let tint = |v: u8| v.saturating_add(28);
    c.color = [tint(piece.color[0]), tint(piece.color[1]), piece.color[2]];
    c.pivot = pivot;
    c.parent = Some(pi);
    for p in [&parent, &c] {
        let r = Model { name: String::new(), parts: vec![p.clone()] }.manifold_report();
        if p.tris.is_empty() || !r.is_watertight() {
            return Err(format!("{} came out of the cut not watertight ({})", p.name, r.summary()));
        }
    }
    let new_i = m.parts.len();
    for p in m.parts.iter_mut() {
        if p.parent == Some(pi) && dot(sub(p.pivot, pivot), z) > 0.0 {
            p.parent = Some(new_i);
        }
    }
    m.parts[pi] = parent;
    m.parts.push(c);
    Ok(new_i)
}

/// A finished segment cut: (new model, new part names, note, parent name, child name).
pub type CutOut = (Model, Vec<(String, Asm)>, String, String, String);

/// Cut an assembly into segments at a spot (elbow, wrist, knee, neck below the chin, waist...):
/// a plain capped plane cut, no hardware. The whole-limb piece is renamed after its top segment
/// (Upper Arm / Thigh) the first time it is cut.
#[cfg(feature = "manifold")]
pub fn plane_cut(model: &Model, assign: &HashMap<String, Asm>, asm: Asm, spot: Spot, pivot: V3, axis: V3) -> Result<CutOut, String> {
    let label = format!("{} cut{}", spot.label(), asm.suffix());
    if spot.on_seam() {
        return Err(format!("{label}: the shoulder / hip was already cut when the figure was split"));
    }
    let chin = chin_y(model);
    if asm == Asm::Core && pivot[1] > chin {
        return Err(format!("{label}: Head Protection Lock - the cut must stay below the chin line ({chin:.1} mm)"));
    }
    let (pi, _, _) = pick_parts(model, assign, asm, spot, pivot).ok_or_else(|| format!("{label}: no piece to cut"))?;
    let pi = if spot == Spot::Neck {
        // the neck cut goes through the torso piece under a separate head
        let body: Vec<usize> = (0..model.parts.len()).filter(|&i| assign.get(&model.parts[i].name) == Some(&asm) && !is_head(&model.parts[i].name) && !model.parts[i].name.starts_with("HW ")).collect();
        body.into_iter().min_by(|&a, &b| min_dist(&model.parts[a].positions, pivot).partial_cmp(&min_dist(&model.parts[b].positions, pivot)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(pi)
    } else {
        pi
    };
    if min_dist(&model.parts[pi].positions, pivot) > 25.0 && section(&[&model.parts[pi]], pivot, axis, 25.0).is_none() {
        return Err(format!("{label}: the cut plane isn't on {} - click the part to place it", model.parts[pi].name));
    }
    let old = model.parts[pi].name.clone();
    let rename = if old == asm.piece() {
        match asm {
            Asm::LeftArm | Asm::RightArm => Some(format!("Upper Arm{}", asm.suffix())),
            Asm::LeftLeg | Asm::RightLeg => Some(format!("Thigh{}", asm.suffix())),
            Asm::Core if spot == Spot::Waist => Some("Torso".to_string()),
            Asm::Core => None,
        }
    } else {
        None
    };
    let mut m = model.clone();
    let child = format!("{}{}", cut_child_label(model, spot), asm.suffix());
    let tris = model.parts[pi].tris.len();
    let ci = split_piece(&mut m, pi, pivot, axis, &child, rename.as_deref()).map_err(|e| format!("{label}: {e}"))?;
    let (pn, cn) = (m.parts[pi].name.clone(), m.parts[ci].name.clone());
    if (volume(&m.parts[pi]) + volume(&m.parts[ci]) - volume(&model.parts[pi])).abs() > volume(&model.parts[pi]).abs() * 0.01 + 1.0 {
        return Err(format!("{label}: the two halves don't add up to the piece - nothing was changed"));
    }
    let note = format!("{label}: {old} ({tris} tris) -> {pn} ({} tris) + {cn} ({} tris), both watertight", m.parts[pi].tris.len(), m.parts[ci].tris.len());
    let mut assign_new = vec![(cn.clone(), asm)];
    if pn != old {
        assign_new.push((pn.clone(), asm));
    }
    Ok((m, assign_new, note, pn, cn))
}

#[cfg(not(feature = "manifold"))]
pub fn plane_cut(_model: &Model, _assign: &HashMap<String, Asm>, _asm: Asm, _spot: Spot, _pivot: V3, _axis: V3) -> Result<CutOut, String> {
    Err("Cutting needs the Manifold kernel (build with the default features).".into())
}

/// The segment cuts each window offers, top to bottom.
pub fn cut_spots(a: Asm) -> &'static [Spot] {
    match a {
        Asm::Core => &[Spot::Neck, Spot::Waist],
        Asm::LeftArm | Asm::RightArm => &[Spot::Elbow, Spot::Wrist, Spot::Bicep],
        Asm::LeftLeg | Asm::RightLeg => &[Spot::Knee, Spot::Ankle],
    }
}

/// The joint spots each window offers (seam joints join the limb to the core window's piece).
pub fn joint_spots(a: Asm) -> &'static [Spot] {
    match a {
        Asm::Core => &[Spot::Neck, Spot::Waist],
        Asm::LeftArm | Asm::RightArm => &[Spot::Shoulder, Spot::Bicep, Spot::Elbow, Spot::Wrist],
        Asm::LeftLeg | Asm::RightLeg => &[Spot::Hip, Spot::Knee, Spot::Ankle],
    }
}

/// The same joint on the other side of the body, mirrored about the mid-line `mid_x`.
pub fn mirror_about(job: &JointJob, mid_x: f32) -> Option<JointJob> {
    let asm = job.asm.mirror()?;
    let mut j = job.clone();
    j.asm = asm;
    j.pivot[0] = 2.0 * mid_x - job.pivot[0];
    j.axis[0] = -job.axis[0];
    // a mirror flips handedness: yaw and roll turn the other way, and so does the gizmo's turn
    j.rot = [job.rot[0], -job.rot[1], -job.rot[2]];
    let s = [-1.0f32, 1.0, 1.0];
    for c in 0..3 {
        for r in 0..3 {
            j.orient[c][r] = s[r] * s[c] * job.orient[c][r];
        }
    }
    Some(j)
}

// ------------------------------------------------------------------ automatic placement

fn asm_parts<'a>(model: &'a Model, assign: &HashMap<String, Asm>, asm: Asm) -> Vec<&'a Part> {
    model.parts.iter().filter(|p| assign.get(&p.name) == Some(&asm) && !p.name.starts_with("HW ")).collect()
}

/// Where a spot's joint goes by default on an assembly: (pivot, parent->child axis, section radius).
pub fn auto_place(model: &Model, assign: &HashMap<String, Asm>, seams: &[Seam], asm: Asm, spot: Spot) -> Option<(V3, V3, f32)> {
    let parts = asm_parts(model, assign, asm);
    if parts.is_empty() {
        return None;
    }
    if spot.on_seam() {
        let s = seams.iter().find(|s| s.asm == asm)?;
        // the joint goes where the limb actually meets the core (an integrated ball must stick out
        // of the arm into the body), when the core's pieces are known
        let core = asm_parts(model, assign, Asm::Core).into_iter().filter(|p| !is_head(&p.name)).collect::<Vec<_>>();
        // a curved (Silurian) hip: the joint sits at the hip centre inside the thigh's rounded top
        if s.curved {
            let r = section(&parts, add(s.point, scale(s.normal, 1.0)), s.normal, 25.0).map(|x| x.1).unwrap_or(4.0);
            return Some((s.point, s.normal, r));
        }
        let at = if core.is_empty() { s.point } else { contact_point(&parts, &core, s.point).unwrap_or(s.point) };
        let inside = add(at, scale(s.normal, 0.8));
        let r = section(&parts, inside, s.normal, 25.0).map(|x| x.1).unwrap_or(4.0);
        return Some((at, s.normal, r));
    }
    if asm == Asm::Core {
        let (lo, hi) = parts.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(mut lo, mut hi), p| {
            let (a, b) = p.bounds();
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
            (lo, hi)
        });
        let h = hi[1] - lo[1];
        let c = scale(add(lo, hi), 0.5);
        let (y, axis) = match spot {
            Spot::Neck => match parts.iter().find(|p| is_head(&p.name)) {
                Some(head) => (head.bounds().0[1] + 0.3, [0.0, 1.0, 0.0]),
                None => (lo[1] + h * 0.866, [0.0, 1.0, 0.0]),
            },
            _ => (lo[1] + h * 0.59, [0.0, -1.0, 0.0]),
        };
        let body: Vec<&Part> = parts.iter().copied().filter(|p| !is_head(&p.name)).collect();
        let probe = [c[0], y - if spot == Spot::Neck { 1.2 } else { 0.0 }, c[2]];
        let (centre, r_in, _) = section(&body, probe, axis, 30.0)?;
        return Some(([centre[0], y, centre[2]], axis, r_in));
    }
    let seam = seams.iter().find(|s| s.asm == asm)?;
    // the tip: the point of the limb farthest from its seam
    let tip = parts.iter().flat_map(|p| p.positions.iter()).copied().max_by(|a, b| length(sub(*a, seam.point)).partial_cmp(&length(sub(*b, seam.point))).unwrap_or(std::cmp::Ordering::Equal))?;
    let guess = lerp(seam.point, tip, spot.along());
    let dir = normalize(sub(tip, seam.point));
    // the straight seam-to-tip line can run outside the limb (a foot pointing forward): start from
    // the middle of the limb's own cross-section on that plane
    let mut pts = Vec::new();
    for p in &parts {
        plane_points(p, guess, dir, 20.0, &mut pts);
    }
    let guess = if pts.len() >= 6 { scale(pts.iter().fold([0.0; 3], |s, q| add(s, *q)), 1.0 / pts.len() as f32) } else { guess };
    let (c0, _, _) = section(&parts, guess, dir, 25.0)?;
    let axis = best_axis(&parts, c0, dir, 25.0);
    let axis = if dot(axis, dir) < 0.0 { scale(axis, -1.0) } else { axis };
    let (c1, r_in, _) = section(&parts, c0, axis, 25.0)?;
    Some((c1, axis, r_in))
}

/// Where two sets of parts meet near `near`: the middle of the limb's points that lie within
/// 0.5 mm of the core's (a shared cut face, or where overlapping shapes cross), else halfway along
/// the closest pair. Sampled, so it stays quick on dense meshes.
pub fn contact_point(limb: &[&Part], core: &[&Part], near: V3) -> Option<V3> {
    let reach = 30.0;
    let pick = |ps: &[&Part], cap: usize| -> Vec<V3> {
        let all: Vec<V3> = ps.iter().flat_map(|p| p.positions.iter().copied()).filter(|q| length(sub(*q, near)) <= reach).collect();
        let step = (all.len() / cap).max(1);
        all.into_iter().step_by(step).collect()
    };
    let (a, b) = (pick(limb, 1500), pick(core, 8000));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let mut sum = [0.0f32; 3];
    let mut n = 0usize;
    let mut best = (f32::MAX, near);
    for p in &a {
        let (d, q) = b.iter().map(|q| (length(sub(*p, *q)), *q)).fold((f32::MAX, *p), |m, x| if x.0 < m.0 { x } else { m });
        if d <= 0.5 {
            sum = add(sum, *p);
            n += 1;
        }
        if d < best.0 {
            best = (d, lerp(*p, q, 0.5));
        }
    }
    if n >= 3 {
        Some(scale(sum, 1.0 / n as f32))
    } else {
        (best.0 < 6.0).then_some(best.1)
    }
}

/// Snap a click: the ray's entry and exit through the clicked piece give a point inside it; the
/// limb axis and the section centre follow. Returns (pivot, parent->child axis, section radius).
pub fn snap_click(model: &Model, assign: &HashMap<String, Asm>, seams: &[Seam], asm: Asm, hits: &[(f32, usize)], o: V3, d: V3) -> Option<(V3, V3, f32)> {
    let &(t0, pi) = hits.first()?;
    let t1 = hits.iter().skip(1).find(|h| h.1 == pi).map(|h| h.0).unwrap_or(t0 + 2.0);
    let inside = add(o, scale(d, (t0 + t1) * 0.5));
    let parts = asm_parts(model, assign, asm);
    let root = if asm == Asm::Core {
        let (lo, hi) = model.bounds();
        [(lo[0] + hi[0]) * 0.5, lo[1] + (hi[1] - lo[1]) * 0.72, (lo[2] + hi[2]) * 0.5]
    } else {
        seams.iter().find(|s| s.asm == asm).map(|s| s.point)?
    };
    let guess = if asm == Asm::Core { [0.0, if inside[1] > root[1] { 1.0 } else { -1.0 }, 0.0] } else { normalize(sub(inside, root)) };
    let guess = if length(guess) < 0.5 { [0.0, -1.0, 0.0] } else { guess };
    let axis = if asm == Asm::Core { guess } else { best_axis(&parts, inside, guess, 25.0) };
    let axis = if dot(axis, sub(inside, root)) < 0.0 { scale(axis, -1.0) } else { axis };
    let (c, r_in, _) = section(&parts, inside, axis, 25.0).unwrap_or((inside, 3.0, 3.0));
    Some((c, axis, r_in))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wt(p: &Part) -> bool {
        Model { name: String::new(), parts: vec![p.clone()] }.manifold_report().is_watertight()
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn stage1_groups_the_test_figure_into_five_watertight_assemblies() {
        let m = test_figure();
        let out = stage1(&m, &[]).expect("stage 1");
        for a in Asm::ALL {
            assert!(out.model.parts.iter().any(|p| p.name == a.piece()), "{} missing", a.piece());
        }
        for p in &out.model.parts {
            assert!(wt(p), "{} watertight", p.name);
            assert!(out.assign.contains_key(&p.name));
        }
        // the head is kept exactly as it was
        let head = out.model.parts.iter().find(|p| p.name == "Head").unwrap();
        let orig = m.parts.iter().find(|p| p.name == "Head").unwrap();
        assert_eq!(head.positions, orig.positions);
        assert_eq!(out.seams.len(), 4);
        // assembled, the limbs no longer sink into the core
        let core: Vec<Part> = out.model.parts.iter().filter(|p| p.name == "Core_Assembly").cloned().collect();
        let arm: Vec<Part> = out.model.parts.iter().filter(|p| p.name == "Left_Arm").cloned().collect();
        assert!(interference(&arm, &core) < 0.05, "overlap {}", interference(&arm, &core));
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn stage1_cuts_a_one_piece_figure_into_five_pieces() {
        let m = test_figure();
        let mut ms = Vec::new();
        for p in &m.parts {
            ms.extend(merged(&solid_of(p).unwrap()).decompose());
        }
        let one = part_of(&M::batch_union(&ms), &m.parts[0], "Figure");
        let model = Model { name: "one".into(), parts: vec![one] };
        let out = stage1(&model, &[]).expect("stage 1 one piece");
        assert_eq!(out.model.parts.len(), 5, "{:?}", out.model.parts.iter().map(|p| &p.name).collect::<Vec<_>>());
        for p in &out.model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
        // the arms keep their hands and the legs their feet
        let la = out.model.parts.iter().find(|p| p.name == "Left_Arm").unwrap();
        assert!(la.bounds().0[1] < 56.0, "hand on the arm: {:?}", la.bounds());
        // the arm carries no leg: nothing of it near the thigh (x < 12) or below the hand
        assert!(la.bounds().0[0] > 12.0 && la.bounds().0[1] > 45.0, "the arm is only the arm: {:?}", la.bounds());
        // no bits of leg left on the pelvis: below the hip joints only the crotch between the legs stays
        let core = out.model.parts.iter().find(|p| p.name == "Core_Assembly").unwrap();
        let stray: Vec<&V3> = core.positions.iter().filter(|q| q[1] < 68.0 && q[0].abs() > 2.5).collect();
        assert!(stray.is_empty(), "{} core points of leg left under the hips, e.g. {:?}", stray.len(), stray.first());
        assert!(core.bounds().0[1] > 62.0, "no leg stubs hanging below the pelvis: {:?}", core.bounds());
        let ll = out.model.parts.iter().find(|p| p.name == "Left_Leg").unwrap();
        assert!(ll.bounds().0[1] < 1.0 && ll.bounds().1[2] > 10.0, "foot on the leg: {:?}", ll.bounds());
        // Silurian-style hip: the leg's top is a curve rising well above the crotch (64 mm) round the
        // hip joint, which sits inside it, and the seam is the curved one
        assert!(ll.bounds().1[1] > 72.0, "rounded thigh top above the crotch: {:?}", ll.bounds());
        let seam = out.seams.iter().find(|s| s.asm == Asm::LeftLeg).unwrap();
        assert!(seam.curved && point_in(ll, seam.point), "the hip joint centre is inside the thigh's rounded top: {:?}", seam.point);
        // nothing of the other leg came with it
        assert!(ll.positions.iter().all(|q| q[0] > -0.5), "left leg stays left of the mid-line");
        // and the library's Silurian hip builds there
        let c = card("lib_hip_hub").unwrap();
        let (pivot, axis, r) = auto_place(&out.model, &out.assign, &out.seams, Asm::LeftLeg, Spot::Hip).unwrap();
        assert!(length(sub(pivot, seam.point)) < 1e-3);
        let job = JointJob { asm: Asm::LeftLeg, card: c.id, pivot, axis, rot: [0.0; 3], r: joint_r(r, 1.0), clear: Clear { radial: c.radial, ..Clear::default() }, cap: (1.1, 0.4), chin_y: 200.0, pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        let j = apply_joint(&out.model, &out.assign, &job).unwrap_or_else(|e| panic!("Silurian hip on the curved seam: {e}"));
        for p in &j.model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
    }

    fn point_in(p: &Part, q: V3) -> bool {
        // count crossings along a slightly skewed ray (never exactly along a row of mesh vertices)
        let q = add(q, [0.0, 0.0131, 0.0173]);
        let mut n = 0;
        for t in &p.tris {
            let v = [p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]];
            if ray_tri(q, normalize([1.0, 0.0123, 0.0071]), &v).is_some() {
                n += 1;
            }
        }
        n % 2 == 1
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn every_card_builds_a_ghost_and_a_verified_cut() {
        let m = test_figure();
        let s1 = stage1(&m, &[]).unwrap();
        for c in CARDS {
            let g = build_ghost(c, 4.5, &Clear::default(), 1.0, (1.1, 0.4));
            assert!(!g.male.is_empty(), "{} ghost has hardware", c.id);
            assert!(!g.cut_edges.is_empty(), "{} ghost has a cutter", c.id);
        }
        let mut model = s1.model.clone();
        let mut assign = s1.assign.clone();
        for (asm, id) in [(Asm::LeftArm, "elbow_silurian"), (Asm::LeftArm, "wrist_swivel"), (Asm::LeftArm, "sh_slotted_ball"), (Asm::LeftLeg, "knee_3stage"), (Asm::LeftLeg, "hip_clevis"), (Asm::Core, "neck_collar"), (Asm::RightArm, "lib_elbow_block"), (Asm::RightArm, "lib_wrist_peg"), (Asm::RightLeg, "lib_knee_block"), (Asm::RightLeg, "lib_ankle_peg"), (Asm::RightLeg, "lib_hip_hub")] {
            let c = card(id).unwrap();
            let (pivot, axis, r) = auto_place(&model, &assign, &s1.seams, asm, c.spot).unwrap_or_else(|| panic!("{id} auto place"));
            let job = JointJob { asm, card: id, pivot, axis, rot: [0.0; 3], r: joint_r(r, 1.0), clear: Clear { radial: c.radial, ..Clear::default() }, cap: (1.1, 0.4), chin_y: chin_y(&model), pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
            let before = model.tri_count();
            let out = apply_joint(&model, &assign, &job).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_ne!(out.model.tri_count(), before, "{id} changed the triangles");
            for p in &out.model.parts {
                assert!(wt(p), "{id}: {} watertight", p.name);
            }
            for (n, a) in &out.assign {
                assign.insert(n.clone(), *a);
            }
            model = out.model;
        }
        assert!(model.parts.iter().any(|p| p.name == "Forearm L"));
        assert!(model.parts.iter().any(|p| p.name.starts_with("HW ") && p.name.contains("Knee Block")));
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn segments_cut_then_jointed_between_them() {
        let s1 = stage1(&test_figure(), &[]).unwrap();
        // the left arm alone, as its own window holds it
        let mut model = Model { name: "Left Arm".into(), parts: s1.model.parts.iter().filter(|p| s1.assign.get(&p.name) == Some(&Asm::LeftArm)).cloned().collect() };
        let mut assign: HashMap<String, Asm> = model.parts.iter().map(|p| (p.name.clone(), Asm::LeftArm)).collect();
        let mut cuts = Vec::new();
        for spot in [Spot::Elbow, Spot::Wrist] {
            let (pivot, axis, _) = auto_place(&model, &assign, &s1.seams, Asm::LeftArm, spot).unwrap();
            let (m, a, note, pn, cn) = plane_cut(&model, &assign, Asm::LeftArm, spot, pivot, axis).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(m.parts.len(), model.parts.len() + 1, "{note}");
            for (n, x) in a {
                assign.insert(n, x);
            }
            cuts.push((spot, pivot, axis, pn, cn));
            model = m;
        }
        let names: Vec<&str> = model.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"Upper Arm L") && names.contains(&"Forearm L") && names.contains(&"Hand L"), "{names:?}");
        for p in &model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
        // the elbow joint goes between the two segments already cut (no new piece)
        let (_, pivot, axis, pn, cn) = cuts[0].clone();
        let c = card("elbow_silurian").unwrap();
        let job = JointJob { asm: Asm::LeftArm, card: c.id, pivot, axis, rot: [0.0; 3], r: 4.0, clear: Clear::default(), cap: (1.1, 0.4), chin_y: 200.0, pair: Some((pn, cn)), scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        let out = apply_joint(&model, &assign, &job).unwrap_or_else(|e| panic!("{e}"));
        let segs = out.model.parts.iter().filter(|p| !p.name.starts_with("HW ")).count();
        assert_eq!(segs, 3, "no extra slice");
        assert!(out.model.parts.iter().any(|p| p.name.starts_with("HW ")), "hub made");
        for p in &out.model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn integrated_shoulder_ball_is_on_the_arm_and_its_socket_in_both_torso_halves() {
        let s1 = stage1(&test_figure(), &[]).unwrap();
        // the torso split front / back first, so the socket has to reach both halves
        let (model, more, _) = clamshell(&s1.model, &s1.assign).unwrap();
        let mut assign = s1.assign.clone();
        for (n, a) in more {
            assign.insert(n, a);
        }
        let c = card("sh_slotted_ball").unwrap();
        assert!(c.host_child && c.default, "the shoulder ball belongs to the arm");
        let (pivot, axis, r) = auto_place(&model, &assign, &s1.seams, Asm::LeftArm, Spot::Shoulder).unwrap();
        let job = JointJob { asm: Asm::LeftArm, card: c.id, pivot, axis, rot: [0.0; 3], r: joint_r(r, 1.0), clear: Clear { radial: 0.15, ..Clear::default() }, cap: (1.1, 0.4), chin_y: chin_y(&model), pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        let out = apply_joint(&model, &assign, &job).unwrap_or_else(|e| panic!("{e}"));
        let vol = |m: &Model, n: &str| m.parts.iter().find(|p| p.name == n).map(volume).unwrap();
        assert!(vol(&out.model, "Left_Arm") > vol(&model, "Left_Arm") + 1.0, "the ball is fused onto the arm");
        assert_eq!(out.rec.host, "Left_Arm");
        let front = vol(&model, "Torso_Front") - vol(&out.model, "Torso_Front");
        let back = vol(&model, "Torso_Back") - vol(&out.model, "Torso_Back");
        assert!(front > 0.05 && back > 0.05, "socket cut into both halves: {front} {back} ({})", out.note);
        assert!(out.rec.hardware.is_empty(), "nothing floating: {:?}", out.rec.hardware);
        for p in &out.model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn silurian_hip_scales_and_a_tilted_cut_takes_a_joint() {
        let s1 = stage1(&test_figure(), &[]).unwrap();
        let c = card("lib_hip_hub").unwrap();
        assert!(c.default && c.lib.is_some(), "the hip is the library's Silurian design");
        let (pivot, axis, r) = auto_place(&s1.model, &s1.assign, &s1.seams, Asm::LeftLeg, Spot::Hip).unwrap();
        let hip = |k: f32| {
            let job = JointJob { asm: Asm::LeftLeg, card: c.id, pivot, axis, rot: [0.0; 3], r: joint_r(r, k), clear: Clear { radial: c.radial, ..Clear::default() }, cap: (1.1, 0.4), chin_y: 200.0, pair: None, scale: k, orient: crate::gizmo3d::IDENTITY };
            apply_joint(&s1.model, &s1.assign, &job).unwrap_or_else(|e| panic!("hip at {k}: {e}"))
        };
        let (small, big) = (hip(1.0), hip(1.3));
        for out in [&small, &big] {
            for p in &out.model.parts {
                assert!(wt(p), "{} watertight", p.name);
            }
        }
        // the bigger joint removes more from the receiving piece
        let removed = |out: &ApplyOut| {
            let n = &out.rec.recv;
            volume(s1.model.parts.iter().find(|p| &p.name == n).unwrap()) - volume(out.model.parts.iter().find(|p| &p.name == n).unwrap())
        };
        assert!(removed(&big) > removed(&small) * 1.05, "scaled: {} vs {}", removed(&big), removed(&small));
        // a knee cut tilted 15 degrees, then the Silurian knee block on it
        let leg = Model { name: "leg".into(), parts: s1.model.parts.iter().filter(|p| s1.assign.get(&p.name) == Some(&Asm::LeftLeg)).cloned().collect() };
        let assign: HashMap<String, Asm> = leg.parts.iter().map(|p| (p.name.clone(), Asm::LeftLeg)).collect();
        let (kp, ka, _) = auto_place(&leg, &assign, &s1.seams, Asm::LeftLeg, Spot::Knee).unwrap();
        let (u, _) = (perpendicular(ka), 0);
        let tilted_axis = normalize(rotate_axis(ka, u, 15f32.to_radians()));
        let (m, a, _, pn, cn) = plane_cut(&leg, &assign, Asm::LeftLeg, Spot::Knee, kp, tilted_axis).unwrap_or_else(|e| panic!("{e}"));
        let mut assign = assign;
        for (n, x) in a {
            assign.insert(n, x);
        }
        let kc = card("lib_knee_block").unwrap();
        let job = JointJob { asm: Asm::LeftLeg, card: kc.id, pivot: kp, axis: tilted_axis, rot: [0.0; 3], r: 4.0, clear: Clear::default(), cap: (1.1, 0.4), chin_y: 200.0, pair: Some((pn, cn)), scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        let out = apply_joint(&m, &assign, &job).unwrap_or_else(|e| panic!("knee on tilted cut: {e}"));
        for p in &out.model.parts {
            assert!(wt(p), "{} watertight", p.name);
        }
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn a_joint_turned_by_the_gizmo_still_builds_watertight() {
        let s1 = stage1(&test_figure(), &[]).unwrap();
        for id in ["lib_elbow_block", "elbow_single"] {
            let c = card(id).unwrap();
            let (pivot, axis, r) = auto_place(&s1.model, &s1.assign, &s1.seams, Asm::LeftArm, Spot::Elbow).unwrap();
            let mut orient = crate::gizmo3d::IDENTITY;
            crate::gizmo3d::rotate_basis(&mut orient, [0.0, 0.0, 1.0], 25f32.to_radians());
            let job = JointJob { asm: Asm::LeftArm, card: c.id, pivot, axis, rot: [0.0; 3], r: joint_r(r, 1.1), clear: Clear::default(), cap: (1.1, 0.4), chin_y: 200.0, pair: None, scale: 1.1, orient };
            let out = apply_joint(&s1.model, &s1.assign, &job).unwrap_or_else(|e| panic!("{id}: {e}"));
            for p in &out.model.parts {
                assert!(wt(p), "{id}: {} watertight", p.name);
            }
            // the split follows the turned axis: the forearm's cut face is no longer level
            let fa = out.model.parts.iter().find(|p| p.name == "Forearm L").unwrap();
            let top = fa.positions.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
            let low_top = fa.positions.iter().filter(|q| q[1] > top - 6.0).map(|q| q[1]).fold(f32::MAX, f32::min);
            assert!(top - low_top > 0.5, "{id}: tilted cut face ({top} vs {low_top})");
        }
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn a_smaller_insert_pin_keeps_the_joint_and_a_steep_cut_angle_is_cut() {
        let s1 = stage1(&test_figure(), &[]).unwrap();
        let (pivot, axis, r) = auto_place(&s1.model, &s1.assign, &s1.seams, Asm::LeftArm, Spot::Elbow).unwrap();
        let build = |id: &'static str, pin: f32| {
            let job = JointJob { asm: Asm::LeftArm, card: id, pivot, axis, rot: [0.0; 3], r: joint_r(r, 1.0), clear: Clear { pin_d: pin, ..Clear::default() }, cap: (1.1, 0.4), chin_y: 200.0, pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
            apply_joint(&s1.model, &s1.assign, &job).unwrap_or_else(|e| panic!("{id} pin {pin}: {e}"))
        };
        // the library's Silurian elbow: same tongue and clevis, smaller pin
        let (big, small) = (build("lib_elbow_block", 1.5), build("lib_elbow_block", 0.8));
        assert!(small.note.contains("reduced to Ø0.80"), "{}", small.note);
        let size = |n: &str| n.split("Knee / Elbow Block:").nth(1).and_then(|t| t.split("hinge tongue").next()).map(|t| t.to_string());
        assert!(size(&big.note).is_some());
        assert_eq!(size(&big.note), size(&small.note), "the joint keeps its size");
        // an own design: the tongue's outline (bounding box) is unchanged
        let (b2, s2) = (build("elbow_single", 1.5), build("elbow_single", 0.8));
        let bb = |o: &ApplyOut| o.model.parts.iter().find(|p| p.name == o.rec.host).unwrap().bounds();
        let (x, y) = (bb(&b2), bb(&s2));
        for k in 0..3 {
            assert!((x.0[k] - y.0[k]).abs() < 1e-3 && (x.1[k] - y.1[k]).abs() < 1e-3, "joint outline unchanged: {x:?} {y:?}");
        }
        for o in [&big, &small, &b2, &s2] {
            for p in &o.model.parts {
                assert!(wt(p), "{} watertight", p.name);
            }
        }
        // a 50 degree cut is cut at 50 degrees
        let arm = Model { name: "arm".into(), parts: s1.model.parts.iter().filter(|p| s1.assign.get(&p.name) == Some(&Asm::LeftArm)).cloned().collect() };
        let assign: HashMap<String, Asm> = arm.parts.iter().map(|p| (p.name.clone(), Asm::LeftArm)).collect();
        let (cp, ca, cr) = auto_place(&arm, &assign, &s1.seams, Asm::LeftArm, Spot::Elbow).unwrap();
        let steep = normalize(rotate_axis(ca, [0.0, 0.0, 1.0], 50f32.to_radians()));
        let (m, _, _, _, cn) = plane_cut(&arm, &assign, Asm::LeftArm, Spot::Elbow, cp, steep).unwrap_or_else(|e| panic!("{e}"));
        let child = m.parts.iter().find(|p| p.name == cn).unwrap();
        // the child's cut face lies on the tilted plane: its points on the plane span well up and down
        let on_plane: Vec<&V3> = child.positions.iter().filter(|q| dot(sub(**q, cp), steep).abs() < 0.05).collect();
        let (lo, hi) = on_plane.iter().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[1]), b.max(q[1])));
        assert!(on_plane.len() > 6 && hi - lo > cr * 0.8, "tilted cut face spans {:.2} mm in height ({} points)", hi - lo, on_plane.len());
        assert!(wt(child));
    }

    #[cfg(feature = "manifold")]
    #[test]
    fn a_cut_that_misses_is_refused_not_reported() {
        let m = test_figure();
        let s1 = stage1(&m, &[]).unwrap();
        let job = JointJob { asm: Asm::LeftArm, card: "elbow_single", pivot: [80.0, 80.0, 0.0], axis: [0.0, -1.0, 0.0], rot: [0.0; 3], r: 4.0, clear: Clear::default(), cap: (1.1, 0.4), chin_y: 120.0, pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        assert!(apply_joint(&s1.model, &s1.assign, &job).is_err());
    }

    #[test]
    fn bvh_finds_entry_and_exit() {
        let m = test_figure();
        let xfs = crate::render::part_transforms(&m, 0.0);
        let b = Bvh::build(&m, &xfs, |_| true);
        let mut hits = Vec::new();
        // straight through the head, a little off its mesh lines
        b.hits([0.37, 128.9, 200.0], [0.0, 0.0, -1.0], &mut hits);
        assert!(hits.len() >= 2, "{hits:?}");
        let head = m.parts.iter().position(|p| p.name == "Head").unwrap();
        assert_eq!(hits[0].1, head);
        assert!((hits[0].0 - (200.0 - 10.08)).abs() < 0.6, "{:?}", hits[0]);
        assert!((hits[1].0 - (200.0 + 9.08)).abs() < 0.6, "{:?}", hits[1]);
    }

    #[test]
    fn mirrored_joint_swaps_side() {
        let j = JointJob { asm: Asm::LeftArm, card: "elbow_single", pivot: [22.0, 84.0, 0.0], axis: [0.1, -1.0, 0.0], rot: [5.0, 10.0, 15.0], r: 4.0, clear: Clear::default(), cap: (1.1, 0.4), chin_y: 120.0, pair: None, scale: 1.0, orient: crate::gizmo3d::IDENTITY };
        let k = mirror_about(&j, 0.0).unwrap();
        assert_eq!(k.asm, Asm::RightArm);
        assert_eq!(k.pivot[0], -22.0);
        assert_eq!(k.axis[0], -0.1);
    }
}

/// Torso clamshell: the core's torso piece split front / back (`Torso_Front` / `Torso_Back`), both
/// closed. Refused while the head is still part of that piece (Head Protection Lock).
#[cfg(feature = "manifold")]
pub fn clamshell(model: &Model, assign: &HashMap<String, Asm>) -> Result<(Model, Vec<(String, Asm)>, String), String> {
    let chin = chin_y(model);
    let core: Vec<usize> = (0..model.parts.len()).filter(|&i| assign.get(&model.parts[i].name) == Some(&Asm::Core) && !is_head(&model.parts[i].name) && !model.parts[i].name.starts_with("HW ")).collect();
    let ci = core.iter().copied().max_by_key(|&i| model.parts[i].tris.len()).ok_or("No torso piece on this page - run Cut Whole Limbs first.")?;
    let piece = &model.parts[ci];
    let (lo, hi) = piece.bounds();
    if hi[1] > chin + 0.5 && !model.parts.iter().any(|p| is_head(&p.name)) {
        return Err("Head Protection Lock: the head is still part of the torso piece. Apply the neck joint first so the head is its own piece, then split the torso.".into());
    }
    let solid = solid_of(piece).ok_or_else(|| format!("{} has holes that couldn't be repaired", piece.name))?;
    let cz = (lo[2] + hi[2]) * 0.5;
    let o = [0.0, 0.0, cz];
    let n = [0.0, 0.0, 1.0];
    let (a, b) = solid.split_by_plane([0.0, 0.0, 1.0], cz as f64);
    let (front, back) = if plus_side(&a, o, n) >= plus_side(&b, o, n) { (a, b) } else { (b, a) };
    if front.is_empty() || back.is_empty() {
        return Err("The clamshell plane missed the torso.".into());
    }
    let mut m = model.clone();
    let mut f = part_of(&front, piece, "Torso_Front");
    f.color = piece.color;
    let mut bk = part_of(&back, piece, "Torso_Back");
    bk.color = [piece.color[0].saturating_sub(18), piece.color[1].saturating_sub(18), piece.color[2].saturating_sub(10)];
    bk.parent = Some(ci);
    for p in [&f, &bk] {
        let r = Model { name: String::new(), parts: vec![p.clone()] }.manifold_report();
        if !r.is_watertight() {
            return Err(format!("{} isn't watertight after the split ({})", p.name, r.summary()));
        }
    }
    let note = format!("Torso clamshell: {} split into Torso_Front ({} tris) and Torso_Back ({} tris), both watertight", piece.name, f.tris.len(), bk.tris.len());
    m.parts[ci] = f;
    m.parts.push(bk);
    Ok((m, vec![("Torso_Front".into(), Asm::Core), ("Torso_Back".into(), Asm::Core)], note))
}

#[cfg(not(feature = "manifold"))]
pub fn clamshell(_model: &Model, _assign: &HashMap<String, Asm>) -> Result<(Model, Vec<(String, Asm)>, String), String> {
    Err("The clamshell split needs the Manifold kernel.".into())
}
