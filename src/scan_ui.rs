//! "Scan Anatomy & Suggest Joints" workflow and the Resize & Orient bar.

use crate::anatomy::{self, Region};
use crate::app::*;
use crate::blender::JobResult;
#[allow(unused_imports)]
use crate::mesh::{self, *};
use crate::settings::JointKind;
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScanMethod {
    /// Built-in offline engine, refined by Blender's cross-sections when it's connected.
    Auto,
    BuiltIn,
    Blender,
    /// Built-in engine, then the optional local vision helper (ONNX / MediaPipe or local Ollama).
    LocalVision,
}

impl ScanMethod {
    const ALL: [ScanMethod; 4] = [ScanMethod::Auto, ScanMethod::BuiltIn, ScanMethod::Blender, ScanMethod::LocalVision];
    fn label(self) -> &'static str {
        match self {
            ScanMethod::Auto => "Auto (offline engine + Blender)",
            ScanMethod::BuiltIn => "Built-in offline engine (instant)",
            ScanMethod::Blender => "Blender cross-sections",
            ScanMethod::LocalVision => "Offline engine + local vision helper",
        }
    }
}

/// Optional AI vision toggle shown in the Cut Checkpoints tab. The built-in da Vinci / Gray's
/// Anatomy engine always runs; this only picks what else refines the result. "Online AI" points at
/// the cloud generators in Step 1 (Meshy / Tripo / Rodin) — the anatomy scanner itself stays on this
/// PC, so it keeps the offline engine as its method.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum VisionMode {
    #[default]
    OfflineOnly,
    LocalAI,
    OnlineAI,
}

impl VisionMode {
    pub const ALL: [VisionMode; 3] = [VisionMode::OfflineOnly, VisionMode::LocalAI, VisionMode::OnlineAI];
    pub fn label(self) -> &'static str {
        match self {
            VisionMode::OfflineOnly => "Offline Only (da Vinci + Gray's Anatomy)",
            VisionMode::LocalAI => "Local AI",
            VisionMode::OnlineAI => "Online AI",
        }
    }
    pub fn scan_method(self) -> ScanMethod {
        match self {
            VisionMode::OfflineOnly => ScanMethod::BuiltIn,
            VisionMode::LocalAI => ScanMethod::LocalVision,
            VisionMode::OnlineAI => ScanMethod::Auto,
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

    /// Run the anatomy scan. Small models are scanned right away; big ones (hundreds of thousands of
    /// triangles and up) are scanned on a background thread using every CPU core, so the window keeps
    /// drawing and the status bar shows progress. `poll_scan` picks up the result.
    pub fn start_scan(&mut self) {
        let Some(model) = self.model.as_ref() else { return };
        let input = ScanInput {
            model: std::sync::Arc::new(model.clone()),
            prior: self.suggestions.clone(),
            outfit: self.outfit,
            pose: self.pose_mode,
            canon_blend: self.steps.canon_blend,
            canon: self.steps.canon,
            torso: self.steps.effective_torso_split(),
            min_wall: self.settings().min_wall,
            clearance: self.settings().swivel,
            arch: self.arch,
            restraint: self.restraint,
        };
        if model.tri_count() < BACKGROUND_SCAN_TRIS {
            let out = compute_scan(&input);
            self.finish_scan(out);
            return;
        }
        let key = crate::checkpoints::model_fingerprint(model);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let out = compute_scan(&input);
            crate::app::time_log("anatomy scan (background, all cores)", t);
            let _ = tx.send(out);
        });
        self.scan_job = Some((key, std::time::Instant::now(), rx));
        self.scan_status = Some("Scanning the anatomy in the background…".into());
        self.info("Scanning the anatomy for joints in the background (all CPU cores)…");
    }

    /// Pick up a background scan when it's done (skipped if the model changed meanwhile).
    pub fn poll_scan(&mut self) {
        let Some((key, _, rx)) = &self.scan_job else { return };
        let out = match rx.try_recv() {
            Ok(o) => o,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.scan_job = None;
                self.warn("The anatomy scan stopped unexpectedly.");
                return;
            }
        };
        let key = *key;
        self.scan_job = None;
        let same = self.model.as_ref().map(|m| crate::checkpoints::model_fingerprint(m) == key).unwrap_or(false);
        if !same {
            self.info("The model changed while scanning, so that scan result was skipped. Re-scan when ready.");
            return;
        }
        self.finish_scan(out);
    }

    fn finish_scan(&mut self, out: Result<ScanOutput, String>) {
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                self.scan_status = Some(e.clone());
                self.warn(format!("Anatomy scan: {e}"));
                return;
            }
        };
        let ScanOutput { fresh, n_locked, pose, canon_notes, torso_notes, guard_notes, thin, contain, contained } = out;
        // Nothing is ticked for you: every found spot starts unticked (a guide), so only the cut points
        // you tick are cut. A re-scan keeps your ticks (same spot, same side).
        let ticked: Vec<(anatomy::Region, i8)> = self.suggestions.iter().filter(|s| s.enabled).map(|s| (s.region, s.side)).collect();
        // only a figure's first scan moves you on to the Cut step (a re-measure leaves you where you are)
        let first_scan = self.suggestions.is_empty();
        let mut fresh = fresh;
        for s in fresh.iter_mut() {
            s.enabled = ticked.contains(&(s.region, s.side));
        }
        self.suggestions = fresh;
        self.sugg_sel = None;
        self.sel_item = None;
        for (i, k, c) in contain {
            self.contain_cache.insert(i, (k, c));
        }
        let n_ticked = self.suggestions.iter().filter(|s| s.enabled).count();
        let mut notes = vec![format!(
            "Offline engine ({}) found {} spots ({}), sized from each limb's local width. {}",
            self.outfit.short(),
            self.suggestions.len(),
            pose,
            if n_ticked == 0 { "None are ticked yet: tick the ones you want cut (or pick a Cut style).".to_string() } else { format!("{n_ticked} kept ticked from before.") }
        )];
        if !thin.is_empty() {
            notes.push(format!("Thin spots: {}.", thin.join("; ")));
        }
        if n_locked > 0 {
            notes.push(format!("{n_locked} locked joint(s) kept where you put them."));
        }
        if !canon_notes.is_empty() {
            notes.push(format!("{} joint(s) pulled towards the {} canon ({}).", canon_notes.len(), self.steps.canon.label(), canon_notes.join("; ")));
        }
        if !torso_notes.is_empty() || !guard_notes.is_empty() {
            notes.push(format!("da Vinci guard: {}", torso_notes.iter().chain(guard_notes.iter()).cloned().collect::<Vec<_>>().join("; ")));
        }
        if !contained.is_empty() {
            notes.push(format!("{} joint(s) moved or shrunk to stay inside the figure.", contained.len()));
        }
        let method = self.scan_method;
        if matches!(method, ScanMethod::Blender | ScanMethod::Auto) {
            if self.blender_ready() {
                self.send_model_job("anatomy", json!({"pose": self.pose_mode.key()}), "anatomy");
                notes.push("Blender is measuring cross-sections…".into());
            } else if method == ScanMethod::Blender {
                notes.push("Blender isn't connected, so the built-in result is shown.".into());
            }
        }
        if method == ScanMethod::LocalVision {
            match self.start_vision_helper() {
                Ok(what) => notes.push(format!("The {what} is refining the joints…")),
                Err(e) => notes.push(e),
            }
        }
        let msg = notes.join(" ");
        self.scan_status = Some(msg.clone());
        self.good(msg);
        if first_scan && matches!(self.tab, Tab::Pics | Tab::Sculpt) {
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
            match anatomy::scan_from_blender_with_pose(&r.report, model, self.pose_mode) {
                Ok(scan) => {
                    let mut n = 0;
                    for s in self.suggestions.iter_mut().filter(|s| matches!(s.source, "built-in" | "offline anatomy engine" | "canonical") && !s.locked) {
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
        }
    }

    pub fn set_scan_note(&mut self, s: String) {
        let base = self.scan_status.clone().unwrap_or_default();
        let base = base.split(" | ").next().unwrap_or("").to_string();
        self.scan_status = Some(format!("{base} | {s}"));
        self.good(s);
    }

    // ------------------------------------------------------------ apply

    pub fn apply_suggestions(&mut self, joints: bool) {
        // no Blender and the figure is already cut: build the joints in ActionCraft itself
        #[cfg(feature = "manifold")]
        if joints && !self.blender_ready() && self.is_separated() {
            let mut list: Vec<anatomy::Suggestion> = self.suggestions.iter().filter(|s| s.enabled && s.parts.is_some()).cloned().collect();
            if list.is_empty() {
                if let Some(m) = &self.model {
                    let st = self.settings().clone();
                    list = anatomy::seam_joints(m, st.min_wall, st.swivel, fig_scale(m));
                }
            }
            if !list.is_empty() {
                self.start_native_joints(list);
                return;
            }
        }
        // nothing is built sticking out of the figure: every joint (unless overridden) is checked through
        // its swing and pulled inside first
        let contained = self.enforce_containment(None);
        if !contained.is_empty() {
            self.info(format!("Containment: {}", contained.join("; ")));
        }
        // the movement limits (and kneecaps) for the assembly sheet callouts
        self.sheet_ranges = self
            .suggestions
            .iter()
            .filter(|s| s.enabled && (s.has_rom() || s.has_rom2() || s.region == anatomy::Region::Knee))
            .map(|s| {
                let mut t = format!("{} {:.0}°…{:.0}°", s.name(), s.rom[0], s.rom[1]);
                if s.has_rom2() {
                    t += &format!(", {} {:.0}°…{:.0}°", s.rom2_label().unwrap_or("twist").to_lowercase(), s.rom2[0], s.rom2[1]);
                }
                if let Some(l) = anatomy::rom3_label(s) {
                    t += &format!(", {} {:.0}°…{:.0}°", l.to_lowercase(), s.rom3[0], s.rom3[1]);
                }
                if s.hard_stop {
                    t += " (stops)";
                }
                match anatomy::kneecap_active(s) {
                    anatomy::KneecapStyle::None => {}
                    k => t += &format!(", {}", k.label().to_lowercase()),
                }
                t
            })
            .collect();
        let Some(model) = &self.model else { return };
        // da Vinci guard always runs before anything is cut / jointed
        let (glo, ghi) = model.bounds();
        let gcx = (glo[0] + ghi[0]) * 0.5;
        let (gpreset, gmode) = (self.steps.canon, self.steps.effective_torso_split());
        let mut guard_notes = crate::canon::guard_suggestions(&mut self.suggestions, glo, ghi, gpreset, gmode);
        guard_notes.extend(crate::canon::guard_manual_cuts(&mut self.manual_cuts, glo, ghi, gpreset, gmode, gcx));
        let plan = plan_cuts_and_joints(model, &self.suggestions, self.settings(), self.rom_relief, &self.templates, &self.manual_cuts);
        if plan.built.is_empty() {
            self.warn("None of the suggested cuts passed through the model. Scan again or move the markers.");
            return;
        }
        self.push_undo();
        for (b, kind) in &plan.kinds {
            self.joint_kinds.insert(b.clone(), *kind);
        }
        self.manifold = Some(plan.model.manifold_report());
        self.model = Some(plan.model);
        self.selected = None;
        let mut msg = format!("Made {} cuts", plan.built.len());
        if !plan.skipped.is_empty() {
            msg += &format!(" ({} skipped: {})", plan.skipped.len(), plan.skipped.join(", "));
        }
        if !guard_notes.is_empty() {
            msg += &format!(" · da Vinci guard: {}", guard_notes.join("; "));
        }
        if joints {
            if self.blender_ready() {
                let n = plan.joints.len();
                self.send_model_job("joints", json!({"joints": plan.joints, "prep_voxel_mm": self.joint_prep_mm}), "joints");
                msg += &format!("; Blender is building {n} joints recessed inside the limbs…");
            } else {
                msg += "; joints need Blender (use 'Find Blender…')";
            }
        }
        self.suggestions.clear();
        self.manual_cuts.clear();
        self.sel_item = None;
        self.sugg_sel = None;
        self.good(msg);
    }

    // ------------------------------------------------------------ panel

    /// Which anatomy scanner finds the landmarks for Auto-split (built-in, Blender, or an AI scanner).
    pub fn scan_controls_ui(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("scan_method").width(ui.available_width() - 8.0).selected_text(self.scan_method.label()).show_ui(ui, |ui| {
            for m in ScanMethod::ALL {
                ui.selectable_value(&mut self.scan_method, m, m.label());
            }
        });
        // ---- pose the picture was taken in: Auto, arms out, or arms hanging by the sides
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pose").size(11.5).color(Color32::from_gray(170)));
            egui::ComboBox::from_id_salt("pose_mode").width(ui.available_width().max(120.0)).selected_text(self.pose_mode.label()).show_ui(ui, |ui| {
                for p in anatomy::PoseMode::ALL {
                    ui.selectable_value(&mut self.pose_mode, p, p.label()).on_hover_text(p.blurb());
                }
            });
        });
        ui.label(RichText::new(self.pose_mode.blurb()).size(11.0).color(Color32::from_gray(150)));
        ui.label(RichText::new("✔ 100% offline: nothing to download. The optional helper below only uses a model already on this PC.").size(11.5).color(OK));
        self.vision_settings_ui(ui);
        if ui.button("🔍 Find landmarks with this scanner").on_hover_text("Shows the neck, shoulders, elbows, wrists, waist, hips, knees and ankles it finds; Auto-split then cuts there").clicked() {
            self.start_scan();
        }
        if ui.button("📚 Reference pictures").on_hover_text("Your own reference photos and assembly sheets at full native resolution, with Z height lines (head 100% … ankles 6%) to compare the scan against").clicked() {
            self.refs.open = !self.refs.open;
        }
        if let Some(s) = &self.scan_status {
            ui.label(RichText::new(s).size(12.0).color(Color32::from_rgb(150, 200, 255)));
        }
    }

    /// The list of joint proxies (on/off, type icon, select) with the selected joint's editor, add-joint,
    /// swing-arc and relief options. Shared by the scanner panel and Step 4.
    pub fn joint_list_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for k in JointKind::ALL {
                crate::icons::joint_icon(ui, k, 22.0, anatomy::joint_color(k));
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
            if ui.small_button("Clear").on_hover_text("Remove every joint (Undo brings them back)").clicked() {
                self.snapshot_edit();
                self.suggestions.clear();
                self.sugg_sel = None;
            }
            let on = self.suggestions.iter().filter(|s| s.enabled).count();
            ui.label(RichText::new(format!("{on} of {} on", self.suggestions.len())).color(Color32::from_gray(150)));
        });
        let mut menu_action: Option<(usize, crate::mouse_ui::JointAction)> = None;
        let mut snap_request: Option<usize> = None;
        let guide_bounds = self.model.as_ref().map(|m| m.bounds());
        egui::ScrollArea::vertical().id_salt("sugg").max_height(230.0).show(ui, |ui| {
            for i in 0..self.suggestions.len() {
                let s = &mut self.suggestions[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.enabled, "");
                    crate::icons::joint_icon(ui, s.kind, 22.0, anatomy::joint_color(s.kind));
                    let r = ui.selectable_label(self.sugg_sel == Some(i), s.name()).on_hover_text("Click to edit · right-click for more (snap, mirror, duplicate, delete…)");
                    if r.clicked() {
                        self.sugg_sel = if self.sugg_sel == Some(i) { None } else { Some(i) };
                        self.mouse.focus = crate::mouse_ui::DeleteFocus::Scene;
                    }
                    let (name, en) = (s.name(), s.enabled);
                    r.context_menu(|ui| {
                        if let Some(a) = crate::mouse_ui::joint_menu(ui, &name, en) {
                            menu_action = Some((i, a));
                        }
                    });
                    let guide_lm = crate::canon::DaVinciLandmark::of_region(s.region);
                    let can_snap = guide_lm.is_some() && guide_bounds.is_some();
                    let tip = match guide_lm {
                        Some(lm) => format!("Snap {} to the da Vinci {} ratio", s.name(), lm.short()),
                        None => format!("{} sits between table lines (no direct da Vinci landmark)", s.name()),
                    };
                    if ui.add_enabled(can_snap, egui::Button::new("📐").small()).on_hover_text(tip).clicked() {
                        snap_request = Some(i);
                    }
                    ui.label(RichText::new(s.kind.label()).size(11.0).color(Color32::from_gray(160)));
                });
            }
        });
        if let Some(i) = snap_request {
            match self.davinci_snap_item(crate::xform::SelItem::Cut(i)) {
                Some(note) => {
                    self.after_joint_edit(i);
                    self.good(note);
                }
                None => self.warn("This joint has no direct da Vinci landmark to snap to."),
            }
        }
        if let Some((i, a)) = menu_action {
            self.joint_action(i, a);
        }
        if let Some(i) = self.sugg_sel.filter(|&i| i < self.suggestions.len()) {
            self.joint_editor(ui, i);
        }
        ui.horizontal(|ui| {
            if ui.button("➕ Add joint at selected part").on_hover_text("Adds a hand-placed joint where the selected part joins its neighbour (or at the view centre)").clicked() {
                self.add_manual_joint();
            }
            ui.checkbox(&mut self.swing_preview_all, "Show all swing arcs");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.rom_relief, "Clear range of motion (anti-bind relief)")
                .on_hover_text("Blender swings each joint through its bend and twist / swing ranges. Wherever the limb would bind on the part it fits into, that part's parents or loose armour nearby, it carves rounded relief with running clearance. It repeats until the range is free, opens hinge clevis pockets a little if they still bind, then re-checks that every part is closed and reports anything still touching");
        });
    }
}

