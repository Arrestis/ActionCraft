//! "Scan Anatomy & Suggest Joints" workflow and the Resize & Orient bar.

use crate::anatomy::{self, Region};
use crate::app::*;
use crate::blender::{Job, JobResult};
use crate::brain::{self, Purpose};
use crate::mesh::{self, *};
use crate::render::Ghost;
use crate::settings::JointKind;
use crate::ui::{big_button, section};
use eframe::egui::{self, Color32, RichText};
use serde_json::json;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScanMethod {
    Auto,
    BuiltIn,
    Blender,
    InstanceRig,
    UniRig,
}

impl ScanMethod {
    const ALL: [ScanMethod; 5] = [ScanMethod::Auto, ScanMethod::BuiltIn, ScanMethod::Blender, ScanMethod::InstanceRig, ScanMethod::UniRig];
    fn label(self) -> &'static str {
        match self {
            ScanMethod::Auto => "Auto (best available)",
            ScanMethod::BuiltIn => "Built-in geometric (instant)",
            ScanMethod::Blender => "Blender cross-sections",
            ScanMethod::InstanceRig => "Instance-Rig keypoints (AI, light)",
            ScanMethod::UniRig => "UniRig skeleton (AI, best)",
        }
    }
}

const PRESETS: [(&str, f32); 3] = [("5.5\" (140 mm)", 140.0), ("6\" (152 mm)", 152.4), ("3.75\" (95 mm)", 95.25)];

impl App {
    // ------------------------------------------------------------ resize & orient

    /// Rotate the whole model about its centre. Axes are Blender's (Z up, front along -Y).
    pub fn rotate_model(&mut self, blender_axis: usize, deg: f32) {
        let Some(m) = &self.model else { return };
        let mut m = m.clone();
        // Blender X = viewport X, Blender Y = viewport -Z, Blender Z = viewport Y
        let (axis, angle) = match blender_axis {
            0 => ([1.0, 0.0, 0.0], deg),
            1 => ([0.0, 0.0, 1.0], -deg),
            _ => ([0.0, 1.0, 0.0], deg),
        };
        let (lo, hi) = m.bounds();
        let c = scale(add(lo, hi), 0.5);
        let rot = |p: V3| add(c, rotate_axis(sub(p, c), axis, angle.to_radians()));
        for part in &mut m.parts {
            for p in part.positions.iter_mut() {
                *p = rot(*p);
            }
            part.pivot = rot(part.pivot);
        }
        self.push_undo();
        self.model = Some(m);
        self.suggestions.clear();
        self.ground_and_center(false);
        self.frame_model();
        self.info(format!("Rotated {deg:+.0}° around {}", ["X", "Y", "Z"][blender_axis.min(2)]));
    }

    /// Lowest point on the ground (Z = 0 in Blender, Y = 0 here), centred on the origin.
    pub fn ground_and_center(&mut self, log: bool) {
        let Some(m) = self.model.as_mut() else { return };
        let (lo, hi) = m.bounds();
        let t = [-(lo[0] + hi[0]) * 0.5, -lo[1], -(lo[2] + hi[2]) * 0.5];
        for part in &mut m.parts {
            for p in part.positions.iter_mut() {
                *p = add(*p, t);
            }
            part.pivot = add(part.pivot, t);
        }
        for s in &mut self.suggestions {
            s.point = add(s.point, t);
        }
        if log {
            self.good("Standing on the ground (Z = 0) and centred");
        }
    }

    pub fn resize_to(&mut self, height_mm: f32) {
        let Some(m) = &self.model else { return };
        let mut m = m.clone();
        let (lo, hi) = m.bounds();
        let h = hi[1] - lo[1];
        if h < 1e-4 {
            return;
        }
        let k = height_mm / h;
        let base = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
        for part in &mut m.parts {
            for p in part.positions.iter_mut() {
                *p = scale(sub(*p, base), k);
            }
            part.pivot = scale(sub(part.pivot, base), k);
        }
        self.push_undo();
        self.model = Some(m);
        for s in &mut self.suggestions {
            s.point = scale(sub(s.point, base), k);
            s.diameter *= k.clamp(0.5, 2.0);
        }
        self.frame_model();
        self.good(format!("Resized to {:.1} mm ({:.2} in) tall, aspect ratio kept (×{k:.3})", height_mm, height_mm / 25.4));
    }

