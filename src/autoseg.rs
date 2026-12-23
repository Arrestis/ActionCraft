//! Offline Anatomical & Geometric Auto-Segmentation Engine.
//!
//! 100% built in: no model download, no network, nothing to install. Clinical surface-anatomy
//! proportions (after Gray's Anatomy surface topography and the 7.5- / 8-head canons used by
//! character riggers) are fused with the cross-section pinches measured on the mesh, under one of
//! three body / outfit presets. An optional local ONNX / MediaPipe pose model or local Ollama vision
//! endpoint can refine the result (see vision.rs), but this engine is always the default.
//!
//! Re-exported from `anatomy`, so everything here is also `crate::anatomy::…`.

use crate::anatomy::{limb_outline, outline_centre, scan_geometric_with_pose, snap_to_center, Region, Suggestion};
use crate::mesh::*;
use crate::settings::JointKind;
use eframe::egui::Color32;

/// Body & outfit preset for the auto-splitter.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum OutfitPreset {
    /// Weights cross-section pinches and surface landmarks equally.
    #[default]
    Standard,
    /// Armour plating, space suits, long coats, robes, kilts: canonical skeleton first, armour-rim
    /// detection, garment-preserving pockets and clamshell torso / pelvis cavities.
    Armored,
    /// Relaxed human ratios: topological branch points and pinches lead.
    Stylized,
}

impl OutfitPreset {
    pub const ALL: [OutfitPreset; 3] = [OutfitPreset::Standard, OutfitPreset::Armored, OutfitPreset::Stylized];
    pub fn label(self) -> &'static str {
        match self {
            OutfitPreset::Standard => "Standard / Form-Fitting Anatomy",
            OutfitPreset::Armored => "Armored / Bulky Outfits & Robes",
            OutfitPreset::Stylized => "Stylized / Creature Proportions",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            OutfitPreset::Standard => "Standard",
            OutfitPreset::Armored => "Armored / Bulky",
            OutfitPreset::Stylized => "Stylized / Creature",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            OutfitPreset::Standard => "Everyday clothes and bare figures. Narrow spots in the mesh and body proportions count equally.",
            OutfitPreset::Armored => "Armour, space suits, long coats, robes and kilts that hide the natural creases. Trusts body proportions more, finds armour rims (shoulder plates, gauntlet cuffs, boot tops, skirt and robe hems) and keeps them whole with recessed pockets, and suggests front/back clamshell torso and pelvis cavities.",
            OutfitPreset::Stylized => "Cartoon, chibi and creature figures. Human ratios are relaxed; the narrow spots and where limbs branch off lead.",
        }
    }
    /// Name sent to the Blender solver.
    pub fn key(self) -> &'static str {
        match self {
            OutfitPreset::Standard => "standard",
            OutfitPreset::Armored => "armored",
            OutfitPreset::Stylized => "stylized",
        }
    }
    /// How much the canonical proportions count against the measured cross-section pinches (0..1).
    pub fn landmark_weight(self) -> f32 {
        match self {
            OutfitPreset::Standard => 0.5,
            OutfitPreset::Armored => 0.8,
            OutfitPreset::Stylized => 0.15,
        }
    }
    /// Pull towards the middle of each proportional window (armour hides the real crease).
    pub fn centre_bias(self) -> f32 {
        match self {
            OutfitPreset::Armored => 0.6,
            _ => 0.0,
        }
    }
    /// How far a landmark may move from the measured spot, as a share of the figure's height.
    pub fn search(self) -> f32 {
        match self {
            OutfitPreset::Standard => 0.035,
            OutfitPreset::Armored => 0.06,
            OutfitPreset::Stylized => 0.03,
        }
    }
    /// Extra room around each proportional window (stylized figures sit outside human ratios).
    pub fn slack(self) -> f32 {
        match self {
            OutfitPreset::Standard => 0.0,
            OutfitPreset::Armored => 0.01,
            OutfitPreset::Stylized => 0.06,
        }
    }
}

/// What a landmark's window is measured along.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Span {
    /// Share of the standing height, from the sole.
    Height,
    /// Share of the arm from the shoulder joint to this figure's own wrist joint, found from its bones
    /// (forearm bone ratio, hand length and the forearm-to-palm shape: see skeleton.rs).
    ShoulderToWrist,
}

/// Canonical hand length as a share of standing height (wrist crease to fingertip).
pub const HAND_FRACTION: f32 = 0.108;

impl Span {
    pub fn label(self) -> &'static str {
        match self {
            Span::Height => "of height",
            Span::ShoulderToWrist => "of shoulder–wrist span",
        }
    }
}

/// One entry of the surface-anatomy knowledge base.
pub struct Landmark {
    pub region: Region,
    pub name: &'static str,
    /// The surface feature it is found at.
    pub surface: &'static str,
    pub span: Span,
    /// Canonical window (fractions along `span`).
    pub window: (f32, f32),
    /// What the cut keeps intact.
    pub keeps: &'static str,
    /// The outfit rim the Armored preset looks for here.
    pub rim: &'static str,
}