/// Ghost of the limb swinging through its range of motion: a fan of lines from the pivot,
/// the arc they sweep, and the two limit positions with their angles.
pub fn draw_swing_arc(p: &egui::Painter, view: &crate::render::View, s: &anatomy::Suggestion, strong: bool) {
    use egui::{Color32, Stroke};
    let pivot = s.pivot();
    let reach = (s.diameter * 4.0).max(18.0);
    let n = normalize(s.normal);
    let alpha = if strong { 220 } else { 110 };
    // orange = bend, cyan = twist / side swing / spread
    let bend = (Color32::from_rgba_unmultiplied(255, 150, 60, alpha), Color32::from_rgba_unmultiplied(255, 150, 60, if strong { 45 } else { 20 }));
    let turn = (Color32::from_rgba_unmultiplied(70, 220, 235, alpha), Color32::from_rgba_unmultiplied(70, 220, 235, if strong { 40 } else { 16 }));
    // (axis, range, arm direction at 0°, arm length, colours)
    let mut sweeps: Vec<(V3, [f32; 2], V3, f32, (Color32, Color32))> = Vec::new();
    if s.has_rom() {
        sweeps.push((s.hinge_axis(), s.rom, n, reach, bend));
    }
    if s.has_rom2() {
        let (axis, twist) = s.rom2_axis();
        // a twist turns the limb about its own direction: drawn as a ring sweep around the joint
        let arm = if twist { s.hinge_axis() } else { n };
        sweeps.push((axis, s.rom2, arm, if twist { reach * 0.45 } else { reach * 0.9 }, turn));
    }
    let col = bend.0;
    let Some((pc, _)) = view.project(pivot) else { return };
    for (axis, [a0, a1], arm, len, (col, fill)) in sweeps {
        let steps = 24;
        let mut pts = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let a = a0 + (a1 - a0) * k as f32 / steps as f32;
            let dir = rotate_axis(arm, axis, a.to_radians());
            if let Some((q, _)) = view.project(add(pivot, scale(dir, len))) {
                pts.push(q);
            }
        }
        if pts.len() < 2 {
            continue;
        }
        for w in pts.windows(2) {
            p.add(egui::Shape::convex_polygon(vec![pc, w[0], w[1]], fill, Stroke::NONE));
        }
        p.add(egui::Shape::line(pts.clone(), Stroke::new(2.0_f32, col)));
        for (end, ang) in [(pts[0], a0), (*pts.last().unwrap(), a1)] {
            p.line_segment([pc, end], Stroke::new(1.5_f32, col));
            if strong {
                p.text(end + egui::vec2(4.0, -4.0), egui::Align2::LEFT_BOTTOM, format!("{ang:+.0}°"), egui::FontId::proportional(11.0), Color32::from_rgb(255, 190, 120));
            }
        }
    }
    p.circle_filled(pc, 3.5, col);
}

