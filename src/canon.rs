//! da Vinci Engine & Anatomy Info System (offline, built in).
//!
//! A landmark table from Leonardo da Vinci's *Vitruvian Man* / 8-head canon and the joint-axis
//! geometry of *Gray's Anatomy*: where each landmark sits as a percentage of standing height,
//! measured up from the floor (0%) to the head top (100%). The same engine:
//!
//! * blends scanned joints towards their anatomical windows,
//! * draws the guide lines over the 3D view and reference pictures,
//! * reports target % / actual % / delta in mm for any selected cut or joint,
//! * snaps cuts and joints to the da Vinci ratio,
//! * guards the torso: flat horizontal cuts through the deltoid/acromion (78–85%) and improper
//!   waist cuts are blocked, and shoulder cuts are anchored as vertical / angled
//!   axillary-to-acromion arm-socket planes.
//!
//! Everything here is pure geometry and works without Blender or an internet connection.

#![allow(dead_code)]

use crate::anatomy::{Region, Suggestion};
use crate::mesh::*;
use crate::xform::{CutPlane, CutRole};

/// The ten landmarks requested for the da Vinci Anatomy Guide.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum DaVinciLandmark {
    HeadTop,
    ChinNeck,
    ShoulderPivot,
    DiaphragmCut,
    ElbowHinge,
    PelvicBeltline,
    HipBall,
    WristJoint,
    KneeHinge,
    AnkleRocker,
}

impl DaVinciLandmark {
    pub const ALL: [DaVinciLandmark; 10] = [
        DaVinciLandmark::HeadTop,
        DaVinciLandmark::ChinNeck,
        DaVinciLandmark::ShoulderPivot,
        DaVinciLandmark::DiaphragmCut,
        DaVinciLandmark::ElbowHinge,
        DaVinciLandmark::PelvicBeltline,
        DaVinciLandmark::HipBall,
        DaVinciLandmark::WristJoint,
        DaVinciLandmark::KneeHinge,
        DaVinciLandmark::AnkleRocker,
    ];

    /// Stable id used by the UI, the Blender bridge and tests.
    pub fn id(self) -> &'static str {
        match self {
            DaVinciLandmark::HeadTop => "head_top",
            DaVinciLandmark::ChinNeck => "chin_neck",
            DaVinciLandmark::ShoulderPivot => "shoulder_pivot",
            DaVinciLandmark::DiaphragmCut => "diaphragm_cut",
            DaVinciLandmark::ElbowHinge => "elbow_hinge",
            DaVinciLandmark::PelvicBeltline => "pelvic_beltline",
            DaVinciLandmark::HipBall => "hip_ball",
            DaVinciLandmark::WristJoint => "wrist_joint",
            DaVinciLandmark::KneeHinge => "knee_hinge",
            DaVinciLandmark::AnkleRocker => "ankle_rocker",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DaVinciLandmark::HeadTop => "Head Top",
            DaVinciLandmark::ChinNeck => "Chin / Neck Pivot (Atlanto-occipital)",
            DaVinciLandmark::ShoulderPivot => "Shoulder Pivot (Glenohumeral)",
            DaVinciLandmark::DiaphragmCut => "Lower Ribcage / Diaphragm Cut",
            DaVinciLandmark::ElbowHinge => "Elbow Hinge Axis",
            DaVinciLandmark::PelvicBeltline => "Pelvic / Waist Split (Iliac Crest / Beltline)",
            DaVinciLandmark::HipBall => "Hip Ball Center (Acetabular / Greater Trochanter)",
            DaVinciLandmark::WristJoint => "Wrist Joint Axis",
            DaVinciLandmark::KneeHinge => "Knee Hinge Axis (Tibiofemoral)",
            DaVinciLandmark::AnkleRocker => "Ankle Rocker Axis (Talocrural)",
        }
    }

    /// Short label for overlay lines and compact table rows.
    pub const fn short(self) -> &'static str {
        match self {
            DaVinciLandmark::HeadTop => "Head Top",
            DaVinciLandmark::ChinNeck => "Chin / Neck",
            DaVinciLandmark::ShoulderPivot => "Shoulder Pivot",
            DaVinciLandmark::DiaphragmCut => "Diaphragm Cut",
            DaVinciLandmark::ElbowHinge => "Elbow Hinge",
            DaVinciLandmark::PelvicBeltline => "Pelvic / Beltline",
            DaVinciLandmark::HipBall => "Hip Ball",
            DaVinciLandmark::WristJoint => "Wrist Joint",
            DaVinciLandmark::KneeHinge => "Knee Hinge",
            DaVinciLandmark::AnkleRocker => "Ankle Rocker",
        }
    }

    /// Anatomical placement note shown in the live guide and as hover help.
    pub const fn note(self) -> &'static str {
        match self {
            DaVinciLandmark::HeadTop => "Vertex of the skull; top of the 8-head canon (100%).",
            DaVinciLandmark::ChinNeck => "Atlanto-occipital joint at the chin / skull base, one head below the crown. Keep the head ball above the collar.",
            DaVinciLandmark::ShoulderPivot => "Glenohumeral ball, medial and slightly inferior to the acromion, inside the pectoral / armpit crease. Cut with a vertical or angled axillary-to-acromion arm-socket plane — never a flat horizontal slice through the deltoids.",
            DaVinciLandmark::DiaphragmCut => "Lower ribcage / diaphragm, under the pectorals and floating ribs. Use only for an explicit Diaphragm / Ab Crunch split — not straight through the mid-belly waist.",
            DaVinciLandmark::ElbowHinge => "Humeroulnar hinge axis, level with the navel / lower ribs.",
            DaVinciLandmark::PelvicBeltline => "Iliac crest / beltline. Separates the pelvis from the upper torso clamshell only when explicitly enabled; the torso front/back stays continuous otherwise.",
            DaVinciLandmark::HipBall => "Acetabular / greater trochanter ball centre, at the half-height midpoint.",
            DaVinciLandmark::WristJoint => "Radiocarpal joint, just below the greater trochanter.",
            DaVinciLandmark::KneeHinge => "Tibiofemoral hinge, roughly a quarter of the standing height above the floor.",
            DaVinciLandmark::AnkleRocker => "Talocrural joint above the heel, where the foot rocks.",
        }
    }

    /// The scanner region this landmark places, if any (Head Top is a guide line only).
    pub fn region(self) -> Option<Region> {
        match self {
            DaVinciLandmark::HeadTop => None,
            DaVinciLandmark::ChinNeck => Some(Region::Neck),
            DaVinciLandmark::ShoulderPivot => Some(Region::Shoulder),
            DaVinciLandmark::DiaphragmCut => Some(Region::Diaphragm),
            DaVinciLandmark::ElbowHinge => Some(Region::Elbow),
            DaVinciLandmark::PelvicBeltline => Some(Region::Waist),
            DaVinciLandmark::HipBall => Some(Region::Hip),
            DaVinciLandmark::WristJoint => Some(Region::Wrist),
            DaVinciLandmark::KneeHinge => Some(Region::Knee),
            DaVinciLandmark::AnkleRocker => Some(Region::Ankle),
        }
    }

    /// Landmark placed by a region, or None for regions without a direct da Vinci line (bicep,
    /// upper thigh, boot, neck base).
    pub fn of_region(r: Region) -> Option<DaVinciLandmark> {
        match r {
            Region::Neck => Some(DaVinciLandmark::ChinNeck),
            Region::Shoulder => Some(DaVinciLandmark::ShoulderPivot),
            Region::Diaphragm => Some(DaVinciLandmark::DiaphragmCut),
            Region::Elbow => Some(DaVinciLandmark::ElbowHinge),
            Region::Waist => Some(DaVinciLandmark::PelvicBeltline),
            Region::Hip => Some(DaVinciLandmark::HipBall),
            Region::Wrist => Some(DaVinciLandmark::WristJoint),
            Region::Knee => Some(DaVinciLandmark::KneeHinge),
            Region::Ankle => Some(DaVinciLandmark::AnkleRocker),
            _ => None,
        }
    }
}

