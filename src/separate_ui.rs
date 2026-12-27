//! Step 3 · Separate Body Parts: split the figure into named, watertight body-part meshes (Head, Neck,
//! Torso, Pelvis, Upper Arm, Forearm, Hand, Thigh, Shin, Foot, left and right) before any joint is
//! placed, with visual cut planes or one-click anatomical auto-split, and the Body Parts Tree (eye,
//! solo, explode, measured thickness).

use crate::anatomy::{self, Region, Suggestion, LANDMARKS};
use crate::app::*;
use crate::canon::{self, CanonPreset, TorsoSplit};
use crate::mesh::*;
use crate::ui::{big_button, section};
use crate::xform::{CutPlane, CutRole};
use crate::engine::boolean::BoxSpec;
use eframe::egui::{self, Color32, RichText};

/// Body-part names the auto-split gives the piece each anatomical cut takes off.
fn piece_name(region: Region, side: i8) -> Option<String> {
    let s = match side {
        1 => " L",
        -1 => " R",
        _ => "",
    };
    let base = match region {
        Region::Shoulder => "Upper Arm",
        Region::Elbow => "Forearm",
        Region::Wrist => "Hand",
        Region::Diaphragm => "Abdomen",
        Region::Waist => "Pelvis",
        Region::Hip => "Thigh",
        Region::Knee => "Shin",
        Region::Ankle => "Foot",
        _ => return None,
    };
    Some(format!("{base}{s}"))
}

/// Separation cut planes from an anatomy scan, in cutting order (body outwards). The neck gives two:
/// "Neck" at mid-neck and "Head" just under the skull. Bicep / upper-thigh / boot spots are joints
/// inside a part, so they don't split anything here.
pub fn separation_planes(sugg: &[Suggestion], height: f32) -> Vec<CutPlane> {
    let reach = (0.03 * height).clamp(2.0, 8.0);
    let mut order: Vec<&Suggestion> = sugg.iter().collect();
    order.sort_by_key(|s| (s.region.order(), -s.side));
    let mut out = Vec::new();
    for s in order {
        let n = normalize(s.normal);
        let r = if s.cut_reach > 0.0 { s.cut_reach } else { reach.max(s.diameter * 0.8) };
        let role = match s.region {
            Region::Shoulder => CutRole::ShoulderSocket,
            Region::Diaphragm => CutRole::Diaphragm,
            Region::Waist => CutRole::Beltline,
            _ => CutRole::General,
        };
        let plane = |name: String, point: V3| CutPlane { name, point, normal: n, hinge_deg: s.hinge_deg, reach: r, enabled: true, auto: true, role };
        if s.region == Region::Neck {
            // the scan puts the head ball at the skull base: the Head comes off just under it, and the
            // Neck piece runs from there down to where the neck meets the shoulders (at least 4% of the
            // figure's height, so it's a real part)
            let skull = add(s.point, scale(n, (s.effective_depth() - 0.03 * height).max(0.0)));
            let neck_len = dot(sub(skull, s.point), n).max(0.04 * height);
            out.push(plane("Neck".into(), sub(skull, scale(n, neck_len))));
            out.push(plane("Head".into(), sub(skull, scale(n, 0.5))));
        } else if let Some(name) = piece_name(s.region, s.side) {
            out.push(plane(name, s.point));
        }
    }
    out
}

/// The da Vinci–guided separation planes. By default the torso stays one continuous clamshell:
/// the Waist/Pelvis plane is left out unless the user explicitly enables the Pelvic/Beltline split
/// (59%) or the Diaphragm / Ab Crunch split (64%). Those torso splits get a reach that spans the
/// whole torso, so the upper chest and trapezius stay intact while the split happens at the right
/// anatomical height.
pub fn separation_planes_guided(
    sugg: &[Suggestion],
    lo: V3,
    hi: V3,
    preset: CanonPreset,
    mode: TorsoSplit,
) -> Vec<CutPlane> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let mut out: Vec<CutPlane> = separation_planes(sugg, h)
        .into_iter()
        .filter(|c| !matches!(c.role, CutRole::Beltline | CutRole::Diaphragm))
        .collect();
    let cx = (lo[0] + hi[0]) * 0.5;
    let cz = (lo[2] + hi[2]) * 0.5;
    if let Some(lm) = mode.landmark() {
        if let Some(l) = canon::line_for(preset, lm) {
            let (name, role) = match mode {
                TorsoSplit::Beltline => ("Pelvis", CutRole::Beltline),
                TorsoSplit::Diaphragm => ("Abdomen", CutRole::Diaphragm),
                TorsoSplit::Locked => unreachable!(),
            };
            // the torso split goes after the arms are off, before the hip cuts (Region::ORDER)
            let plane = CutPlane {
                name: name.into(),
                point: [cx, lo[1] + l.mid() * h, cz],
                normal: [0.0, -1.0, 0.0],
                hinge_deg: 0.0,
                reach: 0.25 * h,
                enabled: true,
                auto: true,
                role,
            };
            // insert before the first hip / thigh plane so the pelvis and thighs split off it cleanly
            let pos = out
                .iter()
                .position(|c| matches!(c.role, CutRole::General) && (c.name.contains("Thigh") || c.name.contains("Hip")))
                .unwrap_or(out.len());
            out.insert(pos, plane);
        }
    }
    out
}

/// Apply separation planes: each cut-off piece is named after its plane (and remembers the part it
/// came from and the seam point, for joints later). The leftover body becomes "Torso".
/// Returns (separated model, parts made, planes skipped).
pub fn separate_model(model: &Model, planes: &[CutPlane]) -> (Model, Vec<String>, Vec<String>) {
    let mut m = model.clone();
    let (mut made, mut skipped) = (Vec::new(), Vec::new());
    for c in planes.iter().filter(|c| c.enabled) {
        let Some(ti) = crate::scan_ui::find_target(&m, c.point, c.reach) else {
            skipped.push(c.name.clone());
            continue;
        };
        match crate::app::cut_into(&mut m, ti, c.point, normalize(c.normal), c.reach) {
            Some(ci) => {
                let mut name = c.name.clone();
                let mut k = 2;
                while m.parts.iter().enumerate().any(|(j, p)| j != ci && p.name == name) {
                    name = format!("{} {k}", c.name);
                    k += 1;
                }
                m.parts[ci].name = name.clone();
                made.push(name);
            }
            None => skipped.push(c.name.clone()),
        }
    }
    // the piece everything else hangs from is the torso, once the pelvis and limbs are off it
    let body_names = ["head", "neck", "torso", "pelvis", "arm", "hand", "thigh", "shin", "foot"];
    if !made.is_empty() {
        if let Some(root) = m.parts.iter_mut().filter(|p| p.parent.is_none()).max_by_key(|p| p.tris.len()) {
            if !body_names.iter().any(|w| root.name.to_lowercase().contains(w)) {
                root.name = "Torso".into();
            }
        }
        // a clear colour per body area, so every separated part is easy to tell apart
        for p in m.parts.iter_mut() {
            if let Some(c) = part_colour(&p.name) {
                p.color = c;
            }
        }
    }
    (m, made, skipped)
}

/// A classic big red push button: a round glossy red dome on a dark bezel, brighter on hover, pushed
/// in while pressed. Returns true when clicked.
fn big_red_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let r = 54.0;
    let size = egui::vec2(ui.available_width(), 2.0 * r + 16.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let c = rect.center();
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    // bezel and shadow
    p.circle_filled(c + egui::vec2(0.0, 4.0), r + 9.0, Color32::from_black_alpha(110));
    p.circle_filled(c, r + 9.0, Color32::from_rgb(38, 38, 42));
    p.circle_stroke(c, r + 9.0, egui::Stroke::new(1.5_f32, Color32::from_gray(90)));
    // the dome (sinks a little while pressed)
    let dc = c + egui::vec2(0.0, if pressed { 3.0 } else { 0.0 });
    let (rim, body) = if !enabled {
        (Color32::from_rgb(90, 40, 40), Color32::from_rgb(120, 55, 55))
    } else if pressed {
        (Color32::from_rgb(120, 10, 10), Color32::from_rgb(170, 18, 18))
    } else if hovered {
        (Color32::from_rgb(170, 20, 20), Color32::from_rgb(240, 48, 40))
    } else {
        (Color32::from_rgb(150, 14, 14), Color32::from_rgb(214, 30, 28))
    };
    p.circle_filled(dc, r, rim);
    p.circle_filled(dc + egui::vec2(0.0, -2.0), r - 5.0, body);
    // glossy highlight
    if !pressed {
        p.add(egui::Shape::ellipse_filled(dc + egui::vec2(0.0, -r * 0.45), egui::vec2(r * 0.55, r * 0.26), Color32::from_white_alpha(if enabled { 70 } else { 30 })));
    }
    p.text(dc + egui::vec2(0.0, 4.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(if label.len() > 4 { 17.0 } else { 26.0 }), Color32::WHITE);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text("Cut the figure at the approved locations").clicked()
}

struct CutJobInfo<'a> {
    original: &'a Model,
    started: std::time::Instant,
}

/// The approved Cut Checkpoints, cut as they are: one plane per approved spot (the neck gives the
/// Neck and Head pieces), the same guided planes and torso guard as Auto Cut, nothing re-detected.
/// How one exact cut is made.
#[derive(Clone)]
pub enum ExactKind {
    /// across the whole body (neck, waist): the piece on the far side goes, within the plane's reach
    Body,
    /// a limb end (hand, foot): flat cut, only the piece at the pin goes
    LimbFlat,
    /// a limb: a box hugging the limb's own slice (u, v across it), `depth` long, only that piece goes
    LimbBox { boxes: Vec<BoxSpec> },
    /// boxes and cylinders joined (the head with a neck plug inside the collar)
    Shapes { boxes: Vec<BoxSpec>, cyls: Vec<crate::engine::boolean::CylSpec> },
    /// a cut plane placed or turned by hand: cut exactly along it, the limb side comes off
    UserPlane,
    /// Silurian-style hip: the leg comes off along a curve round the hip joint (a sphere from the
    /// crotch up and round the hip) plus everything below the crotch on its side
    CurvedHip { side: f32, cx: f32, crotch: f32, hip: V3, radius: f32, lo: V3, hi: V3 },
}

/// The older straight briefs-line hip wedge instead of the curved Silurian hip (a setting on the Cut
/// page).
pub static LEGACY_HIP_WEDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn compute_cut_approved(original: &Model, approved: Vec<Suggestion>, _canon_preset: CanonPreset, _torso_mode: TorsoSplit) -> AutoCutResult {
    if approved.is_empty() {
        return AutoCutResult::Failed("No approved cut locations: tick them in Cut Checkpoints first.".into());
    }
    let m = App::merged_one_piece(original);
    let (lo, hi) = m.bounds();
    let h = (hi[1] - lo[1]).max(1e-3);
    let cx = (lo[0] + hi[0]) * 0.5;
    let Some(part) = m.parts.iter().max_by_key(|p| p.tris.len()) else { return AutoCutResult::Failed("Nothing to cut.".into()) };
    // exactly what was ticked, nothing else: one cut per ticked spot, body outwards (neck, shoulders,
    // arms, torso, legs); no automatic guard moves, adds or blocks any of them
    let mut order: Vec<&Suggestion> = approved.iter().collect();
    order.sort_by_key(|s| (s.region.order(), -s.side));
    let mut planes: Vec<(CutPlane, ExactKind)> = Vec::new();
    let mut notes = Vec::new();
    // each pin is planned on its own (on the uncut figure), so they're all worked out side by side
    use rayon::prelude::*;
    let planned: Vec<Result<(CutPlane, ExactKind), String>> = order.par_iter().map(|s| plan_exact_cut(s, &approved, part, h, cx)).collect();
    for (p, s) in planned.into_iter().zip(order.iter()) {
        if std::env::var_os("ACTIONCRAFT_E2E_DIAG").is_some() {
            if let Ok((c, _)) = &p {
                eprintln!("cut diag {:<16} pin {:6.1} {:6.1} {:6.1}  cut {:6.1} {:6.1} {:6.1}", s.name(), s.point[0], s.point[1], s.point[2], c.point[0], c.point[1], c.point[2]);
            }
        }
        match p {
            Ok(x) => planes.push(x),
            Err(note) => notes.push(note),
        }
    }
    let t = std::time::Instant::now();
    let (sep, made, skipped) = separate_model_exact(&m, &planes);
    crate::app::time_log("cut approved locations: separate_model", t);
    if made.is_empty() {
        return AutoCutResult::Failed("None of the approved cut locations passed through the model. Re-scan or move them in Cut Checkpoints.".into());
    }
    // head / collar / neck finishing from the scanner: three-piece collar ring, hair clearance relief
    #[allow(unused_mut)]
    let mut sep = sep;
    #[cfg(feature = "manifold")]
    if let Some((_, ExactKind::Shapes { boxes, cyls })) = planes.iter().find(|(c, _)| c.name == "Head") {
        notes.extend(protect_head_and_seat_neck(part, &mut sep, boxes, cyls, h));
    }
    #[cfg(feature = "manifold")]
    {
        let t = std::time::Instant::now();
        notes.extend(crate::neck_ui::finish_neck(&mut sep));
        crate::app::time_log("cut approved locations: neck finishing", t);
    }
    let manifold = sep.manifold_report();
    AutoCutResult::Done(Box::new(AutoCutOut { model: sep, manifold, joints: approved, cavities: Vec::new(), skipped, guard_notes: notes, rotated: false }))
}

/// After the head cut: remember the source head for the export guard and check it came through
/// untouched, measure the collar opening for the neck joint, and with a neck peg open the torso's
/// pocket by the running gap and check the peg sits wholly inside the collar.
#[cfg(feature = "manifold")]
fn protect_head_and_seat_neck(source: &Part, sep: &mut Model, boxes: &[BoxSpec], cyls: &[crate::engine::boolean::CylSpec], h: f32) -> Vec<String> {
    use crate::neck_scan::{self, COLLAR_WALL, NECK_GAP};
    use manifold_csg::Manifold;
    let mut notes = Vec::new();
    let Some(head_box) = boxes.first() else { return notes };
    let seam = head_box.origin[1];
    let center = (head_box.origin[0], head_box.origin[2]);
    let scan = crate::neck_ui::finish_scan().or_else(|| neck_scan::scan(&Model { name: "figure".into(), parts: vec![source.clone()] }));
    let bore = scan.as_ref().and_then(|s| neck_scan::measure_collar_bore(source, s, h));
    neck_scan::set_bore(bore);
    if let Some(s) = &scan {
        let hs = neck_scan::head_seam(source, s, seam + 10.0, h);
        notes.push(format!(
            "head seam at {seam:.1} mm: chin underside {:.1} mm, hair / skull underside {:.1} mm, {:.1} mm clear of the head{}",
            hs.chin_low,
            hs.hair_low,
            hs.head_low - seam,
            if hs.overlap { format!(" — the head hangs below the collar top ({:.1} mm), so the seam stays under the head and only collar / torso was given back", hs.floor) } else { String::new() }
        ));
    }
    let n_src = neck_scan::set_head_ref(source, seam, center, 0.3 * h);
    if let Some(hi) = sep.parts.iter().position(|p| p.name == "Head") {
        if let Some((kept, total)) = neck_scan::head_guard(&sep.parts[hi]) {
            notes.push(if kept == total {
                format!("head guard: all {total} head vertices above the seam unchanged (0 sliced)")
            } else {
                format!("HEAD GUARD WARNING: {} of {total} head vertices above the seam were changed", total - kept)
            });
        }
    }
    let _ = n_src;
    // neck peg: the torso pocket gets the running gap round and under the peg
    if let (Some(&(a, b, r)), Some(ti)) = (cyls.first(), sep.parts.iter().position(|p| p.name == "Torso")) {
        let to_m = |p: &Part| {
            let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
            let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
            Manifold::from_mesh_f32(&verts, 3, &tris).ok().filter(|m| !m.is_empty())
        };
        if let Some(torso) = to_m(&sep.parts[ti]) {
            let (lo, hi) = (a[1] - NECK_GAP, b[1]);
            let rr = r + NECK_GAP;
            let pocket = Manifold::cylinder((hi - lo) as f64, rr as f64, rr as f64, ((rr * 14.0) as i32).clamp(32, 96), false).rotate(-90.0, 0.0, 0.0).translate(a[0] as f64, lo as f64, a[2] as f64);
            let opened = torso.difference(&pocket);
            if !opened.is_empty() {
                let (vp, np, tv) = opened.to_mesh_f32();
                let np = np.max(3);
                sep.parts[ti].positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
                sep.parts[ti].tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
            }
        }
        // containment: no peg vertex at or below the collar rim may stand outside the peg's circle, and
        // the circle plus the gap must leave the collar wall
        if let Some(hi) = sep.parts.iter().position(|p| p.name == "Head") {
            let rim = bore.map(|b| b.top).unwrap_or(b[1]);
            let worst = sep.parts[hi].positions.iter().filter(|q| q[1] <= rim).map(|q| (q[0] - a[0]).hypot(q[2] - a[2])).fold(0.0f32, f32::max);
            let wall = bore.map(|bb| 0.5 * bb.outer_d - (r + NECK_GAP)).unwrap_or(f32::MAX);
            let inside = worst <= r + 2e-3 && wall >= COLLAR_WALL - 1e-3;
            notes.push(format!(
                "neck peg Ø{:.2} mm centred in the collar ({}){}: {:.2} mm gap all round, {} — {}",
                2.0 * r,
                bore.map(|b| format!("collar {:.1}–{:.1} mm, opening Ø{:.2} mm, outer Ø{:.2} mm, {}", b.bottom, b.top, b.inner_d, b.outer_d, if b.open { "open collar" } else { "collar fused to the neck" })).unwrap_or_else(|| "no collar found".into()),
                if bore.is_some() { format!(", collar wall {wall:.2} mm") } else { String::new() },
                NECK_GAP,
                format!("widest peg point {worst:.2} mm from the centre"),
                if inside { "fully inside the collar" } else { "WARNING: the peg reaches outside the collar" }
            ));
        }
    }
    notes
}