impl App {
    /// Numeric + angle editor for one joint (position, direction, hinge axis, range of motion, cut override).
    pub fn joint_editor(&mut self, ui: &mut egui::Ui, i: usize) {
        let min_wall = self.settings().min_wall;
        let clearance = self.settings().swivel;
        let templates = self.templates.clone();
        let fscale = self.model.as_ref().map(fig_scale).unwrap_or(1.0);
        let mut snap = false;
        let mut align = false;
        let mut apply_one = false;
        let st = self.settings().clone();
        // how wide the pinned part is across the pin line (outer face to outer face), for the rod readout
        let pin_width = self.model.as_ref().and_then(|m| {
            let s = &self.suggestions[i];
            let part = match &s.parts {
                Some((pa, _)) => m.parts.iter().find(|p| &p.name == pa),
                None => find_target(m, s.point, s.diameter.max(4.0)).map(|ti| &m.parts[ti]),
            }?;
            let (c, ax) = (s.pivot(), s.hinge_axis());
            let w = anatomy::extent_along(part, c, ax, 1.0) + anatomy::extent_along(part, c, scale(ax, -1.0), 1.0);
            (w > 0.5).then_some(w)
        });
        let contain = self.containment_of(i);
        let mut fit_now = false;
        let (rmode, char_arch) = (self.restraint, self.arch);
        let s = &mut self.suggestions[i];
        let before = (s.point, s.normal, s.hinge_deg, s.cut_offset);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                crate::icons::joint_icon(ui, s.kind, 28.0, anatomy::joint_color(s.kind));
                ui.label(RichText::new(format!("{} · {}", s.name(), s.source)).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if s.locked { "🔒 Locked" } else { "🔓 Lock" };
                    ui.toggle_value(&mut s.locked, label)
                        .on_hover_text("Keep this joint exactly where you put it when you scan again or change the print profile");
                });
            });
            // Mesh Containment badge: the disc / socket / clevis / pins stay inside the outer skin
            ui.horizontal_wrapped(|ui| {
                match contain {
                    Some(c) if c.ok(min_wall) => {
                        ui.label(RichText::new(format!("✔ Mesh Containment OK · wall margin {:.2} mm", c.margin)).strong().color(OK))
                            .on_hover_text(format!("Every part of this joint stays at least {min_wall:.1} mm inside the outer surface{}", if c.swing { ", through its whole swing" } else { "" }));
                    }
                    Some(c) => {
                        let txt = if c.protrudes { format!("⚠ Breaks through the outer wall ({:.2} mm)", c.margin) } else { format!("⚠ Wall margin {:.2} mm (needs {min_wall:.1} mm)", c.margin) };
                        ui.label(RichText::new(txt).strong().color(Color32::from_rgb(255, 80, 80)));
                        if ui.small_button("Fit inside mesh").on_hover_text("Move it inwards and shrink it until it keeps the minimum wall").clicked() {
                            fit_now = true;
                        }
                    }
                    None => {
                        ui.label(RichText::new("Checking mesh containment…").color(Color32::from_gray(150)));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.contain_override, RichText::new("Allow outer-wall breakthrough (override)").size(11.5))
                    .on_hover_text("Normally ActionCraft pulls a joint back inside the figure when it gets too close to the skin. Tick this to place it exactly where you want, even through the wall");
            });
            let current = match s.template.as_ref().and_then(|id| templates.iter().find(|t| &t.id == id)) {
                Some(t) => format!("★ {}", t.name),
                None => s.kind.label().to_string(),
            };
            egui::ComboBox::from_id_salt("sugg_kind").selected_text(current).show_ui(ui, |ui| {
                ui.label(RichText::new("Built-in").small().color(Color32::from_gray(140)));
                for k in JointKind::ALL {
                    if ui.selectable_label(s.template.is_none() && s.kind == k, k.label()).clicked() {
                        s.kind = k;
                        s.template = None;
                        s.rom = s.default_rom();
                        s.rom2 = s.default_rom2();
                        s.verified = false;
                    }
                }
                if !templates.is_empty() {
                    ui.separator();
                    ui.label(RichText::new("My Templates").small().color(Color32::from_gray(140)));
                    for t in &templates {
                        if ui.selectable_label(s.template.as_deref() == Some(t.id.as_str()), format!("★ {}", t.name)).clicked() {
                            s.template = Some(t.id.clone());
                            s.template_exact = t.size_mode == "exact";
                            s.kind = t.behaves_like();
                            s.rom = t.rom;
                            s.rom2 = s.default_rom2();
                            s.verified = false;
                        }
                    }
                }
            });
            if s.template.is_some() {
                ui.horizontal(|ui| {
                    ui.label("Template size");
                    ui.selectable_value(&mut s.template_exact, false, "Auto-fit (55–70%)");
                    ui.selectable_value(&mut s.template_exact, true, "Exact 1:1 mm");
                });
            }
            ui.horizontal(|ui| {
                ui.label("Pivot X/Y/Z");
                for k in 0..3 {
                    ui.add(egui::DragValue::new(&mut s.point[k]).speed(0.1).fixed_decimals(2).suffix(" mm"));
                }
            });
            // direction as two angles: turn (around the vertical) and tilt (up/down)
            let n = normalize(s.normal);
            let mut turn = n[0].atan2(n[2]).to_degrees();
            let mut tilt = n[1].clamp(-1.0, 1.0).asin().to_degrees();
            let ch1 = ui.add(egui::Slider::new(&mut turn, -180.0..=180.0).text("Direction turn").suffix("°")).changed();
            let ch2 = ui.add(egui::Slider::new(&mut tilt, -90.0..=90.0).text("Direction tilt").suffix("°")).changed();
            if ch1 || ch2 {
                let (t, p) = (turn.to_radians(), tilt.to_radians());
                s.normal = [p.cos() * t.sin(), p.sin(), p.cos() * t.cos()];
            }
            if s.kind != JointKind::Peg {
                ui.add(egui::Slider::new(&mut s.hinge_deg, -180.0..=180.0).text("Hinge / swing axis").suffix("°"))
                    .on_hover_text("Spins the pin axis around the joint direction (cyan handle in the view)");
                ui.horizontal(|ui| {
                    ui.label(if s.kind == JointKind::Ball { "Bend (fwd/back)" } else { "Bend min / max" });
                    ui.add(egui::DragValue::new(&mut s.rom[0]).range(-180.0..=0.0).speed(1.0).suffix("°"));
                    ui.label("to");
                    ui.add(egui::DragValue::new(&mut s.rom[1]).range(0.0..=180.0).speed(1.0).suffix("°"));
                    if ui.small_button("Typical").clicked() {
                        s.rom = s.default_rom();
                    }
                });
            }
            if let Some(what) = s.rom2_label() {
                ui.horizontal(|ui| {
                    ui.label(format!("{what} min / max"));
                    ui.add(egui::DragValue::new(&mut s.rom2[0]).range(-180.0..=0.0).speed(1.0).suffix("°"));
                    ui.label("to");
                    ui.add(egui::DragValue::new(&mut s.rom2[1]).range(0.0..=180.0).speed(1.0).suffix("°"));
                    if ui.small_button("Typical").clicked() {
                        s.rom2 = s.default_rom2();
                    }
                    if ui.small_button("Off").on_hover_text("Don't check this movement").clicked() {
                        s.rom2 = [0.0, 0.0];
                    }
                });
            }
            if let Some(what) = anatomy::rom3_label(s) {
                ui.horizontal(|ui| {
                    ui.label(format!("{what} min / max"));
                    ui.add(egui::DragValue::new(&mut s.rom3[0]).range(-180.0..=0.0).speed(1.0).suffix("°"));
                    ui.label("to");
                    ui.add(egui::DragValue::new(&mut s.rom3[1]).range(0.0..=180.0).speed(1.0).suffix("°"));
                });
            }
            // anatomical movement restraints: real stops built into the parts
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut s.hard_stop, "Physical hard stop at the limits")
                    .on_hover_text("Blender builds a stop shelf / lug inside the parts so the limb physically stops at these angles (where the parts already meet past the limit, that contact is the stop)");
                if ui.small_button(match rmode { anatomy::RestraintMode::Strict => "Anatomical", anatomy::RestraintMode::Heroic => "Heroic" }).on_hover_text("Reset this joint's ranges to the current restraint mode").clicked() {
                    anatomy::apply_restraints(s, rmode);
                }
            });
            if s.region == anatomy::Region::Knee {
                ui.horizontal(|ui| {
                    ui.label("Kneecap Style");
                    let before = s.kneecap;
                    egui::ComboBox::from_id_salt(("kneecap", i)).selected_text(s.kneecap.label()).show_ui(ui, |ui| {
                        for k in anatomy::KneecapStyle::ALL {
                            ui.selectable_value(&mut s.kneecap, k, k.label());
                        }
                    });
                    if before != s.kneecap {
                        anatomy::apply_restraints(s, rmode);
                    }
                });
                if s.kneecap == anatomy::KneecapStyle::Floating && anatomy::kneecap_active(s) == anatomy::KneecapStyle::None {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("A robe, kilt or coat covers this knee, so the floating kneecap is off.").size(11.5).color(WARN));
                        ui.checkbox(&mut s.kneecap_force, "Build it anyway");
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.label("Architecture");
                let cur = s.arch;
                egui::ComboBox::from_id_salt(("arch", i)).selected_text(match s.arch { None => format!("Character ({})", char_arch.short()), Some(a) => a.short().to_string() }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.arch, None, format!("Character ({})", char_arch.short()));
                    for a in anatomy::Architecture::ALL {
                        ui.selectable_value(&mut s.arch, Some(a), a.label());
                    }
                });
                if cur != s.arch {
                    anatomy::apply_architecture(s, char_arch, rmode);
                }
            });
            ui.label(
                RichText::new(match s.kind {
                    JointKind::Peg => "Swivel: turns a full 360°. Set a twist range (Typical) to have Blender swing it and relieve anything it would hit, like armour or a coat. Cyan arc = twist.",
                    JointKind::Ball => "Ball: bends forward/back (orange arc) and swings side to side (cyan arc).",
                    JointKind::SwivelHinge => "Bends about the pin (orange arc) and twists on its peg (cyan arc).",
                    JointKind::TBar => "Hips kick forward/back (orange arc) and spread outward (cyan arc).",
                    _ => "Min / max bend about the hinge axis. The orange arc in the view shows the swing.",
                })
                .size(11.5)
                .color(Color32::from_gray(150)),
            );
            ui.add(egui::Slider::new(&mut s.cut_offset, -10.0..=10.0).text("Cut plane shift").suffix(" mm"))
                .on_hover_text("Manual override: move the cut along the joint direction (0 = cut right at the pivot)");
            // sizing: auto from the local limb width (with 5.5-inch caps) or exact by hand
            let (cap_lo, cap_hi) = s.region.size_cap();
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.selectable_value(&mut s.size_exact, false, "Auto (local limb)");
                ui.selectable_value(&mut s.size_exact, true, "Exact mm");
            });
            if s.size_exact {
                ui.add(egui::Slider::new(&mut s.diameter, 1.5..=14.0).text("Diameter").suffix(" mm").fixed_decimals(2));
            } else {
                let before_mult = s.scale_mult;
                ui.add(egui::Slider::new(&mut s.scale_mult, 0.5..=1.5).text("Joint Scale Multiplier").suffix("×").fixed_decimals(2));
                if (before_mult - s.scale_mult).abs() > 1e-6 {
                    if let Some(w) = s.measured.map(|m| m.0) {
                        s.diameter = anatomy::auto_diameter(s.region, w, s.scale_mult, min_wall, clearance + s.socket_extra(), fscale).0;
                    }
                }
                ui.label(RichText::new(format!(
                    "Diameter {:.2} mm = 50–60% of the local part width, held to {:.1}–{:.1} mm for a 5.5\" {}",
                    s.diameter, cap_lo * fscale, cap_hi * fscale, s.region.label().to_lowercase()
                )).size(11.5).color(Color32::from_gray(160)));
            }
            // garment-preserving recess (collar, cuff, robe hem, boot top)
            let mut keep = s.garment_depth > 0.0;
            if ui.checkbox(&mut keep, "👕 Keep the outfit rim whole (collar / cuff / robe / boot top)")
                .on_hover_text("Instead of slicing through a collar or cuff, the rim past the seam stays on its shell and the limb plugs into a well inside it")
                .changed()
            {
                s.garment_depth = if keep { 3.0 } else { 0.0 };
            }
            if s.garment_depth > 0.0 {
                ui.horizontal(|ui| {
                    ui.label("Rim depth");
                    ui.add(egui::DragValue::new(&mut s.garment_depth).range(0.5..=30.0).speed(0.05).fixed_decimals(2).suffix(" mm"));
                    ui.label("Limb plug Ø");
                    let mut core = s.garment_core_d(min_wall, clearance);
                    if ui.add(egui::DragValue::new(&mut core).range(2.0..=40.0).speed(0.05).fixed_decimals(2).suffix(" mm")).changed() {
                        s.garment_core = core;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Rim stays on");
                    ui.selectable_value(&mut s.garment_on_child, false, "the body side (collar, cuff, robe)");
                    ui.selectable_value(&mut s.garment_on_child, true, "the limb side (boot top)");
                });
            }
            // pinned hinges: craft rod or printed pin, and how long to cut the rod
            if matches!(s.kind, JointKind::Hinge | JointKind::DoublePin | JointKind::SwivelHinge) {
                let mut src = s.pin_source.unwrap_or(st.pin_source);
                ui.horizontal(|ui| {
                    ui.label("Pin");
                    for p in [crate::settings::PinSource::CraftRod, crate::settings::PinSource::Printed] {
                        if ui.selectable_value(&mut src, p, p.label()).changed() {
                            s.pin_source = Some(src);
                        }
                    }
                });
                let pins = if s.kind == JointKind::DoublePin { 2 } else { 1 };
                let text = match pin_width {
                    Some(w) => format!(
                        "{pins} × {} ≈ {:.1} mm long (joint {w:.1} mm wide − 2 × {:.2} mm seal caps − 0.15 mm end play; exact after building). Holes {:.2} mm.",
                        if src == crate::settings::PinSource::CraftRod { format!("{:.1} mm craft rod cut", st.rod_mm) } else { "printed pin".into() },
                        st.rod_length(w), st.seal_mm, st.hole_mm
                    ),
                    None => "Rod / pin length is measured when the joint is built.".into(),
                };
                ui.label(RichText::new(text).size(11.5).color(Color32::from_gray(170)));
            }
            // insertion depth: mm and % of the host part's thickness along the joint axis (default 1/5)
            let mut depth = s.effective_depth();
            ui.horizontal(|ui| {
                ui.label("Insertion depth");
                if ui.add(egui::DragValue::new(&mut depth).range(1.0..=30.0).speed(0.05).fixed_decimals(2).suffix(" mm")).changed() {
                    s.depth = depth;
                }
                for (txt, step) in [("−0.1", -0.1f32), ("+0.1", 0.1)] {
                    if ui.small_button(txt).clicked() {
                        s.depth = (depth + step).max(1.0);
                    }
                }
            });
            if s.host_len > 0.0 {
                let mut pct = 100.0 * s.effective_depth() / s.host_len;
                ui.horizontal(|ui| {
                    if ui.add(egui::Slider::new(&mut pct, 5.0..=60.0).text("% of part thickness").suffix("%").fixed_decimals(0)).changed() {
                        s.depth = (pct / 100.0 * s.host_len).max(1.0);
                    }
                    if ui.small_button("1/5").on_hover_text("Back to the 1/5 (20%) rule").clicked() {
                        s.depth = anatomy::fifth_depth(s.host_len);
                    }
                });
                ui.label(RichText::new(format!("Host part is {:.1} mm thick along the joint axis; 1/5 = {:.2} mm", s.host_len, anatomy::fifth_depth(s.host_len))).size(11.5).color(Color32::from_gray(160)));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("🎯 Snap to Part Center").on_hover_text("Slices the body part at this joint, moves the pivot to the exact middle of that part's cross-section, re-sizes the joint and reports the width and wall").clicked() {
                    snap = true;
                }
                if ui.button("↕ Align to Limb Axis").on_hover_text("Points the joint along the body part's own long axis").clicked() {
                    align = true;
                }
                if ui.small_button("Flip direction").clicked() {
                    s.normal = scale(s.normal, -1.0);
                }
            });
            if let Some((d, wall)) = s.measured {
                let col = if wall >= min_wall { OK } else { BAD };
                ui.label(RichText::new(format!("Limb Ø {d:.1} mm · wall around the socket ≈ {wall:.2} mm (needs ≥ {min_wall:.1} mm)")).color(col));
            }
            let label = if s.parts.is_some() { "🛠 Build just this joint" } else { "✂ Cut & build just this joint" };
            if ui.button(label).clicked() {
                apply_one = true;
            }
        });
        // any hand edit locks the joint so a re-scan won't move it
        if (s.point, s.normal, s.hinge_deg, s.cut_offset) != before {
            s.locked = true;
            s.source = "hand-placed";
            s.verified = false;
        }
        if fit_now {
            if let Some(s) = self.suggestions.get_mut(i) {
                s.contain_override = false;
            }
            self.after_joint_edit(i);
            if self.containment_of(i).map(|c| c.ok(min_wall)).unwrap_or(false) {
                self.good(format!("{} now fits inside the figure", self.suggestions[i].name()));
            }
        }
        if align {
            self.align_selected(i);
        }
        if snap {
            self.snap_selected(i, clearance);
        }
        if apply_one {
            self.apply_one(i);
        }
    }

    /// Align to Limb Axis: the child part's main axis for a seam joint, else the part it sits in.
    pub fn align_selected(&mut self, i: usize) {
        let Some(model) = &self.model else { return };
        let s = &self.suggestions[i];
        let part = match &s.parts {
            Some((_, child)) => model.parts.iter().find(|p| &p.name == child),
            None => find_target(model, s.point, s.diameter.max(4.0)).map(|ti| &model.parts[ti]),
        };
        let Some(part) = part else {
            self.warn("The joint isn't on a body part. Move it onto a part first.");
            return;
        };
        let mut axis = anatomy::limb_axis_toward(part, s.point);
        if s.parts.is_none() && dot(axis, s.normal) < 0.0 {
            axis = scale(axis, -1.0);
        }
        let name = part.name.clone();
        let sm = &mut self.suggestions[i];
        let turned = dot(normalize(sm.normal), axis).clamp(-1.0, 1.0).acos().to_degrees();
        sm.normal = axis;
        sm.locked = true;
        sm.source = "hand-placed";
        self.good(format!("Aligned to the long axis of {name} (turned {turned:.1}°)"));
    }

    /// Slice the limb with the joint plane to centre the pivot, and measure the limb and walls.
    pub fn snap_selected(&mut self, i: usize, clearance: f32) {
        let Some(model) = &self.model else { return };
        let s = self.suggestions[i].clone();
        // a joint between two separated parts: centre it in those parts' own cross-sections
        if let Some((pa, pc)) = &s.parts {
            let (Some(parent), Some(child)) = (model.parts.iter().find(|p| &p.name == pa), model.parts.iter().find(|p| &p.name == pc)) else {
                self.warn(format!("The parts {pa} / {pc} are no longer in the model."));
                return;
            };
            let st = self.settings().clone();
            let fscale = fig_scale(model);
            let (parent, child) = (parent.clone(), child.clone());
            let sm = &mut self.suggestions[i];
            let moved = anatomy::fit_on_seam(&child, &parent, sm, st.min_wall, clearance, fscale);
            sm.locked = true;
            sm.source = "hand-placed";
            let (w, wall) = sm.measured.unwrap_or((0.0, 0.0));
            let msg = format!(
                "Centred in {} (moved {moved:.2} mm): part width {w:.1} mm, joint {:.2} mm, wall {wall:.2} mm, depth {:.2} mm = {:.0}% of {:.1} mm",
                pc, sm.diameter, sm.effective_depth(), 100.0 * sm.effective_depth() / sm.host_len.max(1e-3), sm.host_len
            );
            if wall < st.min_wall {
                self.warn(msg)
            } else {
                self.good(msg)
            }
            return;
        }
        let Some(ti) = find_target(model, s.point, s.diameter.max(4.0)) else {
            self.warn("The joint isn't inside a part. Move it onto the limb first.");
            return;
        };
        let fscale = fig_scale(model);
        let snapped = anatomy::snap_to_center(&model.parts[ti], s.point, s.normal, s.diameter);
        if let Some((c, _, _)) = snapped {
            if !crate::contain::stays_on_side(&s, c) {
                self.warn("This limb touches the body here (arms down, hands on the thighs, or a sleeve against the jacket), so centring would pull the joint into the body. It was left where it is: place it by hand, or split the arm from the body first.");
                return;
            }
        }
        match snapped {
            Some((c, narrow, wide)) => {
                let st = self.settings().clone();
                let moved = length(sub(c, s.point));
                let sm = &mut self.suggestions[i];
                sm.point = c;
                sm.measured = Some((narrow, 0.0));
                // size like Blender will: 50-65% of the local width, 5.5" caps, minimum wall
                let note = sm.resize_from_width(st.min_wall, clearance, fscale);
                let (d, wall) = (sm.diameter, sm.measured.map(|m| m.1).unwrap_or(0.0));
                sm.locked = true;
                sm.source = "hand-placed";
                let mut msg = format!("Centred in the limb (moved {moved:.2} mm): local width {narrow:.1}–{wide:.1} mm, joint {d:.2} mm, wall left {wall:.2} mm");
                if let Some(n) = note {
                    msg += &format!(" ({n})");
                }
                if wall < st.min_wall {
                    self.warn(msg);
                } else {
                    self.good(msg);
                }
            }
            None => self.warn("Couldn't measure the limb here: the joint plane doesn't cross a closed limb."),
        }
    }

    /// Cut and build only joint `i`.
    pub fn apply_one(&mut self, i: usize) {
        let mut one = self.suggestions[i].clone();
        one.enabled = true;
        let Some(model) = &self.model else { return };
        let plan = plan_cuts_and_joints(model, std::slice::from_ref(&one), self.settings(), self.rom_relief, &self.templates, &[]);
        if plan.built.is_empty() {
            self.warn("That joint's cut plane doesn't pass through a part.");
            return;
        }
        self.push_undo();
        for (b, kind) in &plan.kinds {
            self.joint_kinds.insert(b.clone(), *kind);
        }
        self.model = Some(plan.model);
        self.manifold = self.model.as_ref().map(|m| m.manifold_report());
        if self.blender_ready() {
            self.send_model_job("joints", json!({"joints": plan.joints, "prep_voxel_mm": self.joint_prep_mm}), "joints");
            self.info(format!("Cut made at {}; Blender is building the joint and clearing its range of motion…", one.name()));
        } else {
            self.warn("Cut made; building the joint needs Blender.");
        }
        self.suggestions.remove(i);
        self.sugg_sel = None;
    }

    /// Gizmo handles on the selected joint, and the swing-arc ghost (range of motion) for joints that bend.
    pub fn draw_joint_overlays(&self, p: &egui::Painter, view: &crate::render::View) {
        if !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) {
            return;
        }
        for (i, s) in self.suggestions.iter().enumerate() {
            let sel = self.sugg_sel == Some(i);
            if s.enabled && (s.has_rom() || s.has_rom2()) && (sel || self.swing_preview_all) {
                draw_swing_arc(p, view, s, sel);
            }
        }
        // the selection gizmo is drawn by draw_xform_overlays (Move / Rotate / Scale)
    }

    /// Add a hand-placed joint where the selected part meets its parent (or at the view centre).
    pub fn add_manual_joint(&mut self) {
        let Some(m) = &self.model else { return };
        let (point, normal) = match self.selected.and_then(|s| m.parts.get(s)) {
            Some(p) if p.parent.is_some() => (p.pivot, normalize(sub(p.centroid(), p.pivot))),
            Some(p) => (p.centroid(), [0.0, -1.0, 0.0]),
            None => (self.cam.target, [0.0, -1.0, 0.0]),
        };
        let mut s = anatomy::Suggestion::new(Region::Elbow, 0, point, normal, 5.0, "hand-placed");
        s.kind = JointKind::Peg;
        s.rom = [0.0, 0.0];
        s.rom2 = s.default_rom2();
        s.locked = true;
        self.suggestions.push(s);
        self.sugg_sel = Some(self.suggestions.len() - 1);
        if matches!(self.tab, Tab::Pics | Tab::Sculpt) {
            self.tab = Tab::Joints;
        }
        self.info("Added a hand-placed joint: drag its handles in the view, then 'Snap to limb centre'.");
    }
}