/// One landmark of the canon: a share of standing height above the floor (0 = floor, 1 = head top).
#[derive(Clone, Copy, Debug)]
pub struct CanonLine {
    pub landmark: Option<DaVinciLandmark>,
    pub name: &'static str,
    /// The joint / cut region it places, if any (the head top is a guide only).
    pub region: Option<Region>,
    pub lo: f32,
    pub hi: f32,
    /// The anatomical reference it comes from.
    pub source: &'static str,
    /// Plain-language placement guidance.
    pub note: &'static str,
}

impl CanonLine {
    pub fn mid(&self) -> f32 {
        (self.lo + self.hi) * 0.5
    }

    pub fn range_label(&self) -> String {
        if (self.hi - self.lo).abs() < 1e-4 {
            format!("{:.0}%", self.lo * 100.0)
        } else {
            format!("{:.1}–{:.1}%", self.lo * 100.0, self.hi * 100.0)
        }
    }

    pub fn target_label(&self) -> String {
        if (self.hi - self.lo).abs() < 1e-4 {
            format!("{:.0}%", self.lo * 100.0)
        } else {
            format!("{:.1}–{:.1}% (target {:.1}%)", self.lo * 100.0, self.hi * 100.0, self.mid() * 100.0)
        }
    }
}

const fn line(
    l: DaVinciLandmark,
    region: Option<Region>,
    lo: f32,
    hi: f32,
    source: &'static str,
) -> CanonLine {
    CanonLine { landmark: Some(l), name: l.short(), region, lo, hi, source, note: l.note() }
}

/// The full da Vinci / Gray's Anatomy landmark table (Classical Adult, 7.5–8 heads).
pub const CLASSICAL: [CanonLine; 10] = [
    line(DaVinciLandmark::HeadTop, None, 1.0, 1.0, "vertex of the skull; 1 of 8 heads"),
    line(DaVinciLandmark::ChinNeck, Some(Region::Neck), 0.86, 0.875, "atlanto-occipital joint; one head down from the crown"),
    line(DaVinciLandmark::ShoulderPivot, Some(Region::Shoulder), 0.81, 0.83, "glenohumeral ball, medial and inferior to the acromion"),
    line(DaVinciLandmark::DiaphragmCut, Some(Region::Diaphragm), 0.63, 0.65, "lower ribcage / diaphragm, under the pectorals and floating ribs"),
    line(DaVinciLandmark::ElbowHinge, Some(Region::Elbow), 0.62, 0.64, "humeroulnar axis, level with the navel / lower ribs"),
    line(DaVinciLandmark::PelvicBeltline, Some(Region::Waist), 0.58, 0.60, "iliac crest / beltline, separate from the upper torso clamshell"),
    line(DaVinciLandmark::HipBall, Some(Region::Hip), 0.50, 0.52, "acetabulum / greater trochanter; the half-height midpoint"),
    line(DaVinciLandmark::WristJoint, Some(Region::Wrist), 0.47, 0.49, "radiocarpal joint, just below the greater trochanter"),
    line(DaVinciLandmark::KneeHinge, Some(Region::Knee), 0.27, 0.29, "tibiofemoral rolling pivot, about a quarter of the height"),
    line(DaVinciLandmark::AnkleRocker, Some(Region::Ankle), 0.05, 0.065, "talocrural joint above the heel"),
];

/// Proportion profiles: the classical canon, an action-figure hero, or a stylised / bulky outfit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum CanonPreset {
    #[default]
    ClassicalAdult,
    HeroicFigure,
    StylizedBulky,
}

impl CanonPreset {
    pub const ALL: [CanonPreset; 3] = [CanonPreset::ClassicalAdult, CanonPreset::HeroicFigure, CanonPreset::StylizedBulky];

    pub fn label(self) -> &'static str {
        match self {
            CanonPreset::ClassicalAdult => "Classical Adult (7.5–8 Heads)",
            CanonPreset::HeroicFigure => "Heroic Action Figure (~7.5–8 Heads, broader shoulders)",
            CanonPreset::StylizedBulky => "Stylized / Bulky Outfit",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            CanonPreset::ClassicalAdult => "da Vinci's Vitruvian Man / 8-head canon and Gray's Anatomy joint heights: real actors and everyday clothes",
            CanonPreset::HeroicFigure => "The same anatomical heights with broader, squared shoulders, as on most 5.5-inch action figures",
            CanonPreset::StylizedBulky => "Wider windows and a lighter pull for armour, coats and chunky proportions where the mesh decides more",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            CanonPreset::ClassicalAdult => "classical",
            CanonPreset::HeroicFigure => "heroic",
            CanonPreset::StylizedBulky => "stylized",
        }
    }

    /// (shift added to every window, window widening each side, how strongly a joint is pulled in 0–1)
    fn offsets(self) -> (f32, f32, f32) {
        match self {
            CanonPreset::ClassicalAdult => (0.0, 0.0, 0.6),
            CanonPreset::HeroicFigure => (0.0, 0.0, 0.6),
            CanonPreset::StylizedBulky => (0.0, 0.02, 0.35),
        }
    }

    /// Shoulder breadth multiplier used by the guide notes (the heights stay on the da Vinci lines).
    pub fn shoulder_width_factor(self) -> f32 {
        match self {
            CanonPreset::ClassicalAdult => 1.0,
            CanonPreset::HeroicFigure => 1.12,
            CanonPreset::StylizedBulky => 1.08,
        }
    }
}

/// The landmark table for a preset (windows shifted / widened by its offsets).
pub fn table(p: CanonPreset) -> Vec<CanonLine> {
    let (shift, widen, _) = p.offsets();
    CLASSICAL
        .iter()
        .map(|l| {
            let mut l = *l;
            if l.region.is_some() && l.landmark != Some(DaVinciLandmark::HeadTop) {
                l.lo = (l.lo + shift - widen).clamp(0.0, 1.0);
                l.hi = (l.hi + shift + widen).clamp(0.0, 1.0);
            }
            l
        })
        .collect()
}

/// Alias for [`table`], making the offline engine explicit at call sites.
pub fn davinci_table(p: CanonPreset) -> Vec<CanonLine> {
    table(p)
}

/// The table line for a landmark in a preset.
pub fn line_for(p: CanonPreset, lm: DaVinciLandmark) -> Option<CanonLine> {
    table(p).into_iter().find(|l| l.landmark == Some(lm))
}

/// The table line for a joint / cut region in a preset.
pub fn line_for_region(p: CanonPreset, r: Region) -> Option<CanonLine> {
    let lm = DaVinciLandmark::of_region(r)?;
    line_for(p, lm)
}