/// Plan one ticked spot's cut (see `ExactKind`), or say why it can't be cut.
fn plan_exact_cut(s: &Suggestion, approved: &[Suggestion], part: &Part, h: f32, cx: f32) -> Result<(CutPlane, ExactKind), String> {
    {
        let lr = match s.side { 1 => " L", -1 => " R", _ => "" };
        // the hip region stays with the torso (briefs); the leg comes off at the leg opening as the thigh
        let name = match s.region {
            Region::Hip => format!("Thigh{lr}"),
            Region::Thigh => format!("Lower Thigh{lr}"),
            Region::Boot => format!("Lower Leg{lr}"),
            _ => piece_name(s.region, s.side).unwrap_or_else(|| if s.region == Region::Neck { "Head".to_string() } else { s.name() }),
        };
        let torso_cut = matches!(s.region, Region::Waist | Region::Diaphragm);
        let reach = if s.cut_reach > 0.0 { s.cut_reach } else if torso_cut { 0.25 * h } else { (0.03 * h).clamp(2.0, 8.0).max(s.diameter * 0.8) };
        let mut plane = CutPlane { name: name.clone(), point: s.point, normal: normalize(s.normal), hinge_deg: s.hinge_deg, reach, enabled: true, auto: false, role: CutRole::General };
        // The head is read-only: its seam goes at or below the underside of the chin and the hair
        // (never through them), and only the head's footprint above that seam is taken. With "head +
        // neck peg" the neck goes too, as a peg centred in the collar opening and sized to sit inside it.
        #[cfg(feature = "manifold")]
        if s.region == Region::Neck {
            let scan = crate::neck_ui::finish_scan().or_else(|| crate::neck_scan::scan(&Model { name: "figure".into(), parts: vec![part.clone()] }));
            if let Some(scan) = scan {
                let seam = crate::neck_scan::head_seam(part, &scan, s.point[1], h);
                let (ax, az) = scan.neck_axis;
                if NECK_WITH_HEAD.load(std::sync::atomic::Ordering::Relaxed) {
                    if let Some((pin, boxes, cyls, _note)) = plan_neck_plug(part, s.point, h, &seam, crate::neck_scan::measure_collar_bore(part, &scan, h)) {
                        plane.point = pin;
                        plane.normal = [0.0, 1.0, 0.0];
                        plane.name = "Head".into();
                        return Ok((plane, ExactKind::Shapes { boxes, cyls }));
                    }
                }
                // clean seam: everything of the head's footprint above the seam
                let up = [0.0, 1.0, 0.0];
                let (u, v) = across_axes(up);
                let head = BoxSpec { origin: [ax, seam.y, az], u, v, n: up, ur: (-0.3 * h, 0.3 * h), vr: (-0.3 * h, 0.3 * h), depth: 0.4 * h };
                plane.point = [ax, seam.y, az];
                plane.normal = up;
                plane.name = "Head".into();
                return Ok((plane, ExactKind::Shapes { boxes: vec![head], cyls: Vec::new() }));
            }
        }
        // a cut plane you placed or turned by hand (the projected cut line in the view) is cut
        // exactly where it is and at its angle — the automatic shoulder / briefs-line / along-the-limb
        // rules only apply to planes you left alone
        if s.cut_free.is_some() && s.region != Region::Neck {
            let (up, un) = s.cut_plane();
            plane.point = up;
            plane.normal = normalize(un);
            if s.side == 0 || matches!(s.region, Region::NeckBase | Region::Diaphragm | Region::Waist) {
                return Ok((plane, ExactKind::Body));
            }
            // point the plane from the body into the limb (the limb side is the side that comes off)
            let side = s.side as f32;
            let leg = matches!(s.region, Region::Hip | Region::Thigh | Region::Knee | Region::Boot | Region::Ankle);
            let away = if leg { [0.35 * side, -1.0, 0.0] } else if matches!(s.region, Region::Shoulder | Region::Bicep) { [side, -0.3, 0.0] } else { [0.15 * side, -1.0, 0.0] };
            if dot(plane.normal, away) < 0.0 {
                plane.normal = scale(plane.normal, -1.0);
            }
            return Ok((plane, ExactKind::UserPlane));
        }
        if s.side == 0 || matches!(s.region, Region::Neck | Region::NeckBase | Region::Diaphragm | Region::Waist) {
            return Ok((plane, ExactKind::Body));

        }
        // limbs: cut straight across the limb. The direction runs down the limb: the elbow's for the
        // upper arm (shoulder / bicep), the knee's for the upper leg (hip / thigh), else the spot's own.
        let along = |r: Region| approved.iter().find(|o| o.region == r && o.side == s.side).map(|o| normalize(o.normal));
        let n = match s.region {
            Region::Shoulder | Region::Bicep => along(Region::Elbow).unwrap_or([0.0, -1.0, 0.0]),
            Region::Hip | Region::Thigh => along(Region::Knee).unwrap_or([0.0, -1.0, 0.0]),
            _ => normalize(s.normal),
        };
        let n = if dot(n, n) < 0.5 { [0.0, -1.0, 0.0] } else { n };
        // shoulders and hips sit where the limb still joins the body: walk down the limb until its
        // slice is its own ring, clear of the body; other spots look only a few millimetres around
        // every other cut goes exactly through its pin (only a hair either way if the slice right at
        // the pin happens to graze the body)
        let scan = if matches!(s.region, Region::Shoulder | Region::Hip) { 0.25 * h } else { 0.0 };
        let tr = std::time::Instant::now();
        let leg = matches!(s.region, Region::Hip | Region::Thigh | Region::Knee | Region::Boot | Region::Ankle);
        // legs: first a ring the joint sits in; failing that the nearest leg-sized ring close by
        let mut found = find_limb_ring(part, s.point, n, s.side, cx, h, scan, leg, 0.12 * h).or_else(|| if leg { find_limb_ring(part, s.point, n, s.side, cx, h, scan, false, 0.07 * h) } else { None });
        if found.is_none() && scan == 0.0 {
            let nudge = 0.012 * h;
            found = find_limb_ring(part, s.point, n, s.side, cx, h, nudge, false, 0.07 * h).or_else(|| find_limb_ring(part, s.point, scale(n, -1.0), s.side, cx, h, nudge, false, 0.07 * h));
        }
        crate::app::time_log(&format!("cut approved: finding the limb at {}", s.name()), tr);
        match found {
            // Character Options style shoulder: a near-vertical slice down the side of the chest at the
            // armpit, so the whole shoulder ball goes with the arm and the torso keeps a flat socket face
            Some((p, ring)) if s.region == Region::Shoulder => {
                let side = s.side as f32;
                let inner = ring.iter().map(|q| q[0] * side).fold(f32::MAX, f32::min) * side;
                // the slice runs down through the shoulder pin (where you put it); only a pin left
                // deep inside the chest falls back to the armpit edge
                let pin_x = s.point[0];
                let x = if (pin_x - cx) * side >= 0.85 * (inner - cx) * side { pin_x } else { inner - 0.5 * side };
                let a = [x, p[1], p[2]];
                // top leans in a little, like the reference figures
                let nn = normalize([side, 0.075, 0.0]);
                let v = normalize(cross(nn, [0.0, 0.0, 1.0]));
                let v = if v[1] < 0.0 { scale(v, -1.0) } else { v };
                let u = cross(v, nn);
                // the joint sits in the middle of the shoulder face (between the armpit and the top of
                // the shoulder), not at its bottom edge; the cut box keeps its own origin
                plane.point = [a[0], 0.5 * (p[1] + s.point[1].max(p[1])), p[2]];
                plane.normal = nn;
                // follow the arm down so the box reaches past the hand (a hand hanging lower or further
                // forward than usual stays with its arm, never on the torso)
                let down = [0.0, -1.0, 0.0];
                let (lu, lv) = across_axes(down);
                let (fu, fv, last) = follow_limb(part, p, down, lu, lv, s.side, cx, h, 0.6 * h, (f32::MAX, f32::MIN, f32::MAX, f32::MIN));
                let _ = fu;
                let reach_down = (last + 0.03 * h).max(0.32 * h);
                let half_z = if fv.0 <= fv.1 { (fv.0.abs().max(fv.1.abs()) + 3.0).max(0.12 * h) } else { 0.12 * h };
                let b = BoxSpec { origin: a, u, v, n: nn, ur: (-half_z, half_z), vr: (-reach_down, 0.14 * h), depth: 0.26 * h };
                Ok((plane, ExactKind::LimbBox { boxes: vec![b] }))
            }
            // leg opening: an angled slice from the crotch up and out to the hip (the briefs line), plus
            // the whole leg below the crotch; the hip region stays with the torso
            // Silurian-style hip (the default): a curved cut round the hip joint, so the thigh gets a
            // rounded top in a matching pocket and the hip joint has room at its centre
            #[cfg(feature = "manifold")]
            Some((_, _)) if s.region == Region::Hip && !LEGACY_HIP_WEDGE.load(std::sync::atomic::Ordering::Relaxed) => {
                let (lo, hi) = part.bounds();
                let crotch = crate::limbs::crotch_y(part, cx, lo, h);
                let (hip, radius) = crate::limbs::hip_centre(part, s.side as f32, cx, crotch, lo, h);
                plane.point = hip;
                plane.normal = [0.0, -1.0, 0.0];
                Ok((plane, ExactKind::CurvedHip { side: s.side as f32, cx, crotch, hip, radius, lo, hi }))
            }
            Some((p, ring)) if s.region == Region::Hip => {
                let side = s.side as f32;
                let crotch = ring.iter().copied().min_by(|a, b| (a[0] * side).partial_cmp(&(b[0] * side)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(p);
                let outer_x = ring.iter().map(|q| q[0] * side).fold(f32::MIN, f32::max) * side;
                let c = [crotch[0], p[1], p[2]];
                let o = [outer_x + 1.0 * side, p[1] + 0.085 * h, p[2]];
                let d = normalize(sub(o, c));
                let mut nn = [d[1], -d[0], 0.0];
                if nn[1] > 0.0 {
                    nn = scale(nn, -1.0);
                }
                let wedge_u = cross(d, nn);
                let wedge = BoxSpec { origin: sub(c, scale(d, 1.0)), u: wedge_u, v: d, n: nn, ur: (-0.12 * h, 0.12 * h), vr: (0.0, length(sub(o, c)) + 0.06 * h), depth: 0.25 * h };
                // the leg below: follow its slices down to the floor so the foot and toes are inside
                let down = [0.0, -1.0, 0.0];
                let (lu, lv) = across_axes(down);
                let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for q in &ring {
                    let dd = sub(*q, p);
                    u0 = u0.min(dot(dd, lu));
                    u1 = u1.max(dot(dd, lu));
                    v0 = v0.min(dot(dd, lv));
                    v1 = v1.max(dot(dd, lv));
                }
                let (fu, fv, last) = follow_limb(part, p, down, lu, lv, s.side, cx, h, p[1] + 1.0, (u0, u1, v0, v1));
                let m = 2.0;
                let leg_box = BoxSpec { origin: p, u: lu, v: lv, n: down, ur: (fu.0 - m, fu.1 + m), vr: (fv.0 - m, fv.1 + m), depth: last + 3.0 };
                // the joint sits in the middle of the leg's top (the ring centre), not at the crotch corner
                plane.point = p;
                plane.normal = nn;
                Ok((plane, ExactKind::LimbBox { boxes: vec![wedge, leg_box] }))
            }
            Some((p, ring)) => {
                plane.point = p;
                plane.normal = n;
                let lname = name.to_lowercase();
                let end = lname.starts_with("hand") || lname.starts_with("foot") || matches!(s.region, Region::Wrist | Region::Ankle) || leg || s.region != Region::Shoulder;
                if end {
                    Ok((plane, ExactKind::LimbFlat))
                } else {
                    let (u, v) = across_axes(n);
                    let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                    for q in &ring {
                        let d = sub(*q, p);
                        u0 = u0.min(dot(d, u));
                        u1 = u1.max(dot(d, u));
                        v0 = v0.min(dot(d, v));
                        v1 = v1.max(dot(d, v));
                    }
                    let size = (u1 - u0).max(v1 - v0);
                    let margin = (0.25 * size).max(2.0);
                    let arm = matches!(s.region, Region::Shoulder | Region::Bicep | Region::Elbow);
                    let mut depth = if arm { 0.45 * h } else { 0.7 * h };
                    // follow the limb down in slices so the box covers all of it (a hand hanging forward
                    // of the arm, a bent elbow), stopping where the limb ends
                    {
                        let mut centre = p;
                        let mut t = 4.0f32;
                        let mut last = 0.0f32;
                        while t <= depth {
                            let q = add(p, scale(n, t));
                            let step_ring = slice_rings(part, q, n)
                                .into_iter()
                                .filter(|r| r.iter().all(|x| (x[0] - cx) * s.side as f32 > 0.5))
                                .map(|r| {
                                    let c = scale(r.iter().fold([0.0; 3], |a, x| add(a, *x)), 1.0 / r.len() as f32);
                                    (length(sub(sub(c, centre), scale(n, dot(sub(c, centre), n)))), c, r)
                                })
                                .filter(|(d, _, _)| *d < 0.08 * h)
                                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                            let Some((_, c, r)) = step_ring else { break };
                            for x in &r {
                                let d = sub(*x, p);
                                u0 = u0.min(dot(d, u));
                                u1 = u1.max(dot(d, u));
                                v0 = v0.min(dot(d, v));
                                v1 = v1.max(dot(d, v));
                            }
                            centre = c;
                            last = t;
                            t += 4.0;
                        }
                        if last > 0.0 {
                            depth = (last + 6.0).min(depth);
                        }
                    }
                    let mut boxes = vec![BoxSpec { origin: p, u, v, n, ur: (u0 - margin, u1 + margin), vr: (v0 - margin, v1 + margin), depth }];
                    if s.region == Region::Shoulder {
                        // the shoulder belongs to the arm, not the torso: a second box takes the shoulder
                        // cap, everything outside a slanted plane from the top of the shoulder (the pin)
                        // down to the armpit (the inner edge of the arm's ring)
                        let side = s.side as f32;
                        let armpit = ring.iter().copied().min_by(|a, b| (a[0] * side).partial_cmp(&(b[0] * side)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(p);
                        let top = [s.point[0], s.point[1], p[2]];
                        let d = sub([armpit[0], armpit[1], p[2]], top);
                        let len = length(d).max(1.0);
                        let d = scale(d, 1.0 / len);
                        let mut nc = [d[1], -d[0], 0.0];
                        if nc[0] * side < 0.0 {
                            nc = scale(nc, -1.0);
                        }
                        // a little above the pin, but never in towards the neck
                        let up = 0.015 * h;
                        let half_z = 0.12 * h;
                        boxes.push(BoxSpec { origin: sub(top, scale(d, up)), u: [0.0, 0.0, 1.0], v: d, n: nc, ur: (-half_z, half_z), vr: (0.0, len + up + 0.08 * h), depth: 0.25 * h });
                    }
                    Ok((plane, ExactKind::LimbBox { boxes }))
                }
            }
            // no clear ring: a flat cut through the pin itself (only the piece at the pin goes; it's
            // undone if it would take any of the body)
            None => {
                plane.normal = n;
                Ok((plane, ExactKind::LimbFlat))
            }
        }
    }
}

/// Follow a limb from `p` along `n` in 4 mm slices (each time the ring on the limb's side nearest the
/// last one), up to `max_depth`, growing the footprint (u0..u1, v0..v1 across the limb) to cover every
/// slice. Returns (u range, v range, how far the limb went).
#[allow(clippy::too_many_arguments)]
fn follow_limb(part: &Part, p: V3, n: V3, u: V3, v: V3, side: i8, cx: f32, h: f32, max_depth: f32, start: (f32, f32, f32, f32)) -> ((f32, f32), (f32, f32), f32) {
    let (mut u0, mut u1, mut v0, mut v1) = start;
    let mut centre = p;
    let mut t = 4.0f32;
    let mut last = 0.0f32;
    while t <= max_depth {
        let q = add(p, scale(n, t));
        let best = slice_rings(part, q, n)
            .into_iter()
            .filter(|r| r.iter().all(|x| (x[0] - cx) * side as f32 > 0.0))
            .map(|r| {
                let c = scale(r.iter().fold([0.0; 3], |a, x| add(a, *x)), 1.0 / r.len() as f32);
                (length(sub(sub(c, centre), scale(n, dot(sub(c, centre), n)))), c, r)
            })
            .filter(|(d, _, _)| *d < 0.1 * h)
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let Some((_, c, r)) = best else { break };
        for x in &r {
            let d = sub(*x, p);
            u0 = u0.min(dot(d, u));
            u1 = u1.max(dot(d, u));
            v0 = v0.min(dot(d, v));
            v1 = v1.max(dot(d, v));
        }
        centre = c;
        last = t;
        t += 4.0;
    }
    ((u0, u1), (v0, v1), last.max(max_depth.min(4.0)))
}

/// Cut the head and the neck off together, leaving the collar: the narrowest ring round the neck pin
/// is the neck; going down, the first slice that widens sharply is the collar top. The cutter is
/// everything above the narrow neck (the head) plus a neck-sized cylinder reaching a little way down
/// inside the collar, so the collar ring round it stays on the torso. Returns (pin, boxes, cylinders,
/// what was measured).
pub static NECK_WITH_HEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[allow(clippy::type_complexity)]
fn plan_neck_plug(part: &Part, pin: V3, h: f32, seam: &crate::neck_scan::HeadSeam, bore: Option<crate::neck_scan::CollarBore>) -> Option<(V3, Vec<BoxSpec>, Vec<crate::engine::boolean::CylSpec>, String)> {
    let patch = crate::anatomy::local_patch(part, pin, 0.16 * h);
    let up = [0.0, 1.0, 0.0];
    // the slice ring round the neck's centre line at height y: (width, centre)
    let central = |y: f32| -> Option<(f32, V3)> {
        let p = [pin[0], y, pin[2]];
        slice_rings(&patch, p, up)
            .into_iter()
            .filter(|r| {
                let mut inside = false;
                for i in 0..r.len() {
                    let (a, b) = (r[i], r[(i + 1) % r.len()]);
                    if (a[2] > p[2]) != (b[2] > p[2]) && p[0] < a[0] + (p[2] - a[2]) * (b[0] - a[0]) / (b[2] - a[2]) {
                        inside = !inside;
                    }
                }
                inside
            })
            .map(|r| {
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for q in &r {
                    for k in 0..3 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
                (0.5 * ((hi[0] - lo[0]) + (hi[2] - lo[2])), scale(add(lo, hi), 0.5))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    };
    // the narrow neck near the pin
    let mut best: Option<(f32, f32, V3)> = None;
    let mut y = pin[1] - 0.05 * h;
    while y <= pin[1] + 0.03 * h {
        if let Some((w, c)) = central(y) {
            if w > 0.03 * h && best.map(|b| w < b.0).unwrap_or(true) {
                best = Some((w, y, c));
            }
        }
        y += 0.5;
    }
    let (w_n, y_n, c_n) = best?;
    // down to the collar top: the first slice much wider than the neck
    let mut y_c = y_n - 0.04 * h;
    let mut y = y_n - 0.5;
    while y >= y_n - 0.12 * h {
        if let Some((w, _)) = central(y) {
            if w > 1.45 * w_n {
                y_c = y;
                break;
            }
        }
        y -= 0.5;
    }
    let plug_bottom = y_c - 0.035 * h;
    // the head box starts at the head seam (under the chin and hair), never higher
    let y_box = seam.y.min(y_n);
    // centre the peg in the collar's opening and size it to sit inside it with the running gap and a
    // collar wall all round, shrinking in 0.1 mm steps
    let (cx, cz, d) = match bore {
        Some(b) => {
            let d = b.fit(w_n, 2.0)?;
            (b.center.0, b.center.1, d)
        }
        None => (c_n[0], c_n[2], w_n),
    };
    let r = 0.5 * d;
    let cyl = ([cx, plug_bottom, cz], [cx, y_box + 0.5, cz], r);
    let (u, v) = across_axes(up);
    let head = BoxSpec { origin: [cx, y_box, cz], u, v, n: up, ur: (-0.3 * h, 0.3 * h), vr: (-0.3 * h, 0.3 * h), depth: 0.4 * h };
    let note = format!("neck Ø{:.1} mm at {:.1} mm, head seam {:.1} mm, collar top {:.1} mm, peg Ø{:.1} mm down to {:.1} mm", w_n, y_n, y_box, y_c, d, plug_bottom);
    Some(([cx, plug_bottom + 0.5, cz], vec![head], vec![cyl], note))
}

/// A box hugging one limb from the pin to the limb's end (its slices followed along `n`), for a cut
/// that must not take any of the body the limb happens to touch.
fn limb_follow_boxes(part: &Part, pin: V3, n: V3, side: i8, cx: f32, h: f32) -> Option<Vec<BoxSpec>> {
    let (p, ring) = find_limb_ring(part, pin, n, side, cx, h, 0.012 * h, false, 0.07 * h)?;
    let (u, v) = across_axes(n);
    let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for q in &ring {
        let d = sub(*q, p);
        u0 = u0.min(dot(d, u));
        u1 = u1.max(dot(d, u));
        v0 = v0.min(dot(d, v));
        v1 = v1.max(dot(d, v));
    }
    let (fu, fv, last) = follow_limb(part, p, n, u, v, side, cx, h, 0.5 * h, (u0, u1, v0, v1));
    let m = 1.5;
    Some(vec![BoxSpec { origin: p, u, v, n, ur: (fu.0 - m, fu.1 + m), vr: (fv.0 - m, fv.1 + m), depth: last + 4.0 }])
}

/// Two directions across a cut with normal `n` (x / z for up-down cuts).
fn across_axes(n: V3) -> (V3, V3) {
    let u = if n[1].abs() > 0.9 { normalize(sub([1.0, 0.0, 0.0], scale(n, n[0]))) } else { perpendicular(n) };
    (u, cross(n, u))
}

/// Every closed ring where the plane (p, n) slices `part`, in 3D.
pub(crate) fn slice_rings(part: &Part, p: V3, n: V3) -> Vec<Vec<V3>> {
    use rayon::prelude::*;
    let segs: Vec<(V3, V3)> = part
        .tris
        .par_iter()
        .with_min_len(4096)
        .filter_map(|t| {
            let q = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
            let d = q.map(|x| dot(sub(x, p), n));
            let mut pts = [[0.0f32; 3]; 2];
            let mut k = 0;
            for e in 0..3 {
                let (a, b) = (e, (e + 1) % 3);
                if (d[a] < 0.0) != (d[b] < 0.0) {
                    let (i, j) = if t[a] < t[b] { (a, b) } else { (b, a) };
                    if k < 2 {
                        pts[k] = lerp(q[i], q[j], d[i] / (d[i] - d[j]));
                    }
                    k += 1;
                }
            }
            (k == 2).then(|| (pts[0], pts[1]))
        })
        .collect();
    chain_loops(&segs).into_iter().filter(|l| l.len() >= 3).collect()
}

/// The limb's own ring near a pin: slice across the limb (normal `n`) at the pin, then further along
/// `n` up to `scan` mm, and take the first ring that lies wholly on the pin's side of the body's
/// centre line, is limb-sized and is closest to the pin. Returns (ring centre on the plane, ring).
fn find_limb_ring(part: &Part, pin: V3, n: V3, side: i8, cx: f32, fig_h: f32, scan: f32, must_contain: bool, max_across: f32) -> Option<(V3, Vec<V3>)> {
    let side = side as f32;
    let step = 1.0f32;
    let mut t = 0.0f32;
    // only the mesh around the pin and the stretch of limb searched (much faster than slicing the
    // whole figure at every step)
    let patch = crate::anatomy::local_patch(part, add(pin, scale(n, 0.5 * scan)), 0.5 * scan + 0.15 * fig_h);
    while t <= scan {
        let p = add(pin, scale(n, t));
        let mut best: Option<(f32, V3, Vec<V3>)> = None;
        for ring in slice_rings(&patch, p, n) {
            if !ring.iter().all(|q| (q[0] - cx) * side > 0.5) {
                continue;
            }
            let (mut a, mut b) = ([f32::MAX; 3], [f32::MIN; 3]);
            for q in &ring {
                for k in 0..3 {
                    a[k] = a[k].min(q[k]);
                    b[k] = b[k].max(q[k]);
                }
            }
            let size = (b[0] - a[0]).max(b[1] - a[1]).max(b[2] - a[2]);
            if !(size > 1.0 && size < 0.2 * fig_h) {
                continue;
            }
            let c = scale(add(a, b), 0.5);
            // distance from the pin across the cut (ignore the offset along the limb)
            let d = sub(c, pin);
            let across = length(sub(d, scale(n, dot(d, n))));
            if across > max_across {
                continue;
            }
            // legs: the pin (hip / knee / ankle joint) must sit inside the ring, so a hand hanging at
            // hip height is never taken for the thigh
            if must_contain {
                let (u, v) = across_axes(n);
                let to2 = |q: V3| [dot(sub(q, p), u), dot(sub(q, p), v)];
                let pp = to2(pin);
                let poly: Vec<[f32; 2]> = ring.iter().map(|q| to2(*q)).collect();
                let mut inside = false;
                for i in 0..poly.len() {
                    let (a2, b2) = (poly[i], poly[(i + 1) % poly.len()]);
                    if (a2[1] > pp[1]) != (b2[1] > pp[1]) && pp[0] < a2[0] + (pp[1] - a2[1]) * (b2[0] - a2[0]) / (b2[1] - a2[1]) {
                        inside = !inside;
                    }
                }
                if !inside {
                    continue;
                }
            }
            if best.as_ref().map(|b| across < b.0).unwrap_or(true) {
                best = Some((across, c, ring));
            }
        }
        if let Some((_, c, ring)) = best {
            // the cut goes through the ring's centre, on the plane
            let c = sub(c, scale(n, dot(sub(c, p), n)));
            return Some((c, ring));
        }
        t += step;
    }
    None
}

/// `separate_model` for exact cuts (see `ExactKind`).
pub fn separate_model_exact(model: &Model, planes: &[(CutPlane, ExactKind)]) -> (Model, Vec<String>, Vec<String>) {
    let mut m = model.clone();
    let (lo0, hi0) = model.bounds();
    let cx = (lo0[0] + hi0[0]) * 0.5;
    let total_tris = model.tri_count().max(1);
    let (mut made, mut skipped) = (Vec::new(), Vec::new());
    for (c, kind) in planes.iter().filter(|c| c.0.enabled) {
        let Some(ti) = crate::scan_ui::find_target(&m, c.point, c.reach) else {
            skipped.push(c.name.clone());
            continue;
        };
        let n = normalize(c.normal);
        let limb = !matches!(kind, ExactKind::Body | ExactKind::Shapes { .. });
        let backup = limb.then(|| m.clone());
        let before_tris = m.parts[ti].tris.len();
        let result = match kind {
            // through the kernel with a box as big as the figure (acts as the plane, keeps every piece
            // a closed solid so hollowing and clamshells work); the flat cut is the fallback
            #[cfg(feature = "manifold")]
            ExactKind::Body | ExactKind::LimbFlat => {
                let (u, v) = across_axes(n);
                let big = 3.0 * (hi0[1] - lo0[1]).max(hi0[0] - lo0[0]).max(1.0);
                let b = BoxSpec { origin: c.point, u, v, n, ur: (-big, big), vr: (-big, big), depth: big };
                crate::app::box_cut_into(&mut m, ti, c.point, &[b]).or_else(|| crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, limb))
            }
            #[cfg(not(feature = "manifold"))]
            ExactKind::Body => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, false),
            #[cfg(not(feature = "manifold"))]
            ExactKind::LimbFlat => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true),
            #[cfg(feature = "manifold")]
            ExactKind::LimbBox { boxes } => crate::app::box_cut_into(&mut m, ti, c.point, boxes).or_else(|| crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true)),
            #[cfg(not(feature = "manifold"))]
            ExactKind::LimbBox { .. } => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true),
            #[cfg(feature = "manifold")]
            ExactKind::Shapes { boxes, cyls } => crate::app::shapes_cut_into(&mut m, ti, c.point, boxes, cyls, true).or_else(|| crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, false)),
            #[cfg(not(feature = "manifold"))]
            ExactKind::Shapes { .. } => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, false),
            #[cfg(feature = "manifold")]
            ExactKind::UserPlane => crate::app::plane_take_into(&mut m, ti, c.point, n).or_else(|| crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true)),
            #[cfg(not(feature = "manifold"))]
            ExactKind::UserPlane => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true),
            #[cfg(feature = "manifold")]
            ExactKind::CurvedHip { side, cx, crotch, hip, radius, lo, hi } => crate::app::curved_hip_into(&mut m, ti, *side, *cx, *crotch, *hip, *radius, *lo, *hi),
            #[cfg(not(feature = "manifold"))]
            ExactKind::CurvedHip { .. } => crate::app::cut_into_mode(&mut m, ti, c.point, n, c.reach, true),
        };
        // a limb cut must take only the limb: never across the body's centre line, never most of it
        // (a curved hip's own rounded cut face adds triangles, so only the centre line counts there)
        let curved = matches!(kind, ExactKind::CurvedHip { .. });
        let bad = |m: &Model, ci: usize| {
            let (a, b) = m.parts[ci].bounds();
            let _ = before_tris;
            (a[0] < cx - 1.0 && b[0] > cx + 1.0) || (!curved && m.parts[ci].tris.len() as f32 > 0.4 * total_tris as f32)
        };
        // a limb that touches the body (a hand resting on the hip) makes a flat cut take body with it:
        // retry with a box that follows just this limb from the pin to its end
        #[cfg(feature = "manifold")]
        let result = match (result, limb) {
            (Some(ci), true) if bad(&m, ci) => {
                m = backup.clone().unwrap();
                let side = if c.point[0] >= cx { 1 } else { -1 };
                let h0 = (hi0[1] - lo0[1]).max(1.0);
                match limb_follow_boxes(&m.parts[ti], c.point, n, side, cx, h0) {
                    Some(boxes) => crate::app::box_cut_into(&mut m, ti, c.point, &boxes),
                    None => Some(ci).filter(|_| false),
                }
            }
            (r, _) => r,
        };
        match result {
            Some(ci) if limb && bad(&m, ci) => {
                m = backup.unwrap();
                skipped.push(format!("{} (would have taken part of the body — move the pin onto the limb)", c.name));
            }
            Some(ci) => {
                let mut name = c.name.clone();
                let mut k = 2;
                while m.parts.iter().enumerate().any(|(j, p)| j != ci && p.name == name) {
                    name = format!("{} {k}", c.name);
                    k += 1;
                }
                m.parts[ci].name = name.clone();
                made.push(name);
            }
            None => skipped.push(c.name.clone()),
        }
    }
    let body_names = ["head", "neck", "torso", "pelvis", "arm", "hand", "thigh", "shin", "foot"];
    if !made.is_empty() {
        if let Some(root) = m.parts.iter_mut().filter(|p| p.parent.is_none()).max_by_key(|p| p.tris.len()) {
            if !body_names.iter().any(|w| root.name.to_lowercase().contains(w)) {
                root.name = "Torso".into();
            }
        }
        for p in m.parts.iter_mut() {
            if let Some(c) = part_colour(&p.name) {
                p.color = c;
            }
        }
    }
    (m, made, skipped)
}