/// Models with at least this many triangles are scanned on a background thread.
pub const BACKGROUND_SCAN_TRIS: usize = 150_000;

/// Everything the anatomy scan needs, copied out of the app so it can run on another thread.
pub struct ScanInput {
    pub model: std::sync::Arc<Model>,
    pub prior: Vec<anatomy::Suggestion>,
    pub outfit: anatomy::OutfitPreset,
    pub pose: anatomy::PoseMode,
    pub canon_blend: bool,
    pub canon: crate::canon::CanonPreset,
    pub torso: crate::canon::TorsoSplit,
    pub min_wall: f32,
    pub clearance: f32,
    pub arch: anatomy::Architecture,
    pub restraint: anatomy::RestraintMode,
}

pub struct ScanOutput {
    pub fresh: Vec<anatomy::Suggestion>,
    pub n_locked: usize,
    pub pose: &'static str,
    pub canon_notes: Vec<String>,
    pub torso_notes: Vec<String>,
    pub guard_notes: Vec<String>,
    pub thin: Vec<String>,
    /// containment results per joint index, for the app's containment cache
    pub contain: Vec<(usize, u64, anatomy::Containment)>,
    /// notes for joints that were moved or shrunk to stay inside the figure
    pub contained: Vec<String>,
}

/// The anatomy scan itself (no UI). The per-joint sizing and containment checks are independent of
/// each other, so they run in parallel on every CPU core.
pub fn compute_scan(inp: &ScanInput) -> Result<ScanOutput, String> {
    use rayon::prelude::*;
    let model: &Model = &inp.model;
    // the offline Anatomical & Geometric Auto-Segmentation Engine (pinches + surface landmarks)
    let t = std::time::Instant::now();
    let base = anatomy::auto_detect_with_pose(model, inp.outfit, inp.pose)?;
    crate::app::time_log("scan: auto_detect", t);
    // locked (hand-placed) joints survive a re-scan; the scan only fills in the others
    let (mut fresh, n_locked) = merge_rescan(&inp.prior, base.suggestions);
    let (lo, hi) = model.bounds();
    // blend with the classical anatomy canon (da Vinci / Gray's Anatomy): joints that landed outside
    // their anatomical band are pulled towards it
    let canon_notes = if inp.canon_blend { crate::canon::blend(&mut fresh, lo, hi, inp.canon) } else { Vec::new() };
    // da Vinci Engine: torso policy (locked by default) and shoulder arm-socket planes
    let torso_notes = crate::canon::sync_torso_suggestions(&mut fresh, lo, hi, inp.canon, inp.torso);
    let guard_notes = crate::canon::guard_suggestions(&mut fresh, lo, hi, inp.canon, inp.torso);
    // left / right agreement: on a symmetric figure a pair whose two sides disagree a lot (one landed
    // near the middle of the body, say) is fixed by mirroring the side that sits out on its limb
    let mirrored = mirror_fix_pairs(&mut fresh, lo, hi);
    let mut canon_notes = canon_notes;
    canon_notes.extend(mirrored);
    // remember where the scan put each joint, for "Reset to auto-detect"
    for s in fresh.iter_mut().filter(|s| !s.locked) {
        s.auto = Some((s.point, s.normal, s.kind));
    }
    // size every new joint from the limb's own local width at that spot (across the limb axis)
    let t = std::time::Instant::now();
    let fs = fig_scale(model);
    let thin: Vec<String> = fresh
        .par_iter_mut()
        .filter(|s| !s.locked)
        .filter_map(|s| measure_and_size(model, s, inp.min_wall, inp.clearance, fs).map(|note| format!("{}: {note}", s.name())))
        .collect();
    crate::app::time_log("scan: sizing joints", t);
    // the character's joint architecture and movement ranges
    for s in fresh.iter_mut().filter(|s| !s.locked) {
        anatomy::apply_architecture(s, inp.arch, inp.restraint);
    }
    // keep every joint inside the figure's walls
    let t = std::time::Instant::now();
    let results: Vec<(usize, u64, anatomy::Containment, Option<String>)> = fresh
        .par_iter_mut()
        .enumerate()
        .filter(|(_, s)| s.enabled)
        .map(|(i, s)| {
            let (c, msg) = anatomy::contain_joint(model, s, inp.min_wall, inp.clearance, fs);
            (i, crate::xform::contain_key(s), c, msg)
        })
        .collect();
    crate::app::time_log("scan: containment", t);
    let mut contain = Vec::new();
    let mut contained = Vec::new();
    for (i, k, c, msg) in results {
        contain.push((i, k, c));
        contained.extend(msg);
    }
    Ok(ScanOutput { fresh, n_locked, pose: base.pose, canon_notes, torso_notes, guard_notes, thin, contain, contained })
}