/// The window for a region in a preset (as height shares).
pub fn window(p: CanonPreset, r: Region) -> Option<(f32, f32)> {
    table(p).into_iter().find(|l| l.region == Some(r)).map(|l| (l.lo, l.hi))
}

/// The table line nearest to a height fraction (used to guide generic manual cuts).
pub fn nearest_line(p: CanonPreset, frac: f32) -> CanonLine {
    table(p)
        .into_iter()
        .min_by(|a, b| {
            let da = (a.mid() - frac).abs();
            let db = (b.mid() - frac).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(CLASSICAL[0])
}

/// Live anatomy reading for a cut or joint: target % height, actual % height, delta in mm and the
/// anatomical placement note.
#[derive(Clone, Debug)]
pub struct AnatomyReading {
    pub landmark: DaVinciLandmark,
    pub name: &'static str,
    pub target_lo: f32,
    pub target_hi: f32,
    pub target_pct: f32,
    pub actual_pct: f32,
    /// Positive = the cut / joint sits above the target centre, negative = below.
    pub delta_mm: f32,
    pub in_range: bool,
    pub note: &'static str,
}

impl AnatomyReading {
    pub fn target_label(&self) -> String {
        if (self.target_hi - self.target_lo).abs() < 1e-4 {
            format!("{:.1}%", self.target_lo * 100.0)
        } else {
            format!("{:.1}–{:.1}% (target {:.1}%)", self.target_lo * 100.0, self.target_hi * 100.0, self.target_pct * 100.0)
        }
    }

    pub fn actual_label(&self) -> String {
        format!("{:.1}%", self.actual_pct * 100.0)
    }

    pub fn delta_label(&self) -> String {
        let dir = if self.delta_mm > 0.05 {
            "above target"
        } else if self.delta_mm < -0.05 {
            "below target"
        } else {
            "on target"
        };
        format!("{:+.1} mm ({dir})", self.delta_mm)
    }

    pub fn status(&self) -> &'static str {
        if self.in_range {
            "✔ On the da Vinci ratio"
        } else if self.delta_mm > 0.0 {
            "▲ Too high — snap down"
        } else {
            "▼ Too low — snap up"
        }
    }
}

/// Read the actual height (world mm) against a da Vinci landmark for a figure whose bounds are
/// `(lo, hi)` (mm, Y up).
pub fn evaluate(
    p: CanonPreset,
    lo: V3,
    hi: V3,
    actual_y: f32,
    lm: DaVinciLandmark,
) -> Option<AnatomyReading> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let l = line_for(p, lm)?;
    let target = l.mid();
    let target_y = lo[1] + target * h;
    let actual_pct = (actual_y - lo[1]) / h;
    let delta_mm = actual_y - target_y;
    let in_range = actual_pct >= l.lo - 1e-4 && actual_pct <= l.hi + 1e-4;
    Some(AnatomyReading {
        landmark: lm,
        name: l.name,
        target_lo: l.lo,
        target_hi: l.hi,
        target_pct: target,
        actual_pct,
        delta_mm,
        in_range,
        note: l.note,
    })
}

/// Read a joint / cut region against its da Vinci line. Regions without a direct line (bicep,
/// upper thigh, boot, neck base) return None.
pub fn evaluate_region(p: CanonPreset, lo: V3, hi: V3, actual_y: f32, r: Region) -> Option<AnatomyReading> {
    evaluate(p, lo, hi, actual_y, DaVinciLandmark::of_region(r)?)
}

/// Midpoint height (world Y in mm) of a landmark for a figure with bounds `(lo, hi)`.
pub fn target_y(p: CanonPreset, lo: V3, hi: V3, lm: DaVinciLandmark) -> Option<f32> {
    let l = line_for(p, lm)?;
    Some(lo[1] + l.mid() * (hi[1] - lo[1]).max(1e-3))
}

// ---------------------------------------------------------------- torso split policy

/// What the torso is allowed to do. The default keeps the torso front/back clamshell continuous;
/// the user has to explicitly enable one of the two valid torso splits.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum TorsoSplit {
    #[default]
    Locked,
    Diaphragm,
    Beltline,
}

impl TorsoSplit {
    pub const ALL: [TorsoSplit; 3] = [TorsoSplit::Locked, TorsoSplit::Diaphragm, TorsoSplit::Beltline];

    pub fn label(self) -> &'static str {
        match self {
            TorsoSplit::Locked => "🔒 Lock Torso (clamshell continuous)",
            TorsoSplit::Diaphragm => "Diaphragm / Ab Crunch (63–65%)",
            TorsoSplit::Beltline => "Pelvic / Beltline (58–60%)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            TorsoSplit::Locked => "Locked",
            TorsoSplit::Diaphragm => "Diaphragm",
            TorsoSplit::Beltline => "Beltline",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            TorsoSplit::Locked => "locked",
            TorsoSplit::Diaphragm => "diaphragm",
            TorsoSplit::Beltline => "beltline",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            TorsoSplit::Locked => "The torso stays one continuous front/back clamshell: no flat cut through the waist, ribcage or shoulders. Hips and limbs can still be separated.",
            TorsoSplit::Diaphragm => "Explicit Ab Crunch split at the lower ribcage / diaphragm (63–65%), under the pectorals — not through the mid-belly waist.",
            TorsoSplit::Beltline => "Explicit Pelvic / Beltline split at the iliac crest (58–60%), separating the pelvis from the upper torso clamshell.",
        }
    }

    /// The landmark that defines this torso mode, if any.
    pub fn landmark(self) -> Option<DaVinciLandmark> {
        match self {
            TorsoSplit::Locked => None,
            TorsoSplit::Diaphragm => Some(DaVinciLandmark::DiaphragmCut),
            TorsoSplit::Beltline => Some(DaVinciLandmark::PelvicBeltline),
        }
    }

    /// The torso cut plane role valid in this mode.
    pub fn role(self) -> Option<CutRole> {
        match self {
            TorsoSplit::Locked => None,
            TorsoSplit::Diaphragm => Some(CutRole::Diaphragm),
            TorsoSplit::Beltline => Some(CutRole::Beltline),
        }
    }
}

/// The shoulder / deltoid zone where a flat horizontal torso cut is forbidden (78–85% of height).
pub const SHOULDER_ZONE: (f32, f32) = (0.78, 0.85);
/// Horizontal-ish cut planes have at least this much vertical component in their normal.
pub const HORIZONTAL_DOT: f32 = 0.70;

pub fn is_horizontal_cut(normal: V3) -> bool {
    normalize(normal)[1].abs() >= HORIZONTAL_DOT
}

pub fn in_shoulder_zone(frac: f32) -> bool {
    frac >= SHOULDER_ZONE.0 - 1e-4 && frac <= SHOULDER_ZONE.1 + 1e-4
}

/// The anatomical shoulder arm-socket plane: mostly vertical, angled slightly from the armpit
/// (medial, lower) up to the acromion (lateral, higher), with the normal pointing out towards the
/// arm and slightly down. Signed by `side` (+1 = figure's left / +X, -1 = right / -X).
pub fn arm_socket_normal(side: i8) -> V3 {
    let s = if side < 0 { -1.0 } else { 1.0 };
    normalize([s * 0.985, -0.18, 0.0])
}