/// A background Auto Cut in progress.
pub struct CutJob {
    /// fingerprint of the figure it started from (the result is skipped if the figure changed)
    pub key: u64,
    pub started: std::time::Instant,
    pub rx: std::sync::mpsc::Receiver<AutoCutResult>,
    /// the figure before the cut, for the one Undo step
    pub original: Model,
}

pub struct AutoCutOut {
    pub model: Model,
    pub manifold: ManifoldReport,
    /// the joints the cuts came from (garment pockets ride along to the joint build)
    pub joints: Vec<Suggestion>,
    pub cavities: Vec<&'static str>,
    pub skipped: Vec<String>,
    pub guard_notes: Vec<String>,
    pub rotated: bool,
}

pub enum AutoCutResult {
    Done(Box<AutoCutOut>),
    /// one body part on its own: cut it in half instead (done on the window's thread)
    Lone,
    Failed(String),
}

/// Turn the figure about its centre (the same as the Resize & Orient rotate), then stand it on the
/// ground, centred.
fn rotate_and_ground(m: &mut Model, blender_axis: usize, deg: f32) {
    use rayon::prelude::*;
    let (axis, angle) = match blender_axis {
        0 => ([1.0, 0.0, 0.0], deg),
        1 => ([0.0, 0.0, 1.0], -deg),
        _ => ([0.0, 1.0, 0.0], deg),
    };
    let (lo, hi) = m.bounds();
    let c = scale(add(lo, hi), 0.5);
    let rot = |p: V3| add(c, rotate_axis(sub(p, c), axis, angle.to_radians()));
    for part in &mut m.parts {
        part.positions.par_iter_mut().for_each(|p| *p = rot(*p));
        part.pivot = rot(part.pivot);
    }
    let (lo, hi) = m.bounds();
    let t = [-(lo[0] + hi[0]) * 0.5, -lo[1], -(lo[2] + hi[2]) * 0.5];
    for part in &mut m.parts {
        part.positions.par_iter_mut().for_each(|p| *p = add(*p, t));
        part.pivot = add(part.pivot, t);
    }
}