/// Make left / right pairs agree. For each joint found on both sides (neither placed by hand), if
/// their distances from the centre line or their heights differ a lot, the side that sits further out
/// on its limb (the more plausible one) is mirrored onto the other. Returns a note per fixed pair.
pub fn mirror_fix_pairs(list: &mut [anatomy::Suggestion], lo: V3, hi: V3) -> Vec<String> {
    let h = (hi[1] - lo[1]).max(1e-3);
    let cx = (lo[0] + hi[0]) * 0.5;
    let mut notes = Vec::new();
    let n = list.len();
    for i in 0..n {
        if list[i].side != 1 || list[i].locked {
            continue;
        }
        let Some(j) = (0..n).find(|&j| list[j].region == list[i].region && list[j].side == -1 && !list[j].locked) else { continue };
        let (l, r) = (list[i].point, list[j].point);
        let (dl, dr) = (l[0] - cx, cx - r[0]);
        let off_x = (dl - dr).abs();
        let off_y = (l[1] - r[1]).abs();
        if off_x < 0.035 * h && off_y < 0.03 * h {
            continue;
        }
        // keep the one further out on its limb, mirror it across the centre line
        let (keep, fix) = if dl >= dr { (i, j) } else { (j, i) };
        let p = list[keep].point;
        let nrm = list[keep].normal;
        let (name_fix, name_keep) = (list[fix].name(), list[keep].name());
        list[fix].point = [2.0 * cx - p[0], p[1], p[2]];
        list[fix].normal = [-nrm[0], nrm[1], nrm[2]];
        list[fix].diameter = list[keep].diameter;
        list[fix].depth = list[keep].depth;
        notes.push(format!("{name_fix} mirrored from {name_keep}"));
    }
    notes
}