/// Whether a normal is an acceptable vertical / angled arm-socket plane for this side.
pub fn arm_socket_valid(side: i8, normal: V3) -> bool {
    if side == 0 {
        return false;
    }
    let n = normalize(normal);
    let s = side.signum() as f32;
    n[0] * s >= 0.85 && n[1].abs() <= 0.45 && n[2].abs() <= 0.35
}

pub fn side_of_point(x: f32, cx: f32) -> i8 {
    if x >= cx {
        1
    } else {
        -1
    }
}

pub fn side_of_name(name: &str, x: f32, cx: f32) -> i8 {
    let n = name.to_lowercase();
    if n.contains("right") || n.ends_with(" r") || n.ends_with("_r") {
        -1
    } else if n.contains("left") || n.ends_with(" l") || n.ends_with("_l") {
        1
    } else if x.abs() <= 1e-4 && cx.abs() <= 1e-4 {
        1
    } else {
        // a centred symmetric name (for example "Shoulder cut") mirrors with the point's side
        side_of_point(x, cx)
    }
}

// ---------------------------------------------------------------- snapping

/// One-click "Snap to da Vinci Ratio" for a joint or cut suggestion. Moves its height to the
/// landmark midpoint; shoulder pivots are anchored on a vertical / angled arm-socket plane.
/// Returns a description of the change, or None when the region has no direct da Vinci line.
pub fn snap_suggestion(
    s: &mut Suggestion,
    lo: V3,
    hi: V3,
    p: CanonPreset,
    _mode: TorsoSplit,
) -> Option<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let old = (s.point[1] - lo[1]) / h;
    let lm = DaVinciLandmark::of_region(s.region)?;
    let l = line_for(p, lm)?;
    let new_y = lo[1] + l.mid() * h;
    s.point[1] = new_y;
    s.cut_offset = 0.0;
    s.cut_removed = false;
    s.enabled = true;
    if s.region == Region::Shoulder {
        let cx = (lo[0] + hi[0]) * 0.5;
        let side = if s.side != 0 { s.side } else { side_of_point(s.point[0], cx) };
        s.normal = arm_socket_normal(side);
        s.linked = true;
        s.cut_free = None;
        return Some(format!(
            "{}: snapped to the glenohumeral socket at {:.1}% (was {:.1}%) with a vertical/angled arm-socket plane",
            s.name(),
            l.mid() * 100.0,
            old * 100.0
        ));
    }
    if matches!(s.region, Region::Waist | Region::Diaphragm) {
        s.normal = [0.0, -1.0, 0.0];
        s.linked = true;
        s.cut_free = None;
    }
    Some(format!("{}: snapped to {:.1}% (was {:.1}%) {}", s.name(), l.mid() * 100.0, old * 100.0, l.range_label()))
}

/// One-click "Snap to da Vinci Ratio" for a pending cut plane. Torso-role cuts snap to the enabled
/// mode; a shoulder-socket plane is re-anchored vertically; generic cuts snap to the nearest
/// landmark height. Returns a description of the change.
/// The da Vinci landmark a pending cut plane belongs to, if any. Limb-named cuts (thigh, knee,
/// wrist…) are intentionally left alone; shoulder, torso and generic cuts follow the guide.
pub fn manual_cut_landmark(
    c: &CutPlane,
    lo: V3,
    hi: V3,
    p: CanonPreset,
    mode: TorsoSplit,
) -> Option<DaVinciLandmark> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let frac = (c.point[1] - lo[1]) / h;
    let n = c.name.to_lowercase();
    match c.role {
        CutRole::ShoulderSocket => Some(DaVinciLandmark::ShoulderPivot),
        // the cut's own role defines its target, even while the torso is locked and the line is off,
        // so the live guide can still show why it is blocked
        CutRole::Diaphragm => Some(DaVinciLandmark::DiaphragmCut),
        CutRole::Beltline => Some(DaVinciLandmark::PelvicBeltline),
        CutRole::General => {
            if n.contains("shoulder") {
                Some(DaVinciLandmark::ShoulderPivot)
            } else if is_limb_named(&c.name) {
                None
            } else if is_torso_named(&c.name) || (is_horizontal_cut(c.normal) && in_shoulder_zone(frac)) {
                mode.landmark()
            } else if is_horizontal_cut(c.normal) && (0.56..=0.78).contains(&frac) && (c.reach >= 0.05 * h) {
                mode.landmark()
            } else {
                nearest_line(p, frac).landmark
            }
        }
    }
}

pub fn snap_manual_cut(
    c: &mut CutPlane,
    lo: V3,
    hi: V3,
    p: CanonPreset,
    mode: TorsoSplit,
    cx: f32,
) -> Option<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let old_frac = (c.point[1] - lo[1]) / h;
    let lm = manual_cut_landmark(c, lo, hi, p, mode).or_else(|| {
        if c.role == CutRole::General && !is_torso_named(&c.name) && is_horizontal_cut(c.normal) && in_shoulder_zone(old_frac) {
            Some(DaVinciLandmark::ShoulderPivot)
        } else {
            None
        }
    })?;
    let l = line_for(p, lm)?;
    c.point[1] = lo[1] + l.mid() * h;
    c.enabled = true;
    c.auto = false;
    if lm == DaVinciLandmark::ShoulderPivot {
        let side = side_of_name(&c.name, c.point[0], cx);
        c.role = CutRole::ShoulderSocket;
        c.normal = arm_socket_normal(side);
        c.point[0] += side as f32 * 2.0;
    } else if lm == DaVinciLandmark::DiaphragmCut {
        c.role = CutRole::Diaphragm;
        c.normal = [0.0, -1.0, 0.0];
    } else if lm == DaVinciLandmark::PelvicBeltline {
        c.role = CutRole::Beltline;
        c.normal = [0.0, -1.0, 0.0];
    } else if matches!(c.role, CutRole::General) && is_horizontal_cut(c.normal) {
        c.role = CutRole::General;
    }
    Some(format!("{}: snapped from {:.1}% to {:.1}% ({})", c.name, old_frac * 100.0, l.mid() * 100.0, l.range_label()))
}

/// First snap (strictly to the midpoint) for every joint / cut that has a direct da Vinci line.
/// Shoulder pivots also get their arm-socket plane; the torso split mode is respected.
pub fn snap_all_suggestions(sugg: &mut [Suggestion], lo: V3, hi: V3, p: CanonPreset, mode: TorsoSplit) -> Vec<String> {
    let mut notes = Vec::new();
    for s in sugg.iter_mut() {
        if s.locked {
            continue;
        }
        if s.region == Region::Shoulder {
            if let Some(n) = snap_suggestion(s, lo, hi, p, mode) {
                notes.push(n);
            }
            continue;
        }
        if matches!(s.region, Region::Waist | Region::Diaphragm) {
            match mode {
                TorsoSplit::Locked => {
                    s.cut_removed = true;
                    continue;
                }
                TorsoSplit::Diaphragm => s.region = Region::Diaphragm,
                TorsoSplit::Beltline => s.region = Region::Waist,
            }
        }
        if let Some(n) = snap_suggestion(s, lo, hi, p, mode) {
            notes.push(n);
        }
    }
    notes
}

// ---------------------------------------------------------------- torso / shoulder guard

fn contains_any(n: &str, words: &[&str]) -> bool {
    words.iter().any(|w| n.contains(w))
}

