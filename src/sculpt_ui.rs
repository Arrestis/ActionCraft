//! Sculpt step: fast brush dabs (only the vertices under the brush, patched straight into video
//! memory), the Grab brush, and limb posing — swing a limb about its joint to widen the gap
//! between arm and body, or repose an imported figure.

use crate::anatomy::Region;
use crate::app::App;
use crate::mesh::*;
use crate::sculpt::{self, Limb};
use eframe::egui::{self, Color32, RichText};

/// Mirror the body (below the neck plane `neck`) across the midline `x = mid`: mode 0 copies the
/// figure's right side (−X) onto its left, mode 1 the left onto the right. The head is kept as it
/// is. Every result goes through the Manifold kernel, so mirrored faces keep outward normals and
/// the midline seam is welded closed.
#[cfg(feature = "manifold")]
pub fn mirror_body(model: &Model, neck: f32, mode: u8, mid: f32) -> Result<Model, String> {
    use manifold_csg::Manifold;
    if mode == 2 {
        return Ok(blend_body(model, neck, mid));
    }
    let mut out = model.clone();
    for p in out.parts.iter_mut().filter(|p| p.visible) {
        let verts: Vec<f32> = p.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
        let tris: Vec<u32> = p.tris.iter().flat_map(|t| *t).collect();
        let m = Manifold::from_mesh_f32(&verts, 3, &tris).map_err(|e| format!("{} isn't a closed solid ({e:?}) — fix holes first", p.name))?;
        if m.is_empty() {
            return Err(format!("{} isn't a closed solid — fix holes first", p.name));
        }
        let (head, body) = m.split_by_plane([0.0, 1.0, 0.0], neck as f64);
        // keep the source side (x > mid for left, x < mid for right … the figure's left is +X)
        let (left, right) = body.split_by_plane([1.0, 0.0, 0.0], mid as f64);
        let src = if mode == 0 { right } else { left };
        if src.is_empty() {
            continue;
        }
        let mirrored = src.translate(-mid as f64, 0.0, 0.0).mirror([1.0, 0.0, 0.0]).translate(mid as f64, 0.0, 0.0);
        let mut whole = src.union(&mirrored);
        if !head.is_empty() {
            whole = whole.union(&head);
        }
        let (vp, np, tv) = whole.to_mesh_f32();
        let np = np.max(3);
        p.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
        p.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
    }
    Ok(out)
}

