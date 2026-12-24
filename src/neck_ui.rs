//! Head / collar / neck scanner in the Cut Points page, the separation modes it drives, and the
//! finishing step the cut runs afterwards (three-piece collar ring, hair-on-collar clearance).

use crate::app::App;
use crate::mesh::*;
use crate::neck_scan::NeckScan;
use eframe::egui::{self, Color32, RichText};
use std::sync::Mutex;

/// What the cut should do round the neck (set by the UI, read by the cut on its own thread).
#[derive(Clone)]
pub struct NeckFinish {
    pub scan: NeckScan,
    /// 0 clean seam, 1 head + neck peg, 2 three pieces (head, collar ring, torso)
    pub sep_mode: u8,
    /// 0 preserve & relief-fit, 1 undercut seat, 2 no relief (the head is never clipped in any mode)
    pub hair_fit: u8,
}

static FINISH: Mutex<Option<NeckFinish>> = Mutex::new(None);
static SCAN_JOB: Mutex<Option<std::sync::mpsc::Receiver<Option<NeckScan>>>> = Mutex::new(None);

pub const SEP_MODES: [(&str, &str); 3] = [
    ("Clean seam", "Head comes off at the neck along the scanned boundary; the neck stays on the torso. Plane cut only, no remeshing, so sculpt detail next to the seam is untouched."),
    ("Head + neck peg", "The neck goes with the head as a peg that drops into the collar (classic figure style); the collar and the torso cavity stay on the torso."),
    ("Three pieces", "Head (with its neck peg), the collar as its own ring, and the torso — each a closed solid. Needs a collar to be found."),
];
pub const HAIR_FITS: [(&str, &str); 3] = [
    ("Preserve & relief-fit", "Keep the hair full length and carve a 0.20 mm clearance pocket into the collar / torso top that follows the hair, swept so the head can turn."),
    ("Undercut seat", "As relief-fit with 0.25 mm and a wider turn sweep, tucking the collar lip under the hair."),
    ("No relief", "No clearance pocket in the collar / torso: a plain flat seam under the head. The head itself is never clipped or sliced in any mode."),
];

/// The scanned neck (width, depth), for sizing the neck joint from the real neck rather than the
/// cut face.
pub fn scanned_neck() -> Option<(f32, f32)> {
    FINISH.lock().ok().and_then(|g| g.as_ref().map(|f| (f.scan.neck_w, f.scan.neck_d)))
}

/// The head / collar / neck scan the cut works from (with the user's neck override applied).
pub fn finish_scan() -> Option<NeckScan> {
    FINISH.lock().ok().and_then(|g| g.as_ref().map(|f| f.scan.clone()))
}

/// Set what the cut does round the neck (the UI does this every frame; the end-to-end test once).
pub fn set_finish(f: Option<NeckFinish>) {
    if let Ok(mut g) = FINISH.lock() {
        *g = f;
    }
}

#[cfg(feature = "manifold")]
fn to_m(p: &Part) -> Option<manifold_csg::Manifold> {
    let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
    let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
    let m = manifold_csg::Manifold::from_mesh_f32(&verts, 3, &tris).ok()?;
    (!m.is_empty()).then_some(m)
}

#[cfg(feature = "manifold")]
fn set_mesh(p: &mut Part, m: &manifold_csg::Manifold) {
    let (vp, np, tv) = m.to_mesh_f32();
    let np = np.max(3);
    p.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
    p.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
}