    pub fn transform_ui(&mut self, ui: &mut egui::Ui) {
        let Some(m) = &self.model else { return };
        let (lo, hi) = m.bounds();
        let (w, d, h) = (hi[0] - lo[0], hi[2] - lo[2], hi[1] - lo[1]);
        ui.label(RichText::new(format!("📏 {w:.1} × {d:.1} × {h:.1} mm  (W × D × H)")).strong());
        ui.label(RichText::new(format!("Height {:.2} in · lowest point at {:.2} mm", h / 25.4, lo[1])).size(12.0).color(Color32::from_gray(160)));
        egui::Grid::new("rot").num_columns(5).spacing([4.0, 4.0]).show(ui, |ui| {
            for (axis, name) in ["Rotate X", "Rotate Y", "Rotate Z"].iter().enumerate() {
                ui.label(*name);
                for deg in [-90.0f32, 90.0, 180.0] {
                    if ui.small_button(format!("{deg:+.0}°")).clicked() {
                        self.rotate_model(axis, deg);
                    }
                }
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.fine_rot[axis]).range(-45.0..=45.0).speed(0.5).suffix("°"));
                    if ui.small_button("Apply").on_hover_text("Apply this fine rotation").clicked() && self.fine_rot[axis] != 0.0 {
                        let a = self.fine_rot[axis];
                        self.fine_rot[axis] = 0.0;
                        self.rotate_model(axis, a);
                    }
                });
                ui.end_row();
            }
        });
        if ui.button("⬇ Auto-align to ground & centre").clicked() {
            self.push_undo();
            self.ground_and_center(true);
        }
        ui.horizontal_wrapped(|ui| {
            for (label, mm) in PRESETS {
                if ui.small_button(label).clicked() {
                    self.target_mm = mm;
                    self.resize_to(mm);
                }
            }
        });
        ui.horizontal(|ui| {
            let mut v = if self.use_inches { self.target_mm / 25.4 } else { self.target_mm };
            let (range, suffix) = if self.use_inches { (0.5..=40.0, " in") } else { (10.0..=1000.0, " mm") };
            if ui.add(egui::DragValue::new(&mut v).range(range).speed(0.1).suffix(suffix)).changed() {
                self.target_mm = if self.use_inches { v * 25.4 } else { v };
            }
            ui.selectable_value(&mut self.use_inches, false, "mm");
            ui.selectable_value(&mut self.use_inches, true, "in");
            if ui.button("Resize").clicked() {
                let t = self.target_mm;
                self.resize_to(t);
            }
        });
        if ui
            .add_enabled(self.blender_ready(), egui::Button::new("Apply transforms in Blender"))
            .on_hover_text("Runs transform_apply in Blender so cuts and joints use real millimetres")
            .clicked()
        {
            self.send_model_job("transform", json!({"rotate_deg": [0, 0, 0], "scale": 1.0, "ground": true}), "transform");
            self.info("Blender is applying transforms…");
        }
    }

    // ------------------------------------------------------------ scanning

    pub fn start_scan(&mut self) {
        let Some(model) = self.model.clone() else { return };
        let model = &model;
        let base = match anatomy::scan_geometric(model) {
            Ok(r) => r,
            Err(e) => {
                self.scan_status = Some(e.clone());
                self.warn(format!("Anatomy scan: {e}"));
                return;
            }
        };
        self.suggestions = base.suggestions;
        self.sugg_sel = None;
        let mut notes = vec![format!("Built-in scan found {} spots ({}).", self.suggestions.len(), base.pose)];
        let method = self.scan_method;
        if matches!(method, ScanMethod::Blender | ScanMethod::Auto) {
            if self.blender_ready() {
                self.send_model_job("anatomy", json!({}), "anatomy");
                notes.push("Blender is measuring cross-sections…".into());
            } else if method == ScanMethod::Blender {
                notes.push("Blender isn't connected, so the built-in result is shown.".into());
            }
        }
        let dir = self.brain_dir();
        let ai = match method {
            ScanMethod::UniRig => Some("unirig"),
            ScanMethod::InstanceRig => Some("instancerig"),
            ScanMethod::Auto => ["unirig", "instancerig"].into_iter().find(|id| brain::is_installed(&dir, id)),
            _ => None,
        };
        if let Some(id) = ai {
            let spec = brain::agent(id).unwrap();
            if !brain::is_installed(&dir, id) {
                notes.push(format!("{} isn't installed: open the AI Brain to add it.", spec.name));
            } else if self.brain_task.is_some() {
                notes.push("The AI Brain is busy, so the AI scanner was skipped.".into());
            } else {
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let out = dir.join("outputs").join(format!("scan-{id}-{stamp}"));
                let _ = std::fs::create_dir_all(&out);
                let input = if id == "instancerig" {
                    let (img, map) = anatomy::render_front(model, 768);
                    self.scan_map = Some(map);
                    let p = out.join("front.png");
                    img.save(&p).map(|_| p).map_err(|e| e.to_string())
                } else {
                    let p = out.join("mesh.obj");
                    mesh::save_obj(model, &p, true).map(|_| p)
                };
                match input {
                    Ok(p) => {
                        self.brain_task = Some(brain::start_run(spec, &dir, [Some(p), None, None], out, None));
                        notes.push(format!("{} is refining the joints…", spec.name));
                    }
                    Err(e) => notes.push(format!("Could not prepare the AI scan: {e}")),
                }
            }
        }
        let msg = notes.join(" ");
        self.scan_status = Some(msg.clone());
        self.good(msg);
        if self.tab != Tab::Cut && self.tab != Tab::Joints {
            self.tab = Tab::Cut;
        }
    }

    /// Results of the Blender "anatomy" and "skeleton" jobs.
    pub fn anatomy_blender_result(&mut self, r: &JobResult) {
        if !r.ok {
            self.warn(r.message.clone());
            return;
        }
        let Some(model) = &self.model else { return };
        if r.tag == "anatomy" {
            match anatomy::scan_from_blender(&r.report, model) {
                Ok(scan) => {
                    let mut n = 0;
                    for s in self.suggestions.iter_mut().filter(|s| s.source == "built-in") {
                        if let Some(b) = scan.suggestions.iter().find(|b| b.region == s.region && b.side == s.side) {
                            s.point = b.point;
                            s.diameter = b.diameter;
                            s.source = b.source;
                            n += 1;
                        }
                    }
                    self.set_scan_note(format!("Blender cross-sections placed {n} spots."));
                }
                Err(e) => self.set_scan_note(format!("Blender scan: {e}; keeping the built-in result.")),
            }
        } else {
            let (lo, hi) = model.bounds();
            let h = hi[1] - lo[1];
            let joints: Vec<(Option<Region>, V3)> = r
                .report
                .get("joints")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let f = |i: usize| p.get(i).and_then(|x| x.as_f64()).map(|x| x as f32);
                            Some((None, [f(0)?, f(2)?, -f(1)?]))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let n = anatomy::refine(&mut self.suggestions, &joints, 0.07 * h, "UniRig");
            self.set_scan_note(format!("UniRig skeleton: {} joints read, {n} spots snapped to it.", joints.len()));
        }
    }

    /// Results of the AI Brain anatomy agents.
    pub fn anatomy_ai_result(&mut self, agent: &str, path: &Path) {
        if agent == "unirig" {
            let Some(bridge) = self.bridge.as_mut() else {
                self.warn("Reading UniRig's skeleton needs Blender.");
                return;
            };
            bridge.submit(Job { op: "skeleton".into(), input: Some(path.to_string_lossy().into()), output: None, params: json!({}) }, "skeleton");
            self.info("Blender is reading UniRig's skeleton…");
            return;
        }
        let (Some(model), Some(map)) = (&self.model, self.scan_map) else { return };
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        let mut pts: Vec<(Option<Region>, V3)> = Vec::new();
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                let (Ok(i), Some(a)) = (k.parse::<usize>(), val.as_array()) else { continue };
                let g = |j: usize| a.get(j).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                if g(2) < 0.3 {
                    continue;
                }
                if let (Some(region), Some(p)) = (anatomy::mediapipe_region(i), anatomy::keypoint_to_3d(model, map, 768, g(0), g(1))) {
                    pts.push((Some(region), p));
                }
            }
        }
        let (lo, hi) = model.bounds();
        let n = anatomy::refine(&mut self.suggestions, &pts, 0.1 * (hi[1] - lo[1]), "Instance-Rig");
        self.set_scan_note(format!("Instance-Rig found {} keypoints and moved {n} spots.", pts.len()));
    }

    fn set_scan_note(&mut self, s: String) {
        let base = self.scan_status.clone().unwrap_or_default();
        let base = base.split(" | ").next().unwrap_or("").to_string();
        self.scan_status = Some(format!("{base} | {s}"));
        self.good(s);
    }

    pub fn ghosts(&self) -> Vec<Ghost> {
        if !matches!(self.tab, Tab::Cut | Tab::Joints) {
            return Vec::new();
        }
        self.suggestions
            .iter()
            .enumerate()
            .map(|(i, s)| Ghost {
                point: s.point,
                normal: s.normal,
                radius: (s.diameter * 1.7).max(5.0),
                color: anatomy::joint_color(s.kind),
                selected: self.sugg_sel == Some(i),
                enabled: s.enabled,
            })
            .collect()
    }

    // ------------------------------------------------------------ apply

    pub fn apply_suggestions(&mut self, joints: bool) {
        let Some(model) = &self.model else { return };
        let mut model = model.clone();
        let mut order: Vec<usize> = (0..self.suggestions.len()).filter(|&i| self.suggestions[i].enabled).collect();
        order.sort_by_key(|&i| (self.suggestions[i].region.order(), -self.suggestions[i].side));
        let (lo, hi) = model.bounds();
        let reach = (0.03 * (hi[1] - lo[1])).clamp(2.0, 8.0);
        let mut built = Vec::new();
        let mut skipped = Vec::new();
        for i in order {
            let s = self.suggestions[i].clone();
            let target = find_target(&model, s.point, reach.max(s.diameter));
            let Some(ti) = target else {
                skipped.push(s.name());
                continue;
            };
            match cut_into(&mut model, ti, s.point, s.normal, reach.max(s.diameter * 0.8)) {
                Some(ci) => {
                    model.parts[ci].name = format!("{} ({})", s.name(), model.parts[ti].name.split(" (").next().unwrap_or("part"));
                    built.push((ti, ci, s));
                }
                None => skipped.push(s.name()),
            }
        }
        if built.is_empty() {
            self.warn("None of the suggested cuts passed through the model. Scan again or move the markers.");
            return;
        }
        self.push_undo();
        let mut list = Vec::new();
        for (a, b, s) in &built {
            self.joint_kinds.insert(model.parts[*b].name.clone(), s.kind);
            let st = self.settings();
            let clearance = match s.kind {
                JointKind::Hinge | JointKind::TBar => st.hinge,
                _ => st.swivel,
            };
            list.push(json!({
                "label": s.name(),
                "kind": s.kind.bridge_name(),
                "part_a": model.parts[*a].name.replace(' ', "_"),
                "part_b": model.parts[*b].name.replace(' ', "_"),
                "point": crate::blender::to_blender(s.point),
                "normal": crate::blender::to_blender(s.normal),
                "diameter_mm": s.diameter,
                "length_mm": (s.diameter * 1.2).clamp(3.0, 10.0),
                "clearance_mm": clearance,
                "pin_mm": st.pin_hole,
            }));
        }
        self.manifold = Some(model.manifold_report());
        self.model = Some(model);
        self.selected = None;
        let mut msg = format!("Made {} cuts", built.len());
        if !skipped.is_empty() {
            msg += &format!(" ({} skipped: {})", skipped.len(), skipped.join(", "));
        }
        if joints {
            if self.blender_ready() {
                self.send_model_job("joints", json!({"joints": list}), "joints");
                msg += &format!("; Blender is building {} joints…", list.len());
            } else {
                msg += "; joints need Blender (use 'Find Blender…')";
            }
        }
        self.suggestions.clear();
        self.sugg_sel = None;
        self.good(msg);
    }

    // ------------------------------------------------------------ panel

    pub fn suggestions_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "🔍 AI Anatomy Scanner");
        ui.label(RichText::new("Finds the neck, shoulders, arms, waist, hips and legs, and suggests Character Options–style cuts and joints.").size(12.5));
        egui::ComboBox::from_id_salt("scan_method").width(ui.available_width() - 8.0).selected_text(self.scan_method.label()).show_ui(ui, |ui| {
            for m in ScanMethod::ALL {
                ui.selectable_value(&mut self.scan_method, m, m.label());
            }
        });
        let dir = self.brain_dir();
        let installed: Vec<&str> = brain::AGENTS.iter().filter(|a| a.purpose == Purpose::Anatomy && brain::is_installed(&dir, a.id)).map(|a| a.name).collect();
        ui.horizontal(|ui| {
            ui.label(RichText::new(if installed.is_empty() { "AI scanners: none installed".to_string() } else { format!("AI scanners: {}", installed.join(", ")) }).size(11.5).color(Color32::from_gray(150)));
            if ui.small_button("AI Brain…").clicked() {
                self.brain_open = true;
            }
        });
        if big_button(ui, "🔍 Scan Anatomy & Suggest Joints").clicked() {
            self.start_scan();
        }
        if let Some(s) = &self.scan_status {
            ui.label(RichText::new(s).size(12.0).color(Color32::from_rgb(150, 200, 255)));
        }
        if self.suggestions.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for k in [JointKind::Peg, JointKind::Hinge, JointKind::SwivelHinge, JointKind::TBar] {
                swatch(ui, anatomy::joint_color(k));
                ui.label(RichText::new(k.label()).size(11.5));
            }
        });
        ui.horizontal(|ui| {
            if ui.small_button("All on").clicked() {
                self.suggestions.iter_mut().for_each(|s| s.enabled = true);
            }
            if ui.small_button("All off").clicked() {
                self.suggestions.iter_mut().for_each(|s| s.enabled = false);
            }
            if ui.small_button("Clear").clicked() {
                self.suggestions.clear();
                self.sugg_sel = None;
            }
            let on = self.suggestions.iter().filter(|s| s.enabled).count();
            ui.label(RichText::new(format!("{on} of {} on", self.suggestions.len())).color(Color32::from_gray(150)));
        });
        egui::ScrollArea::vertical().id_salt("sugg").max_height(230.0).show(ui, |ui| {
            for i in 0..self.suggestions.len() {
                let s = &mut self.suggestions[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.enabled, "");
                    swatch(ui, anatomy::joint_color(s.kind));
                    if ui.selectable_label(self.sugg_sel == Some(i), s.name()).clicked() {
                        self.sugg_sel = if self.sugg_sel == Some(i) { None } else { Some(i) };
                    }
                    ui.label(RichText::new(s.kind.label()).size(11.0).color(Color32::from_gray(160)));
                });
            }
        });
        if let Some(i) = self.sugg_sel.filter(|&i| i < self.suggestions.len()) {
            let s = &mut self.suggestions[i];
            ui.group(|ui| {
                ui.label(RichText::new(format!("{} · found by {}", s.name(), s.source)).strong());
                egui::ComboBox::from_id_salt("sugg_kind").selected_text(s.kind.label()).show_ui(ui, |ui| {
                    for k in JointKind::ALL {
                        ui.selectable_value(&mut s.kind, k, k.label());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Position");
                    for k in 0..3 {
                        ui.add(egui::DragValue::new(&mut s.point[k]).speed(0.2).fixed_decimals(1));
                    }
                });
                ui.add(egui::Slider::new(&mut s.diameter, 2.0..=14.0).text("Joint size").suffix(" mm"));
                ui.horizontal(|ui| {
                    if ui.small_button("Flip direction").clicked() {
                        s.normal = scale(s.normal, -1.0);
                    }
                    ui.label(RichText::new("Tip: drag the dot in the view to move it.").size(11.5).color(Color32::from_gray(150)));
                });
            });
        }
        ui.add_space(4.0);
        if big_button(ui, "✅ Apply All Suggested Cuts & Joints").clicked() {
            self.apply_suggestions(true);
        }
        if ui.button("Apply cuts only").clicked() {
            self.apply_suggestions(false);
        }
    }
}

/// The visible part the point sits in (closest centre among parts whose box holds it).
fn find_target(model: &Model, pt: V3, pad: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, part) in model.parts.iter().enumerate() {
        if !part.visible || part.tris.is_empty() {
            continue;
        }
        let (lo, hi) = part.bounds();
        if (0..3).all(|k| pt[k] >= lo[k] - pad * 0.5 && pt[k] <= hi[k] + pad * 0.5) {
            // prefer the part whose surface is nearest the point
            let d = part.positions.iter().map(|p| length(sub(*p, pt))).fold(f32::MAX, f32::min);
            if best.map(|b| d < b.1).unwrap_or(true) {
                best = Some((i, d));
            }
        }
    }
    best.map(|b| b.0)
}

fn swatch(ui: &mut egui::Ui, c: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(11.0, 11.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, c);
}