/// Surface-anatomy joint landmarks for a standing 7.5- to 8-head figure.
pub const LANDMARKS: [Landmark; 8] = [
    Landmark { region: Region::Neck, name: "Cervical / Neck Pivot", surface: "C7 / suprasternal notch transition", span: Span::Height, window: (0.85, 0.87), keeps: "collars and hoods stay on the torso shell; the neck socket is recessed", rim: "collar / hood" },
    Landmark { region: Region::Shoulder, name: "Glenohumeral / Shoulder", surface: "acromion / axillary fold (upper torso–arm pinch)", span: Span::Height, window: (0.81, 0.83), keeps: "shoulder armour and lapels are not sliced", rim: "pauldron overhang" },
    // arm joints are placed along this figure's own shoulder → wrist span (the wrist found from its bones,
    // see skeleton.rs): the elbow where the humerus ends (humerus / (humerus + forearm) ≈ 0.56), the
    // wrist swivel-peg just above the radiocarpal joint, on the styloid narrowing
    Landmark { region: Region::Elbow, name: "Humeroulnar / Elbow Hinge", surface: "end of the humerus: cubital fossa / olecranon", span: Span::ShoulderToWrist, window: (0.54, 0.58), keeps: "the hinge sits in the arm's own narrowing", rim: "elbow plate" },
    Landmark { region: Region::Wrist, name: "Radiocarpal / Wrist Swivel-Peg", surface: "distal radius / ulna styloid narrowing", span: Span::ShoulderToWrist, window: (0.95, 1.0), keeps: "sleeve cuffs stay on the forearm", rim: "gauntlet / sleeve cuff" },
    Landmark { region: Region::Waist, name: "Iliac Crest / Beltline", surface: "iliac crest / beltline", span: Span::Height, window: (0.58, 0.60), keeps: "front/back clamshell torso (split only when the user enables the Beltline split)", rim: "belt / cuirass rim" },
    Landmark { region: Region::Hip, name: "Acetabular / Hip & Pelvis", surface: "hip / inguinal crease", span: Span::Height, window: (0.50, 0.53), keeps: "front/back clamshell pelvis", rim: "skirt / robe / kilt hem" },
    Landmark { region: Region::Knee, name: "Tibiofemoral / Knee Hinge", surface: "patellar / popliteal pinch", span: Span::Height, window: (0.27, 0.29), keeps: "the hinge sits in the leg's own narrowing", rim: "knee plate" },
    Landmark { region: Region::Ankle, name: "Talocrural / Ankle", surface: "malleolar narrowing above the heel", span: Span::Height, window: (0.05, 0.07), keeps: "boot tops stay whole on the lower leg", rim: "boot top / greave" },
];

pub fn landmark(region: Region) -> Option<&'static Landmark> {
    LANDMARKS.iter().find(|l| l.region == region)
}

/// The four joint families the auto-splitter sorts every joint into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JointClass {
    Hinge,
    BallSocket,
    SwivelPeg,
    Clamshell,
}

impl JointClass {
    pub fn label(self) -> &'static str {
        match self {
            JointClass::Hinge => "Hinge",
            JointClass::BallSocket => "Ball-and-Socket",
            JointClass::SwivelPeg => "Swivel Peg",
            JointClass::Clamshell => "Clamshell Cavity",
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            JointClass::Hinge => Color32::from_rgb(255, 150, 60),
            JointClass::BallSocket => Color32::from_rgb(255, 110, 170),
            JointClass::SwivelPeg => Color32::from_rgb(70, 210, 200),
            JointClass::Clamshell => Color32::from_rgb(250, 220, 70),
        }
    }
    pub const ALL: [JointClass; 4] = [JointClass::Hinge, JointClass::BallSocket, JointClass::SwivelPeg, JointClass::Clamshell];
}

pub fn joint_class(s: &Suggestion) -> JointClass {
    if s.cavity {
        return JointClass::Clamshell;
    }
    match s.kind {
        JointKind::Hinge | JointKind::DoublePin => JointClass::Hinge,
        JointKind::Ball | JointKind::TBar => JointClass::BallSocket,
        JointKind::Peg => JointClass::SwivelPeg,
        JointKind::SwivelHinge => {
            if s.region == Region::Wrist {
                JointClass::SwivelPeg
            } else {
                JointClass::BallSocket
            }
        }
    }
}

/// Pass 1: canonical orientation and bilateral symmetry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orientation {
    /// Viewport axis the figure stands along (1 = Y is up, as it should be).
    pub up_axis: usize,
    pub upside_down: bool,
    /// Feet point to -Z: the figure faces away from the front view.
    pub faces_back: bool,
    /// The bilateral symmetry plane X = sym_x.
    pub sym_x: f32,
    /// 1 = perfectly mirror-symmetric outline.
    pub sym_score: f32,
}

impl Orientation {
    /// Turns that bring the figure to +Y up (Blender +Z) facing +Z (Blender -Y):
    /// (Blender axis for App::rotate_model, degrees).
    pub fn fixes(&self) -> Vec<(usize, f32)> {
        match self.up_axis {
            0 => vec![(1, -90.0)],
            2 => vec![(0, -90.0)],
            _ if self.upside_down => vec![(0, 180.0)],
            _ if self.faces_back => vec![(2, 180.0)],
            _ => vec![],
        }
    }
}