/// The whole Auto Cut without the UI: stand the figure up, find the joints, plan the guided cut
/// planes and separate it into watertight body parts.
/// The joints Auto Cut cuts at (head, shoulders, elbows, wrists, leg openings, knees, ankles; a torso
/// split only when switched on).
fn auto_cut_spots(list: &[Suggestion], torso_mode: TorsoSplit) -> Vec<Suggestion> {
    list.iter()
        .filter(|s| match s.region {
            Region::Neck | Region::Shoulder | Region::Elbow | Region::Wrist | Region::Hip | Region::Knee | Region::Ankle => true,
            Region::Waist => torso_mode == TorsoSplit::Beltline,
            Region::Diaphragm => torso_mode == TorsoSplit::Diaphragm,
            _ => false,
        })
        .cloned()
        .map(|mut s| {
            s.enabled = true;
            s
        })
        .collect()
}

/// Auto Cut, using `checkpoints` (the scanned, sized Cut Points, as shown on that page) when there
/// are some and the figure already stands upright; otherwise it scans the figure itself.
pub fn compute_auto_cut_with(original: &Model, outfit: anatomy::OutfitPreset, canon_preset: CanonPreset, torso_mode: TorsoSplit, checkpoints: Vec<Suggestion>) -> AutoCutResult {
    if !checkpoints.is_empty() {
        // the ticked Cut Points, exactly as ticked: nothing is added, re-ticked or dropped
        return compute_cut_approved(original, checkpoints.into_iter().filter(|s| s.enabled).collect(), canon_preset, torso_mode);
    }
    // a one-piece figure's first scan is reused below when it doesn't need turning upright
    let mut first_scan = None;
    if original.parts.len() == 1 {
        let r = anatomy::auto_detect(original, outfit);
        let lone = match &r {
            Ok(seg) => seg.suggestions.len() < 5 || seg.heads < 3.0,
            Err(_) => true,
        };
        if lone {
            return AutoCutResult::Lone;
        }
        first_scan = r.ok();
    }
    let mut m = App::merged_one_piece(original);
    let mut rotated = false;
    for _ in 0..2 {
        let fixes = anatomy::study_orientation(&m).fixes();
        if fixes.is_empty() {
            break;
        }
        for (axis, deg) in fixes {
            rotate_and_ground(&mut m, axis, deg);
            rotated = true;
        }
    }
    let (lo, hi) = m.bounds();
    let t = std::time::Instant::now();
    // the merged copy of a one-piece figure is the same mesh, so its scan is the same
    let found = match first_scan.filter(|_| !rotated) {
        Some(seg) => Ok(seg),
        None => anatomy::auto_detect(&m, outfit),
    };
    let seg = match found {
        Ok(mut seg) => {
            let notes = canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, canon_preset, torso_mode);
            seg.notes.extend(notes);
            let guard = canon::guard_suggestions(&mut seg.suggestions, lo, hi, canon_preset, torso_mode);
            seg.notes.extend(guard);
            seg
        }
        Err(e) => return AutoCutResult::Failed(format!("Auto-split: {e}")),
    };
    crate::app::time_log("cut: find cut points", t);
    let _ = (lo, hi);
    // the same watertight cut as the red CUT button (so joints can be built on every part): the
    // head, shoulders, elbows, wrists, legs at the leg openings, knees and ankles, plus a torso split
    // only when one is switched on
    let approved = auto_cut_spots(&seg.suggestions, torso_mode);
    if approved.is_empty() {
        return AutoCutResult::Failed("Auto Cut found no cut points on this figure. Open Cut Points and tick or add them by hand.".into());
    }
    match compute_cut_approved(&m, approved, canon_preset, torso_mode) {
        AutoCutResult::Done(mut out) => {
            out.rotated = rotated;
            out.cavities = seg.cavities;
            AutoCutResult::Done(out)
        }
        other => other,
    }
}

/// Display colour for a body part by name (skin, shirt, trousers, boots…).
fn part_colour(name: &str) -> Option<[u8; 3]> {
    let n = name.to_lowercase();
    let has = |w: &str| n.contains(w);
    Some(if has("head") || has("hand") {
        [214, 170, 140]
    } else if has("neck") {
        [196, 150, 122]
    } else if has("torso") {
        [70, 120, 200]
    } else if has("upper arm") {
        [140, 180, 240]
    } else if has("forearm") {
        [200, 160, 132]
    } else if has("pelvis") {
        [60, 66, 80]
    } else if has("hip") {
        [96, 104, 126]
    } else if has("thigh") {
        [82, 90, 108]
    } else if has("shin") {
        [120, 84, 60]
    } else if has("foot") {
        [90, 60, 45]
    } else {
        return None;
    })
}

impl App {
    /// True once the figure is in separate body parts that joints can link.
    pub fn is_separated(&self) -> bool {
        self.model
            .as_ref()
            .map(|m| m.parts.iter().enumerate().filter(|(i, p)| p.parent.map(|q| q < m.parts.len() && q != *i).unwrap_or(false)).count() >= 1)
            .unwrap_or(false)
    }

    /// Auto-Detect Joints & Separate Limbs (preview): the offline Anatomical Auto-Splitter turns the
    /// figure upright if needed, finds every joint under the chosen outfit preset and shows named
    /// separation planes, rings, pivots and joint classes. Nothing is cut yet.
    pub fn auto_split_planes(&mut self) {
        self.auto_split_planes_inner(true);
    }