fn is_limb_named(name: &str) -> bool {
    let n = name.to_lowercase();
    contains_any(&n, &[
        "head", "neck", "arm", "forearm", "hand", "wrist", "thigh", "shin", "leg", "foot", "ankle", "knee", "hip",
        "bicep", "elbow", "boot", "calf",
    ]) && !contains_any(&n, &["torso", "waist", "pelvis", "belt", "abdomen", "diaphragm", "chest"])
}

fn is_torso_named(name: &str) -> bool {
    let n = name.to_lowercase();
    contains_any(&n, &["torso", "waist", "pelvis", "belt", "abdomen", "ab crunch", "diaphragm", "chest", "rib", "belly", "trunk", "davinci", "da vinci"])
}

/// Whether a generic pending cut is a torso cut (and so must obey the torso policy):
/// an explicit torso name, or a flat horizontal centre-line cut that spans the torso.
pub fn is_torso_cut(c: &CutPlane, lo: V3, hi: V3, cx: f32) -> bool {
    if c.role != CutRole::General {
        return false;
    }
    if is_limb_named(&c.name) {
        return false;
    }
    if is_torso_named(&c.name) {
        return true;
    }
    let h = (hi[1] - lo[1]).max(1e-3);
    let frac = (c.point[1] - lo[1]) / h;
    let horizontal = is_horizontal_cut(c.normal);
    if !horizontal {
        return false;
    }
    // a flat cut on the centre line, spanning the torso: shoulder zone always, waist / rib zone when
    // it is wide enough to be a torso cut rather than a limb cut
    let centre = (c.point[0] - cx).abs() <= 0.06 * h;
    (in_shoulder_zone(frac) && centre) || ((0.56..=0.78).contains(&frac) && centre && c.reach >= 0.05 * h)
}

fn set_torso_plane(c: &mut CutPlane, lo: V3, hi: V3, p: CanonPreset, mode: TorsoSplit, old_frac: f32) -> Option<String> {
    match mode {
        TorsoSplit::Locked => {
            if c.enabled {
                c.enabled = false;
                Some(format!(
                    "{}: BLOCKED — a flat cut at {:.1}% would slice the torso / deltoids; the torso clamshell stays locked, so the line was turned off",
                    c.name,
                    old_frac * 100.0
                ))
            } else {
                None
            }
        }
        TorsoSplit::Diaphragm | TorsoSplit::Beltline => {
            let lm = mode.landmark()?;
            let l = line_for(p, lm)?;
            let old_role = c.role;
            c.point[1] = lo[1] + l.mid() * (hi[1] - lo[1]).max(1e-3);
            c.role = mode.role()?;
            c.enabled = true;
            if old_role != c.role || is_horizontal_cut(c.normal) || is_torso_named(&c.name) {
                c.normal = [0.0, -1.0, 0.0];
            }
            if (old_frac - l.mid()).abs() > 0.004 || old_role != c.role {
                Some(format!(
                    "{}: snapped from {:.1}% to the valid {} boundary at {:.1}%",
                    c.name,
                    old_frac * 100.0,
                    lm.short(),
                    l.mid() * 100.0
                ))
            } else {
                None
            }
        }
    }
}

fn fix_shoulder_plane(
    name: &str,
    point: &mut V3,
    normal: &mut V3,
    lo: V3,
    hi: V3,
    p: CanonPreset,
    cx: f32,
) -> Option<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let frac = (point[1] - lo[1]) / h;
    let side = side_of_name(name, point[0], cx);
    let was_socket = arm_socket_valid(side, *normal);
    let was_in_zone = in_shoulder_zone(frac);
    let was_flat = is_horizontal_cut(*normal);
    let l = line_for(p, DaVinciLandmark::ShoulderPivot)?;
    let mut changed = false;
    if !was_socket {
        *normal = arm_socket_normal(side);
        changed = true;
    }
    if frac < l.lo - 1e-3 || frac > l.hi + 1e-3 {
        point[1] = lo[1] + l.mid() * h;
        changed = true;
    }
    if !changed {
        return None;
    }
    let what = if was_flat || !was_in_zone {
        "flat / misplaced shoulder cut replaced by a vertical/angled axillary-to-acromion arm-socket plane"
    } else {
        "shoulder cut re-anchored to the arm-socket plane"
    };
    Some(format!("{name}: {what} at {:.1}%", (point[1] - lo[1]) / h * 100.0))
}

/// Guard every joint / cut suggestion: shoulder cuts become vertical / angled arm-socket planes;
/// torso waist cuts follow the torso split mode; any flat cut in the deltoid/acromion zone
/// (78–85%) that would slice across the shoulders is moved out of the zone or removed. Returns one
/// note per fixed cut / joint.
pub fn guard_suggestions(
    sugg: &mut [Suggestion],
    lo: V3,
    hi: V3,
    p: CanonPreset,
    mode: TorsoSplit,
) -> Vec<String> {
    let mut notes = Vec::new();
    let h = (hi[1] - lo[1]).max(1e-3);
    let cx = (lo[0] + hi[0]) * 0.5;
    let belt_line = line_for(p, DaVinciLandmark::PelvicBeltline);
    let dia_line = line_for(p, DaVinciLandmark::DiaphragmCut);
    for s in sugg.iter_mut() {
        if s.locked {
            continue;
        }
        if s.region == Region::Shoulder {
            let old_frac = (s.point[1] - lo[1]) / h;
            let side = if s.side != 0 { s.side } else { side_of_point(s.point[0], cx) };
            let mut note = None;
            if let Some(n) = fix_shoulder_plane(&s.name(), &mut s.point, &mut s.normal, lo, hi, p, cx) {
                note = Some(n);
            }
            if s.side == 0 {
                s.side = side;
            }
            if !s.linked {
                s.linked = true;
                s.cut_free = None;
            }
            if let Some(n) = note {
                let _ = old_frac;
                notes.push(n);
            }
            continue;
        }
        if matches!(s.region, Region::Waist | Region::Diaphragm) {
            if s.parts.is_some() {
                continue; // a joint between already separated parts: no cut plane to guard
            }
            let old_frac = (s.point[1] - lo[1]) / h;
            match mode {
                TorsoSplit::Locked => {
                    if !s.cut_removed {
                        s.cut_removed = true;
                        notes.push(format!(
                            "{}: BLOCKED — the torso is locked, so the cut at {:.1}% is turned off; enable the Diaphragm or Beltline split to cut there",
                            s.name(),
                            old_frac * 100.0
                        ));
                    }
                }
                TorsoSplit::Beltline => {
                    if let Some(l) = belt_line {
                        let new_region = Region::Waist;
                        let changed = s.region != new_region || (old_frac - l.mid()).abs() > 0.004 || s.cut_removed || is_horizontal_cut(s.normal);
                        s.region = new_region;
                        s.point[1] = lo[1] + l.mid() * h;
                        s.normal = [0.0, -1.0, 0.0];
                        s.cut_removed = false;
                        s.linked = true;
                        s.cut_free = None;
                        if changed {
                            notes.push(format!("{}: moved from {:.1}% to the Pelvic / Beltline split at {:.1}%", s.name(), old_frac * 100.0, l.mid() * 100.0));
                        }
                    }
                }
                TorsoSplit::Diaphragm => {
                    if let Some(l) = dia_line {
                        let changed = s.region != Region::Diaphragm || (old_frac - l.mid()).abs() > 0.004 || s.cut_removed || is_horizontal_cut(s.normal);
                        s.region = Region::Diaphragm;
                        s.point[1] = lo[1] + l.mid() * h;
                        s.normal = [0.0, -1.0, 0.0];
                        s.cut_removed = false;
                        s.linked = true;
                        s.cut_free = None;
                        if changed {
                            notes.push(format!("{}: moved from {:.1}% to the Diaphragm / Ab Crunch split at {:.1}%", s.name(), old_frac * 100.0, l.mid() * 100.0));
                        }
                    }
                }
            }
            continue;
        }
        // any other joint whose flat cut plane sits in the deltoid / acromion zone: move it below it
        let frac = (s.point[1] - lo[1]) / h;
        if is_horizontal_cut(s.normal) && in_shoulder_zone(frac) {
            s.point[1] = lo[1] + (SHOULDER_ZONE.0 - 0.01) * h;
            notes.push(format!(
                "{}: BLOCKED across-shoulder cut at {:.1}% and moved down to {:.1}% (below the deltoid zone)",
                s.name(),
                frac * 100.0,
                (SHOULDER_ZONE.0 - 0.01) * 100.0
            ));
        }
    }
    notes
}