/// Re-scan merge: keep every locked (hand-placed) joint exactly as it is and only take the scanner's
/// suggestions for the spots that aren't locked. Returns the joints and how many were kept.
pub fn merge_rescan(old: &[anatomy::Suggestion], fresh: Vec<anatomy::Suggestion>) -> (Vec<anatomy::Suggestion>, usize) {
    let locked: Vec<anatomy::Suggestion> = old.iter().filter(|s| s.locked).cloned().collect();
    let n = locked.len();
    let mut out: Vec<anatomy::Suggestion> = fresh.into_iter().filter(|s| !locked.iter().any(|l| l.region == s.region && l.side == s.side)).collect();
    out.extend(locked);
    out.sort_by_key(|s| (s.region.order(), -s.side));
    (out, n)
}

/// Figure height relative to a 5.5-inch (140 mm) figure, for scaling the joint size caps.
pub fn fig_scale(model: &Model) -> f32 {
    let (lo, hi) = model.bounds();
    ((hi[1] - lo[1]) / FIGURE_HEIGHT_MM).clamp(0.3, 3.0)
}

/// Measure the limb's local width across the joint (perpendicular to its axis) and size the joint
/// from it (50-65% of the width, 5.5-inch caps, minimum wall). Returns a note for thin spots.
pub fn measure_and_size(model: &Model, s: &mut anatomy::Suggestion, min_wall: f32, clearance: f32, fig_scale: f32) -> Option<String> {
    // one pass over the part's triangles per joint, so even heavy meshes are measured
    let ti = find_target(model, s.point, s.diameter.max(4.0))?;
    let part = &model.parts[ti];
    let (mut narrow, _) = anatomy::measure_width(part, s.point, s.normal, s.diameter)?;
    // recessed joints are sized where they sit: the shoulder disc inside the deltoid cap, a ball at its
    // centre (the skull base for the neck); the cut face only has to pass the stem
    let inner = if s.region == anatomy::Region::Shoulder {
        Some(add(s.point, scale(normalize(s.normal), 0.5 * s.effective_depth())))
    } else if s.kind == JointKind::Ball {
        Some(s.pivot())
    } else {
        None
    };
    if let Some(inner) = inner {
        if let Some((w, _)) = anatomy::measure_width(part, inner, s.normal, s.diameter) {
            if w < 3.0 * narrow {
                narrow = narrow.max(w);
            }
        }
    }
    s.measured = Some((narrow, 0.0));
    s.resize_from_width(min_wall, clearance, fig_scale)
}

/// The visible part the point sits in (closest centre among parts whose box holds it).
pub fn find_target(model: &Model, pt: V3, pad: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, part) in model.parts.iter().enumerate() {
        if !part.visible || part.tris.is_empty() {
            continue;
        }
        let (lo, hi) = part.bounds();
        if (0..3).all(|k| pt[k] >= lo[k] - pad * 0.5 && pt[k] <= hi[k] + pad * 0.5) {
            // prefer the part whose surface is nearest the point
            use rayon::prelude::*;
            let d = part.positions.par_iter().map(|p| length(sub(*p, pt))).reduce(|| f32::MAX, f32::min);
            if best.map(|b| d < b.1).unwrap_or(true) {
                best = Some((i, d));
            }
        }
    }
    best.map(|b| b.0)
}


impl App {
    /// The cutaway plane, if the section view is on: through the chosen joint (or the model centre).
    pub fn section_plane(&self) -> Option<(V3, V3)> {
        if !self.section_on || !matches!(self.tab, Tab::Joints | Tab::Test) {
            return None;
        }
        let m = self.model.as_ref()?;
        let (lo, hi) = m.bounds();
        let c = self.section_center.unwrap_or(scale(add(lo, hi), 0.5));
        let n = match self.section_axis {
            0 => [1.0, 0.0, 0.0],
            1 => [0.0, 0.0, 1.0],
            _ => [0.0, 1.0, 0.0],
        };
        Some((add(c, scale(n, self.section_offset)), n))
    }

    /// X-ray / cutaway section controls for checking peg-to-socket gaps, walls and pin lines.
    pub fn section_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "🔎 Fit check: X-ray & cutaway");
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.section_on, "Cutaway section view");
            if ui.selectable_label(self.shading == crate::render::Shading::XRay, "X-Ray").clicked() {
                self.shading = if self.shading == crate::render::Shading::XRay { crate::render::Shading::Solid } else { crate::render::Shading::XRay };
            }
        });
        if !self.section_on {
            ui.label(RichText::new("Slice the figure open to see the gap around each peg, the wall thickness and the pin line.").size(12.0).color(Color32::from_gray(150)));
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Cut");
            ui.selectable_value(&mut self.section_axis, 0, "Side (X)");
            ui.selectable_value(&mut self.section_axis, 1, "Front");
            ui.selectable_value(&mut self.section_axis, 2, "Top");
        });
        ui.add(egui::Slider::new(&mut self.section_offset, -40.0..=40.0).text("Move").suffix(" mm"));
        ui.horizontal(|ui| {
            let sel = self.selected.and_then(|s| self.model.as_ref().and_then(|m| m.parts.get(s)).map(|p| p.pivot));
            if ui.add_enabled(sel.is_some(), egui::Button::new("Through selected joint")).clicked() {
                self.section_center = sel;
                self.section_offset = 0.0;
            }
            if ui.button("Model centre").clicked() {
                self.section_center = None;
                self.section_offset = 0.0;
            }
        });
        ui.label(RichText::new("Red = inside surfaces of sockets, cups and pockets. The dark band between peg and socket is the clearance gap.").size(12.0).color(Color32::from_gray(160)));
    }
}

pub struct Plan {
    pub model: Model,
    pub built: Vec<String>,
    pub skipped: Vec<String>,
    pub kinds: Vec<(String, JointKind)>,
    pub joints: Vec<serde_json::Value>,
}