fn sample_points(model: &Model, max: usize) -> Vec<V3> {
    let n: usize = model.parts.iter().filter(|p| p.visible).map(|p| p.positions.len()).sum();
    let step = (n / max.max(1)).max(1);
    let mut pts: Vec<V3> = model.parts.iter().filter(|p| p.visible).flat_map(|p| p.positions.iter().copied()).step_by(step).collect();
    // low-poly meshes: sample the triangles too, so long faces still show up in every height band
    if n < 30_000 {
        let (lo, hi) = model.bounds();
        let s = ((hi[1] - lo[1]) / 150.0).max(1e-3);
        for p in model.parts.iter().filter(|p| p.visible) {
            for t in &p.tris {
                let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
                let k = (length(sub(b, a)).max(length(sub(c, a))).max(length(sub(c, b))) / s).ceil().clamp(1.0, 40.0) as usize;
                if k < 2 {
                    continue;
                }
                for i in 0..=k {
                    for j in 0..=(k - i) {
                        let (u, v) = (i as f32 / k as f32, j as f32 / k as f32);
                        pts.push(add(a, add(scale(sub(b, a), u), scale(sub(c, a), v))));
                    }
                }
                if pts.len() > 4 * max {
                    return pts;
                }
            }
        }
    }
    pts
}