/// The humanoid torso rule (Cut Checkpoints): on a humanoid, no cut may cross the torso except
/// the neck and the waist. A Diaphragm / Ab Crunch checkpoint — even a hand-ticked one — is muted
/// and turned off while the rule is on. Returns one note per blocked checkpoint.
pub fn enforce_humanoid_torso_rule(sugg: &mut [Suggestion]) -> Vec<String> {
    let mut notes = Vec::new();
    for s in sugg.iter_mut() {
        if s.parts.is_some() {
            continue; // a joint between already-separated parts, not a torso cut plane
        }
        if s.region == Region::Diaphragm
            && (!s.cut_removed || s.enabled) {
                s.cut_removed = true;
                s.enabled = false;
                s.locked = false;
                notes.push(format!(
                    "{}: BLOCKED — the humanoid rule allows a cut across the torso only at the neck and the waist (the Ab Crunch is off)",
                    s.name()
                ));
            }
    }
    notes
}

/// Guard every pending cut plane. Flat horizontal cuts in the shoulder zone (78–85%) are blocked
/// and, for a locked torso, turned off; when a torso split is enabled they snap to the valid
/// Diaphragm (64%) or Beltline (59%) boundary. Explicit torso cuts outside their valid boundary snap
/// back as well; shoulder-socket cuts are anchored as vertical / angled arm-socket planes.
pub fn guard_manual_cuts(
    cuts: &mut [CutPlane],
    lo: V3,
    hi: V3,
    p: CanonPreset,
    mode: TorsoSplit,
    cx: f32,
) -> Vec<String> {
    let mut notes = Vec::new();
    let h = (hi[1] - lo[1]).max(1e-3);
    for c in cuts.iter_mut() {
        let old_frac = (c.point[1] - lo[1]) / h;
        let horizontal = is_horizontal_cut(c.normal);
        match c.role {
            CutRole::ShoulderSocket => {
                if let Some(n) = fix_shoulder_plane(&c.name, &mut c.point, &mut c.normal, lo, hi, p, cx) {
                    notes.push(n);
                }
            }
            CutRole::Diaphragm | CutRole::Beltline => {
                if let Some(n) = set_torso_plane(c, lo, hi, p, mode, old_frac) {
                    notes.push(n);
                }
            }
            CutRole::General => {
                let shoulder_named = c.name.to_lowercase().contains("shoulder");
                if shoulder_named {
                    c.role = CutRole::ShoulderSocket;
                    if let Some(n) = fix_shoulder_plane(&c.name, &mut c.point, &mut c.normal, lo, hi, p, cx) {
                        notes.push(n);
                    }
                } else if horizontal && in_shoulder_zone(old_frac) && !is_limb_named(&c.name) {
                    // an across-the-shoulders flat cut: always blocked, then snapped per torso mode
                    if let Some(n) = set_torso_plane(c, lo, hi, p, mode, old_frac) {
                        notes.push(n);
                    }
                } else if is_torso_cut(c, lo, hi, cx) {
                    if let Some(n) = set_torso_plane(c, lo, hi, p, mode, old_frac) {
                        notes.push(n);
                    }
                } else if horizontal && in_shoulder_zone(old_frac) && is_limb_named(&c.name) {
                    // a limb cut placed inside the deltoid / acromion band: push it just below it
                    c.point[1] = lo[1] + (SHOULDER_ZONE.0 - 0.01) * h;
                    notes.push(format!(
                        "{}: BLOCKED across-shoulder cut at {:.1}% and moved down to {:.1}%",
                        c.name,
                        old_frac * 100.0,
                        (SHOULDER_ZONE.0 - 0.01) * 100.0
                    ));
                }
            }
        }
    }
    notes
}

/// Sync the scanner / plan torso joints with the chosen torso mode: locked keeps the cut off,
/// Diaphragm converts it to `Region::Diaphragm` at 64%, Beltline converts it to `Region::Waist`
/// at 59%. Locked joints are left where the user put them.
pub fn sync_torso_suggestions(
    sugg: &mut [Suggestion],
    lo: V3,
    hi: V3,
    p: CanonPreset,
    mode: TorsoSplit,
) -> Vec<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let mut notes = Vec::new();
    let Some(lm) = mode.landmark() else {
        for s in sugg.iter_mut().filter(|s| !s.locked && s.parts.is_none() && matches!(s.region, Region::Waist | Region::Diaphragm)) {
            if !s.cut_removed {
                s.cut_removed = true;
                notes.push(format!("Torso locked: the waist cut at {:.1}% is off; enable Diaphragm or Beltline split to cut there", (s.point[1] - lo[1]) / h * 100.0));
            }
        }
        return notes;
    };
    let Some(l) = line_for(p, lm) else { return notes };
    for s in sugg.iter_mut().filter(|s| !s.locked && s.parts.is_none() && matches!(s.region, Region::Waist | Region::Diaphragm)) {
        let target = if mode == TorsoSplit::Diaphragm { Region::Diaphragm } else { Region::Waist };
        let old_frac = (s.point[1] - lo[1]) / h;
        let changed = s.region != target || (old_frac - l.mid()).abs() > 0.004 || s.cut_removed;
        s.region = target;
        s.point[1] = lo[1] + l.mid() * h;
        s.normal = [0.0, -1.0, 0.0];
        s.cut_removed = false;
        s.linked = true;
        s.cut_free = None;
        if changed {
            notes.push(format!("Torso split: {} joint set to {:.1}%", mode.short(), l.mid() * 100.0));
        }
    }
    notes
}