/// Make every enabled cut (body outwards) and list the joints Blender should build.
pub fn plan_cuts_and_joints(model: &Model, suggestions: &[anatomy::Suggestion], st: &crate::settings::PrintSettings, rom_relief: bool, templates: &[crate::templates::TemplateManifest], manual: &[crate::xform::CutPlane]) -> Plan {
    let mut model = model.clone();
    let mut order: Vec<&anatomy::Suggestion> = suggestions.iter().filter(|s| s.enabled).collect();
    order.sort_by_key(|s| (s.region.order(), -s.side));
    let (lo, hi) = model.bounds();
    let reach = (0.03 * (hi[1] - lo[1])).clamp(2.0, 8.0);
    let fscale = ((hi[1] - lo[1]) / FIGURE_HEIGHT_MM).clamp(0.3, 3.0);
    let mut plan = Plan { model: Model::default(), built: Vec::new(), skipped: Vec::new(), kinds: Vec::new(), joints: Vec::new() };
    for s in order {
        // its cut line was deleted (joint kept unlinked): it can only join parts that are already separate
        if s.cut_removed && s.parts.is_none() {
            plan.skipped.push(format!("{} (its cut line was removed)", s.name()));
            continue;
        }
        // the cut is worked out from the joint itself: its pivot point and direction (plus any manual offset)
        let (cp, cn) = s.cut_plane();
        let (ti, ci) = if let Some((pa, pc)) = &s.parts {
            // separate-first: the parts already exist, so the joint just links them (no new cut)
            match (model.parts.iter().position(|p| &p.name == pa), model.parts.iter().position(|p| &p.name == pc)) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    plan.skipped.push(s.name());
                    continue;
                }
            }
        } else {
            let cut_r = if s.cut_reach > 0.0 { s.cut_reach } else { reach.max(s.diameter * 0.8) };
            let Some(ti) = find_target(&model, cp, reach.max(s.diameter)) else {
                plan.skipped.push(s.name());
                continue;
            };
            let Some(ci) = cut_into(&mut model, ti, cp, cn, cut_r) else {
                plan.skipped.push(s.name());
                continue;
            };
            let base = model.parts[ti].name.split(" (").next().unwrap_or("part").to_string();
            model.parts[ci].name = format!("{} ({})", s.name().replace('/', "-"), base);
            (ti, ci)
        };
        // tolerance offset for the sockets: the profile's hinge or swivel gap, held inside the material's
        // range (Resin 0.15-0.30 mm, Filament 0.25-0.45 mm)
        let (c_lo, c_hi) = (st.clearance_min.min(st.clearance_max), st.clearance_max.max(st.clearance_min));
        // ball sockets: the middle of the material's range (resin ~0.23 mm, filament 0.35 mm), never under 0.20
        let clearance = if s.kind == JointKind::Ball {
            ((c_lo + c_hi) * 0.5).max(0.20).min(c_hi)
        } else {
            (if s.kind.is_hinge() || s.kind == JointKind::TBar { st.hinge } else { st.swivel }).clamp(c_lo, c_hi)
        };
        let barbell = s.kind == JointKind::Ball && s.source.contains("barbell");
        plan.kinds.push((model.parts[ci].name.clone(), s.kind));
        plan.built.push(s.name());
        plan.joints.push(json!({
            "label": s.name(),
            // a double-jointed clevis kneecap is a double-pin knee round an armoured patella block
            "kind": if barbell { "barbell" } else if anatomy::kneecap_active(s) == anatomy::KneecapStyle::DoubleClevis { JointKind::DoublePin.bridge_name() } else { s.kind.bridge_name() },
            "part_a": model.parts[ti].name.replace(' ', "_"),
            "part_b": model.parts[ci].name.replace(' ', "_"),
            // (a shoulder's disc sits where the containment check put it, which may be inside the
            // body from its cut on the arm seam)
            "point": crate::blender::to_blender(if s.linked && s.region != anatomy::Region::Shoulder { cp } else { s.point }),
            "normal": crate::blender::to_blender(s.normal),
            "hinge_axis": crate::blender::to_blender(s.hinge_axis()),
            "rom": if rom_relief && s.has_rom() { json!(s.rom) } else { json!(null) },
            "rom2": if rom_relief && s.has_rom2() { json!(s.rom2) } else { json!(null) },
            "clearance_range": [c_lo, c_hi],
            "diameter_mm": s.diameter,
            "length_mm": s.effective_depth(),
            "size_rule": s.size_rule_json(fscale),
            "clearance_mm": clearance,
            "pin_mm": st.pin_hole,
            "min_wall_mm": st.min_wall,
            "auto_size": true,
            // a locked (hand-placed) joint keeps its exact position, and so does a joint between separated
            // parts (already centred in the narrower part's own cross-section); otherwise Blender centres
            // it on the cut face
            // a shoulder placed by the containment check (inwards and down) keeps that spot in Blender
            "recenter": !s.locked && s.parts.is_none() && !(s.region == anatomy::Region::Shoulder && !s.contain_override),
            "hollow_bore": true,
            // separate-first: depth is 1/5 of the host part's thickness along the joint axis, and the two
            // parts are trimmed where they overlap at the seam before the joint is built
            "depth_exact": s.parts.is_some(),
            "host_len_mm": s.host_len,
            "trim_seam": s.parts.is_some(),
            // anatomical hard stops: Blender builds a physical stop where the limb would swing past its range
            "hard_stop": rom_relief && s.hard_stop && (s.has_rom() || s.has_rom2()),
            "rom3": if s.rom3[1] - s.rom3[0] > 0.5 { json!(s.rom3) } else { json!(null) },
            "kneecap": anatomy::kneecap_active(s).key(),
            // Hero Hack pop-in sockets: chamfered entry lip (flex relief), resin 0.25 / filament 0.375 mm
            "entry_chamfer_mm": if s.snap_fit { anatomy::entry_chamfer(if st.min_wall < 1.75 { crate::settings::Material::Resin } else { crate::settings::Material::Filament }) } else { 0.0 },
        }));
        // Blender re-checks containment against the real parts before building (unless overridden)
        {
            let j = plan.joints.last_mut().unwrap();
            j["contain"] = json!({ "min_wall_mm": st.min_wall, "override": s.contain_override });
        }
        // garment-preserving recess: keep the collar / cuff / robe / boot-top rim whole on its shell
        if s.garment_depth > 0.0 {
            let j = plan.joints.last_mut().unwrap();
            j["garment"] = json!({
                "depth_mm": s.garment_depth,
                "core_d_mm": s.garment_core_d(st.min_wall, clearance),
                "keep_on": if s.garment_on_child { "child" } else { "parent" },
            });
        }
        // pinned hinges: craft rod (snug hole, seal-cap counterbores, cut-length) or printed pins
        if matches!(s.kind, JointKind::Hinge | JointKind::DoublePin | JointKind::SwivelHinge) {
            let src = s.pin_source.unwrap_or(st.pin_source);
            let j = plan.joints.last_mut().unwrap();
            j["pin"] = json!({
                "source": src.bridge(),
                "rod_mm": st.rod_mm,
                "hole_mm": st.hole_mm,
                "seal_mm": st.seal_mm,
                "counterbore_mm": st.counterbore_mm,
                "print_clear_mm": st.pin_print_clear,
            });
        }
        // a custom joint from My Templates replaces the built-in shape
        if let Some(t) = s.template.as_ref().and_then(|id| templates.iter().find(|t| &t.id == id)) {
            let j = plan.joints.last_mut().unwrap();
            j["kind"] = json!("custom");
            j["template"] = t.bridge_json(if s.template_exact { "exact" } else { "auto" });
            j["label"] = json!(format!("{} ({})", s.name(), t.name));
        }
    }
    // pending extra cut planes (cuts only, no joint)
    for c in manual.iter().filter(|c| c.enabled) {
        let Some(ti) = find_target(&model, c.point, c.reach) else {
            plan.skipped.push(c.name.clone());
            continue;
        };
        match cut_into(&mut model, ti, c.point, c.normal, c.reach) {
            Some(ci) => {
                let base = model.parts[ti].name.split(" (").next().unwrap_or("part").to_string();
                model.parts[ci].name = format!("{} ({})", c.name, base);
                plan.built.push(c.name.clone());
            }
            None => plan.skipped.push(c.name.clone()),
        }
    }
    plan.model = model;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cuts the one-piece test figure exactly like 'Apply All' and writes the mesh and
    /// joint list to the temp folder, so the Blender joint engine can be tested on real cut faces.
    #[test]
    fn plan_on_one_piece_figure() {
        let mut fig = mesh::test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let scan = anatomy::scan_geometric(&fig).unwrap();
        let plan = plan_cuts_and_joints(&fig, &scan.suggestions, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert!(plan.built.len() >= 16, "built {:?} skipped {:?}", plan.built, plan.skipped);
        assert!(plan.model.manifold_report().is_watertight());
        let dir = std::env::temp_dir().join("ac_joint_test");
        std::fs::create_dir_all(&dir).unwrap();
        mesh::save_obj(&plan.model, &dir.join("figure.obj"), false).unwrap();
        std::fs::write(dir.join("joints.json"), serde_json::to_string_pretty(&plan.joints).unwrap()).unwrap();
    }

    #[test]
    fn plan_sends_bend_and_twist_ranges_and_material_gaps() {
        let fig = one_piece();
        let sugg = anatomy::scan_geometric(&fig).unwrap().suggestions;
        for (st, lo, hi) in [(crate::settings::PrintSettings::resin(), 0.15, 0.30), (crate::settings::PrintSettings::filament(), 0.25, 0.45)] {
            let mut st = st;
            st.hinge = 0.9; // an out-of-range profile value is held inside the material's range
            let plan = plan_cuts_and_joints(&fig, &sugg, &st, true, &[], &[]);
            let j = |label: &str| plan.joints.iter().find(|j| j["label"] == label).cloned().unwrap_or_else(|| panic!("{label}"));
            for j in &plan.joints {
                let c = j["clearance_mm"].as_f64().unwrap() as f32;
                assert!(c >= lo - 1e-4 && c <= hi + 1e-4, "{} gap {c}", j["label"]);
                assert_eq!(j["clearance_range"][1].as_f64().unwrap() as f32, hi);
            }
            // elbows bend only; biceps twist; shoulders bend and twist; the neck bends and swings sideways
            assert!(j("Elbow L")["rom"].is_array() && j("Elbow L")["rom2"].is_null());
            assert!(j("Bicep L")["rom"].is_null() && j("Bicep L")["rom2"].is_null());
            assert!(j("Waist / Pelvis")["rom"].is_null() && j("Waist / Pelvis")["rom2"][1].as_f64().unwrap() >= 30.0);
            assert!(j("Shoulder L")["rom"].is_array() && j("Shoulder L")["rom2"].is_array());
            assert!(j("Neck / Head")["rom"].is_array() && j("Neck / Head")["rom2"].is_array());
            assert!(j("Hip / Pelvis L")["rom2"].is_array());
        }
        // turning relief off sends no ranges at all
        let plan = plan_cuts_and_joints(&fig, &sugg, &crate::settings::PrintSettings::resin(), false, &[], &[]);
        assert!(plan.joints.iter().all(|j| j["rom"].is_null() && j["rom2"].is_null()));
        // mirroring flips a twist range but keeps a hip spread measured outward
        let mut l = sugg.iter().find(|s| s.name() == "Bicep L").unwrap().clone();
        l.rom2 = [-30.0, 120.0];
        let mut r = sugg.iter().find(|s| s.name() == "Bicep R").unwrap().clone();
        crate::xform::mirror_joint(&l, &mut r);
        assert_eq!(r.rom2, [-120.0, 30.0]);
        let hl = sugg.iter().find(|s| s.name() == "Hip / Pelvis L").unwrap().clone();
        let mut hr = sugg.iter().find(|s| s.name() == "Hip / Pelvis R").unwrap().clone();
        crate::xform::mirror_joint(&hl, &mut hr);
        assert_eq!(hr.rom2, hl.rom2);
        // the spread axis swings each leg away from the centre line
        for h in [&hl, &hr] {
            let (axis, twist) = h.rom2_axis();
            let moved = rotate_axis(normalize(h.normal), axis, 20f32.to_radians());
            assert!(!twist && (moved[0] - h.normal[0]) * h.side as f32 > 0.0, "{} {moved:?}", h.name());
        }
    }

    #[test]
    fn snap_to_limb_centre_centres_and_measures() {
        // an 8 mm-wide upright limb, joint placed 1.6 mm off-centre
        let limb = mesh::make_cylinder([10.0, 0.0, 5.0], [10.0, 40.0, 5.0], 4.0, 4.0, 64);
        let (c, narrow, wide) = anatomy::snap_to_center(&limb, [11.6, 20.0, 5.0], [0.0, -1.0, 0.0], 5.0).expect("snap");
        assert!(length(sub(c, [10.0, 20.0, 5.0])) < 0.08, "centre {c:?}");
        assert!((narrow - 8.0).abs() < 0.1 && (wide - 8.0).abs() < 0.1, "width {narrow} {wide}");
        // also works when the joint starts just outside the limb
        let (c2, _, _) = anatomy::snap_to_center(&limb, [14.5, 20.0, 5.0], [0.0, -1.0, 0.0], 5.0).expect("snap from outside");
        assert!(length(sub(c2, [10.0, 20.0, 5.0])) < 0.08, "centre {c2:?}");
    }

    #[test]
    fn gizmo_axis_drag_moves_along_that_axis_only() {
        let cam = crate::render::Camera { yaw: 0.0, pitch: 0.0, distance: 200.0, target: [0.0, 0.0, 0.0], fov_deg: 38.0 };
        let view = cam.view(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)));
        // camera looks along -Z, so screen-right is +X: a 50 px drag to the right along the X handle
        let p = crate::xform::drag_along_axis(&view, [1.0, 2.0, 3.0], [1.0, 0.0, 0.0], egui::vec2(50.0, 0.0));
        assert!(p[0] > 1.0 && (p[1] - 2.0).abs() < 1e-5 && (p[2] - 3.0).abs() < 1e-5, "{p:?}");
        // dragging straight up doesn't move it along X
        let q = crate::xform::drag_along_axis(&view, [1.0, 2.0, 3.0], [1.0, 0.0, 0.0], egui::vec2(0.0, -50.0));
        assert!((q[0] - 1.0).abs() < 1e-4);
        // the Y handle follows an upward drag (screen y goes down)
        let r = crate::xform::drag_along_axis(&view, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], egui::vec2(0.0, -50.0));
        assert!(r[1] > 2.0);
    }

    #[test]
    fn hinge_axis_and_cut_follow_the_joint() {
        let mut s = anatomy::Suggestion::new(Region::Elbow, 1, [22.0, 84.0, 0.0], [0.0, -1.0, 0.0], 5.0, "test");
        let a = s.hinge_axis();
        assert!(dot(a, s.normal).abs() < 1e-5 && (length(a) - 1.0).abs() < 1e-5);
        s.hinge_deg = 90.0;
        assert!(dot(s.hinge_axis(), a).abs() < 1e-4, "spinning 90 degrees turns the axis");
        // elbow default range bends one way only
        assert!(s.rom[0] < -90.0 && s.rom[1] <= 10.0 && s.has_rom());
        // the cut comes straight from the joint pivot and direction, with the manual offset applied
        s.cut_offset = 2.0;
        assert!(length(sub(s.cut_point(), [22.0, 82.0, 0.0])) < 1e-5);
        // swivels never get a bend range
        let peg = anatomy::Suggestion::new(Region::Bicep, 1, [21.0, 96.0, 0.0], [0.0, -1.0, 0.0], 5.0, "test");
        assert!(!peg.has_rom());
    }

    fn one_piece() -> Model {
        let mut fig = mesh::test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        fig
    }

    #[test]
    fn joint_sizes_follow_local_width_and_5_5_inch_caps() {
        let fig = one_piece();
        let st = crate::settings::PrintSettings::resin();
        let mut sugg = anatomy::scan_geometric(&fig).unwrap().suggestions;
        for s in sugg.iter_mut() {
            measure_and_size(&fig, s, st.min_wall, st.swivel, fig_scale(&fig));
            let (w, wall) = s.measured.expect("measured");
            let (lo, hi) = s.region.size_cap();
            let wall_limited = (s.diameter - (w - 2.0 * (st.min_wall + st.swivel)).max(2.0)).abs() < 1e-3;
            assert!(s.diameter <= hi + 1e-3, "{} {:.2} mm > cap {hi}", s.name(), s.diameter);
            assert!(s.diameter >= lo - 1e-3 || wall_limited, "{} {:.2} mm < cap {lo} without a wall reason (limb {w:.1})", s.name(), s.diameter);
            assert!(wall >= st.min_wall - 1e-3 || s.diameter <= 2.0 + 1e-3, "{} wall {wall:.2}", s.name());
            // never more than 65% of the local width unless the 5.5" minimum asks for it
            assert!(s.diameter <= 0.65 * w + 1e-3 || s.diameter <= lo + 1e-3, "{} {:.2} mm in a {w:.1} mm limb", s.name(), s.diameter);
            println!("{:<16} limb {:5.1} mm  joint {:4.2} mm  wall {:4.2} mm  cap {lo}-{hi}", s.name(), w, s.diameter, wall);
        }
        // a 5.5" figure's wrists are small and its hips big
        let d = |name: &str| sugg.iter().find(|s| s.name() == name).unwrap().diameter;
        assert!(d("Wrist L") <= 4.5 && d("Elbow L") >= d("Wrist L") && d("Bicep L") >= 4.0);
    }

    #[test]
    fn hand_adjustments_survive_a_rescan() {
        let fig = one_piece();
        let mut sugg = anatomy::scan_geometric(&fig).unwrap().suggestions;
        let i = sugg.iter().position(|s| s.name() == "Knee L").unwrap();
        sugg[i].point[1] += 1.25;
        sugg[i].size_exact = true;
        sugg[i].diameter = 5.25;
        sugg[i].scale_mult = 1.2;
        sugg[i].locked = true;
        let kept = sugg[i].clone();
        let (merged, n) = merge_rescan(&sugg, anatomy::scan_geometric(&fig).unwrap().suggestions);
        assert_eq!(n, 1);
        let k = merged.iter().find(|s| s.name() == "Knee L").unwrap();
        assert_eq!(k.point, kept.point);
        assert!(k.size_exact && (k.diameter - 5.25).abs() < 1e-6 && (k.scale_mult - 1.2).abs() < 1e-6);
        assert_eq!(merged.iter().filter(|s| s.name() == "Knee L").count(), 1);
        assert_eq!(merged.len(), sugg.len());
    }

    #[test]
    fn center_in_limb_lands_inside_the_cross_section() {
        let fig = one_piece();
        let st = crate::settings::PrintSettings::resin();
        let mut sugg = anatomy::scan_geometric(&fig).unwrap().suggestions;
        let s = sugg.iter_mut().find(|s| s.name() == "Knee L").unwrap();
        s.point[0] += 1.5; // knocked off-centre
        s.point[2] -= 1.0;
        let ti = find_target(&fig, s.point, 4.0).unwrap();
        let (c, narrow, _) = anatomy::snap_to_center(&fig.parts[ti], s.point, s.normal, s.diameter).unwrap();
        // the shin is centred on x = 6.5, z = 0 in the test figure
        assert!((c[0] - 6.5).abs() < 0.15 && c[2].abs() < 0.15, "centre {c:?}");
        assert!(crate::app::point_inside(&fig.parts[ti].positions, &fig.parts[ti].tris, c));
        s.point = c;
        s.measured = Some((narrow, 0.0));
        s.resize_from_width(st.min_wall, st.swivel, 1.0);
        let wall = s.measured.unwrap().1;
        assert!(wall >= st.min_wall - 1e-3, "wall {wall}");
    }
}