/// After the cut: split off the collar ring (three-piece mode) and carve the hair clearance into
/// the collar / torso top. Returns notes for the cut report.
#[cfg(feature = "manifold")]
pub fn finish_neck(model: &mut Model) -> Vec<String> {
    use manifold_csg::Manifold;
    let Some(f) = FINISH.lock().ok().and_then(|g| g.clone()) else { return Vec::new() };
    let mut notes = Vec::new();
    let (Some(hi), Some(ti)) = (model.parts.iter().position(|p| p.name == "Head"), model.parts.iter().position(|p| p.name == "Torso")) else { return notes };
    let s = &f.scan;
    let (ax, az) = s.neck_axis;
    // 1) the collar ring as its own part
    let mut collar_idx = None;
    if f.sep_mode == 2 {
        match s.collar {
            Some((top, bottom)) if s.has_collar() => {
                if let Some(torso) = to_m(&model.parts[ti]) {
                    // ring radius from the collar's depth (shoulders widen the figure sideways, not in depth)
                    let depth = s.profile.iter().filter(|p| p.0 <= top + 0.5 && p.0 >= bottom - 0.5).map(|p| p.2).fold(0.0f32, f32::max);
                    let r = (0.5 * depth + 0.3).max(s.neck_d_min() * 0.5 + 1.0);
                    let tall = (s.neck_y + 20.0) - bottom;
                    let cutter = Manifold::cylinder(tall as f64, r as f64, r as f64, 96, false).rotate(-90.0, 0.0, 0.0).translate(ax as f64, bottom as f64, az as f64);
                    let ring = torso.intersection(&cutter);
                    let rest = torso.difference(&cutter);
                    if !ring.is_empty() && !rest.is_empty() {
                        let mut cp = model.parts[ti].clone();
                        set_mesh(&mut cp, &ring);
                        cp.name = "Collar".into();
                        cp.parent = Some(ti);
                        cp.color = [model.parts[ti].color[0].saturating_add(20), model.parts[ti].color[1], model.parts[ti].color[2].saturating_add(10)];
                        set_mesh(&mut model.parts[ti], &rest);
                        model.parts.push(cp);
                        collar_idx = Some(model.parts.len() - 1);
                        notes.push(format!("three-piece: collar ring split off ({:.1}–{:.1} mm, Ø{:.1} mm)", bottom, top, 2.0 * r));
                    }
                }
            }
            _ => notes.push("three-piece: no collar found, kept head + torso".into()),
        }
    }
    // 2) hair hanging past the seam: a clearance pocket that follows it, swept for head turns
    if f.hair_fit < 2 && s.has_hair() {
        let (off, sweep) = if f.hair_fit == 0 { (0.20f32, [-24.0f32, -12.0, 12.0, 24.0]) } else { (0.25, [-36.0, -18.0, 18.0, 36.0]) };
        if let Some(head) = to_m(&model.parts[hi]) {
            // only the part of the head that reaches down near the seam
            let (_, low) = head.split_by_plane([0.0, 1.0, 0.0], (s.neck_y + 3.0) as f64);
            if !low.is_empty() {
                let mut keep = low.clone();
                for d in [[off, 0.0, 0.0], [-off, 0.0, 0.0], [0.0, off, 0.0], [0.0, -off, 0.0], [0.0, 0.0, off], [0.0, 0.0, -off]] {
                    keep = keep.union(&low.translate(d[0] as f64, d[1] as f64, d[2] as f64));
                }
                let mut swept = keep.clone();
                for a in sweep {
                    swept = swept.union(&keep.translate(-ax as f64, 0.0, -az as f64).rotate(0.0, a as f64, 0.0).translate(ax as f64, 0.0, az as f64));
                }
                if f.hair_fit == 1 {
                    swept = swept.union(&swept.translate(0.0, -0.5, 0.0));
                }
                let mut carved = 0;
                for idx in [Some(ti), collar_idx].into_iter().flatten() {
                    if let Some(m) = to_m(&model.parts[idx]) {
                        let after = m.difference(&swept);
                        if !after.is_empty() && (m.volume() - after.volume()) > 1e-3 {
                            set_mesh(&mut model.parts[idx], &after);
                            carved += 1;
                        }
                    }
                }
                notes.push(if carved > 0 { format!("hair relief: {off:.2} mm clearance pocket carved for the hair, swept ±{:.0}° for head turns", sweep[3]) } else { "hair relief: the hair already clears the collar".into() });
            }
        }
    }
    notes
}