    /// Same, with `ask_blender` off when Auto Cut is about to cut straight away (the preview-only
    /// double check would arrive after the figure is already separated and only hide the result).
    fn auto_split_planes_inner(&mut self, ask_blender: bool) {
        // pass 1: canonical orientation (stand it up, face it front) before anything is measured
        for _ in 0..2 {
            let Some(m) = &self.model else { return };
            let fixes = anatomy::study_orientation(m).fixes();
            if fixes.is_empty() {
                break;
            }
            for (axis, deg) in fixes {
                self.rotate_model(axis, deg);
            }
        }
        let Some(m) = &self.model else { return };
        // landmarks from the chosen scanner if it has run (Blender / helper), else the offline engine
        let scanned = (!self.suggestions.is_empty() && self.suggestions.iter().all(|s| s.parts.is_none())).then(|| self.suggestions.clone());
        let (lo, hi) = m.bounds();
        let (canon_preset, torso_mode) = (self.steps.canon, self.steps.effective_torso_split());
        let found = anatomy::auto_detect(m, self.outfit).map(|mut seg| {
            if let Some(s) = scanned {
                seg.suggestions = s;
            }
            // da Vinci Engine: keep the torso locked unless an explicit split was enabled, and
            // anchor every shoulder cut as a vertical / angled arm-socket plane.
            let notes = canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, canon_preset, torso_mode);
            seg.notes.extend(notes);
            let guard = canon::guard_suggestions(&mut seg.suggestions, lo, hi, canon_preset, torso_mode);
            seg.notes.extend(guard);
            seg
        });
        match found {
            Ok(seg) => {
                let planes = separation_planes_guided(&seg.suggestions, lo, hi, canon_preset, torso_mode);
                let n = planes.len();
                self.manual_cuts = planes;
                self.suggestions.clear();
                self.sugg_sel = None;
                // select the enabled torso split for the live da Vinci readout, else the first arm-socket cut
                let pick = self
                    .manual_cuts
                    .iter()
                    .position(|c| matches!(c.role, CutRole::Beltline | CutRole::Diaphragm) && c.enabled)
                    .or_else(|| self.manual_cuts.iter().position(|c| c.role == CutRole::ShoulderSocket));
                self.sel_item = pick.map(crate::xform::SelItem::Manual);
                // garment-preserving pockets ride along to the joint build, by the part each cut makes
                self.pending_garments = seg
                    .suggestions
                    .iter()
                    .filter(|s| s.garment_depth > 0.0)
                    .filter(|s| torso_mode != TorsoSplit::Locked || !matches!(s.region, Region::Waist | Region::Diaphragm))
                    .filter_map(|s| piece_name(s.region, s.side).or_else(|| (s.region == Region::Neck).then(|| "Neck".to_string())).map(|n| (n, s.garment_depth, s.garment_on_child)))
                    .collect();
                for c in &seg.cavities {
                    self.clam.chosen.insert(c.to_string());
                }
                let pockets = self.pending_garments.len();
                let mut msg = format!(
                    "{} {}: {n} cut planes and {} joints found offline ({}). Check the coloured rings, tweak or mirror any plane, then click ✂ Cut Parts Now.",
                    self.outfit.short(),
                    "auto-split",
                    seg.suggestions.len(),
                    seg.pose
                );
                if pockets > 0 {
                    msg += &format!(" {pockets} outfit rim(s) will get recessed pockets.");
                }
                self.autoseg = Some(seg);
                self.show_autoseg = true;
                if ask_blender && self.blender_ready() {
                    let preset = self.outfit.key();
                    self.send_model_job(
                        "autosplit",
                        serde_json::json!({
                            "preset": preset,
                            "torso_split": torso_mode.key(),
                            "canon": canon_preset.key(),
                            "shoulder_zone": [canon::SHOULDER_ZONE.0, canon::SHOULDER_ZONE.1],
                        }),
                        "autosplit",
                    );
                    msg += " Blender is double-checking with its geodesic solver…";
                }
                self.good(msg);
            }
            Err(e) => self.warn(format!("Auto-split: {e}")),
        }
    }

    /// The Blender solver's joints: snap each matching plane (same spot and side) onto them when they
    /// agree closely enough, keeping anything moved by hand.
    pub fn autosplit_blender_result(&mut self, r: &crate::blender::JobResult) {
        if !r.ok {
            self.warn(r.message.clone());
            return;
        }
        let Some(m) = &self.model else { return };
        let (lo, hi) = m.bounds();
        let h = hi[1] - lo[1];
        let Some(seg) = self.autoseg.as_mut() else {
            self.good(r.message.clone());
            return;
        };
        let f = |v: &serde_json::Value, i: usize| v.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
        let mut moved = 0;
        let mut seen = 0;
        for j in r.report.get("joints").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let region = match j.get("region").and_then(|v| v.as_str()).unwrap_or("") {
                "Neck" => Region::Neck,
                "Shoulder" => Region::Shoulder,
                "Elbow" => Region::Elbow,
                "Wrist" => Region::Wrist,
                "Diaphragm" => Region::Diaphragm,
                "Waist" => Region::Waist,
                "Hip" => Region::Hip,
                "Knee" => Region::Knee,
                "Ankle" => Region::Ankle,
                _ => continue,
            };
            let side = j.get("side").and_then(|v| v.as_i64()).unwrap_or(0) as i8;
            let Some(pt) = j.get("point") else { continue };
            // Blender (x, y, z) -> viewport (x, z, -y)
            let p = [f(pt, 0), f(pt, 2), -f(pt, 1)];
            seen += 1;
            if let Some(s) = seg.suggestions.iter_mut().find(|s| s.region == region && s.side == side && !s.locked) {
                let d = length(sub(p, s.point));
                // the two solvers agree: average them (the shoulder keeps its torso-edge cut)
                if d < 0.05 * h && region != Region::Shoulder {
                    s.point = lerp(s.point, p, 0.5);
                    s.source = "offline engine + Blender";
                    moved += 1;
                }
            }
        }
        let mode = self.steps.effective_torso_split();
        let guard = canon::guard_suggestions(&mut seg.suggestions, lo, hi, self.steps.canon, mode);
        let sync = canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, self.steps.canon, mode);
        let planes = separation_planes_guided(&seg.suggestions, lo, hi, self.steps.canon, mode);
        // keep hand-edited planes; replace the rest by name
        for p in planes {
            if let Some(c) = self.manual_cuts.iter_mut().find(|c| c.name == p.name && c.enabled) {
                c.point = p.point;
            }
        }
        seg.notes.extend(guard);
        seg.notes.extend(sync);
        seg.notes.push(format!("Blender's geodesic solver traced {seen} joints; {moved} agreed and were averaged in."));
        self.good(format!("{} · {moved} spot(s) refined", r.message));
    }

    /// Mirror every left-side plane onto the right (figure's left is +X).
    pub fn mirror_planes_left_to_right(&mut self) {
        let lefts: Vec<CutPlane> = self.manual_cuts.iter().filter(|c| c.name.ends_with(" L")).cloned().collect();
        let mut n = 0;
        for l in lefts {
            let name = format!("{} R", l.name.trim_end_matches(" L"));
            let m = CutPlane { name: name.clone(), point: [-l.point[0], l.point[1], l.point[2]], normal: [-l.normal[0], l.normal[1], l.normal[2]], ..l.clone() };
            match self.manual_cuts.iter().position(|c| c.name == name) {
                Some(i) => self.manual_cuts[i] = m,
                None => self.manual_cuts.push(m),
            }
            n += 1;
        }
        self.good(format!("Mirrored {n} left-side plane(s) onto the right"));
    }

    /// Colour-coded anatomical rings, cut planes and pivot gizmos of the auto-split preview.
    pub fn draw_autoseg_overlay(&self, p: &egui::Painter, view: &crate::render::View) {
        if self.tab != Tab::Cut || !self.show_autoseg || self.manual_cuts.is_empty() {
            return;
        }
        let Some(seg) = &self.autoseg else { return };
        for (s, ring) in seg.suggestions.iter().zip(seg.rings.iter()) {
            let class = anatomy::joint_class(s);
            let col = class.color();
            let pts: Vec<egui::Pos2> = ring.iter().filter_map(|q| view.project(*q).map(|x| x.0)).collect();
            if pts.len() >= 3 {
                let mut closed = pts.clone();
                closed.push(pts[0]);
                p.add(egui::Shape::line(closed.clone(), egui::Stroke::new(3.5_f32, Color32::from_black_alpha(140))));
                p.add(egui::Shape::line(closed, egui::Stroke::new(2.0_f32, col)));
            }
            // pivot gizmo: a dot with the joint axis
            let piv = s.pivot();
            if let (Some(a), Some(b)) = (view.project(piv), view.project(add(piv, scale(normalize(s.normal), (s.diameter * 1.2).max(4.0))))) {
                p.circle_filled(a.0, 3.5, col);
                p.circle_stroke(a.0, 5.5, egui::Stroke::new(1.0_f32, Color32::WHITE));
                p.line_segment([a.0, b.0], egui::Stroke::new(1.5_f32, col));
            }
            if s.garment_depth > 0.0 {
                if let Some(a) = view.project(s.point) {
                    p.text(a.0 + egui::vec2(8.0, 6.0), egui::Align2::LEFT_TOP, format!("pocket {:.1} mm", s.garment_depth), egui::FontId::proportional(11.0), Color32::from_rgb(120, 220, 255));
                }
            }
        }
        for (name, q) in &seg.extremities {
            if let Some(a) = view.project(*q) {
                p.circle_stroke(a.0, 4.0, egui::Stroke::new(1.5_f32, Color32::from_rgb(200, 255, 140)));
                p.text(a.0 + egui::vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, *name, egui::FontId::proportional(10.5), Color32::from_rgb(200, 255, 140));
            }
        }
        // symmetry plane trace at the figure's feet and head
        if let Some(m) = &self.model {
            let (lo, hi) = m.bounds();
            let x = seg.orientation.sym_x;
            if let (Some(a), Some(b)) = (view.project([x, lo[1], 0.0]), view.project([x, hi[1], 0.0])) {
                p.add(egui::Shape::dashed_line(&[a.0, b.0], egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(200, 255, 140, 120)), 6.0, 5.0));
            }
        }
    }

    /// The big, friendly Auto Cut card (Step 3) and the optional editable preview.
    pub fn auto_splitter_ui(&mut self, ui: &mut egui::Ui) {
        let separated = self.is_separated();
        let n_parts = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
        let mut auto_cut = false;
        let mut preview = false;
        let mut load_one = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(27, 39, 62))
            .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(70, 112, 182)))
            .corner_radius(12.0)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("✨ Auto Cut").size(20.0).strong().color(Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("ONE CLICK").size(10.5).strong().color(Color32::from_rgb(150, 200, 255)));
                    });
                });
                ui.label(RichText::new("Find the joints and cut your figure into separate, print-ready body parts — all in one click.").size(12.5).color(Color32::from_gray(215)));
                ui.add_space(9.0);
                let big = egui::Button::new(RichText::new("✨ Auto Cut Body Parts").size(18.5).strong().color(Color32::WHITE))
                    .fill(Color32::from_rgb(48, 132, 246))
                    .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(140, 195, 255)))
                    .corner_radius(12.0)
                    .min_size(egui::vec2(ui.available_width(), 60.0));
                if ui
                    .add(big)
                    .on_hover_text("One click: stands the figure up, finds the neck, shoulders, elbows, wrists, hips, knees and ankles, cuts the body into named parts, fills every cut face and keeps every piece watertight. Undo (Ctrl+Z) puts the figure back.")
                    .clicked()
                {
                    auto_cut = true;
                }
                ui.add_space(4.0);
                ui.label(RichText::new("The friendly one-click way: finds the joints, cuts the body parts and caps every cut face. Runs offline on this PC, and Undo (Ctrl+Z) brings the figure back.").size(11.5).color(Color32::from_gray(165)));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let can_preview = self.model.is_some();
                    let preview_label = if self.autoseg.is_some() { "↻ Refresh preview" } else { "👀 Preview cuts first" };
                    if ui
                        .add_enabled(can_preview, egui::Button::new(preview_label))
                        .on_hover_text("Show the colour-coded cut planes and joint rings in the 3D view before anything is cut. The preview stays editable, with a Cut button right below it.")
                        .clicked()
                    {
                        preview = true;
                    }
                    if ui
                        .button("👤 Try a one-piece Test Figure")
                        .on_hover_text("Load the 140 mm Test Figure as one solid piece, ready for Auto Cut")
                        .clicked()
                    {
                        load_one = true;
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Body & outfit preset").size(12.0).color(Color32::from_gray(180)));
                let before = self.outfit;
                egui::ComboBox::from_id_salt("auto_cut_outfit")
                    .selected_text(self.outfit.label())
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for pr in anatomy::OutfitPreset::ALL {
                            ui.selectable_value(&mut self.outfit, pr, pr.label()).on_hover_text(pr.blurb());
                        }
                    });
                ui.label(RichText::new(self.outfit.blurb()).size(11.0).color(Color32::from_gray(155)));
                if before != self.outfit {
                    self.config.outfit = self.outfit;
                    self.save_config();
                }
                if separated {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("✔ This figure is already cut into {n_parts} parts. Click Auto Cut to rebuild the cuts automatically.")).size(12.0).color(OK));
                }
            });
        if load_one {
            self.load_one_piece_test_figure();
            return;
        }
        if preview {
            self.auto_preview_now();
        }
        if auto_cut {
            self.auto_cut_now();
            return;
        }
        let Some(seg) = self.autoseg.clone() else { return };
        let n_planes = self.manual_cuts.iter().filter(|c| c.enabled).count();
        let mut cut_now = false;
        let mut mirror = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(32, 36, 45))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_gray(75)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.label(RichText::new("Preview ready — nothing cut yet").strong().size(14.5).color(ACCENT));
                ui.label(RichText::new(format!("{n_planes} cut planes and {} joints found offline · {}", seg.suggestions.len(), seg.pose)).size(12.0));
                ui.horizontal_wrapped(|ui| {
                    for c in anatomy::JointClass::ALL {
                        let n = seg.suggestions.iter().filter(|s| anatomy::joint_class(s) == c).count();
                        if n > 0 {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 5.0, c.color());
                            ui.label(RichText::new(format!("{} ×{n}", c.label())).size(11.5));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.show_autoseg, "Show rings & pivots in 3D");
                    if ui.small_button("Mirror L to R").on_hover_text("Copy every left-side cut plane onto the right side").clicked() {
                        mirror = true;
                    }
                });
                ui.add_space(4.0);
                let cut_label = if n_planes > 0 { format!("✂ Cut {n_planes} Parts Now") } else { "✂ Cut Parts Now".to_string() };
                let cut_btn = egui::Button::new(RichText::new(cut_label).size(15.0).strong().color(Color32::WHITE))
                    .fill(Color32::from_rgb(40, 116, 216))
                    .corner_radius(9.0)
                    .min_size(egui::vec2(ui.available_width(), 40.0));
                if ui
                    .add_enabled(n_planes > 0, cut_btn)
                    .on_hover_text("Apply the previewed cut planes and separate the figure into named, watertight body parts")
                    .clicked()
                {
                    cut_now = true;
                }
                ui.label(RichText::new("Tip: tweak any coloured plane in the 3D view first (drag its handles or use Precision Transform below), or mute a plane, then cut.").size(11.0).color(Color32::from_gray(155)));
                let o = seg.orientation;
                ui.label(RichText::new(format!("{} preset · upright, facing front · symmetry plane X = {:.1} mm ({:.0}% symmetric) · about {:.1} heads tall · {}", seg.preset.short(), o.sym_x, o.sym_score * 100.0, seg.heads, seg.pose)).size(11.0).color(Color32::from_gray(150)));
                for n in seg.notes.iter().take(3) {
                    ui.label(RichText::new(format!("• {n}")).size(11.5).color(Color32::from_rgb(150, 200, 255)));
                }
                egui::CollapsingHeader::new(format!("Landmarks ({} fused)", seg.table.len())).id_salt("autoseg_table").default_open(false).show(ui, |ui| {
                    egui::Grid::new("autoseg_grid").striped(true).num_columns(3).show(ui, |ui| {
                        for f in &seg.table {
                            ui.label(RichText::new(&f.joint).size(11.5));
                            let lm = LANDMARKS.iter().find(|l| l.name == f.landmark);
                            ui.label(RichText::new(f.landmark).size(11.0).color(Color32::from_gray(170)))
                                .on_hover_text(lm.map(|l| format!("Surface landmark: {}
Keeps: {}", l.surface, l.keeps)).unwrap_or_default());
                            ui.label(RichText::new(format!("{:.0}% → {:.0}% {} (window {:.0}–{:.0}%)", f.measured * 100.0, f.fused * 100.0, f.span.label(), f.window.0 * 100.0, f.window.1 * 100.0)).size(11.0))
                                .on_hover_text("Where the narrowest spot in the mesh was → where it ended up after fusing with the body proportions");
                            ui.end_row();
                        }
                    });
                });
                egui::CollapsingHeader::new("Skeleton knowledge (bone proportions)").id_salt("bones_table").default_open(false).show(ui, |ui| {
                    ui.label(RichText::new("Joints sit where this figure's own bones meet, so they change from model to model. The wrist is found from three clues on each arm: the forearm bone ratio, the hand length and where the forearm flattens into the palm.").size(11.0).color(Color32::from_gray(165)));
                    egui::Grid::new("bones_grid").striped(true).num_columns(3).show(ui, |ui| {
                        for b in anatomy::BONES.iter() {
                            ui.label(RichText::new(b.name).size(11.0));
                            ui.label(RichText::new(format!("{:.1}% of height", b.of_height * 100.0)).size(11.0));
                            ui.label(RichText::new(b.note).size(10.5).color(Color32::from_gray(160)));
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new(format!("Forearm / upper arm {:.2} · elbow at {:.0}% of the shoulder–wrist span", anatomy::BRACHIAL_INDEX, anatomy::ELBOW_OF_ARM * 100.0)).size(11.0));
                });
            });
        if mirror {
            self.mirror_planes_left_to_right();
        }
        if cut_now {
            self.separate_now();
        }
    }

    /// Combine every part of a model into one solid body for automatic cutting. This lets the big
    /// Auto Cut button work the same way on a one-piece scan and on a figure that is already split.
    /// Auto Cut on a background thread (big figures): the whole find-and-cut runs off the window's
    /// thread on all cores; `poll_auto_cut` applies the result with one Undo step, like the
    /// one-click path.
    fn start_auto_cut_job(&mut self) {
        let Some(original) = self.model.clone() else { return };
        let (outfit, canon_preset, torso) = (self.outfit, self.steps.canon, self.steps.effective_torso_split());
        let key = crate::checkpoints::model_fingerprint(&original);
        let (tx, rx) = std::sync::mpsc::channel();
        let input = original.clone();
        // the scanned Cut Points (when the figure is still one piece), so Auto Cut cuts where they show
        // only the ticked ones: an unticked Cut Point is never cut
        let checkpoints: Vec<Suggestion> = if self.is_separated() { Vec::new() } else { self.suggestions.iter().filter(|s| s.enabled && s.parts.is_none()).cloned().collect() };
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = compute_auto_cut_with(&input, outfit, canon_preset, torso, checkpoints);
            crate::app::time_log("Auto Cut (background, all cores)", t);
            let _ = tx.send(r);
        });
        self.cut_job = Some(CutJob { key, started: std::time::Instant::now(), rx, original });
        self.info("✂ Auto Cut is finding the joints and cutting the figure in the background (all CPU cores)…");
    }

    /// The big red button: cut the figure at the approved Cut Checkpoints, exactly where they are.
    /// Big figures are cut on a background thread (all cores); Undo brings the figure back.
    pub fn cut_approved_now(&mut self) {
        if self.cut_job.is_some() {
            self.info("A cut is already running in the background…");
            return;
        }
        if self.sym_job.is_some() {
            self.info("Body Symmetry is still being applied — the cut waits for it, then press CUT again.");
            return;
        }
        let Some(original) = self.model.clone() else {
            self.warn("Load a model first: use Import or + New in the Scene panel.");
            return;
        };
        let approved: Vec<Suggestion> = self.suggestions.iter().filter(|s| s.enabled && s.parts.is_none()).cloned().collect();
        let (canon_preset, torso) = (self.steps.canon, self.steps.effective_torso_split());
        let started = std::time::Instant::now();
        if original.tri_count() < crate::scan_ui::BACKGROUND_SCAN_TRIS {
            let r = compute_cut_approved(&original, approved, canon_preset, torso);
            self.apply_cut_result(&original, started, r);
            return;
        }
        let key = crate::checkpoints::model_fingerprint(&original);
        let (tx, rx) = std::sync::mpsc::channel();
        let input = original.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = compute_cut_approved(&input, approved, canon_preset, torso);
            crate::app::time_log("cut approved locations (background, all cores)", t);
            let _ = tx.send(r);
        });
        self.cut_job = Some(CutJob { key, started, rx, original });
        self.info("✂ Cutting the figure at your approved locations in the background (all CPU cores)…");
    }

    /// The simple Cut page once the cut locations are approved: what will be cut, and one big red
    /// button that does it.
    fn approved_cut_card(&mut self, ui: &mut egui::Ui, approved: usize) {
        let busy = self.cut_job.is_some();
        let names: Vec<String> = self.suggestions.iter().filter(|s| s.enabled && s.parts.is_none()).map(|s| s.name()).collect();
        let mut cut = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(40, 26, 28))
            .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(190, 70, 64)))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.label(RichText::new(format!("✅ {approved} cut location(s) approved")).size(17.0).strong().color(Color32::WHITE));
                ui.label(RichText::new(names.join(" · ")).size(11.5).color(Color32::from_gray(185)));
                ui.add_space(10.0);
                cut = big_red_button(ui, if busy { "CUTTING…" } else { "CUT" }, !busy);
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    let line = if busy {
                        format!("Cutting in the background… {:.0} s", self.cut_job.as_ref().map(|j| j.started.elapsed().as_secs_f32()).unwrap_or(0.0))
                    } else {
                        "Cuts the figure at exactly these spots and caps every cut face. Ctrl+Z undoes.".to_string()
                    };
                    ui.label(RichText::new(line).size(11.5).color(Color32::from_gray(190)));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("← Change the cut locations").on_hover_text("Back to Cut Checkpoints to tick, move or add cut points").clicked() {
                        self.tab = Tab::Checkpoints;
                    }
                });
                ui.horizontal_wrapped(|ui| self.cut_style_ui(ui));
                // (the neck scanner's separation mode is the one setting; the cut reads it every frame)
                let mut neck = self.sep_mode != 0;
                if ui
                    .checkbox(&mut neck, "Head & neck come off together (neck peg into the collar)")
                    .on_hover_text("Off (default): the head comes off under the chin, at the Neck / Head cut point, and the neck and collar stay on the torso. On: the neck goes with the head as a plug that sits down inside the collar.")
                    .changed()
                {
                    self.sep_mode = if neck { 1 } else { 0 };
                    NECK_WITH_HEAD.store(neck, std::sync::atomic::Ordering::Relaxed);
                }
                ui.horizontal_wrapped(|ui| self.pin_snap_ui(ui));
                let mut curved = !LEGACY_HIP_WEDGE.load(std::sync::atomic::Ordering::Relaxed);
                if ui.checkbox(&mut curved, "Silurian curved hips (the leg comes off with a rounded top round the hip joint)").on_hover_text("On (default): each leg is cut along a curve from the crotch up and round the hip, so the thigh has a rounded top in a matching pocket and the hip joint sits at its centre. Off: the older straight briefs-line cut.").changed() {
                    LEGACY_HIP_WEDGE.store(!curved, std::sync::atomic::Ordering::Relaxed);
                }
                ui.label(RichText::new("Only the ticked spots are cut — nothing is added. Shoulders come off down the side of the chest (the shoulder ball goes with the arm); legs come off with a Silurian curved hip round the hip joint.").size(11.0).color(Color32::from_gray(170)));
            });
        if cut {
            self.cut_approved_now();
        }
    }

    /// Apply a finished background Auto Cut (skipped if the figure was changed meanwhile).
    pub fn poll_auto_cut(&mut self) {
        let Some(job) = &self.cut_job else { return };
        let r = match job.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.cut_job = None;
                self.warn("Auto Cut stopped unexpectedly.");
                return;
            }
        };
        let job = self.cut_job.take().unwrap();
        if self.model.as_ref().map(|m| crate::checkpoints::model_fingerprint(m) != job.key).unwrap_or(true) {
            self.info("The figure changed while Auto Cut was working, so that cut was skipped. Click Auto Cut again.");
            return;
        }
        self.apply_cut_result(&job.original, job.started, r);
    }

    /// Put a finished cut (Auto Cut or the approved locations) into the scene, as one Undo step.
    fn apply_cut_result(&mut self, original: &Model, started: std::time::Instant, r: AutoCutResult) {
        let job = CutJobInfo { original, started };
        match r {
            AutoCutResult::Lone => {
                self.cut_part_by_itself(0);
                if self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0) == 2 {
                    self.good("✨ Auto Cut finished — this is one body part, so it was cut in half into 2 watertight parts. Next: add a joint on the seam in Step 4 (Ctrl+Z undoes)");
                }
            }
            AutoCutResult::Failed(msg) => self.warn(msg),
            AutoCutResult::Done(out) => {
                for s in out.skipped.iter().chain(out.guard_notes.iter()) {
                    eprintln!("ActionCraft cut note: {s}");
                }
                let out = *out;
                let torso_mode = self.steps.effective_torso_split();
                // garment-preserving pockets ride along to the joint build, by the part each cut makes
                self.pending_garments = out
                    .joints
                    .iter()
                    .filter(|s| s.garment_depth > 0.0)
                    .filter(|s| torso_mode != TorsoSplit::Locked || !matches!(s.region, Region::Waist | Region::Diaphragm))
                    .filter_map(|s| piece_name(s.region, s.side).or_else(|| (s.region == Region::Neck).then(|| "Neck".to_string())).map(|n| (n, s.garment_depth, s.garment_on_child)))
                    .collect();
                // the clamshell is just the torso
                self.clam.chosen.clear();
                if out.model.parts.iter().any(|p| p.name == "Torso") {
                    self.clam.chosen.insert("Torso".to_string());
                }
                let _ = &out.cavities;
                // one clean Undo step: the figure exactly as it was before the click
                self.history.push(job.original);
                self.note_model_undo();
                self.manifold = Some(out.manifold);
                self.model = Some(out.model);
                self.manual_cuts.clear();
                self.suggestions.clear();
                self.autoseg = None;
                self.sugg_sel = None;
                self.sel_item = None;
                self.selected = None;
                self.collisions.clear();
                self.part_thick.clear();
                self.map_seeded = false;
                self.joint_panel = crate::body_map::JointPanel::Map;
                if out.rotated {
                    self.frame_model();
                }
                let n = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
                let watertight = self.manifold.as_ref().map(|r| r.is_watertight()).unwrap_or(false);
                let mut msg = format!(
                    "✂ Cut finished in {:.1} s — {n} body parts ready{}! Next: Add Joints ▶ (Ctrl+Z undoes)",
                    job.started.elapsed().as_secs_f32(),
                    if watertight { ", all watertight" } else { "" }
                );
                if !out.skipped.is_empty() {
                    msg += &format!(" ({} plane(s) missed: {})", out.skipped.len(), out.skipped.join(", "));
                }
                if !out.guard_notes.is_empty() {
                    msg += &format!(" · da Vinci guard: {}", out.guard_notes.join("; "));
                }
                self.good(msg);
            }
        }
    }

    pub fn merged_one_piece(model: &Model) -> Model {
        let mut fig = model.clone();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &model.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        fig
    }

    /// Load the 140 mm Test Figure as one solid piece, ready to try Auto Cut.
    pub fn load_one_piece_test_figure(&mut self) {
        let mut fig = Self::merged_one_piece(&test_figure());
        fig.name = "Test Figure, one piece (140 mm)".into();
        self.push_undo();
        self.manual_cuts.clear();
        self.suggestions.clear();
        self.autoseg = None;
        self.sel_item = None;
        self.sugg_sel = None;
        self.selected = None;
        self.load_model(fig, "One-piece Test Figure ready — click the big Auto Cut button!");
        self.tab = Tab::Cut;
    }

    /// Preview cuts first: find every joint and show the editable cut planes and rings. On a figure
    /// that is already split, the preview works on a joined copy so the preview and the cut agree.
    pub fn auto_preview_now(&mut self) {
        let Some(current) = self.model.clone() else {
            self.warn("Load a model first: use Import or + New in the Scene panel.");
            return;
        };
        if self.is_separated() {
            let fig = Self::merged_one_piece(&current);
            self.history.push(&current);
            self.note_model_undo();
            self.model = Some(fig);
            self.suggestions.clear();
            self.manual_cuts.clear();
            self.autoseg = None;
            self.sel_item = None;
            self.sugg_sel = None;
            self.selected = None;
            self.collisions.clear();
        }
        self.auto_split_planes();
    }

    /// The big friendly Auto Cut button: find the joints and separate the figure into watertight
    /// body parts in one click. Works on a one-piece figure and on one that is already cut; Undo
    /// brings back the exact figure from before the click.
    pub fn auto_cut_now(&mut self) {
        if self.cut_job.is_some() {
            self.info("Auto Cut is already working on this figure in the background…");
            return;
        }
        // The figure has Cut Points: only the ticked ones are cut, never anything the scanner found
        // that you didn't tick.
        if !self.is_separated() && self.suggestions.iter().any(|s| s.parts.is_none()) {
            if self.suggestions.iter().any(|s| s.enabled && s.parts.is_none()) {
                self.cut_approved_now();
            } else {
                self.tab = Tab::Checkpoints;
                self.warn("Nothing is ticked yet: tick the cut points you want (or pick a Cut style) in Cut Points, then press CUT. Only ticked points are cut.");
            }
            return;
        }
        // big figures are cut on a background thread with every CPU core, so the window stays live
        if self.model.as_ref().map(|m| m.tri_count() >= crate::scan_ui::BACKGROUND_SCAN_TRIS).unwrap_or(false) {
            self.start_auto_cut_job();
            return;
        }
        let Some(original) = self.model.clone() else {
            self.warn("Load a model first: use Import or + New in the Scene panel.");
            return;
        };
        // A limb or other single body part loaded on its own has no whole-body landmarks to find.
        // Auto Cut handles it by cutting that part across its narrow middle into two closed halves,
        // so it can be worked on by itself (add a joint on the new seam, or cut again).
        if original.parts.len() == 1 {
            let lone = match anatomy::auto_detect(&original, self.outfit) {
                Ok(seg) => seg.suggestions.len() < 5 || seg.heads < 3.0,
                Err(_) => true,
            };
            if lone {
                self.cut_part_by_itself(0);
                if self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0) == 2 {
                    self.good("✨ Auto Cut finished — this is one body part, so it was cut in half into 2 watertight parts. Next: add a joint on the seam in Step 4 (Ctrl+Z undoes)");
                }
                return;
            }
        }
        let hist_len = self.history.undo.len();
        // Work on one joined body, so the result is deterministic even when starting from 16 parts.
        let tt = std::time::Instant::now();
        self.model = Some(Self::merged_one_piece(&original));
        crate::app::time_log("cut: merge one piece", tt);
        self.suggestions.clear();
        self.manual_cuts.clear();
        self.autoseg = None;
        self.sel_item = None;
        self.sugg_sel = None;
        self.selected = None;
        self.collisions.clear();
        // Detect joints and cut planes (this also stands the model upright and faces it front).
        let tt = std::time::Instant::now();
        self.auto_split_planes_inner(false);
        crate::app::time_log("cut: find cut planes", tt);
        let ready = self.autoseg.is_some() && self.manual_cuts.iter().any(|c| c.enabled);
        if !ready {
            // Detection failed (the warning is already in the status bar): put the figure back.
            self.model = Some(original);
            self.history.undo.truncate(hist_len);
            while self.mouse.model_undo_times.len() > self.history.undo.len() {
                self.mouse.model_undo_times.remove(0);
            }
            self.autoseg = None;
            self.manual_cuts.clear();
            return;
        }
        // One clean Undo step for the whole Auto Cut: the figure exactly as it was before the click.
        // (Rotation snapshots taken while facing the figure are folded into this one step.)
        self.history.undo.truncate(hist_len);
        self.history.push(&original);
        self.note_model_undo();
        match self.separate_now_inner(false) {
            Some(msg) => {
                if self.log.last().map(|l| l.1 == msg).unwrap_or(false) {
                    self.log.pop();
                }
                let n = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
                self.good(format!("✨ Auto Cut finished — {n} body parts ready, all watertight! Next: Add Joints ▶ (Ctrl+Z undoes)"));
            }
            None => {
                // Cutting missed every plane: restore the figure and forget the undo step.
                self.history.undo.pop();
                if self.mouse.model_undo_times.len() > self.history.undo.len() {
                    self.mouse.model_undo_times.remove(0);
                }
                self.model = Some(original);
                self.autoseg = None;
                self.manual_cuts.clear();
            }
        }
    }

    /// Start the optional local vision helper on a front picture of the model.
    pub fn start_vision_helper(&mut self) -> Result<&'static str, String> {
        if self.vision_task.is_some() {
            return Err("The local vision helper is already working.".into());
        }
        let Some(model) = &self.model else { return Err("Nothing loaded".into()) };
        let (img, map) = anatomy::render_front(model, 768);
        let path = std::env::temp_dir().join("actioncraft_front.png");
        img.save(&path).map_err(|e| e.to_string())?;
        let t = crate::vision::start(&self.config.vision, path, map, 768)?;
        let what = t.what;
        self.vision_task = Some(t);
        Ok(what)
    }

    /// Results of the local vision helper: snap matching spots onto its keypoints.
    pub fn poll_vision(&mut self) {
        let Some(t) = &self.vision_task else { return };
        let Ok(r) = t.rx.try_recv() else { return };
        let (map, size, what) = (t.map, t.size, t.what);
        self.vision_task = None;
        let kp = match r {
            Ok(k) => k,
            Err(e) => {
                self.warn(format!("Local vision helper: {e} (the offline result is kept)"));
                return;
            }
        };
        let Some(model) = &self.model else { return };
        let mut pts: Vec<(Option<Region>, V3)> = Vec::new();
        for (name, [u, v, conf]) in &kp {
            if *conf < 0.3 {
                continue;
            }
            if let (Some((region, _)), Some(p)) = (crate::vision::region_of(name), anatomy::keypoint_to_3d(model, map, size, *u, *v)) {
                pts.push((Some(region), p));
            }
        }
        let (lo, hi) = model.bounds();
        let n = anatomy::refine(&mut self.suggestions, &pts, 0.08 * (hi[1] - lo[1]), "local vision helper");
        self.set_scan_note(format!("The {what} found {} keypoints and moved {n} spots.", pts.len()));
    }

    /// Settings for the optional local vision helper.
    pub fn vision_settings_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Optional local vision helper").id_salt("vision_helper").default_open(false).show(ui, |ui| {
            ui.label(RichText::new("Only if you already have one on this PC. It never downloads anything and the picture stays on this machine.").size(11.5).color(Color32::from_gray(165)));
            let mut changed = false;
            let v = &mut self.config.vision;
            egui::ComboBox::from_id_salt("vision_kind").selected_text(v.kind.label()).show_ui(ui, |ui| {
                for k in [crate::vision::HelperKind::Off, crate::vision::HelperKind::PoseModel, crate::vision::HelperKind::Ollama] {
                    changed |= ui.selectable_value(&mut v.kind, k, k.label()).changed();
                }
            });
            match v.kind {
                crate::vision::HelperKind::PoseModel => {
                    ui.horizontal(|ui| {
                        ui.label("Model");
                        changed |= ui.text_edit_singleline(&mut v.model_path).changed();
                        if ui.small_button("…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Pose model", &["onnx", "task"]).pick_file() {
                                v.model_path = p.display().to_string();
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Python");
                        changed |= ui.text_edit_singleline(&mut v.python).changed();
                    });
                    ui.label(RichText::new("MediaPipe .task needs the 'mediapipe' package; MoveNet-style .onnx needs 'onnxruntime' and 'pillow' in that Python.").size(11.0).color(Color32::from_gray(150)));
                }
                crate::vision::HelperKind::Ollama => {
                    ui.horizontal(|ui| {
                        ui.label("Address");
                        changed |= ui.text_edit_singleline(&mut v.ollama_url).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Model");
                        changed |= ui.text_edit_singleline(&mut v.ollama_model).changed();
                    });
                }
                crate::vision::HelperKind::Off => {}
            }
            if changed {
                self.save_config();
            }
            let busy = self.vision_task.is_some();
            if ui.add_enabled(!busy && self.config.vision.kind != crate::vision::HelperKind::Off, egui::Button::new(if busy { "Helper working…" } else { "Refine joints with the helper" })).clicked() {
                if self.suggestions.is_empty() {
                    self.start_scan();
                }
                match self.start_vision_helper() {
                    Ok(w) => self.info(format!("The {w} is looking at a front picture of the model…")),
                    Err(e) => self.warn(e),
                }
            }
        });
    }

    /// Cut along every enabled plane and name the pieces.
    pub fn separate_now(&mut self) {
        let _ = self.separate_now_inner(true);
    }

    /// Apply the pending cut planes. `record_undo` is false when Auto Cut already saved the figure
    /// from before the click, so the whole automatic cut is a single Undo step.
    fn separate_now_inner(&mut self, record_undo: bool) -> Option<String> {
        let (lo, hi) = self.model.as_ref().map(|m| m.bounds())?;
        let cx = (lo[0] + hi[0]) * 0.5;
        // da Vinci guard: never slice flat across the deltoids / acromion, and keep the torso
        // clamshell continuous unless an explicit Diaphragm or Beltline split is enabled.
        let guard_notes = canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, self.steps.canon, self.steps.effective_torso_split(), cx);
        if self.manual_cuts.iter().all(|c| !c.enabled) {
            self.warn("No cut planes yet: click Auto Cut, preview the cuts first, draw a cut line, or add a cut plane.");
            return None;
        }
        let m = self.model.as_ref()?;
        let tt = std::time::Instant::now();
        let (sep, made, skipped) = separate_model(m, &self.manual_cuts);
        crate::app::time_log("cut: separate_model", tt);
        if made.is_empty() {
            self.warn("None of the cut planes passed through the model. Move them onto the figure and try again.");
            return None;
        }
        if record_undo {
            self.push_undo();
        }
        let tt = std::time::Instant::now();
        self.manifold = Some(sep.manifold_report());
        crate::app::time_log("cut: manifold report", tt);
        self.model = Some(sep);
        self.manual_cuts.clear();
        self.suggestions.clear();
        self.autoseg = None;
        self.sugg_sel = None;
        self.sel_item = None;
        self.selected = None;
        self.part_thick.clear();
        self.map_seeded = false;
        self.joint_panel = crate::body_map::JointPanel::Map;
        let mut msg = format!("Separated into {} body parts: {}", self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0), made.join(", "));
        if !skipped.is_empty() {
            msg += &format!(" ({} plane(s) missed: {})", skipped.len(), skipped.join(", "));
        }
        if !guard_notes.is_empty() {
            msg += &format!(" · da Vinci guard: {}", guard_notes.join("; "));
        }
        self.good(msg.clone());
        Some(msg)
    }

    /// A part's measured local thickness, cached (recomputed when the part changes).
    fn thickness_of(&mut self, i: usize) -> f32 {
        let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(i)) else { return 0.0 };
        let key = (p.name.clone(), p.tris.len());
        if let Some(t) = self.part_thick.get(&key) {
            return *t;
        }
        let t = anatomy::part_thickness(p);
        self.part_thick.insert(key, t);
        t
    }

    /// Body Parts Tree: each part under the part it hangs from, with a visibility eye, solo, its
    /// measured thickness, and the explode slider.
    pub fn parts_tree(&mut self, ui: &mut egui::Ui) {
        section(ui, "🧍 Body Parts Tree");
        let Some(m) = &self.model else {
            ui.label("Nothing loaded yet.");
            return;
        };
        let n = m.parts.len();
        let parents: Vec<Option<usize>> = m.parts.iter().map(|p| p.parent.filter(|&q| q < n)).collect();
        // depth-first order from the roots
        let mut rows: Vec<(usize, usize)> = Vec::new();
        fn walk(i: usize, depth: usize, parents: &[Option<usize>], rows: &mut Vec<(usize, usize)>) {
            if rows.iter().any(|r| r.0 == i) || depth > 16 {
                return;
            }
            rows.push((i, depth));
            for (j, p) in parents.iter().enumerate() {
                if *p == Some(i) {
                    walk(j, depth + 1, parents, rows);
                }
            }
        }
        for i in 0..n {
            if parents[i].is_none() {
                walk(i, 0, &parents, &mut rows);
            }
        }
        for i in 0..n {
            if !rows.iter().any(|r| r.0 == i) {
                rows.push((i, 0));
            }
        }
        ui.horizontal(|ui| {
            ui.label("Explode");
            ui.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).show_value(false));
            if ui.small_button("Show all").clicked() {
                if let Some(m) = self.model.as_mut() {
                    m.parts.iter_mut().for_each(|p| p.visible = true);
                }
                self.solo = None;
            }
        });
        egui::ScrollArea::vertical().id_salt("parts_tree").max_height(300.0).show(ui, |ui| {
            for (i, depth) in rows {
                let thick = self.thickness_of(i);
                let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(i)) else { continue };
                let (name, visible, color) = (p.name.clone(), p.visible, p.color);
                ui.horizontal(|ui| {
                    ui.add_space(14.0 * depth as f32);
                    let eye = if visible { "👁" } else { "—" };
                    if ui.small_button(eye).on_hover_text("Show / hide this part").clicked() {
                        if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(i)) {
                            p.visible = !p.visible;
                        }
                    }
                    let solo_on = self.solo == Some(i);
                    if ui.selectable_label(solo_on, "◎").on_hover_text("Solo: show only this part (click again to show all)").clicked() {
                        self.solo = if solo_on { None } else { Some(i) };
                        if let Some(m) = self.model.as_mut() {
                            for (j, p) in m.parts.iter_mut().enumerate() {
                                p.visible = self.solo.map(|s| s == j).unwrap_or(true);
                            }
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(color[0], color[1], color[2]));
                    if ui.selectable_label(self.selected == Some(i), &name).clicked() {
                        self.selected = Some(i);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{thick:.1} mm")).size(11.5).color(Color32::from_gray(160)))
                            .on_hover_text("Measured local thickness (narrowest width across the middle of the part)");
                    });
                });
            }
        });
    }

    /// Step 3 panel: the big friendly Auto Cut button comes first. Preview, manual cut planes,
    /// freehand drawing, scanner and AI live in fold-out sections below so the main action stays obvious.
    pub fn tab_separate(&mut self, ui: &mut egui::Ui) {
        section(ui, "3 · Cut — separate body parts");
        // Cut Checkpoints is the single source of truth ("bible") for every auto-cut: only the
        // checkpoints ticked in Step 2 are cut here, one plane and one joint anchor per approved point.
        let approved = self.suggestions.iter().filter(|s| s.enabled && s.parts.is_none()).count();
        if approved == 0 && !self.is_separated() && self.suggestions.iter().any(|s| s.parts.is_none()) {
            egui::Frame::new()
                .fill(Color32::from_rgb(52, 44, 24))
                .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(210, 170, 70)))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.label(RichText::new("No cut points ticked yet").size(16.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new("Only the cut points you tick are cut — nothing is added for you. Tick them in Cut Points (or pick a Cut style there), then come back and press CUT.").size(12.0).color(Color32::from_gray(205)));
                    ui.add_space(6.0);
                    if big_button(ui, "◀ Tick cut points").clicked() {
                        self.tab = Tab::Checkpoints;
                    }
                });
            ui.add_space(8.0);
        }
        if approved > 0 && !self.is_separated() {
            // the simple page: the approved spots and one big red button; everything else folded away
            ui.label(RichText::new("Your cut locations are approved. Press the red button to cut the figure into body parts.").size(12.5));
            ui.add_space(6.0);
            self.approved_cut_card(ui, approved);
            ui.add_space(8.0);
            egui::CollapsingHeader::new("Other ways to cut (Auto Cut, single part, hand-drawn…)").id_salt("other_cut_ways").default_open(false).show(ui, |ui| {
                self.auto_splitter_ui(ui);
                ui.add_space(6.0);
                self.single_part_tools_ui(ui);
                if self.sel_item.is_some() || self.autoseg.is_some() {
                    ui.add_space(6.0);
                    self.precision_panel(ui);
                }
                ui.add_space(6.0);
                egui::CollapsingHeader::new("🛠 More cut tools").id_salt("manual_cut_tools").default_open(false).show(ui, |ui| {
                    egui::CollapsingHeader::new("✏ Draw a cut line by hand").id_salt("manual_draw_tool").default_open(false).show(ui, |ui| {
                        self.draw_cut_panel(ui);
                    });
                    egui::CollapsingHeader::new("📐 One-off cut presets & manual plane").id_salt("manual_cut_planes").default_open(false).show(ui, |ui| {
                        self.tab_cut(ui);
                    });
                    self.pending_cuts_ui(ui);
                    self.davinci_guide_ui(ui);
                    ui.separator();
                    self.cut_lines_panel(ui);
                    egui::CollapsingHeader::new("Landmark scanner & local helper").id_salt("scan_controls").default_open(false).show(ui, |ui| {
                        self.scan_controls_ui(ui);
                    });
                    self.ai_panel(ui);
                });
            });
            self.oneoff_open = false;
            return;
        }
        if self.is_separated() && self.autoseg.is_none() && self.sel_item.is_none() {
            // already cut: say so, point to the next step, keep the re-cut tools folded away
            let n = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            egui::Frame::new()
                .fill(Color32::from_rgb(24, 48, 34))
                .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(90, 190, 120)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("✔ Cut into {n} body parts")).size(17.0).strong().color(Color32::WHITE));
                    let tight = self.manifold.as_ref().map(|r| r.is_watertight()).unwrap_or(false);
                    ui.label(RichText::new(if tight { "Every part is closed and printable. Ctrl+Z undoes the cut." } else { "Some parts have small open edges (see the Scene panel). Ctrl+Z undoes the cut." }).size(11.5).color(Color32::from_gray(190)));
                    ui.add_space(8.0);
                    if big_button(ui, "Next: Add Joints ▶").on_hover_text("Continue to Step 4 to place and build joints between the body parts").clicked() {
                        self.tab = Tab::Joints;
                    }
                });
            ui.add_space(6.0);
            self.parts_tree(ui);
            ui.add_space(6.0);
            egui::CollapsingHeader::new("Re-cut or cut more (Auto Cut, single part, hand-drawn…)").id_salt("recut_ways").default_open(false).show(ui, |ui| {
                self.auto_splitter_ui(ui);
                ui.add_space(6.0);
                self.single_part_tools_ui(ui);
                egui::CollapsingHeader::new("🛠 More cut tools").id_salt("manual_cut_tools").default_open(false).show(ui, |ui| {
                    egui::CollapsingHeader::new("✏ Draw a cut line by hand").id_salt("manual_draw_tool").default_open(false).show(ui, |ui| {
                        self.draw_cut_panel(ui);
                    });
                    egui::CollapsingHeader::new("📐 One-off cut presets & manual plane").id_salt("manual_cut_planes").default_open(false).show(ui, |ui| {
                        self.tab_cut(ui);
                    });
                    self.pending_cuts_ui(ui);
                    self.cut_lines_panel(ui);
                });
            });
            self.oneoff_open = false;
            return;
        }
        ui.label(
            RichText::new("Split the figure into separate body parts: Head, Neck, Torso, Pelvis, Upper Arms, Forearms, Hands, Thighs, Shins and Feet. Every cut face is filled in, so each part stays a closed, printable solid.")
                .size(12.5),
        );
        if approved == 0 && !self.suggestions.is_empty() {
            ui.label(RichText::new("Tip: approve cut locations in Cut Checkpoints and this page turns into one big red CUT button.").size(11.5).color(Color32::from_rgb(150, 205, 255)));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(24, 52, 78))
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(90, 150, 220)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("🔒 Locked to {approved} approved checkpoint(s)"))
                            .strong()
                            .size(12.5)
                            .color(Color32::from_rgb(150, 205, 255)),
                    );
                });
            if ui.small_button("← Edit Checkpoints").on_hover_text("Open Cut Checkpoints (under 2 · Sculpt & Fix) to tick, move or delete the cut points that drive Auto Cut").clicked() {
                self.tab = Tab::Checkpoints;
            }
            if self.suggestions.is_empty() {
                ui.label(RichText::new("No checkpoints yet — open Cut Checkpoints to scan.").size(11.0).color(Color32::from_gray(160)));
            }
        });
        ui.add_space(6.0);
        self.auto_splitter_ui(ui);
        ui.add_space(6.0);
        self.single_part_tools_ui(ui);
        ui.add_space(8.0);
        if self.sel_item.is_some() || self.autoseg.is_some() {
            self.precision_panel(ui);
        }
        let more = egui::CollapsingHeader::new("🛠 More cut tools")
            .id_salt("manual_cut_tools")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(RichText::new("Hand drawing, one-off cut presets, custom planes, scanner, da Vinci guide and AI — all optional.").size(11.5).color(Color32::from_gray(155)));
                egui::CollapsingHeader::new("✏ Draw a cut line by hand").id_salt("manual_draw_tool").default_open(false).show(ui, |ui| {
                    self.draw_cut_panel(ui);
                });
                egui::CollapsingHeader::new("📐 One-off cut presets & manual plane").id_salt("manual_cut_planes").default_open(false).show(ui, |ui| {
                    self.tab_cut(ui);
                });
                self.pending_cuts_ui(ui);
                self.davinci_guide_ui(ui);
                ui.separator();
                self.cut_lines_panel(ui);
                egui::CollapsingHeader::new("Landmark scanner & local helper").id_salt("scan_controls").default_open(false).show(ui, |ui| {
                    self.scan_controls_ui(ui);
                });
                self.ai_panel(ui);
            });
        self.oneoff_open = more.body_returned.is_some();
        ui.add_space(4.0);
        self.parts_tree(ui);
        if self.is_separated() {
            ui.add_space(4.0);
            if big_button(ui, "Next: Add Joints ▶").on_hover_text("Continue to Step 4 to place and build joints between the body parts").clicked() {
                self.tab = Tab::Joints;
            }
        }
    }

    /// Put a joint proxy on the seam of a separated part nearest to where the part was clicked (or
    /// select the one already there), centred in that part's own cross-section.
    pub fn place_joint_at(&mut self, part: usize, hit: V3) {
        let Some(m) = &self.model else { return };
        // seams touching the clicked part: its own (to its parent) and its children's
        let seams: Vec<usize> = (0..m.parts.len())
            .filter(|&c| m.parts[c].parent.is_some() && (c == part || m.parts[c].parent == Some(part)))
            .collect();
        let Some(&child) = seams.iter().min_by(|&&a, &&b| {
            let da = length(sub(m.parts[a].pivot, hit));
            let db = length(sub(m.parts[b].pivot, hit));
            da.partial_cmp(&db).unwrap()
        }) else {
            self.warn(format!("{} has no seam to another part yet. Separate the body parts first (Step 3).", m.parts[part].name));
            return;
        };
        let parent = m.parts[child].parent.unwrap();
        let key = (m.parts[parent].name.clone(), m.parts[child].name.clone());
        if let Some(i) = self.suggestions.iter().position(|s| s.parts.as_ref() == Some(&key)) {
            self.sugg_sel = Some(i);
            self.sel_item = Some(crate::xform::SelItem::Joint(i));
            self.good(format!("Selected the joint between {} and {}", key.0, key.1));
            return;
        }
        let st = self.settings().clone();
        let fs = crate::scan_ui::fig_scale(m);
        match anatomy::seam_joint(m, child, st.min_wall, st.swivel, fs) {
            Some(mut s) => {
                s.locked = true;
                s.source = "placed";
                let msg = format!(
                    "Placed a {} between {} and {}: centred in the part, {:.2} mm across ({:.0}% of {:.1} mm), {:.2} mm deep (1/5 of {:.1} mm)",
                    s.kind.label(), key.0, key.1, s.diameter, 100.0 * s.diameter / s.measured.map(|m| m.0).unwrap_or(1.0).max(1e-3),
                    s.measured.map(|m| m.0).unwrap_or(0.0), s.depth, s.host_len
                );
                self.suggestions.push(s);
                let i = self.suggestions.len() - 1;
                self.sugg_sel = Some(i);
                self.sel_item = Some(crate::xform::SelItem::Joint(i));
                self.apply_articulation(Some(vec![i]), true);
                let fixed = self.enforce_containment(Some(vec![i]));
                self.good(if fixed.is_empty() { msg } else { format!("{msg}. Kept inside: {}", fixed.join("; ")) });
            }
            None => self.warn(format!("Couldn't tell what kind of joint {} needs. Use 'Add joint at selected part' and pick the type.", key.1)),
        }
    }

    /// Joint proxies on every seam (keeps any you've already moved by hand).
    pub fn suggest_seam_joints(&mut self) {
        let Some(m) = &self.model else { return };
        let st = self.settings().clone();
        let fresh = anatomy::seam_joints(m, st.min_wall, st.swivel, crate::scan_ui::fig_scale(m));
        let n = fresh.len();
        let (merged, kept) = crate::scan_ui::merge_rescan(&self.suggestions, fresh);
        self.suggestions = merged;
        // garment-preserving pockets the auto-splitter or the draw tool found (collars, cuffs, boot tops)
        let mut pockets = 0;
        for s in self.suggestions.iter_mut().filter(|s| !s.locked) {
            let child = s.parts.as_ref().map(|p| p.1.clone()).unwrap_or_default();
            if let Some((_, depth, on_child)) = self.pending_garments.iter().find(|g| g.0 == child) {
                s.garment_depth = *depth;
                s.garment_on_child = *on_child;
                pockets += 1;
            }
        }
        self.sugg_sel = None;
        self.sel_item = None;
        self.apply_articulation(None, false);
        let contained = self.enforce_containment(None);
        let thin: Vec<String> = self.suggestions.iter().filter(|s| s.diameter <= 2.0 + 1e-3).map(|s| s.name()).collect();
        let mut msg = format!("{n} joints placed on the seams, each centred in its own part, 50–60% of the part's width, 1/5 deep");
        if kept > 0 {
            msg += &format!(" ({kept} hand-placed kept)");
        }
        if pockets > 0 {
            msg += &format!("; {pockets} with garment-preserving pockets");
        }
        if !contained.is_empty() {
            msg += &format!("; {} moved or shrunk to stay inside the figure", contained.len());
        }
        if !thin.is_empty() {
            msg += &format!(". Thin spots: {}", thin.join(", "));
        }
        self.good(msg);
    }

    /// Step 4 panel: place and customise joints on the separated parts, then build them.
    pub fn tab_place_joints(&mut self, ui: &mut egui::Ui) {
        section(ui, "4 · Add Joints — place & customize");
        if !self.is_separated() {
            ui.label(RichText::new("⚠ Separate the body parts first. Joints go between separate parts, so they can be centred inside each part and sized from it.").color(WARN));
            if big_button(ui, "◀ Go to 3. Cut").clicked() {
                self.tab = Tab::Cut;
            }
            return;
        }
        ui.label(RichText::new("Click a body part (or the seam between two parts) to drop a joint, or suggest one on every seam. Each joint is centred inside its own part, 50–60% of the part's width and 1/5 of its thickness deep.").size(12.5));
        ui.horizontal_wrapped(|ui| {
            if ui.button(RichText::new("🔩 Suggest joints at every seam").strong()).clicked() {
                self.suggest_seam_joints();
            }
            ui.toggle_value(&mut self.place_mode, "➕ Click a part to place a joint")
                .on_hover_text("While this is on, clicking a body part in the 3D view drops a joint on its nearest seam");
        });
        self.articulation_ui(ui);
        self.precision_panel(ui);
        if !self.suggestions.is_empty() {
            self.joint_list_ui(ui);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Moving and sizing joints is only a preview. Nothing is cut or rebuilt until you build.").size(11.5).color(Color32::from_gray(150)));
        let on = self.suggestions.iter().filter(|s| s.enabled).count();
        if ui.add_enabled(on > 0, egui::Button::new(RichText::new(format!("🛠 Build Joints & Relief Cuts ({on})")).strong()).min_size(egui::vec2(ui.available_width(), 32.0)))
            .on_hover_text("Blender builds each joint inside its parts at the set depth, then swings it through its bend and twist limits and carves relief wherever it would bind")
            .clicked()
        {
            self.apply_suggestions(true);
            self.tab = Tab::Test;
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new("Advanced: build one joint by hand").default_open(false).show(ui, |ui| {
            self.tab_joints(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The red CUT button's hip, left alone: the Silurian curved hip — the thigh's top rises round
    /// the hip joint, well above the crotch, and stays on its own side.
    #[cfg(feature = "manifold")]
    #[test]
    fn red_cut_makes_a_curved_silurian_hip() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let mut hip = Suggestion::new(Region::Hip, 1, [7.0, 70.0, 0.0], [0.0, -1.0, 0.0], 8.0, "test");
        hip.enabled = true;
        let r = compute_cut_approved(&fig, vec![hip], CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        let AutoCutResult::Done(out) = r else { panic!("the cut didn't happen") };
        let thigh = out.model.parts.iter().find(|q| q.name.contains("Thigh")).unwrap_or_else(|| panic!("no thigh: {:?}", out.model.parts.iter().map(|q| &q.name).collect::<Vec<_>>()));
        let (lo, hi) = thigh.bounds();
        assert!(hi[1] > 72.0 && lo[1] < 1.0, "rounded thigh top above the crotch, foot on: {lo:?} {hi:?}");
        assert!(thigh.positions.iter().all(|q| q[0] > -0.5), "the other leg stays put");
        for q in &out.model.parts {
            assert!(Model { name: String::new(), parts: vec![q.clone()] }.manifold_report().is_watertight(), "{} watertight", q.name);
        }
    }

    /// The red CUT button with a hip cut plane turned by hand: the leg comes off along that tilted
    /// plane, not along the automatic straight / briefs-line cut.
    #[cfg(feature = "manifold")]
    #[test]
    fn red_cut_follows_a_cut_plane_turned_by_hand() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let p = [7.0, 66.0, 0.0];
        let n = normalize(rotate_axis([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], 35f32.to_radians()));
        let mut hip = Suggestion::new(Region::Hip, 1, p, [0.0, -1.0, 0.0], 8.0, "test");
        hip.enabled = true;
        // what the gizmo leaves behind when the cut plane is turned
        hip.linked = false;
        hip.cut_free = Some((p, n));
        let r = compute_cut_approved(&fig, vec![hip], CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        let AutoCutResult::Done(out) = r else { panic!("the cut didn't happen") };
        let thigh = out.model.parts.iter().find(|q| q.name.contains("Thigh")).unwrap_or_else(|| panic!("no thigh: {:?}", out.model.parts.iter().map(|q| &q.name).collect::<Vec<_>>()));
        let on_plane: Vec<&V3> = thigh.positions.iter().filter(|q| dot(sub(**q, p), n).abs() < 0.05).collect();
        let (lo, hi) = on_plane.iter().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[1]), b.max(q[1])));
        assert!(on_plane.len() > 6 && hi - lo > 2.0, "the thigh's cut face lies on the tilted plane: {} points spanning {:.2} mm", on_plane.len(), hi - lo);
        // and nothing of the thigh is on the body side of the plane
        assert!(thigh.positions.iter().all(|q| dot(sub(*q, p), n) > -0.05), "the leg stops at the plane");
        for q in &out.model.parts {
            assert!(Model { name: String::new(), parts: vec![q.clone()] }.manifold_report().is_watertight(), "{} watertight", q.name);
        }
    }

    #[test]
    fn auto_split_makes_named_watertight_body_parts() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let scan = anatomy::scan_geometric(&fig).unwrap();
        let planes = separation_planes(&scan.suggestions, 140.0);
        let (sep, made, skipped) = separate_model(&fig, &planes);
        let names: Vec<&str> = sep.parts.iter().map(|p| p.name.as_str()).collect();
        for want in ["Head", "Neck", "Torso", "Pelvis", "Upper Arm L", "Upper Arm R", "Forearm L", "Forearm R", "Hand L", "Hand R", "Thigh L", "Thigh R", "Shin L", "Shin R", "Foot L", "Foot R"] {
            assert!(names.contains(&want), "missing {want}: {names:?} (skipped {skipped:?})");
        }
        assert_eq!(made.len(), 15, "{made:?}");
        assert!(sep.manifold_report().is_watertight());
        // every piece knows the part it came off, so joints go on the seams
        let joints = anatomy::seam_joints(&sep, 1.5, 0.2, 1.0);
        assert!(joints.len() >= 15, "{:?}", joints.iter().map(|s| s.name()).collect::<Vec<_>>());
        let pelvis = sep.parts.iter().position(|p| p.name == "Pelvis").unwrap();
        let thigh = sep.parts.iter().find(|p| p.name == "Thigh L").unwrap();
        assert_eq!(thigh.parent, Some(pelvis));
        // each limb piece hangs from the one above it (shin from thigh, hand from forearm)
        let idx = |n: &str| sep.parts.iter().position(|p| p.name == n).unwrap();
        for (child, parent) in [("Shin L", "Thigh L"), ("Foot R", "Shin R"), ("Hand L", "Forearm L"), ("Forearm R", "Upper Arm R"), ("Head", "Neck"), ("Pelvis", "Torso")] {
            assert_eq!(sep.parts[idx(child)].parent, Some(idx(parent)), "{child} should hang from {parent}");
        }
        // building joints on separated parts makes no new cuts: each joint links two existing parts,
        // at the 1/5 depth, centred where Rust put it
        let plan = crate::scan_ui::plan_cuts_and_joints(&sep, &joints, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan.model.parts.len(), sep.parts.len());
        assert_eq!(plan.joints.len(), joints.len(), "skipped {:?}", plan.skipped);
        for (j, s) in plan.joints.iter().zip(joints.iter()) {
            let (pa, pc) = s.parts.clone().unwrap();
            assert_eq!(j["part_a"], pa.replace(' ', "_"));
            assert_eq!(j["part_b"], pc.replace(' ', "_"));
            assert!(j["depth_exact"].as_bool().unwrap() && j["trim_seam"].as_bool().unwrap() && !j["recenter"].as_bool().unwrap());
            assert!((j["length_mm"].as_f64().unwrap() as f32 - anatomy::fifth_depth(s.host_len)).abs() < 1e-3);
        }
        let dir = std::env::temp_dir().join("ac_sep_test");
        std::fs::create_dir_all(&dir).unwrap();
        save_obj(&plan.model, &dir.join("figure.obj"), false).unwrap();
        std::fs::write(dir.join("joints.json"), serde_json::to_string_pretty(&plan.joints).unwrap()).unwrap();
        // the ready-made 16-part Test Figure (parts that overlap, as many imports do) works the same way
        let fig16 = test_figure();
        let j16 = anatomy::seam_joints(&fig16, 1.5, 0.2, 1.0);
        let plan16 = crate::scan_ui::plan_cuts_and_joints(&fig16, &j16, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan16.joints.len(), 15);
        let dir16 = std::env::temp_dir().join("ac_seam16_test");
        std::fs::create_dir_all(&dir16).unwrap();
        save_obj(&plan16.model, &dir16.join("figure.obj"), false).unwrap();
        std::fs::write(dir16.join("joints.json"), serde_json::to_string_pretty(&plan16.joints).unwrap()).unwrap();
    }

    #[test]
    fn auto_cut_works_from_a_whole_figure_and_from_an_already_split_one() {
        // The big Auto Cut button joins the current parts into one body, detects the joints and cuts
        // it in one click. Starting from the 16-part sample must give the same clean 16 parts back.
        let split = test_figure();
        let one = App::merged_one_piece(&split);
        assert_eq!(one.parts.len(), 1, "auto cut works on one joined body");
        assert_eq!(one.tri_count(), split.tri_count(), "joining keeps every triangle");
        assert_eq!(one.bounds(), split.bounds(), "joining keeps the exact shape");
        let seg = anatomy::auto_detect(&one, anatomy::OutfitPreset::Standard).expect("auto-detect joined figure");
        assert_eq!(seg.suggestions.len(), 20);
        let (lo, hi) = one.bounds();
        let planes = separation_planes_guided(&seg.suggestions, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        assert_eq!(planes.len(), 14, "locked torso: 14 separation planes");
        assert!(planes.iter().any(|c| c.role == CutRole::ShoulderSocket));
        let (sep, made, skipped) = separate_model(&one, &planes);
        assert!(skipped.is_empty(), "every auto-cut plane should land: {skipped:?}");
        assert_eq!(made.len(), 14, "{made:?}");
        assert_eq!(sep.parts.len(), 15, "{:?}", sep.parts.iter().map(|p| &p.name).collect::<Vec<_>>());
        for want in ["Head", "Neck", "Torso", "Upper Arm L", "Upper Arm R", "Forearm L", "Forearm R", "Hand L", "Hand R", "Thigh L", "Thigh R", "Shin L", "Shin R", "Foot L", "Foot R"] {
            assert!(sep.parts.iter().any(|p| p.name == want), "missing {want}");
        }
        assert!(!sep.parts.iter().any(|p| p.name == "Pelvis"), "locked torso stays whole");
        assert!(sep.manifold_report().is_watertight(), "auto cut parts stay closed");
        // every limb ends up hanging from another part, ready for Step 4 joints
        assert_eq!(sep.parts.iter().filter(|p| p.parent.is_some()).count(), 14);
        // with the explicit Beltline split the same automatic cut makes 16 parts, including the Pelvis
        let planes16 = separation_planes_guided(&seg.suggestions, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Beltline);
        let (sep16, made16, skipped16) = separate_model(&one, &planes16);
        assert!(skipped16.is_empty(), "{skipped16:?}");
        assert_eq!(made16.len(), 15, "{made16:?}");
        assert_eq!(sep16.parts.len(), 16);
        assert!(sep16.parts.iter().any(|p| p.name == "Pelvis"));
        assert!(sep16.manifold_report().is_watertight());
    }

    #[test]
    fn davinci_torso_policy_keeps_torso_whole_and_snaps_enabled_splits() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let (lo, hi) = fig.bounds();
        let h = hi[1] - lo[1];
        let scan = anatomy::scan_geometric(&fig).unwrap();
        let mut sugg = scan.suggestions;
        let _ = canon::sync_torso_suggestions(&mut sugg, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        let _ = canon::guard_suggestions(&mut sugg, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);

        // default: locked — no waist / pelvis cut plane, torso clamshell stays one piece
        let planes = separation_planes_guided(&sugg, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Locked);
        assert!(planes.iter().all(|c| c.role != CutRole::Beltline && c.role != CutRole::Diaphragm), "no torso split plane while locked");
        let shoulder = planes.iter().find(|c| c.role == CutRole::ShoulderSocket).expect("shoulder arm-socket planes");
        assert!(canon::arm_socket_valid(canon::side_of_name(&shoulder.name, shoulder.point[0], (lo[0] + hi[0]) * 0.5), shoulder.normal));
        let (sep, made, _) = separate_model(&fig, &planes);
        let names: Vec<&str> = sep.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(!names.contains(&"Pelvis") && !names.contains(&"Abdomen"), "torso stays whole: {names:?} ({made:?})");
        assert!(names.contains(&"Torso"), "{names:?}");
        assert!(sep.manifold_report().is_watertight());
        let torso = sep.parts.iter().find(|p| p.name == "Torso").unwrap();
        let (tlo, thi) = torso.bounds();
        assert!(tlo[1] < lo[1] + 0.47 * h, "the locked torso stays continuous down through the pelvis (bottom {:.1} mm)", tlo[1]);
        assert!(thi[1] > lo[1] + 0.70 * h, "the locked torso keeps the upper chest (top {:.1} mm)", thi[1]);

        // explicit Beltline split at 59%: Pelvis comes off the torso
        let planes = separation_planes_guided(&sugg, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Beltline);
        let belt = planes.iter().find(|c| c.role == CutRole::Beltline).expect("beltline plane");
        assert!((belt.point[1] - (lo[1] + 0.59 * h)).abs() < 0.2, "beltline at 59%: {}", belt.point[1]);
        let (sep, _, _) = separate_model(&fig, &planes);
        let names: Vec<&str> = sep.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"Pelvis"), "beltline split makes a pelvis: {names:?}");
        assert!(!names.contains(&"Abdomen"));
        assert!(sep.manifold_report().is_watertight());
        let torso = sep.parts.iter().find(|p| p.name == "Torso").unwrap();
        let pelvis = sep.parts.iter().find(|p| p.name == "Pelvis").unwrap();
        assert_eq!(pelvis.parent, Some(sep.parts.iter().position(|p| p.name == "Torso").unwrap()));
        assert!((torso.bounds().0[1] - (lo[1] + 0.59 * h)).abs() < 3.0, "upper torso starts at the beltline (bottom {:.1} mm)", torso.bounds().0[1]);

        // explicit Diaphragm / Ab Crunch split at 64%: the abdomen comes off at the lower ribcage
        let planes = separation_planes_guided(&sugg, lo, hi, CanonPreset::ClassicalAdult, TorsoSplit::Diaphragm);
        let dia = planes.iter().find(|c| c.role == CutRole::Diaphragm).expect("diaphragm plane");
        assert!((dia.point[1] - (lo[1] + 0.64 * h)).abs() < 0.2, "diaphragm at 64%: {}", dia.point[1]);
        let (sep, _, _) = separate_model(&fig, &planes);
        let names: Vec<&str> = sep.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"Abdomen"), "diaphragm split makes an abdomen: {names:?}");
        assert!(!names.contains(&"Pelvis"));
        assert!(sep.manifold_report().is_watertight());
        let abdomen = sep.parts.iter().find(|p| p.name == "Abdomen").unwrap();
        assert_eq!(abdomen.parent, Some(sep.parts.iter().position(|p| p.name == "Torso").unwrap()));
        let seams = anatomy::seam_joints(&sep, 1.5, 0.2, 1.0);
        assert!(seams.iter().any(|s| s.region == Region::Diaphragm), "ab crunch joint is proposed on the diaphragm seam: {:?}", seams.iter().map(|s| s.name()).collect::<Vec<_>>());
    }
}