/// Up axis, facing and the bilateral symmetry plane of a figure.
pub fn study_orientation(model: &Model) -> Orientation {
    let pts = sample_points(model, 150_000);
    let (lo, hi) = model.bounds();
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut o = Orientation { up_axis: 1, upside_down: false, faces_back: false, sym_x: (lo[0] + hi[0]) * 0.5, sym_score: 0.0 };
    // the standing height is the longest side, unless it's only a little longer (T-pose arms)
    let up = (0..3).max_by(|&a, &b| ext[a].partial_cmp(&ext[b]).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(1);
    if up != 1 && ext[up] > 1.25 * ext[1] {
        o.up_axis = up;
        return o;
    }
    let h = ext[1];
    if h < 1e-3 || pts.is_empty() {
        return o;
    }
    // upside down: two blobs (feet) spread wide at the top, one narrow blob (head) at the bottom
    let band = |y0: f32, y1: f32| -> (usize, f32) {
        let mut xs: Vec<f32> = pts.iter().filter(|p| p[1] >= y0 && p[1] <= y1).map(|p| p[0]).collect();
        if xs.is_empty() {
            return (0, 0.0);
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let blobs = 1 + xs.windows(2).filter(|w| w[1] - w[0] > 0.03 * h).count();
        (blobs, xs[xs.len() - 1] - xs[0])
    };
    let (bottom_n, bottom_w) = band(lo[1], lo[1] + 0.04 * h);
    let (top_n, top_w) = band(hi[1] - 0.04 * h, hi[1]);
    o.upside_down = top_n == 2 && bottom_n == 1 && top_w > 1.3 * bottom_w;
    // facing: the toes reach further forwards (+Z) past the shins than the heels reach back
    let z_range = |y0: f32, y1: f32| -> Option<(f32, f32)> {
        let zs: Vec<f32> = pts.iter().filter(|p| p[1] >= y0 && p[1] <= y1).map(|p| p[2]).collect();
        (!zs.is_empty()).then(|| (zs.iter().copied().fold(f32::MAX, f32::min), zs.iter().copied().fold(f32::MIN, f32::max)))
    };
    if let (Some(feet), Some(shins)) = (z_range(lo[1], lo[1] + 0.05 * h), z_range(lo[1] + 0.10 * h, lo[1] + 0.25 * h)) {
        let forward = (feet.1 - shins.1) - (shins.0 - feet.0);
        o.faces_back = !o.upside_down && forward < -0.02 * h;
    }
    // bilateral symmetry plane: the X that best mirrors the left and right outline in every band
    const B: usize = 48;
    let mut bands = vec![(f32::MAX, f32::MIN); B];
    for p in &pts {
        let i = (((p[1] - lo[1]) / h * B as f32) as usize).min(B - 1);
        bands[i].0 = bands[i].0.min(p[0]);
        bands[i].1 = bands[i].1.max(p[0]);
    }
    let valid: Vec<(f32, f32)> = bands.into_iter().filter(|b| b.1 >= b.0).collect();
    let w = ext[0].max(1e-3);
    let cx = (lo[0] + hi[0]) * 0.5;
    let mut best = (cx, f32::MAX);
    for k in 0..=40 {
        let c = cx + (k as f32 / 20.0 - 1.0) * 0.06 * w;
        let err = valid.iter().map(|(a, b)| (a + b - 2.0 * c).abs()).sum::<f32>() / valid.len().max(1) as f32;
        if err < best.1 {
            best = (c, err);
        }
    }
    o.sym_x = best.0;
    o.sym_score = (1.0 - best.1 / (0.25 * w)).clamp(0.0, 1.0);
    o
}

fn loop_area(l: &[[f32; 2]]) -> f32 {
    let mut a = 0.0;
    for i in 0..l.len() {
        let (p, q) = (l[i], l[(i + 1) % l.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    (a * 0.5).abs()
}

/// The limb's cross-section at `p` across `n`: (area mm², centre, outline loop), all in 3D.
pub fn section_at(part: &Part, p: V3, n: V3) -> Option<(f32, V3, Vec<V3>)> {
    let (l, u, v) = limb_outline(part, p, n)?;
    let to3 = |q: [f32; 2]| add(p, add(scale(u, q[0]), scale(v, q[1])));
    Some((loop_area(&l), to3(outline_centre(&l)), l.iter().map(|q| to3(*q)).collect()))
}

/// The triangles of `part` near `c` (box test), so repeated cross-sections stay fast on big meshes.
pub fn local_patch(part: &Part, c: V3, r: f32) -> Part {
    let mut out = Part::new(&part.name, part.color);
    let mut map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let near = |p: V3| (0..3).all(|k| (p[k] - c[k]).abs() <= r);
    // the box test over every triangle runs on all cores; the (much smaller) patch is then rebuilt
    // in the original triangle order, so the result is identical to the one-core version
    use rayon::prelude::*;
    let hits: Vec<[u32; 3]> = part.tris.par_iter().filter(|t| t.iter().any(|&i| near(part.positions[i as usize]))).copied().collect();
    for t in &hits {
        let mut nt = [0u32; 3];
        for k in 0..3 {
            let len = map.len() as u32;
            let id = *map.entry(t[k]).or_insert(len);
            if id == len {
                out.positions.push(part.positions[t[k] as usize]);
            }
            nt[k] = id;
        }
        out.tris.push(nt);
    }
    out
}

/// How one landmark was placed (shown in the auto-splitter's table).
#[derive(Clone, Debug)]
pub struct Fused {
    pub joint: String,
    pub landmark: &'static str,
    pub span: Span,
    pub window: (f32, f32),
    /// Where the measured pinch put it and where it ended up (fractions along `span`).
    pub measured: f32,
    pub fused: f32,
}

/// Everything the auto-splitter found, for the preview before cutting.
#[derive(Clone, Debug)]
pub struct AutoSeg {
    pub preset: OutfitPreset,
    pub suggestions: Vec<Suggestion>,
    /// The cross-section ring at each suggestion's cut (same order as `suggestions`; may be empty).
    pub rings: Vec<Vec<V3>>,
    /// Pass 2: the five limb extremities (head, hands, feet).
    pub extremities: Vec<(&'static str, V3)>,
    pub orientation: Orientation,
    pub table: Vec<Fused>,
    pub notes: Vec<String>,
    /// Parts suggested as front/back clamshells (Armored preset).
    pub cavities: Vec<&'static str>,
    pub pose: &'static str,
    /// Measured head count (standing height / head height).
    pub heads: f32,
}

/// Canonical placement when the pinch scan can't see the limbs (legs hidden under a robe, creature
/// bodies): every joint from the proportional windows, centred in the local cross-section.
pub fn canonical_layout(model: &Model, sym_x: f32) -> Vec<Suggestion> {
    let (lo, hi) = model.bounds();
    let h = hi[1] - lo[1];
    let zc = (lo[2] + hi[2]) * 0.5;
    let y = |f: f32| lo[1] + f * h;
    let mid = |r: Region| landmark(r).map(|l| (l.window.0 + l.window.1) * 0.5).unwrap_or(0.5);
    let mut out = vec![
        Suggestion::new(Region::Neck, 0, [sym_x, y(mid(Region::Neck)), zc], [0.0, 1.0, 0.0], 5.0, "canonical"),
        Suggestion::new(Region::Waist, 0, [sym_x, y(mid(Region::Waist)), zc], [0.0, -1.0, 0.0], 6.0, "canonical"),
    ];
    for side in [1.0f32, -1.0] {
        let s = side as i8;
        let x = |k: f32| sym_x + side * k * h;
        let shoulder = [x(0.115), y(mid(Region::Shoulder)), zc];
        let wrist = [x(0.16), y(0.485), zc];
        let arm = normalize(sub(wrist, shoulder));
        out.push(Suggestion::new(Region::Shoulder, s, shoulder, [side, 0.0, 0.0], 6.0, "canonical"));
        out.push(Suggestion::new(Region::Elbow, s, lerp(shoulder, wrist, 0.52), arm, 5.0, "canonical"));
        out.push(Suggestion::new(Region::Wrist, s, wrist, arm, 3.5, "canonical"));
        out.push(Suggestion::new(Region::Hip, s, [x(0.05), y(mid(Region::Hip)), zc], [side * 0.55, -0.83, 0.0], 7.0, "canonical"));
        out.push(Suggestion::new(Region::Knee, s, [x(0.055), y(mid(Region::Knee)), zc], [0.0, -1.0, 0.0], 5.0, "canonical"));
        let mut a = Suggestion::new(Region::Ankle, s, [x(0.05), y(mid(Region::Ankle)), zc], [0.0, -1.0, 0.0], 4.0, "canonical");
        a.hinge_deg = 90.0;
        out.push(a);
    }
    for s in out.iter_mut() {
        if s.region == Region::Shoulder {
            continue;
        }
        if let Some(ti) = crate::scan_ui::find_target(model, s.point, 0.06 * h) {
            // arms down / hands on thighs: the merged slice's centre is in the body, so keep the limb
            if let Some((c, _, _)) = snap_to_center(&model.parts[ti], s.point, s.normal, s.diameter).filter(|(c, _, _)| crate::contain::stays_in_limb(s, *c)) {
                s.point = c;
            }
        }
    }
    out.sort_by_key(|s| (s.region.order(), -s.side));
    out
}

/// Auto-Detect Joints: the multi-pass offline solver.
///  1. canonical orientation & bilateral symmetry,
///  2. topological extremity tracing (head, hands, feet) from the torso core along each limb,
///  3. anatomical landmark + cross-section pinch fusion under the outfit preset, snapped to the
///     limb's own centre line and classified (Hinge, Ball-and-Socket, Swivel Peg, Clamshell Cavity),
///  4. preview data (rings, cut planes, pivots) so nothing is cut before the user agrees.
pub fn auto_detect(model: &Model, preset: OutfitPreset) -> Result<AutoSeg, String> {
    auto_detect_with_pose(model, preset, crate::anatomy::PoseMode::Auto)
}

/// Same, with an explicit pose mode (`Auto`, `T-Pose / A-Pose`, `Arms Down by Side`).
pub fn auto_detect_with_pose(model: &Model, preset: OutfitPreset, pose: crate::anatomy::PoseMode) -> Result<AutoSeg, String> {
    let tt = std::time::Instant::now();
    let orientation = study_orientation(model);
    crate::app::time_log("autoseg: orientation", tt);
    let tt = std::time::Instant::now();
    if orientation.up_axis != 1 {
        return Err("The figure is lying down. Use 'Stand upright' (or Resize & Orient) first.".into());
    }
    let (lo, hi) = model.bounds();
    let h = hi[1] - lo[1];
    let mut notes: Vec<String> = Vec::new();
    let (mut sugg, pose) = match scan_geometric_with_pose(model, pose) {
        Ok(r) => (r.suggestions, r.pose),
        Err(e) if e.contains("legs") || e.contains("neck") || e.contains("chest") => {
            notes.push(format!("{e} Every joint was placed from canonical proportions instead (legs under a robe, or a creature body): check them before cutting."));
            (canonical_layout(model, orientation.sym_x), "canonical layout (limbs hidden)")
        }
        Err(e) => return Err(e),
    };
    crate::app::time_log("autoseg: geometric scan", tt);
    let tt = std::time::Instant::now();
    // ---- pass 2: extremities, traced from the torso core along each limb
    let pts = sample_points(model, 300_000);
    let mut extremities: Vec<(&'static str, V3)> = Vec::new();
    if let Some(top) = pts.iter().copied().max_by(|a, b| a[1].partial_cmp(&b[1]).unwrap()) {
        extremities.push(("Head", top));
    }
    let get = |sugg: &[Suggestion], r: Region, side: i8| sugg.iter().find(|s| s.region == r && s.side == side).map(|s| s.point);
    let mut tips: [Option<V3>; 2] = [None, None];
    for (k, side) in [(0usize, 1i8), (1, -1i8)] {
        if let (Some(sh), Some(wr)) = (get(&sugg, Region::Shoulder, side), get(&sugg, Region::Wrist, side)) {
            // along the forearm (elbow to wrist) where there is an elbow: with the arms down the
            // shoulder-to-wrist line runs close to the hip and thigh, and a wide search there finds
            // the leg instead of the fingertips
            let el = get(&sugg, Region::Elbow, side).filter(|e| length(sub(wr, *e)) > 0.05 * h);
            let (sh, r) = match el {
                Some(e) => (e, 0.05 * h),
                None => (sh, 0.08 * h),
            };
            let axis = normalize(sub(wr, sh));
            let tip = pts
                .iter()
                .copied()
                .filter(|p| {
                    let d = sub(*p, sh);
                    let t = dot(d, axis);
                    t > 0.0 && length(sub(d, scale(axis, t))) < r
                })
                .max_by(|a, b| dot(sub(*a, sh), axis).partial_cmp(&dot(sub(*b, sh), axis)).unwrap());
            if let Some(t) = tip {
                tips[k] = Some(t);
                extremities.push((if side > 0 { "Hand L" } else { "Hand R" }, t));
            }
        }
        let foot = pts.iter().copied().filter(|p| (p[0] - orientation.sym_x) * side as f32 > 0.0).min_by(|a, b| a[1].partial_cmp(&b[1]).unwrap());
        if let Some(f) = foot {
            extremities.push((if side > 0 { "Foot L" } else { "Foot R" }, f));
        }
    }
    // ---- the skeleton under the flesh: this figure's own wrist on each arm, from three clues
    let mut wrists: [Option<crate::skeleton::WristEstimate>; 2] = [None, None];
    for (k, side) in [(0usize, 1i8), (1, -1i8)] {
        if let (Some(sh), Some(tip)) = (get(&sugg, Region::Shoulder, side), tips[k]) {
            if let Some(est) = crate::skeleton::find_wrist(model, sh, get(&sugg, Region::Elbow, side), tip) {
                let reach = length(sub(tip, sh)).max(1e-3);
                notes.push(format!(
                    "Wrist {}: found at {:.0}% of the arm from {}.",
                    if side > 0 { "L" } else { "R" },
                    100.0 * est.at / reach,
                    est.clues.iter().map(|(c, t)| format!("{c} {:.0}%", 100.0 * t / reach)).collect::<Vec<_>>().join(", ")
                ));
                wrists[k] = Some(est);
            }
        }
    }
    crate::app::time_log("autoseg: extremities + wrists", tt);
    let tt = std::time::Instant::now();
    // ---- pass 3: landmark + pinch fusion
    let w = preset.landmark_weight();
    let cb = preset.centre_bias();
    let slack = preset.slack();
    let reach = preset.search() * h;
    let mut table = Vec::new();
    // shoulders first, so elbows and wrists are measured along the fused arm
    let mut order: Vec<usize> = (0..sugg.len()).collect();
    order.sort_by_key(|&i| if sugg[i].region == Region::Shoulder { 0 } else { 1 });
    for i in order {
        if sugg[i].locked {
            continue;
        }
        let s = sugg[i].clone();
        let Some(lm) = landmark(s.region) else { continue };
        let tip = tips[if s.side > 0 { 0 } else { 1 }];
        let (origin, axis, len) = match lm.span {
            Span::Height => ([s.point[0], lo[1], s.point[2]], [0.0, 1.0, 0.0], h),
            Span::ShoulderToWrist => match (get(&sugg, Region::Shoulder, s.side), &wrists[if s.side > 0 { 0 } else { 1 }], tip, get(&sugg, Region::Wrist, s.side)) {
                // this figure's own wrist joint, from its bones (shoulder moved by fusion: re-anchor)
                (Some(a), Some(est), _, _) => (a, est.axis, est.at + dot(sub(est.shoulder, a), est.axis)),
                // no fingertip found: fall back to a canonical hand length
                (Some(a), None, Some(t), _) => {
                    let ax = normalize(sub(t, a));
                    let reach = length(sub(t, a));
                    (a, ax, (reach - HAND_FRACTION * h).max(0.6 * reach))
                }
                (Some(a), None, None, Some(b)) => (a, normalize(sub(b, a)), length(sub(b, a))),
                _ => continue,
            },
        };
        if len < 1e-3 {
            continue;
        }
        let Some(ti) = crate::scan_ui::find_target(model, s.point, s.diameter.max(0.03 * h)) else { continue };
        let patch = local_patch(&model.parts[ti], s.point, 0.16 * h);
        let n = normalize(s.normal);
        let f_seed = dot(sub(s.point, origin), axis) / len;
        let (w_lo, w_hi) = (lm.window.0 - slack, lm.window.1 + slack);
        let w_mid = (lm.window.0 + lm.window.1) * 0.5;
        let a0 = section_at(&patch, s.point, n).map(|x| x.0).filter(|a| *a > 1e-6);
        // the 17 trial cross-sections are independent: slice them on all cores, then pick the best
        // in the same order as before (first lowest score wins)
        let scored: Vec<(f32, f32)> = {
            use rayon::prelude::*;
            (0..=16).into_par_iter().map(|k| {
            let off = reach * (k as f32 / 8.0 - 1.0);
            let f = f_seed + off / len;
            let outside = if f < w_lo {
                w_lo - f
            } else if f > w_hi {
                f - w_hi
            } else {
                0.0
            };
            let canon = ((1.0 - cb) * outside + cb * (f - w_mid).abs()) / 0.05;
            let pinch = match a0 {
                // a section far smaller than the limb is the rounded end of a separate shell (an
                // overlapping head or hand), not a joint crease
                Some(a0) => section_at(&patch, add(s.point, scale(axis, off)), n).map(|x| x.0 / a0).map(|r| if r < 0.5 { 2.0 } else { r.clamp(0.0, 2.0) }).unwrap_or(2.5),
                None => 1.0,
            };
            let score = w * canon + (1.0 - w) * pinch + 0.15 * off.abs() / reach;
            (score, off)
            }).collect()
        };
        let mut best = (f32::MAX, 0.0f32);
        for (score, off) in scored {
            if score < best.0 {
                best = (score, off);
            }
        }
        let off = best.1;
        let mut p = add(s.point, scale(axis, off));
        // Snap to Part Center: onto the limb's own centre line (the shoulder stays at the torso edge)
        if s.region != Region::Shoulder {
            if let Some((_, c, _)) = section_at(&patch, p, n) {
                if length(sub(c, p)) < 0.06 * h {
                    p = c;
                }
            }
        }
        let t = &mut sugg[i];
        t.point = p;
        if t.region == Region::Neck && t.depth > 0.0 {
            // keep the head's pivot at the skull base
            t.depth = (t.depth - off * axis[1]).clamp(3.0, 0.12 * h);
        }
        t.source = "offline anatomy engine";
        table.push(Fused { joint: t.name(), landmark: lm.name, span: lm.span, window: lm.window, measured: f_seed, fused: f_seed + off / len });
    }
    // the bicep swivel follows the fused shoulder and elbow
    for side in [1i8, -1] {
        if let (Some(sh), Some(el)) = (get(&sugg, Region::Shoulder, side), get(&sugg, Region::Elbow, side)) {
            if let Some(b) = sugg.iter_mut().find(|s| s.region == Region::Bicep && s.side == side && !s.locked) {
                let y = lerp(sh, el, 0.36)[1];
                let dy = y - b.point[1];
                if dy.abs() < 0.03 * h {
                    b.point[1] = y;
                }
            }
        }
    }
    // ---- armour rims and clamshell cavities (Armored preset)
    let mut cavities = Vec::new();
    if preset == OutfitPreset::Armored {
        let step = 0.008 * h;
        const K: i32 = 9;
        for s in sugg.iter_mut().filter(|s| !s.locked) {
            let Some(lm) = landmark(s.region) else { continue };
            if s.region == Region::Shoulder {
                // the shoulder cut stays at the torso edge, under any pauldron
                continue;
            }
            let Some(ti) = crate::scan_ui::find_target(model, s.point, s.diameter.max(0.03 * h)) else { continue };
            let patch = local_patch(&model.parts[ti], s.point, 0.12 * h);
            let n = normalize(s.normal);
            // area profile across the seam (negative = body side, positive = the next part)
            let prof: Vec<(f32, f32)> = (-K..=K)
                .filter_map(|k| {
                    let d = k as f32 * step;
                    section_at(&patch, add(s.point, scale(n, d)), n).map(|x| (d, x.0))
                })
                .collect();
            if prof.len() < 5 {
                continue;
            }
            // the limb core: the narrowest section near the seam
            let core = prof.iter().filter(|(d, _)| d.abs() <= 4.0 * step).map(|x| x.1).fold(f32::MAX, f32::min);
            if !(core > 1e-6 && core < f32::MAX) {
                continue;
            }
            // a rim is a ring: the outline widens sharply, then narrows back to the limb (a collar, cuff,
            // greave, plate edge or hem), unlike a head or a hand that just stays wide
            let mut rims: Vec<(f32, f32)> = Vec::new();
            let mut i = 0;
            while i < prof.len() {
                if prof[i].1 > 1.35 * core && i > 0 && prof[i - 1].1 <= 1.2 * core {
                    let start = i;
                    while i + 1 < prof.len() && prof[i + 1].1 > 1.2 * core {
                        i += 1;
                    }
                    // ...and is short next to the limb's own width (a hand or a head is not a rim)
                    let core_d = 2.0 * (core / std::f32::consts::PI).sqrt();
                    if i + 1 < prof.len() && prof[i].0 - prof[start].0 <= (1.0 * core_d).max(2.0 * step) {
                        rims.push((prof[start].0, prof[i].0));
                    }
                }
                i += 1;
            }
            // the rim that crosses or overhangs the seam: boot tops rise up the shin (kept on the boot),
            // every other rim hangs onto the next part (kept on the body side)
            let pick = if s.region == Region::Ankle {
                rims.iter().filter(|r| r.0 < 0.5 * step).max_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
            } else {
                rims.iter().filter(|r| r.1 > -0.5 * step).min_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
            };
            if let Some(&(start, end)) = pick {
                let on_child = s.region == Region::Ankle;
                let reach = if on_child { -start } else { end };
                s.garment_depth = (reach.max(0.0) + 0.5 * step + 0.5).clamp(1.0, 12.0);
                s.garment_on_child = on_child;
                notes.push(format!(
                    "{}: {} ({:.1}–{:.1} mm from the seam) is kept whole on the {} with a recessed pocket {:.1} mm deep.",
                    s.name(),
                    lm.rim,
                    start,
                    end,
                    if on_child { "lower part" } else { "body side" },
                    s.garment_depth
                ));
            }
        }
        for s in sugg.iter_mut().filter(|s| matches!(s.region, Region::Waist | Region::Hip)) {
            s.cavity = true;
        }
        cavities = vec!["Torso"];
        notes.push("The torso is suggested as the front/back clamshell, so armour plates aren't sliced through.".into());
    }
    // ---- proportion check
    let neck_y = get(&sugg, Region::Neck, 0).map(|p| p[1]).unwrap_or(lo[1] + 0.86 * h);
    let heads = h / (hi[1] - neck_y).max(1e-3);
    if preset == OutfitPreset::Standard && !(6.8..=9.0).contains(&heads) {
        notes.push(format!("This figure measures about {heads:.1} heads tall; the canonical windows are tuned for 7.5–8 heads. If joints land off, try the Stylized preset."));
    }
    if orientation.sym_score < 0.8 {
        notes.push(format!("The outline is only {:.0}% mirror-symmetric (a turned head or a pose): check left and right before cutting.", orientation.sym_score * 100.0));
    }
    // ---- pass 4: preview rings at every cut
    use rayon::prelude::*;
    let rings = sugg
        .par_iter()
        .map(|s| {
            let (p, n) = s.cut_plane();
            crate::scan_ui::find_target(model, p, s.diameter.max(4.0)).and_then(|ti| section_at(&model.parts[ti], p, n)).map(|x| x.2).unwrap_or_default()
        })
        .collect();
    crate::app::time_log("autoseg: fusion + rest", tt);
    Ok(AutoSeg { preset, suggestions: sugg, rings, extremities, orientation, table, notes, cavities, pose, heads })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_piece(extra: Option<Part>) -> Model {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        if let Some(e) = extra {
            one.append(&e);
        }
        fig.parts = vec![one];
        fig
    }

    #[test]
    fn knowledge_base_matches_the_surface_anatomy_windows() {
        let w = |r: Region| landmark(r).unwrap().window;
        assert_eq!(w(Region::Neck), (0.85, 0.87));
        assert_eq!(w(Region::Shoulder), (0.81, 0.83));
        // arm joints follow the figure's own bones: the elbow where the humerus ends, the wrist peg
        // just above this figure's own wrist joint
        let e = crate::skeleton::ELBOW_OF_ARM;
        assert!(w(Region::Elbow).0 <= e && w(Region::Elbow).1 >= e);
        assert!(w(Region::Wrist).0 < 1.0 && w(Region::Wrist).1 <= 1.0);
        assert_eq!(w(Region::Waist), (0.58, 0.60));
        assert_eq!(w(Region::Hip), (0.50, 0.53));
        assert_eq!(w(Region::Knee), (0.27, 0.29));
        assert_eq!(w(Region::Ankle), (0.05, 0.07));
        assert!(OutfitPreset::Armored.landmark_weight() > OutfitPreset::Standard.landmark_weight());
        assert!(OutfitPreset::Stylized.landmark_weight() < OutfitPreset::Standard.landmark_weight());
    }

    #[test]
    fn every_preset_auto_splits_the_test_figure_into_watertight_parts() {
        let fig = one_piece(None);
        let o = study_orientation(&fig);
        assert_eq!(o.up_axis, 1);
        assert!(!o.faces_back && !o.upside_down, "{o:?}");
        assert!(o.sym_x.abs() < 0.5 && o.sym_score > 0.9, "{o:?}");
        for preset in OutfitPreset::ALL {
            let seg = auto_detect(&fig, preset).expect("auto-detect");
            assert_eq!(seg.suggestions.len(), 20, "{preset:?}");
            assert_eq!(seg.extremities.len(), 5, "{:?}", seg.extremities);
            assert!(seg.rings.iter().filter(|r| r.len() >= 3).count() >= 16, "{preset:?}");
            for f in &seg.table {
                println!("{preset:?} {:<12} {:<34} measured {:.3} → fused {:.3} (window {:?} {})", f.joint, f.landmark, f.measured, f.fused, f.window, f.span.label());
            }
            let planes = crate::separate_ui::separation_planes(&seg.suggestions, 140.0);
            let (sep, made, skipped) = crate::separate_ui::separate_model(&fig, &planes);
            assert!(made.len() >= 14, "{preset:?}: made {made:?} skipped {skipped:?}");
            assert!(sep.manifold_report().is_watertight(), "{preset:?}: {}", sep.manifold_report().summary());
            let classes: Vec<JointClass> = seg.suggestions.iter().map(joint_class).collect();
            assert!(classes.contains(&JointClass::Hinge) && classes.contains(&JointClass::SwivelPeg) && classes.contains(&JointClass::BallSocket));
            assert_eq!(classes.contains(&JointClass::Clamshell), preset == OutfitPreset::Armored);
        }
    }

    #[test]
    fn armored_preset_keeps_a_collar_whole_with_a_recessed_pocket() {
        // a stiff stand-up collar round the neck (bare neck above and below it)
        let mut collar = make_tube([0.0, 115.5, 0.0], 4.3, 7.8, 3.0, 24);
        collar.name = "collar".into();
        let fig = one_piece(Some(collar));
        let std = auto_detect(&fig, OutfitPreset::Standard).unwrap();
        // a bare figure gets no pockets: heads and hands are not collars and cuffs
        let bare = auto_detect(&one_piece(None), OutfitPreset::Armored).unwrap();
        assert!(bare.suggestions.iter().all(|s| s.garment_depth == 0.0), "{:?}", bare.notes);
        let arm = auto_detect(&fig, OutfitPreset::Armored).unwrap();
        let neck = |s: &AutoSeg| s.suggestions.iter().find(|x| x.region == Region::Neck).unwrap().clone();
        assert_eq!(neck(&std).garment_depth, 0.0);
        let n = neck(&arm);
        println!("armored neck at {:?}, pocket {} mm; notes {:?}", n.point, n.garment_depth, arm.notes);
        // the collar (114–117 mm) stays whole on the torso: a recessed pocket, or a neck cut that clears it
        assert!((n.garment_depth > 0.0 && !n.garment_on_child) || n.point[1] >= 117.0, "{:?} {:?}", n.point, arm.notes);
        assert_eq!(arm.cavities, vec!["Torso"]);
    }

    #[test]
    fn lying_and_backwards_figures_are_turned_upright() {
        let mut fig = one_piece(None);
        // lying on its back along Z
        for p in fig.parts[0].positions.iter_mut() {
            *p = [p[0], -p[2], p[1]];
        }
        assert_eq!(study_orientation(&fig).fixes(), vec![(0, -90.0)]);
        let mut back = one_piece(None);
        for p in back.parts[0].positions.iter_mut() {
            *p = [-p[0], p[1], -p[2]];
        }
        assert!(study_orientation(&back).faces_back, "{:?} vs front {:?}", study_orientation(&back), study_orientation(&one_piece(None)));
        assert_eq!(study_orientation(&back).fixes(), vec![(2, 180.0)]);
    }

    #[test]
    fn robed_figure_falls_back_to_canonical_proportions() {
        // a long robe hides the legs: one solid cone from the waist to the floor
        // (stacked in short rings, like a real scanned robe's dense mesh)
        let mut robe = Part::new("robe", [120, 60, 60]);
        for k in 0..13 {
            let (y0, y1) = (2.0 + k as f32 * 6.0, 8.0 + k as f32 * 6.0);
            robe.append(&make_cylinder([0.0, y0, 0.0], [0.0, y1, 0.0], 17.0 - 5.0 * (y0 - 2.0) / 78.0, 17.0 - 5.0 * (y1 - 2.0) / 78.0, 32));
        }
        let fig = one_piece(Some(robe));
        if let Ok(r) = scan_geometric_with_pose(&fig, crate::anatomy::PoseMode::Auto) {
            for s in &r.suggestions { println!("{} {:?}", s.name(), s.point); }
            panic!("robe scan should fail: {}", r.pose);
        }
        let seg = auto_detect(&fig, OutfitPreset::Armored).expect("canonical fallback");
        assert!(seg.pose.contains("canonical"));
        assert!(seg.suggestions.iter().any(|s| s.region == Region::Knee));
    }
}