/// Average / Blend symmetry: every body vertex (below the head line `neck`) moves halfway towards the
/// mirror image of its counterpart on the other side, so both sides meet in the middle. The mesh
/// keeps its own triangles (nothing is cut or re-joined, so a closed part stays closed); a 2 mm band
/// under the head line fades the move out so the head is never touched.
pub fn blend_body(model: &Model, neck: f32, mid: f32) -> Model {
    use rayon::prelude::*;
    use std::collections::HashMap;
    let cell = 1.0f32;
    let key = |q: V3| ((q[0] / cell).floor() as i32, (q[1] / cell).floor() as i32, (q[2] / cell).floor() as i32);
    let mut out = model.clone();
    for p in out.parts.iter_mut().filter(|p| p.visible) {
        let src = p.positions.clone();
        let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
        for (i, q) in src.iter().enumerate() {
            if q[1] < neck {
                grid.entry(key(*q)).or_default().push(i as u32);
            }
        }
        let nearest = |m: V3| -> Option<V3> {
            let (cx, cy, cz) = key(m);
            for ring in 1..=3i32 {
                let mut best: Option<(f32, V3)> = None;
                for dx in -ring..=ring {
                    for dy in -ring..=ring {
                        for dz in -ring..=ring {
                            if let Some(v) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                                for &j in v {
                                    let d = length(sub(src[j as usize], m));
                                    if best.map(|b| d < b.0).unwrap_or(true) {
                                        best = Some((d, src[j as usize]));
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(b) = best {
                    return Some(b.1);
                }
            }
            None
        };
        p.positions.par_iter_mut().for_each(|q| {
            if q[1] >= neck {
                return;
            }
            let w = ((neck - q[1]) / 2.0).clamp(0.0, 1.0);
            let m = [2.0 * mid - q[0], q[1], q[2]];
            if let Some(o) = nearest(m) {
                let back = [2.0 * mid - o[0], o[1], o[2]];
                let avg = scale(add(*q, back), 0.5);
                *q = add(*q, scale(sub(avg, *q), w));
            }
        });
    }
    out
}

impl App {
    /// Step 2's "Pipeline / Model Processing" block: Body Symmetry (head excluded) and what it does.
    pub fn pipeline_processing_ui(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "Pipeline / Model Processing");
        egui::Frame::new()
            .fill(Color32::from_rgb(28, 36, 50))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(80, 110, 160)))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| self.body_symmetry_controls(ui));
    }

    /// The Body Symmetry controls. Ticking the box mirrors the body straight away (from a copy kept of
    /// the figure as it was), before the cut points are re-sampled and before any cut; changing the
    /// mode or the midline re-runs it from that copy; unticking puts the figure back.
    pub fn body_symmetry_controls(&mut self, ui: &mut egui::Ui) {
        let mut on = self.body_sym;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut on, RichText::new("Enable Body Symmetry (Exclude Head)").strong())
                .on_hover_text("Off by default so naturally asymmetric sculpts stay as they are. On: the body is made symmetrical before the cut points are measured and before anything is cut; the head (face, hair, ears, chin) is never touched.");
            ui.label(RichText::new("🔒 Head Excluded (Locked)").size(11.5).strong().color(Color32::from_rgb(130, 210, 150)).background_color(Color32::from_rgb(30, 60, 42)));
        });
        let mut changed = false;
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal(|ui| {
                ui.label("Mode");
                // (⬅: the window's built-in fonts have no plain "←" glyph)
                let labels = ["Mirror Left ⬅ Right", "Mirror Right ⬅ Left", "Average / Blend"];
                egui::ComboBox::from_id_salt("body_sym_mode").selected_text(labels[self.body_sym_mode.min(2) as usize]).show_ui(ui, |ui| {
                    for (k, l) in labels.iter().enumerate() {
                        changed |= ui.selectable_value(&mut self.body_sym_mode, k as u8, *l).changed();
                    }
                });
            });
            let r = ui.add(egui::Slider::new(&mut self.body_sym_offset, -5.0..=5.0).suffix(" mm").step_by(0.1).text("Midline Offset (mm)"));
            changed |= r.drag_stopped() || (r.changed() && !r.dragged());
        });
        let busy = self.sym_job.is_some();
        if busy {
            ui.label(RichText::new("Making the body symmetrical…").size(11.0).color(Color32::from_gray(170)));
        }
        ui.label(RichText::new("When on, left / right cut points mirror each other and both sides get identical joints.").size(11.0).color(Color32::from_gray(150)));
        if on != self.body_sym {
            self.body_sym = on;
            if on {
                self.sym_backup = self.model.clone();
                self.run_body_symmetry();
            } else if let Some(b) = self.sym_backup.take() {
                if self.is_separated() {
                    self.info("Body symmetry off. The figure is already cut, so it was left as it is (Ctrl+Z steps back).");
                } else {
                    self.push_undo();
                    self.model = Some(b);
                    self.sculpt_cache.clear();
                    #[cfg(feature = "wgpu")]
                    crate::gpu_view::invalidate();
                    self.start_scan();
                    self.good("Body symmetry off: the figure is back as it was");
                }
            }
        } else if changed && on && !busy {
            self.run_body_symmetry();
        }
    }

    fn sculpt_cache_for(&mut self, pi: usize) {
        let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(pi)) else { return };
        if !self.sculpt_cache.get(&pi).map(|c| c.valid_for(p)).unwrap_or(false) {
            let c = sculpt::Cache::build(p);
            self.sculpt_cache.insert(pi, c);
        }
    }

    /// Keep part `pi` in video memory for this stroke and patch it there (when the GPU view is on).
    fn sculpt_pin(&mut self, pi: usize) -> bool {
        if self.sculpt_pinned.contains(&pi) {
            return true;
        }
        #[cfg(feature = "wgpu")]
        if let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(pi)) {
            if crate::gpu_view::sculpt_begin(p) {
                self.sculpt_pinned.push(pi);
                return true;
            }
        }
        false
    }

    /// Tell the view which vertices of part `pi` moved (their one-ring normals change too).
    fn sculpt_show(&mut self, pi: usize, moved: &[u32], with_ring: bool) {
        if moved.is_empty() {
            return;
        }
        let pinned = self.sculpt_pinned.contains(&pi);
        let (Some(p), Some(cache)) = (self.model.as_ref().and_then(|m| m.parts.get(pi)), self.sculpt_cache.get(&pi)) else { return };
        if pinned {
            use rayon::prelude::*;
            let verts = if with_ring {
                sculpt::ring_of(p, cache, moved)
            } else {
                let mut v = moved.to_vec();
                v.sort_unstable();
                v
            };
            let normals: Vec<V3> = verts.par_iter().map(|&v| cache.normal(p, v as usize)).collect();
            #[cfg(feature = "wgpu")]
            crate::gpu_view::sculpt_patch(p, &verts, &normals);
            let _ = normals;
        } else {
            #[cfg(feature = "wgpu")]
            crate::gpu_view::invalidate();
        }
    }

    /// One brush dab at `hit` (part space) on part `pi`, plus the mirrored dab with symmetry.
    /// `radius` is in mm (the screen-size option converts before calling); `pressure` scales the strength (pen).
    pub fn fast_dab(&mut self, pi: usize, hit: V3, radius: f32, pressure: f32) {
        let (brush, r, s, inv) = (self.brush, radius, self.strength * 0.35 * pressure.clamp(0.05, 1.0), self.invert);
        let sym = self.symmetry && !self.in_head(hit);
        let falloff = self.sculpt_falloff;
        let Some(n_parts) = self.model.as_ref().map(|m| m.parts.len()) else { return };
        let mut targets = vec![(pi, hit)];
        if sym && hit[0].abs() > r * 0.5 {
            let m = [-hit[0], hit[1], hit[2]];
            targets.extend((0..n_parts).filter(|&q| self.model.as_ref().map(|md| md.parts[q].visible).unwrap_or(false)).map(|q| (q, m)));
        }
        for (q, h) in targets {
            let affected = match self.model.as_ref().and_then(|m| m.parts.get(q)) {
                Some(p) => sculpt::gather_with(p, h, r, falloff),
                None => continue,
            };
            if affected.is_empty() {
                continue;
            }
            self.sculpt_cache_for(q);
            self.sculpt_pin(q);
            let Some(cache) = self.sculpt_cache.remove(&q) else { continue };
            let moved = match self.model.as_mut().and_then(|m| m.parts.get_mut(q)) {
                Some(p) => sculpt::dab_with(p, &cache, h, affected, brush, r, s, inv),
                None => Vec::new(),
            };
            self.sculpt_cache.insert(q, cache);
            self.sculpt_show(q, &moved, true);
        }
    }

    /// Grab brush: remember the surface under the brush at the start of the stroke.
    pub fn grab_begin(&mut self, pi: usize, hit: V3, radius: f32) {
        let r = radius;
        let falloff = self.sculpt_falloff;
        let sym = self.symmetry && !self.in_head(hit);
        let Some(model) = self.model.as_ref() else { return };
        let Some(p) = model.parts.get(pi) else { return };
        let picked = sculpt::gather_with(p, hit, r, falloff);
        let mirror = (sym && hit[0].abs() > r * 0.5).then(|| {
            let m = [-hit[0], hit[1], hit[2]];
            model.parts.iter().enumerate().filter(|(_, q)| q.visible).map(|(qi, q)| (qi, sculpt::gather_with(q, m, r, falloff))).find(|(_, v)| !v.is_empty())
        });
        let mirror = mirror.flatten();
        self.sculpt_cache_for(pi);
        self.sculpt_pin(pi);
        if let Some((qi, _)) = &mirror {
            self.sculpt_cache_for(*qi);
            self.sculpt_pin(*qi);
        }
        self.grab_pick = Some((pi, picked, mirror, hit));
    }

    /// Grab brush: move the picked surface by `delta` (world mm).
    pub fn grab_move(&mut self, delta: V3) {
        let Some((pi, picked, mirror, anchor)) = self.grab_pick.take() else { return };
        let s = self.strength;
        let moved = self.model.as_mut().and_then(|m| m.parts.get_mut(pi)).map(|p| sculpt::grab(p, &picked, delta, s)).unwrap_or_default();
        self.sculpt_show(pi, &moved, true);
        if let Some((qi, mv)) = &mirror {
            let d = [-delta[0], delta[1], delta[2]];
            self.sculpt_cache_for(*qi);
            let moved = self.model.as_mut().and_then(|m| m.parts.get_mut(*qi)).map(|p| sculpt::grab(p, mv, d, s)).unwrap_or_default();
            self.sculpt_show(*qi, &moved, true);
        }
        // the anchor (where the grab is, in world mm) follows the pointer
        self.grab_pick = Some((pi, picked, mirror, add(anchor, delta)));
    }

    /// End of a stroke: the patched meshes in video memory now stand for the new shapes.
    pub fn sculpt_stroke_end(&mut self) {
        self.grab_pick = None;
        #[cfg(feature = "wgpu")]
        for pi in std::mem::take(&mut self.sculpt_pinned) {
            if let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(pi)) {
                crate::gpu_view::sculpt_end(p);
            }
        }
        self.sculpt_pinned.clear();
    }

    /// The height above which the head starts (scanner neck plane, the override, or the neck pin).
    pub fn head_line(&self) -> Option<f32> {
        self.neck_override
            .or_else(|| self.neck_scan.as_ref().map(|s| s.neck_y))
            .or_else(|| self.suggestions.iter().find(|s| s.region == Region::Neck).map(|s| s.point[1]))
    }

    /// With "exclude the head" on, strokes on the head are never mirrored.
    pub fn in_head(&self, p: V3) -> bool {
        self.sym_skip_head && self.head_line().map(|y| p[1] > y).unwrap_or(false)
    }

    /// Re-check the figure is watertight, in the background (big figures take a second or two).
    pub fn revalidate_manifold(&mut self) {
        let Some(m) = self.shared_model() else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(m.manifold_report());
        });
        self.manifold_job = Some(rx);
        self.info("Re-checking that every part is a closed solid…");
    }

    pub fn poll_sculpt_jobs(&mut self) {
        if let Some(rx) = &self.manifold_job {
            if let Ok(r) = rx.try_recv() {
                self.manifold_job = None;
                let ok = r.is_watertight();
                let s = r.summary();
                self.manifold = Some(r);
                if ok {
                    self.good(format!("✔ Watertight: {s}"));
                } else {
                    self.warn(format!("Not watertight: {s}"));
                }
            }
        }
        if let Some(rx) = &self.sym_job {
            if let Ok(r) = rx.try_recv() {
                self.sym_job = None;
                match r {
                    Ok(m) if self.body_sym => {
                        self.push_undo();
                        self.model = Some(m);
                        self.sculpt_cache.clear();
                        #[cfg(feature = "wgpu")]
                        crate::gpu_view::invalidate();
                        self.revalidate_manifold();
                        // the cut points are measured again on the symmetrical body (your ticks are kept)
                        if !self.is_separated() {
                            self.start_scan();
                        }
                        self.good("Body made symmetrical (the head was left exactly as it is); cut points re-measured");
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.body_sym = false;
                        self.sym_backup = None;
                        self.warn(format!("Couldn't make the body symmetrical: {e}"));
                    }
                }
            }
        }
    }

    /// Mirror one side of the body onto the other, leaving the head (above the neck plane) as it is.
    #[cfg(not(feature = "manifold"))]
    pub fn run_body_symmetry(&mut self) {
        self.warn("Body symmetry needs the Manifold engine (this build was made without it)");
    }

    #[cfg(feature = "manifold")]
    pub fn run_body_symmetry(&mut self) {
        // always from the figure as it was before symmetry, so changing the mode never stacks passes
        let model = match &self.sym_backup {
            Some(b) => std::sync::Arc::new(b.clone()),
            None => match self.shared_model() {
                Some(m) => m,
                None => return,
            },
        };
        let Some(scan) = self.neck_scan.clone() else {
            self.warn("The head scan is still running — tick Body Symmetry again in a moment so the head can be left out");
            self.body_sym = false;
            return;
        };
        let pin = self.head_line().unwrap_or(scan.neck_y);
        let (mode, mid) = (self.body_sym_mode, self.body_sym_offset);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            // the head line is the protected head seam: under the chin and the hair, so no part of the
            // head (face, ears, hair) is mirrored, blended or cut
            let (lo, hi) = model.bounds();
            let fig = App::merged_one_piece(&model);
            let neck = crate::neck_scan::head_seam(&fig.parts[0], &scan, pin, hi[1] - lo[1]).y;
            let _ = tx.send(mirror_body(&model, neck, mode, mid));
            crate::app::time_log("body symmetry (background)", t);
        });
        self.sym_job = Some(rx);
        self.info("Making the body symmetrical in the background (head excluded)…");
    }

    /// Sculpt extras under the brushes: falloff, screen-size radius, head guard, re-check.
    pub fn sculpt_extras_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Falloff");
            for f in sculpt::Falloff::ALL {
                ui.selectable_value(&mut self.sculpt_falloff, f, f.label());
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.sculpt_px_mode, "Radius in screen pixels").on_hover_text("The brush stays the same size on screen however far you zoom");
            if self.sculpt_px_mode {
                ui.add(egui::Slider::new(&mut self.sculpt_px, 8.0..=300.0).suffix(" px"));
            }
        });
        ui.checkbox(&mut self.sym_skip_head, "Symmetry leaves the head alone").on_hover_text("Strokes on the head (above the neck the scan found) are never mirrored, so faces, hair and scars stay asymmetric");
        ui.horizontal(|ui| {
            let busy = self.manifold_job.is_some();
            let badge = match &self.manifold {
                _ if busy => RichText::new("checking…").color(Color32::from_gray(170)),
                Some(r) if r.is_watertight() => RichText::new("✔ watertight").color(Color32::from_rgb(110, 210, 130)),
                Some(_) => RichText::new("✖ has holes").color(Color32::from_rgb(240, 110, 100)),
                None => RichText::new("not checked").color(Color32::from_gray(150)),
            };
            if ui.add_enabled(!busy, egui::Button::new("Re-validate manifold")).clicked() {
                self.revalidate_manifold();
            }
            ui.label(badge);
        });
        ui.label(RichText::new("Pen / touch pressure sets the strength. Click to dab, drag to stroke; right-drag still orbits.").size(11.0).color(Color32::from_gray(140)));
    }


    // ------------------------------------------------------------ limb posing

    /// The joints a limb can be swung about.
    fn pose_joints(&self) -> Vec<usize> {
        self.suggestions
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s.region, Region::Shoulder | Region::Elbow | Region::Wrist | Region::Hip | Region::Knee | Region::Ankle | Region::Neck))
            .map(|(i, _)| i)
            .collect()
    }

    fn joint_point(&self, region: Region, side: i8) -> Option<V3> {
        self.suggestions.iter().find(|s| s.region == region && s.side == side).map(|s| s.point)
    }

    /// The limb beyond joint `i` (and the joints that ride on it).
    fn limb_of(&mut self, i: usize) -> Option<(Limb, Vec<usize>)> {
        let s = self.suggestions.get(i)?.clone();
        let side = s.side;
        let (child, grand) = match s.region {
            Region::Shoulder => (Some(Region::Elbow), Some(Region::Wrist)),
            Region::Elbow => (Some(Region::Wrist), None),
            Region::Hip => (Some(Region::Knee), Some(Region::Ankle)),
            Region::Knee => (Some(Region::Ankle), None),
            _ => (None, None),
        };
        let parent = match s.region {
            Region::Wrist => self.joint_point(Region::Elbow, side),
            Region::Ankle => self.joint_point(Region::Knee, side),
            _ => None,
        };
        let child_pt = child.and_then(|r| self.joint_point(r, side));
        let along = match (s.region, child_pt, parent) {
            (Region::Neck, ..) => [0.0, 1.0, 0.0],
            (_, Some(c), _) => normalize(sub(c, s.point)),
            (_, None, Some(p)) => normalize(sub(s.point, p)),
            _ => [0.0, -1.0, 0.0],
        };
        // shoulders and hips: tilt the dividing plane outward, so the armpit / crotch stay with the body
        let into = match s.region {
            Region::Shoulder => normalize(add(along, [side as f32, 0.0, 0.0])),
            Region::Hip => normalize(add(along, [side as f32 * 0.4, 0.0, 0.0])),
            _ => along,
        };
        let seed = child_pt.unwrap_or_else(|| add(s.point, scale(along, (s.diameter * 1.2).max(6.0))));
        let band = (s.diameter * 0.7).max(3.0);
        let model = self.model.as_ref()?;
        let limb = sculpt::select_limb(model, &mut self.sculpt_cache, s.point, into, seed, side, band)?;
        let riders: Vec<usize> = self
            .suggestions
            .iter()
            .enumerate()
            .filter(|(_, o)| o.side == side && (Some(o.region) == child || Some(o.region) == grand))
            .map(|(k, _)| k)
            .collect();
        Some((limb, riders))
    }

    /// The same joint on the other side of the body.
    fn partner_of(&self, i: usize) -> Option<usize> {
        let s = self.suggestions.get(i)?;
        if s.side == 0 {
            return None;
        }
        self.suggestions.iter().position(|o| o.region == s.region && o.side == -s.side)
    }

    /// Swing the limb beyond joint `i` by `deg` about `axis` (world), mirrored on the partner limb
    /// when symmetry is on. Joints riding on the limb move with it.
    pub fn pose_joint_by(&mut self, i: usize, axis: V3, deg: f32, mirror: bool) -> bool {
        let Some((limb, riders)) = self.limb_of(i) else { return false };
        self.apply_pose(&limb, &riders, axis, deg);
        if mirror {
            if let Some(j) = self.partner_of(i) {
                // a mirror image of the turn: axis reflected across X, angle reversed
                self.pose_joint_by(j, [axis[0], -axis[1], -axis[2]], deg, false);
            }
        }
        true
    }

    /// Turn an already-picked limb (and the joints riding on it) by `deg` about `axis`.
    fn apply_pose(&mut self, limb: &Limb, riders: &[usize], axis: V3, deg: f32) {
        self.sculpt_pin(limb.part);
        let ang = deg.to_radians();
        if let Some(m) = self.model.as_mut() {
            sculpt::pose_limb(m, limb, axis, ang);
        }
        for &k in riders {
            if let Some(o) = self.suggestions.get_mut(k) {
                o.point = sculpt::rotate_point(o.point, limb.pivot, axis, ang);
            }
        }
        let moved: Vec<u32> = limb.verts.iter().map(|v| v.0).collect();
        self.sculpt_show(limb.part, &moved, false);
    }

    /// Swing out (away from the body), forward / back, or twist, by `deg`.
    pub fn pose_step(&mut self, i: usize, kind: u8, deg: f32) {
        let Some(s) = self.suggestions.get(i).cloned() else { return };
        let side = if s.side == 0 { 1.0 } else { s.side as f32 };
        let axis = match kind {
            0 => [0.0, 0.0, side], // swing out
            1 => [-1.0, 0.0, 0.0], // forward
            _ => {
                let along = self.limb_of(i).map(|l| l.0.into).unwrap_or([0.0, -1.0, 0.0]);
                scale(along, side)
            }
        };
        let name = s.name();
        self.push_undo();
        if self.pose_joint_by(i, axis, deg, self.symmetry) {
            self.sculpt_stroke_end();
            self.good(format!("Posed {name} by {deg:+.0}°"));
        } else {
            self.warn(format!("Couldn't find the limb beyond {name} — run the scan on the Cut Points page first"));
        }
    }

    /// Both arms (or legs) a little further from the body.
    pub fn widen_gap(&mut self, legs: bool, deg: f32) {
        let region = if legs { Region::Hip } else { Region::Shoulder };
        let joints: Vec<usize> = self.suggestions.iter().enumerate().filter(|(_, s)| s.region == region && s.side != 0).map(|(i, _)| i).collect();
        if joints.is_empty() {
            self.warn("No shoulder / hip points yet — open Cut Points so the scan finds them");
            return;
        }
        self.push_undo();
        let mut n = 0;
        for i in joints {
            let side = self.suggestions[i].side as f32;
            if self.pose_joint_by(i, [0.0, 0.0, side], deg, false) {
                n += 1;
            }
        }
        self.sculpt_stroke_end();
        self.good(format!("Swung {n} {} out by {deg:.0}° — a wider gap to the body", if legs { "legs" } else { "arms" }));
    }

    /// Drag in the view to swing the chosen limb around its joint (in the screen plane).
    pub fn pose_view_drag(&mut self, view: &crate::render::View, resp: &egui::Response) -> bool {
        let Some(i) = self.pose_joint.filter(|_| self.pose_view) else { return false };
        let Some(s) = self.suggestions.get(i) else { return false };
        let Some((c, _)) = view.project(s.point) else { return false };
        if resp.drag_started_by(egui::PointerButton::Primary) {
            // pick the limb(s) once per drag; every frame then just turns them
            self.push_undo();
            let mut limbs = Vec::new();
            if let Some((l, r)) = self.limb_of(i) {
                limbs.push((l, r, false));
            }
            if self.symmetry {
                if let Some((l, r)) = self.partner_of(i).and_then(|j| self.limb_of(j)) {
                    limbs.push((l, r, true));
                }
            }
            self.pose_drag = Some(limbs);
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(cur), Some(limbs)) = (resp.interact_pointer_pos(), self.pose_drag.take()) {
                let prev = cur - resp.drag_delta();
                let da = crate::xform::ring_angle_delta(c, prev, cur);
                if da.abs() > 1e-4 {
                    // turning about the view direction (into the screen) follows the pointer
                    let a = view.fwd;
                    for (l, r, mirrored) in &limbs {
                        let axis = if *mirrored { [a[0], -a[1], -a[2]] } else { a };
                        self.apply_pose(l, r, axis, da);
                    }
                }
                self.pose_drag = Some(limbs);
            }
            return true;
        }
        if resp.drag_stopped() && self.pose_drag.take().is_some() {
            self.sculpt_stroke_end();
            return true;
        }
        false
    }

    /// The posing controls under the sculpt brushes.
    pub fn pose_ui(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "Repose & widen gaps");
        ui.label(RichText::new("Swing a limb about its joint (the joint bends smoothly). Uses the cut points found by the scan.").size(11.5).color(Color32::from_gray(160)));
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut self.pose_step, 1.0..=20.0).suffix("°").text("step"));
        });
        ui.horizontal_wrapped(|ui| {
            let d = self.pose_step;
            if ui.button("↔ Arms out").on_hover_text("Both arms swing out from the body (bigger gap at the armpits)").clicked() {
                self.widen_gap(false, d);
            }
            if ui.button("↕ Arms in").clicked() {
                self.widen_gap(false, -d);
            }
            if ui.button("↔ Legs apart").on_hover_text("Both legs swing out at the hips").clicked() {
                self.widen_gap(true, d * 0.5);
            }
            if ui.button("↕ Legs together").clicked() {
                self.widen_gap(true, -d * 0.5);
            }
        });
        let joints = self.pose_joints();
        let label = self.pose_joint.and_then(|i| self.suggestions.get(i)).map(|s| s.name()).unwrap_or_else(|| "pick a joint…".into());
        ui.horizontal(|ui| {
            ui.label("Joint");
            egui::ComboBox::from_id_salt("pose_joint").selected_text(label).show_ui(ui, |ui| {
                for &i in &joints {
                    let name = self.suggestions[i].name();
                    if ui.selectable_label(self.pose_joint == Some(i), name).clicked() {
                        self.pose_joint = Some(i);
                    }
                }
            });
        });
        if let Some(i) = self.pose_joint.filter(|i| *i < self.suggestions.len()) {
            let d = self.pose_step;
            ui.horizontal_wrapped(|ui| {
                for (txt, kind, sgn) in [("Out", 0u8, 1.0f32), ("In", 0, -1.0), ("Forward", 1, 1.0), ("Back", 1, -1.0), ("Twist ⟳", 2, 1.0), ("Twist ⟲", 2, -1.0)] {
                    if ui.button(txt).clicked() {
                        self.pose_step(i, kind, d * sgn);
                    }
                }
            });
            ui.checkbox(&mut self.pose_view, "Drag in the view to swing this limb").on_hover_text("Left-drag around the joint to swing the limb in the screen plane; right-drag still orbits");
        }
        ui.label(RichText::new("X-axis symmetry poses both sides. Ctrl+Z undoes a pose.").size(11.0).color(Color32::from_gray(140)));
    }
}