impl App {
    /// Re-scan the head / collar / neck in the background when the figure changes, and keep the
    /// cut's neck settings up to date.
    pub fn ensure_neck_scan(&mut self) {
        let key = self
            .model
            .as_ref()
            .map(|m| {
                let n: usize = m.parts.iter().map(|p| p.positions.len()).sum();
                (m.parts.len() as u64) << 48 ^ n as u64 ^ (m.parts.first().map(|p| p.positions.as_ptr() as u64).unwrap_or(0) << 8)
            })
            .unwrap_or(0);
        if let Ok(mut job) = SCAN_JOB.lock() {
            if let Some(rx) = job.as_ref() {
                if let Ok(r) = rx.try_recv() {
                    *job = None;
                    if let Some(s) = &r {
                        eprintln!("ActionCraft neck scan: {}", s.summary());
                    }
                    self.neck_scan = r;
                }
            } else if key != 0 && key != self.neck_scan_key && self.loading.is_none() {
                self.neck_scan_key = key;
                if let Some(m) = self.shared_model() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let t = std::time::Instant::now();
                        let _ = tx.send(crate::neck_scan::scan(&m));
                        crate::app::time_log("head / collar / neck scan", t);
                    });
                    *job = Some(rx);
                }
            }
        }
        // the cut reads these on its own thread; body symmetry: mirrored cut points and identical joints
        #[cfg(feature = "manifold")]
        crate::engine::joints::silurian::SYM_SOURCE.store(if !self.body_sym { 0 } else if self.body_sym_mode == 0 { -1 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
        if self.body_sym {
            self.checkpoints_symmetry = true;
        }
        crate::separate_ui::NECK_WITH_HEAD.store(self.sep_mode != 0, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut g) = FINISH.lock() {
            *g = self.neck_scan.clone().map(|mut scan| {
                if let Some(y) = self.neck_override {
                    scan.neck_y = y;
                }
                NeckFinish { scan, sep_mode: self.sep_mode, hair_fit: self.hair_fit }
            });
        }
    }

    /// The scanner report, overrides and separation modes (Cut Points page).
    pub fn neck_scan_ui(&mut self, ui: &mut egui::Ui) {
        let title = match &self.neck_scan {
            Some(s) => format!("🧑 Head, collar & neck scanner · neck Ø{:.1} mm{}{}", s.neck_d_min(), if s.has_collar() { " · collar" } else { "" }, if s.has_hair() { " · hair over the seam" } else { "" }),
            None => "🧑 Head, collar & neck scanner · scanning…".to_string(),
        };
        egui::CollapsingHeader::new(RichText::new(title).strong().size(13.0)).id_salt("neck_scan").default_open(false).show(ui, |ui| {
            let Some(s) = self.neck_scan.clone() else {
                ui.label("Scanning the figure…");
                return;
            };
            let bar = |ui: &mut egui::Ui, label: &str, conf: f32, text: String| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).strong());
                    ui.add(egui::ProgressBar::new(conf).desired_width(80.0).text(format!("{:.0}%", conf * 100.0)));
                    ui.label(RichText::new(text).size(11.5).color(Color32::from_gray(185)));
                });
            };
            bar(ui, "Head ", s.neck_conf, format!("{:.1} mm tall, {:.1} mm wide at the jaw ({:.1} mm)", s.head_top - s.neck_y, s.head_w, s.jaw_y));
            bar(ui, "Neck ", s.neck_conf, format!("at {:.1} mm: {:.1} × {:.1} mm, d_min {:.1} mm", s.neck_y, s.neck_w, s.neck_d, s.neck_d_min()));
            match s.collar {
                Some((t, b)) if s.has_collar() => bar(ui, "Collar", s.collar_conf, format!("{b:.1}–{t:.1} mm, steps out {:.0}%", s.collar_step * 100.0)),
                _ => bar(ui, "Collar", 0.0, "none found".into()),
            }
            if s.has_hair() {
                bar(ui, "Hair ", s.hair_conf, format!("hangs {:.1} mm below the neck seam", s.hair_below));
            }
            ui.horizontal(|ui| {
                let mut ov = self.neck_override.is_some();
                if ui.checkbox(&mut ov, "Override neck plane").changed() {
                    self.neck_override = ov.then_some(s.neck_y);
                }
                if let Some(y) = self.neck_override.as_mut() {
                    ui.add(egui::Slider::new(y, (s.neck_y - 15.0)..=(s.neck_y + 15.0)).suffix(" mm"));
                }
            });
            if ui.button("Put the neck cut point on the scanned neck").clicked() {
                let y = self.neck_override.unwrap_or(s.neck_y);
                self.snapshot_edit();
                if let Some(n) = self.suggestions.iter_mut().find(|n| n.region == crate::anatomy::Region::Neck) {
                    n.point = [s.neck_axis.0, y, s.neck_axis.1];
                    n.locked = true;
                    n.source = "neck scanner";
                    self.good(format!("Neck cut point moved to the scanned neck ({y:.1} mm)"));
                } else {
                    self.warn("No neck cut point yet — add one with the Neck button below");
                }
            }
            ui.label(RichText::new("Head / collar / neck separation").strong());
            ui.horizontal_wrapped(|ui| {
                for (k, (name, tip)) in SEP_MODES.iter().enumerate() {
                    ui.selectable_value(&mut self.sep_mode, k as u8, *name).on_hover_text(*tip);
                }
            });
            if s.has_hair() || self.hair_fit != 0 {
                ui.label(RichText::new("Hair on the collar").strong());
                ui.horizontal_wrapped(|ui| {
                    for (k, (name, tip)) in HAIR_FITS.iter().enumerate() {
                        ui.selectable_value(&mut self.hair_fit, k as u8, *name).on_hover_text(*tip);
                    }
                });
            }
            ui.label(RichText::new("Cuts are plane / Boolean only (never a remesh), so the sculpt detail next to the seams stays exactly as it is.").size(11.0).color(Color32::from_gray(150)));
        });
    }

    /// Draw the scanned zones on the front picture: head top, neck plane, collar band.
    pub fn neck_scan_overlay(&self, painter: &egui::Painter, to_screen: &dyn Fn(f32) -> egui::Pos2, x0: f32, x1: f32) {
        let Some(s) = &self.neck_scan else { return };
        let line = |y: f32, col: Color32, txt: &str| {
            let p = to_screen(y);
            painter.add(egui::Shape::dashed_line(&[egui::pos2(x0, p.y), egui::pos2(x1, p.y)], egui::Stroke::new(1.2_f32, col), 5.0, 4.0));
            painter.text(egui::pos2(x1 - 4.0, p.y - 2.0), egui::Align2::RIGHT_BOTTOM, txt, egui::FontId::proportional(10.0), col);
        };
        line(s.head_top, Color32::from_rgb(160, 200, 255), "head");
        line(self.neck_override.unwrap_or(s.neck_y), Color32::from_rgb(255, 210, 90), "neck");
        if let (Some((t, b)), true) = (s.collar, s.has_collar()) {
            line(t, Color32::from_rgb(200, 140, 255), "collar top");
            line(b, Color32::from_rgb(200, 140, 255), "collar");
        }
    }
}