/// Blend the measured joints with the canon: any joint whose height lies outside its anatomical window
/// is pulled part of the way towards the window's nearest edge (never past it), and the canon's
/// joint-axis conventions are applied where the mesh gave no direction of its own. Locked (hand-placed)
/// joints are left alone. Returns how many joints were adjusted and a note for each.
pub fn blend(sugg: &mut [Suggestion], lo: V3, hi: V3, p: CanonPreset) -> Vec<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let (_, _, pull) = p.offsets();
    let mut notes = Vec::new();
    for s in sugg.iter_mut().filter(|s| !s.locked) {
        let Some((wlo, whi)) = window(p, s.region) else { continue };
        let f = (s.point[1] - lo[1]) / h;
        let target = if f < wlo {
            Some(wlo)
        } else if f > whi {
            Some(whi)
        } else {
            None
        };
        if let Some(t) = target {
            let nf = f + (t - f) * pull;
            let dy = (nf - f) * h;
            s.point[1] += dy;
            notes.push(format!("{}: {:.1}% → {:.1}% of the height (canon {:.1}–{:.1}%)", s.name(), f * 100.0, nf * 100.0, wlo * 100.0, whi * 100.0));
        }
        match s.region {
            // Gray's Anatomy: the knee hinge rolls a little behind the kneecap (room for a floating one)
            Region::Knee => {
                let off = 0.004 * h;
                s.point[2] -= off;
            }
            // the elbow's carrying angle: the forearm angles 5-10° outwards (valgus). Only applied when the
            // scanner had no direction of its own (a straight-down axis)
            Region::Elbow if s.side != 0 => {
                let n = normalize(s.normal);
                if n[1].abs() > 0.999 {
                    let a = 7.0f32.to_radians();
                    let side = s.side as f32;
                    // along the forearm (down the arm), tilted outwards to this side
                    s.normal = normalize([side * a.sin(), n[1].signum() * a.cos(), 0.0]);
                }
            }
            _ => {}
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xform::CutRole;

    fn bounds() -> (V3, V3) {
        ([0.0, 0.0, 0.0], [50.0, 140.0, 30.0])
    }

    #[test]
    fn davinci_table_matches_the_requested_landmarks_and_presets() {
        let t = table(CanonPreset::ClassicalAdult);
        assert_eq!(t.len(), 10);
        let get = |lm: DaVinciLandmark| *t.iter().find(|l| l.landmark == Some(lm)).unwrap();
        assert_eq!((get(DaVinciLandmark::HeadTop).lo, get(DaVinciLandmark::HeadTop).hi), (1.0, 1.0));
        assert_eq!((get(DaVinciLandmark::ChinNeck).lo, get(DaVinciLandmark::ChinNeck).hi), (0.86, 0.875));
        assert_eq!((get(DaVinciLandmark::ShoulderPivot).lo, get(DaVinciLandmark::ShoulderPivot).hi), (0.81, 0.83));
        assert_eq!((get(DaVinciLandmark::DiaphragmCut).lo, get(DaVinciLandmark::DiaphragmCut).hi), (0.63, 0.65));
        assert_eq!((get(DaVinciLandmark::ElbowHinge).lo, get(DaVinciLandmark::ElbowHinge).hi), (0.62, 0.64));
        assert_eq!((get(DaVinciLandmark::PelvicBeltline).lo, get(DaVinciLandmark::PelvicBeltline).hi), (0.58, 0.60));
        assert_eq!((get(DaVinciLandmark::HipBall).lo, get(DaVinciLandmark::HipBall).hi), (0.50, 0.52));
        assert_eq!((get(DaVinciLandmark::WristJoint).lo, get(DaVinciLandmark::WristJoint).hi), (0.47, 0.49));
        assert_eq!((get(DaVinciLandmark::KneeHinge).lo, get(DaVinciLandmark::KneeHinge).hi), (0.27, 0.29));
        assert_eq!((get(DaVinciLandmark::AnkleRocker).lo, get(DaVinciLandmark::AnkleRocker).hi), (0.05, 0.065));

        for w in t.windows(2) {
            assert!(w[0].mid() >= w[1].mid(), "{} above {}", w[0].name, w[1].name);
        }
        assert_eq!(window(CanonPreset::ClassicalAdult, Region::Shoulder), Some((0.81, 0.83)));
        assert_eq!(window(CanonPreset::ClassicalAdult, Region::Knee), Some((0.27, 0.29)));
        assert_eq!(window(CanonPreset::ClassicalAdult, Region::Waist), Some((0.58, 0.60)));
        assert_eq!(window(CanonPreset::ClassicalAdult, Region::Diaphragm), Some((0.63, 0.65)));
        // presets keep the requested heights; Heroic broadens the shoulders and Stylized widens windows
        assert_eq!(window(CanonPreset::HeroicFigure, Region::Shoulder), Some((0.81, 0.83)));
        assert!(CanonPreset::HeroicFigure.shoulder_width_factor() > 1.0);
        let wide = window(CanonPreset::StylizedBulky, Region::Knee).unwrap();
        assert!(wide.0 < 0.27 && wide.1 > 0.29);
        assert_eq!(CanonPreset::ClassicalAdult.label(), "Classical Adult (7.5–8 Heads)");
        assert!(CanonPreset::HeroicFigure.label().contains("broader shoulders"));
        assert_eq!(CanonPreset::StylizedBulky.label(), "Stylized / Bulky Outfit");
        for lm in DaVinciLandmark::ALL {
            assert!(line_for(CanonPreset::ClassicalAdult, lm).is_some());
            assert!(!lm.note().is_empty());
        }
    }

    #[test]
    fn reading_reports_target_actual_and_delta_mm() {
        let (lo, hi) = bounds();
        // a waist cut at 68% sits above the 59% beltline target
        let r = evaluate(CanonPreset::ClassicalAdult, lo, hi, lo[1] + 0.68 * 140.0, DaVinciLandmark::PelvicBeltline).unwrap();
        assert!((r.actual_pct - 0.68).abs() < 1e-4);
        assert!((r.target_pct - 0.59).abs() < 1e-4);
        assert!((r.delta_mm - 0.09 * 140.0).abs() < 1e-3);
        assert!(!r.in_range);
        assert!(r.delta_label().contains("above target"));
        let ok = evaluate(CanonPreset::ClassicalAdult, lo, hi, lo[1] + 0.64 * 140.0, DaVinciLandmark::DiaphragmCut).unwrap();
        assert!(ok.in_range);
        assert!((ok.delta_mm).abs() < 1e-3);
        assert!(ok.status().contains("On the da Vinci ratio"));
        assert!(evaluate_region(CanonPreset::ClassicalAdult, lo, hi, 80.0, Region::Bicep).is_none());
    }

    #[test]
    fn shoulder_guard_blocks_flat_across_shoulder_cuts_and_anchors_arm_socket_planes() {
        let (lo, hi) = bounds();
        // a flat horizontal "waist" cut at 82% would slice straight across the deltoids
        let mut flat = Suggestion::new(Region::Waist, 0, [25.0, 0.82 * 140.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test");
        flat.locked = false;
        let mut v = vec![flat.clone()];
        let notes = guard_suggestions(&mut v, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        assert!(!notes.is_empty());
        assert!(v[0].cut_removed, "locked torso blocks the waist cut");
        assert!(v[0].enabled, "the joint suggestion stays editable; only its cut is turned off");
        // a shoulder suggestion with a flat cut becomes a vertical / angled arm-socket plane at 82%
        let mut sh = Suggestion::new(Region::Shoulder, 1, [17.0, 0.78 * 140.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test");
        sh.locked = false;
        let mut v = vec![sh.clone()];
        let notes = guard_suggestions(&mut v, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        assert!(!notes.is_empty());
        assert!(arm_socket_valid(1, v[0].normal));
        assert!(v[0].normal[0] > 0.9, "plane normal points out towards the arm: {:?}", v[0].normal);
        assert!((v[0].point[1] - 0.82 * 140.0).abs() < 0.1, "shoulder pivot snapped to 82%");
        assert!(v[0].linked);
        // a manual flat cut at 82% is blocked (turned off) while the torso is locked
        let mut cuts = vec![CutPlane { name: "Cut across Figure".into(), point: [0.0, 0.82 * 140.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 12.0, enabled: true, auto: false, role: CutRole::General }];
        let notes = guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked, 0.0);
        assert!(!notes.is_empty());
        assert!(!cuts[0].enabled);
        // a vertical shoulder plane is accepted and its role anchored
        let mut cuts = vec![CutPlane { name: "Shoulder L".into(), point: [17.0, 0.82 * 140.0, 0.0], normal: arm_socket_normal(1), hinge_deg: 0.0, reach: 10.0, enabled: true, auto: false, role: CutRole::ShoulderSocket }];
        let notes = guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked, 0.0);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(arm_socket_valid(1, cuts[0].normal));
    }

    #[test]
    fn torso_guard_keeps_the_waist_locked_and_snaps_to_enabled_boundaries() {
        let (lo, hi) = bounds();
        let waist = |y: f32| CutPlane { name: "Waist / Torso".into(), point: [0.0, y, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 12.0, enabled: true, auto: false, role: CutRole::General };
        // default: locked, an improper flat waist cut is turned off
        let mut cuts = vec![waist(0.61 * 140.0)];
        let notes = guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked, 0.0);
        assert!(!notes.is_empty());
        assert!(!cuts[0].enabled);
        // Diaphragm enabled: the same cut snaps to 64%
        let mut cuts = vec![waist(0.70 * 140.0)];
        let notes = guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Diaphragm, 0.0);
        assert!(!notes.is_empty());
        assert!(cuts[0].enabled);
        assert!((cuts[0].point[1] - 0.64 * 140.0).abs() < 0.1);
        assert_eq!(cuts[0].role, CutRole::Diaphragm);
        // Beltline enabled: snaps to 59%
        let mut cuts = vec![waist(0.70 * 140.0)];
        guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Beltline, 0.0);
        assert!((cuts[0].point[1] - 0.59 * 140.0).abs() < 0.1);
        assert_eq!(cuts[0].role, CutRole::Beltline);
        // a limb cut (off-centre, named) is never treated as a torso cut
        let mut cuts = vec![CutPlane { name: "Thigh L".into(), point: [6.5, 0.58 * 140.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 8.0, enabled: true, auto: false, role: CutRole::General }];
        let notes = guard_manual_cuts(&mut cuts, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked, 0.0);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(cuts[0].enabled);
    }

    #[test]
    fn snapping_places_joints_and_cuts_on_the_ratio() {
        let (lo, hi) = bounds();
        let mut sh = Suggestion::new(Region::Shoulder, 1, [17.0, 100.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test");
        let note = snap_suggestion(&mut sh, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked).unwrap();
        assert!(note.contains("82.0%"));
        assert!((sh.point[1] - 0.82 * 140.0).abs() < 0.05);
        assert!(arm_socket_valid(1, sh.normal));
        let mut knee = Suggestion::new(Region::Knee, 1, [6.0, 50.0, 0.0], [0.0, -1.0, 0.0], 5.0, "test");
        snap_suggestion(&mut knee, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked).unwrap();
        assert!((knee.point[1] - 0.28 * 140.0).abs() < 0.05);
        let mut c = CutPlane { name: "Waist cut".into(), point: [25.0, 100.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 12.0, enabled: false, auto: false, role: CutRole::Beltline };
        let note = snap_manual_cut(&mut c, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Beltline, 25.0).unwrap();
        assert!(note.contains("59.0%"));
        assert!((c.point[1] - 0.59 * 140.0).abs() < 0.1);
        assert!(c.enabled);
        let mut c = CutPlane { name: "Shoulder cut".into(), point: [17.0, 114.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 10.0, enabled: true, auto: false, role: CutRole::ShoulderSocket };
        snap_manual_cut(&mut c, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked, 0.0).unwrap();
        assert_eq!(c.role, CutRole::ShoulderSocket);
        assert!(arm_socket_valid(1, c.normal));
        assert!((c.point[1] - 0.82 * 140.0).abs() < 0.1);
    }

    #[test]
    fn blend_pulls_outliers_towards_their_window_and_leaves_locked_joints() {
        let (lo, hi) = bounds();
        let mut a = Suggestion::new(Region::Knee, 1, [10.0, 0.40 * 140.0, 0.0], [0.0, -1.0, 0.0], 5.0, "built-in");
        let inside = Suggestion::new(Region::Hip, 1, [8.0, 0.51 * 140.0, 0.0], [0.0, -1.0, 0.0], 6.0, "built-in");
        let mut locked = a.clone();
        locked.locked = true;
        a.locked = false;
        let mut v = vec![a, inside.clone(), locked.clone()];
        let notes = blend(&mut v, lo, hi, CanonPreset::ClassicalAdult);
        let f = v[0].point[1] / 140.0;
        assert!((0.29..0.40).contains(&f), "knee pulled down towards 29%: {f}");
        assert_eq!(v[1].point[1], inside.point[1], "a joint inside its window keeps its height");
        assert_eq!(v[2].point, locked.point, "hand-placed joints are never moved");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn torso_sync_switches_between_locked_diaphragm_and_beltline() {
        let (lo, hi) = bounds();
        let mut v = vec![Suggestion::new(Region::Waist, 0, [25.0, 0.61 * 140.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test")];
        let _ = sync_torso_suggestions(&mut v, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        assert!(v[0].cut_removed);
        let _ = sync_torso_suggestions(&mut v, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Diaphragm);
        assert!(!v[0].cut_removed);
        assert_eq!(v[0].region, Region::Diaphragm);
        assert!((v[0].point[1] - 0.64 * 140.0).abs() < 0.1);
        let _ = sync_torso_suggestions(&mut v, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Beltline);
        assert_eq!(v[0].region, Region::Waist);
        assert!((v[0].point[1] - 0.59 * 140.0).abs() < 0.1);
    }

    #[test]
    fn humanoid_torso_rule_blocks_the_ab_crunch_but_keeps_neck_and_waist() {
        let (lo, hi) = bounds();
        // a hand-ticked Diaphragm / Ab Crunch checkpoint must be muted and turned off
        let mut diaphragm = Suggestion::new(Region::Diaphragm, 0, [25.0, 0.64 * 140.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test");
        diaphragm.enabled = true;
        diaphragm.locked = true;
        let mut neck = Suggestion::new(Region::Neck, 0, [25.0, 0.86 * 140.0, 10.0], [0.0, -1.0, 0.0], 5.0, "test");
        neck.enabled = true;
        let mut waist = Suggestion::new(Region::Waist, 0, [25.0, 0.59 * 140.0, 10.0], [0.0, -1.0, 0.0], 6.0, "test");
        waist.enabled = true;
        let mut v = vec![diaphragm, neck, waist];
        let notes = enforce_humanoid_torso_rule(&mut v);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(v[0].cut_removed && !v[0].enabled && !v[0].locked, "the Ab Crunch is blocked even when hand-ticked");
        assert!(v[1].enabled && !v[1].cut_removed, "the neck is untouched");
        assert!(v[2].enabled && !v[2].cut_removed, "the waist is untouched");
        let _ = (lo, hi);
    }
}
