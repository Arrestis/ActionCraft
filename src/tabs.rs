//! The five guided workflow tabs:
//! 1. Pics to 3D → 2. Sculpt & Fix → 3. Cut → 4. Add Joints → 5. Test & Export

use crate::app::*;
use crate::mesh::{self, *};
use crate::settings::*;
use crate::ui::{big_button, mm, section, wide_button};
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use serde_json::json;

impl App {
    pub fn tab_pics(&mut self, ui: &mut egui::Ui) {
        section(ui, "1 · Pics to 3D — reference pictures");
        ui.label("Add up to four pictures of your character. A plain background and a straight-on view work best.");
        let names = ["Front", "Side", "Back", "Head detail"];
        egui::Grid::new("photos").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
            for i in 0..4 {
                let size = Vec2::new(148.0, 118.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let hovered = resp.hovered();
                let p = ui.painter();
                p.rect_filled(rect, 8.0, Color32::from_rgb(40, 44, 52));
                p.rect_stroke(rect, 8.0, egui::Stroke::new(1.0_f32, if hovered { ACCENT } else { Color32::from_gray(80) }), egui::StrokeKind::Inside);
                if let Some(photo) = &self.photos[i] {
                    let ts = photo.tex.size_vec2();
                    let k = ((size.x - 8.0) / ts.x).min((size.y - 26.0) / ts.y);
                    let img = egui::Rect::from_center_size(rect.center() - egui::vec2(0.0, 8.0), ts * k);
                    p.image(photo.tex.id(), img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    p.text(rect.center() - egui::vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(30.0), Color32::from_gray(140));
                }
                p.text(rect.center_bottom() - egui::vec2(0.0, 11.0), egui::Align2::CENTER_CENTER, names[i], egui::FontId::proportional(13.0), Color32::from_gray(210));
                if resp.on_hover_text("Click to choose a picture").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                        match image::open(&path) {
                            Ok(img) => {
                                // full resolution (never downscaled or recompressed; the AI reads the file itself)
                                let (tex, _, _) = crate::references::full_res_texture(ui.ctx(), &format!("photo{i}"), &img);
                                self.photos[i] = Some(Photo { tex, path: path.clone() });
                                self.good(format!("{} picture added: {}", names[i], path.display()));
                            }
                            Err(e) => self.warn(format!("Could not open picture: {e}")),
                        }
                    }
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        section(ui, "AI 3D generator");
        self.gpu_panel(ui);
        match &self.vram {
            Some(v) => {
                ui.label(format!("Graphics card: {v}"));
            }
            None if self.sys_rx.is_some() => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking this PC…");
                });
            }
            None => {
                ui.label(RichText::new("No NVIDIA graphics card found: pick a light agent or a cloud generator.").color(WARN));
            }
        }
        for g in Generator::ALL {
            ui.radio_value(&mut self.generator, g, g.label());
        }
        if self.generator == Generator::Brain {
            let dir = self.brain_dir();
            let spec = crate::brain::agent(self.brain_agent);
            let name = spec.map(|a| a.name).unwrap_or("?");
            let installed = crate::brain::is_installed(&dir, self.brain_agent);
            ui.horizontal(|ui| {
                ui.label("Agent:");
                ui.label(RichText::new(name).strong());
                if installed {
                    ui.label(RichText::new("✔ ready").color(OK));
                } else {
                    ui.label(RichText::new("not yet").color(WARN));
                }
            });
            if spec.map(|s| s.multiview).unwrap_or(false) {
                ui.label(RichText::new("Uses your Front, Side and Back pictures together.").size(12.0).color(Color32::from_gray(160)));
            }
            if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("💡 Open AI Brain (download free agents)")).clicked() {
                self.brain_open = true;
            }
            if let Some(task) = &self.brain_task {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(task.step.2.clone()).color(WARN));
                });
            }
        } else if self.generator == Generator::Comfy {
            ui.horizontal(|ui| {
                ui.label("Endpoint");
                if ui.add(egui::TextEdit::singleline(&mut self.config.comfy_url).hint_text("http://127.0.0.1:8188")).lost_focus() {
                    self.save_config();
                }
            });
        } else if let Some(k) = self.generator.cloud_slot() {
            ui.horizontal(|ui| {
                ui.label("Account key");
                if ui.add(egui::TextEdit::singleline(&mut self.config.cloud_tokens[k]).password(true)).lost_focus() {
                    self.save_config();
                }
            });
            ui.label(RichText::new("Saved on this computer only.").size(11.5).color(Color32::from_gray(140)));
        }
        let has_photo = self.photos.iter().any(|p| p.is_some());
        let make = ui.add_enabled(has_photo && self.brain_task.is_none(), egui::Button::new(RichText::new("✨ Make 3D model from pictures").strong()).min_size(egui::vec2(ui.available_width(), 30.0)));
        if make.on_disabled_hover_text("Add at least one picture first").clicked() {
            if self.generator == Generator::Brain {
                self.make_from_pictures();
                return;
            }
            self.warn(format!("Sending pictures to {} isn't connected in this version yet. Run the generator, then use 'Import generated model' below.", self.generator.label()));
        }
        section(ui, "Clean up the generated model");
        ui.checkbox(&mut self.fix_on_import, "Fix holes and loose bits when importing (off: keep the file exactly as it is)").on_hover_text("Off by default: imports keep 100% of the original vertices and faces. Remeshing or fixing only happens when you ask for it.");
        ui.label(RichText::new("Every import is scaled to 140 mm (5.5 in) tall and checked for holes.").size(12.5));
        if big_button(ui, "📥 Import generated model…").clicked() {
            self.import_dialog();
        }
        ui.horizontal(|ui| {
            ui.label("Remesh detail");
            ui.add(egui::Slider::new(&mut self.voxel_mm, 0.15..=1.5).suffix(" mm").logarithmic(true));
        });
        self.remesh_readout(ui);
        if wide_button(ui, self.blender_ready(), "Make watertight (Blender remesh)") {
            self.remesh_before = self.model.as_ref().map(|m| m.tri_count());
            self.send_model_job("remesh", json!({"voxel_mm": self.voxel_mm}), "remesh");
            self.info("Blender is remeshing…");
        }
    }

    pub fn tab_sculpt(&mut self, ui: &mut egui::Ui) {
        // first thing on the step: Body Symmetry runs before the cut points are measured and cut
        self.pipeline_processing_ui(ui);
        section(ui, "2 · Sculpt & Fix — scale & stand upright");
        ui.label(RichText::new("Make the figure 5.5 in (140 mm) tall and stand it flat on the ground before separating it into parts.").size(12.0).color(Color32::from_gray(160)));
        self.transform_ui(ui);
        ui.separator();
        section(ui, "Sculpt brushes");
        let label = if self.brush_on { "🖐 Stop sculpting (back to orbit)" } else { "✏ Start sculpting" };
        if big_button(ui, label).clicked() {
            self.brush_on = !self.brush_on;
        }
        ui.horizontal_wrapped(|ui| {
            for b in [Brush::Clay, Brush::Inflate, Brush::Smooth, Brush::Flatten, Brush::Scrape, Brush::Pinch, Brush::Crease, Brush::Grab, Brush::PushPull] {
                if ui.selectable_label(self.brush == b, b.label()).clicked() {
                    self.brush = b;
                    self.brush_on = true;
                }
            }
        });
        ui.add(egui::Slider::new(&mut self.radius, 1.0..=30.0).text("Radius").suffix(" mm"));
        ui.add(egui::Slider::new(&mut self.strength, 0.05..=1.0).text("Strength"));
        ui.checkbox(&mut self.invert, "Invert (pull out / dig in)");
        ui.checkbox(&mut self.symmetry, "X-axis symmetry (left ↔ right)");
        self.sculpt_extras_ui(ui);
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.history.undo.is_empty(), egui::Button::new("↶ Undo")).on_hover_text("Ctrl+Z").clicked() {
                self.do_undo();
            }
            if ui.add_enabled(!self.history.redo.is_empty(), egui::Button::new("↷ Redo")).on_hover_text("Ctrl+Y").clicked() {
                self.do_redo();
            }
            ui.label(RichText::new(format!("{} undo · {} redo", self.history.undo.len(), self.history.redo.len())).color(Color32::from_gray(140)));
        });
        ui.checkbox(&mut self.smooth_shading, "Smooth shading in the view");
        self.pose_ui(ui);
        ui.label(RichText::new("Tip: simple parts sculpt better after 'Add detail'.").size(12.0).color(Color32::from_gray(150)));
        if ui.button("➕ Add detail (selected part, or all)").clicked() {
            self.push_undo();
            let sel = self.selected;
            if let Some(m) = self.model.as_mut() {
                for (i, p) in m.parts.iter_mut().enumerate() {
                    if sel.map(|s| s == i).unwrap_or(true) && p.tris.len() < 400_000 {
                        p.smooth_subdivide();
                    }
                }
            }
            self.manifold = self.model.as_ref().map(|m| m.manifold_report());
            self.good("Added detail: each triangle split into four, curved areas rounded, sharp edges kept");
        }
        section(ui, "Remesh & repair (Blender)");
        ui.horizontal(|ui| {
            ui.label("Remesh / detail resolution");
        });
        ui.add(egui::Slider::new(&mut self.voxel_mm, 0.1..=1.5).suffix(" mm voxels").logarithmic(true));
        ui.label(RichText::new(format!("Smaller = finer detail. At {:.2} mm a 140 mm figure gets roughly {} k triangles.", self.voxel_mm, estimate_tris_k(self.voxel_mm))).size(11.5).color(Color32::from_gray(150)));
        ui.checkbox(&mut self.remesh_preserve, "Preserve sculpt detail (project back onto the original surface)");
        let ready = self.blender_ready();
        let parts: Vec<String> = match (self.selected, &self.model) {
            (Some(s), Some(m)) => vec![m.parts[s].name.replace(' ', "_")],
            _ => vec![],
        };
        self.remesh_readout(ui);
        if wide_button(ui, ready, "Remesh (selected part, or all)") {
            self.remesh_before = self.model.as_ref().map(|m| m.tri_count());
            self.send_model_job("remesh", json!({"voxel_mm": self.voxel_mm, "parts": parts, "preserve": self.remesh_preserve}), "remesh");
            self.info("Blender is remeshing…");
        }
        if wide_button(ui, ready, "Fix manifold / close holes") {
            self.send_model_job("check", json!({"fix": true, "normalize": false}), "fix");
            self.info("Blender is closing holes and fixing normals…");
        }
        if wide_button(ui, true, "Check for holes (built-in)") {
            self.manifold = self.model.as_ref().map(|m| m.manifold_report());
            let s = self.manifold.as_ref().map(|r| r.summary()).unwrap_or_default();
            self.info(s);
        }
        section(ui, "Round trip");
        ui.label("Send the figure to Nomad Sculpt or Blender, then bring it back.");
        ui.horizontal(|ui| {
            if ui.button("Export .obj").clicked() {
                self.export_obj();
            }
            if ui.button("Export .stl").clicked() {
                self.export_stl(false);
            }
            if ui.button("Export .blend").clicked() {
                self.export_via_blender("blend");
            }
        });
        if ui.button("📥 Import edited model…").clicked() {
            self.import_dialog();
        }
    }

    pub fn tab_cut(&mut self, ui: &mut egui::Ui) {
        section(ui, "One-off cuts");
        ui.label("Pick where to cut. Arms and legs are cut on both sides at once. Pick a part in the list to cut only that part.");
        let mut changed = false;
        egui::Grid::new("presets").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
            for (i, p) in CUT_PRESETS.iter().enumerate() {
                if ui.add_sized([146.0, 26.0], egui::Button::new(p.name).selected(self.cut_preset == i)).clicked() {
                    self.cut_preset = i;
                    changed = true;
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if changed && self.cut_preset != CUT_PRESETS.len() - 1 {
            let p = &CUT_PRESETS[self.cut_preset];
            let k = self.model.as_ref().map(|m| {
                let (lo, hi) = m.bounds();
                (hi[1] - lo[1]) / FIGURE_HEIGHT_MM
            });
            let k = k.unwrap_or(1.0);
            self.cut_point = [p.x * k, p.y * k, 0.0];
            self.cut_normal = p.normal;
        }
        section(ui, "Cut plane");
        egui::Grid::new("plane").num_columns(4).show(ui, |ui| {
            ui.label("Position");
            for k in 0..3 {
                ui.add(egui::DragValue::new(&mut self.cut_point[k]).speed(0.2).suffix(" mm").fixed_decimals(1));
            }
            ui.end_row();
            ui.label("Direction");
            for k in 0..3 {
                ui.add(egui::DragValue::new(&mut self.cut_normal[k]).speed(0.01).range(-1.0..=1.0).fixed_decimals(2));
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.small_button("Flat").clicked() {
                self.cut_normal = [0.0, 1.0, 0.0];
            }
            if ui.small_button("Upright").clicked() {
                self.cut_normal = [1.0, 0.0, 0.0];
            }
            if ui.small_button("Flip").clicked() {
                self.cut_normal = scale(self.cut_normal, -1.0);
            }
            if ui.small_button("Tilt 15°").clicked() {
                self.cut_normal = rotate_axis(self.cut_normal, [0.0, 0.0, 1.0], 15f32.to_radians());
            }
        });
        ui.add(egui::Slider::new(&mut self.cut_point[1], 0.0..=150.0).text("Height").suffix(" mm"));
        ui.add(egui::Slider::new(&mut self.cut_reach, 3.0..=40.0).text("Reach").suffix(" mm"))
            .on_hover_text("How far from the plane's centre the cut reaches, so other limbs stay whole");
        ui.add_space(4.0);
        if ui.button("✂ Cut now (immediately)").on_hover_text("Cuts straight away. To preview first, add it as a pending cut plane below.").clicked() {
            self.do_cut();
        }
        self.pending_cuts_ui(ui);
        if ui.add_enabled(!self.history.undo.is_empty(), egui::Button::new("↶ Undo")).clicked() {
            self.do_undo();
        }
        ui.label(RichText::new("Cut faces are filled in automatically, so every part stays solid.").size(12.0).color(Color32::from_gray(150)));
        section(ui, "Practise on a one-piece figure");
        if ui.button("👤 Load one-piece Test Figure").clicked() {
            self.load_one_piece_test_figure();
        }
    }

    pub fn tab_joints(&mut self, ui: &mut egui::Ui) {
        self.section_ui(ui);
        ui.separator();
        section(ui, "4 · Joint type");
        egui::Grid::new("joint_kinds").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            for k in JointKind::ALL {
                let tint = if self.joint_kind == k { ACCENT } else { crate::anatomy::joint_color(k) };
                let icon = crate::icons::joint_icon(ui, k, 40.0, tint);
                let pick = ui.radio_value(&mut self.joint_kind, k, k.label());
                if pick.changed() || icon.clicked() {
                    self.joint_kind = k;
                    let (d, l) = k.defaults();
                    self.joint_d = d;
                    self.joint_len = l;
                }
                ui.end_row();
            }
        });
        ui.label(RichText::new(self.joint_kind.hint()).size(12.5).color(Color32::from_gray(170)));
        self.my_templates_ui(ui);
        section(ui, "Size");
        let size_label = if self.joint_kind == JointKind::Hinge { "Tab thickness" } else { "Diameter" };
        ui.add(egui::Slider::new(&mut self.joint_d, 2.0..=12.0).text(size_label).suffix(" mm"));
        ui.add(egui::Slider::new(&mut self.joint_len, 2.0..=16.0).text("Depth").suffix(" mm"));
        ui.label(RichText::new("Blender re-measures each cut face and sizes the joint to 55–70% of the limb, keeping the minimum wall. All round parts use 64 segments around (32 rings on balls and heads) with rounded edges.").size(11.5).color(Color32::from_gray(150)));
        ui.horizontal(|ui| {
            let mut on = self.joint_prep_mm > 0.0;
            if ui.checkbox(&mut on, "Smooth limbs first (Blender remesh)").on_hover_text("Evens out coarse or decimated limbs before cutting joints, keeping their sculpted shape").changed() {
                self.joint_prep_mm = if on { 0.25 } else { 0.0 };
            }
            if on {
                ui.add(egui::DragValue::new(&mut self.joint_prep_mm).range(0.1..=1.0).speed(0.01).suffix(" mm"));
            }
        });
        section(ui, "Fit");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.fit, Fit::Tight, "Tight / friction");
            ui.selectable_value(&mut self.fit, Fit::Smooth, "Smooth / swivel");
            ui.selectable_value(&mut self.fit, Fit::Loose, "Loose / reworkable");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.override_on, "Set the gap by hand");
            ui.add_enabled(self.override_on, mm(&mut self.override_mm, 0.05, 0.8));
        });
        let c = self.clearance();
        let s = self.settings().clone();
        let in_range = c >= s.clearance_min - 1e-4 && c <= s.clearance_max + 1e-4;
        ui.label(RichText::new(format!("Gap used: {c:.2} mm ({:?} range {:.2}–{:.2} mm)", self.material, s.clearance_min, s.clearance_max)).color(if in_range { OK } else { WARN }));
        if self.joint_kind == JointKind::Hinge {
            ui.label(format!("Pin hole: {:.2} mm", s.pin_hole));
        }

        section(ui, "Where");
        let joints = self.joint_list();
        let names: Vec<String> = self.model.as_ref().map(|m| m.parts.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
        if joints.is_empty() {
            ui.label("No joints yet: cut the figure into parts first (step 3).");
        }
        egui::ScrollArea::vertical().id_salt("joints").max_height(220.0).show(ui, |ui| {
            for j in &joints {
                let built = self.joint_kinds.get(&names[j.1]).copied();
                ui.horizontal(|ui| {
                    let mut t = RichText::new(format!("{} ↔ {}", names[j.0], names[j.1]));
                    if let Some(k) = built {
                        t = t.color(OK);
                        ui.label(RichText::new("✔").color(OK)).on_hover_text(k.label());
                    }
                    if ui.selectable_label(self.selected == Some(j.1), t).clicked() {
                        self.selected = Some(j.1);
                    }
                });
            }
        });
        let mut build = None;
        if let Some(j) = self.selected.and_then(|sel| joints.iter().find(|j| j.1 == sel).copied()) {
            if let Some(m) = &self.model {
                let (lo, hi) = m.parts[j.1].bounds();
                let thick = (0..3).map(|k| hi[k] - lo[k]).fold(f32::MAX, f32::min);
                let wall = thick * 0.5 - (self.joint_d * 0.5 + c);
                let col = if wall >= s.min_wall { OK } else { BAD };
                ui.label(RichText::new(format!("Wall left around the socket ≈ {wall:.1} mm (needs ≥ {:.1} mm, estimate)", s.min_wall)).color(col));
            }
            let what = match self.joint_template.as_ref().and_then(|id| self.templates.iter().find(|t| &t.id == id)) {
                Some(t) => format!("★ {}", t.name),
                None => self.joint_kind.label().to_string(),
            };
            if big_button(ui, &format!("🔩 Build {what} here")).clicked() {
                build = Some(j);
            }
        } else if !joints.is_empty() {
            ui.label(RichText::new("Pick a joint in the list, or click a part in the view.").color(Color32::from_gray(160)));
        }
        if let Some(j) = build {
            self.build_joint(j);
        }
    }

    pub fn tab_test(&mut self, ui: &mut egui::Ui) {
        self.section_ui(ui);
        ui.separator();
        section(ui, "5 · Test & Export — pose test");
        let part = self.selected.and_then(|s| self.model.as_ref().and_then(|m| m.parts.get(s)).map(|p| (s, p.name.clone(), p.parent.is_some())));
        match part {
            None => {
                ui.label("Click a limb in the view (or in the parts list) to pose it.");
            }
            Some((sel, name, has_parent)) => {
                let kind = self.joint_kinds.get(&name).copied();
                let lim = kind.map(|k| k.limits()).unwrap_or([150.0, 180.0, 90.0]);
                ui.label(RichText::new(format!("{name}: {}", kind.map(|k| k.label()).unwrap_or("joint not built yet (free pose)"))).strong());
                let mut changed = false;
                if !has_parent {
                    ui.label("This is the root part, so it stays still.");
                } else if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(sel)) {
                    for (k, label) in [(0usize, "Bend"), (1, "Twist"), (2, "Side")] {
                        if lim[k] > 0.0 {
                            changed |= ui.add(egui::Slider::new(&mut p.pose[k], -lim[k]..=lim[k]).text(label).suffix("°")).changed();
                        } else {
                            p.pose[k] = 0.0;
                        }
                    }
                    if ui.button("Reset this joint").clicked() {
                        p.pose = [0.0; 3];
                        changed = true;
                    }
                }
                if changed {
                    self.check_collisions();
                }
            }
        }
        if ui.button("Reset whole pose").clicked() {
            if let Some(m) = self.model.as_mut() {
                m.parts.iter_mut().for_each(|p| p.pose = [0.0; 3]);
            }
            self.check_collisions();
        }
        if !self.collisions.is_empty() {
            ui.label(RichText::new(format!("⚠ {} parts bump into each other in this pose (shown red)", self.collisions.len())).color(BAD));
        } else {
            ui.label(RichText::new("✔ No parts bump into each other.").color(OK));
        }
        self.stances_ui(ui);
        self.joint_preview_ui(ui);

        let settings_before = (self.resin.clone(), self.filament.clone());
        section(ui, "Print profile");
        match self.material {
            Material::Resin => {
                egui::Grid::new("resin").num_columns(2).show(ui, |ui| {
                    ui.label("Gap range");
                    ui.horizontal(|ui| {
                        ui.add(mm(&mut self.resin.clearance_min, 0.05, 0.5));
                        ui.label("–");
                        ui.add(mm(&mut self.resin.clearance_max, 0.05, 0.6));
                    });
                    ui.end_row();
                    ui.label("Swivel gap");
                    ui.add(mm(&mut self.resin.swivel, 0.05, 0.6));
                    ui.end_row();
                    ui.label("Hinge gap");
                    ui.add(mm(&mut self.resin.hinge, 0.05, 0.6));
                    ui.end_row();
                    ui.label("Pin holes");
                    ui.add(mm(&mut self.resin.pin_hole, 0.8, 3.0));
                    ui.end_row();
                });
                ui.checkbox(&mut self.tough_flex_blend, "~80/20 tough + flexible resin blend");
                if self.tough_flex_blend {
                    ui.label(RichText::new("Blend preset: tougher, slightly bendy joints that resist snapping. Print the tolerance strip once to confirm your gaps.").size(12.0).color(Color32::from_gray(170)));
                }
            }
            Material::Filament => {
                egui::Grid::new("fil").num_columns(2).show(ui, |ui| {
                    ui.label("Gap range");
                    ui.horizontal(|ui| {
                        ui.add(mm(&mut self.filament.clearance_min, 0.1, 0.7));
                        ui.label("–");
                        ui.add(mm(&mut self.filament.clearance_max, 0.1, 0.8));
                    });
                    ui.end_row();
                    ui.label("Minimum walls");
                    ui.add(egui::Slider::new(&mut self.filament.min_wall, 1.6..=2.0).suffix(" mm"));
                    ui.end_row();
                    ui.label("Swivel / hinge gap");
                    ui.horizontal(|ui| {
                        ui.add(mm(&mut self.filament.swivel, 0.1, 0.8));
                        ui.add(mm(&mut self.filament.hinge, 0.1, 0.8));
                    });
                    ui.end_row();
                });
            }
        }
        ui.horizontal(|ui| {
            ui.label("Tolerance strip");
            ui.add(mm(&mut self.calib_from, 0.05, 0.6));
            ui.label("to");
            ui.add(mm(&mut self.calib_to, 0.1, 0.8));
        });

        self.pins_ui(ui);
        // clearance / print-profile edits go on the Undo stack (one step per edit, not per frame)
        thread_local!(static EDITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        let changed = (self.resin.clone(), self.filament.clone()) != settings_before;
        let editing = EDITING.with(|e| e.get());
        if changed && !editing {
            self.snapshot_edit_with_settings(settings_before.0.clone(), settings_before.1.clone());
        }
        let still = changed || (ui.ctx().input(|i| i.pointer.any_down()) && editing);
        EDITING.with(|e| e.set(still));
        self.clamshell_ui(ui);

        if self.material == Material::Resin {
            section(ui, "Hollow for resin");
            ui.add(egui::Slider::new(&mut self.wall_mm, 1.2..=4.0).text("Wall").suffix(" mm"));
            ui.add(egui::Slider::new(&mut self.drain_mm, 0.0..=5.0).text("Drain hole").suffix(" mm"));
            let parts: Vec<String> = match (self.selected, &self.model) {
                (Some(s), Some(m)) => vec![m.parts[s].name.replace(' ', "_")],
                _ => vec![],
            };
            if wide_button(ui, self.blender_ready(), "Hollow parts (selected, or all big ones)") {
                self.send_model_job("hollow", json!({"wall_mm": self.wall_mm, "drain_mm": self.drain_mm, "parts": parts}), "hollow");
                self.info("Blender is hollowing…");
            }
        }

        section(ui, "Export");
        if ui.button(RichText::new("🗺 Assembly sheet (numbered exploded view)…").strong()).on_hover_text("A printable picture with numbered steps, arrows, rod / pin lengths and clamshell notes").clicked() {
            self.sheet.open = true;
        }
        let label = match self.material {
            Material::Resin => "Resin",
            Material::Filament => "Filament",
        };
        ui.label(RichText::new("Every export is the full-resolution mesh (never the lighter viewport copy); each file is read back and its triangle count checked.").size(11.5).color(Color32::from_gray(160)));
        // the pre-flight checklist runs first (watertight, walls, pin channels), then the files are written
        if big_button(ui, &format!("💾 STL for {label}, one file per part (01_Head.stl …)")).clicked() {
            self.preflight(crate::steps_ui::ExportKind::StlParts);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("STL (one file)").clicked() {
                self.preflight(crate::steps_ui::ExportKind::StlOne);
            }
            if ui.button("OBJ").clicked() {
                self.export_obj();
            }
            if ui.button(".blend").clicked() {
                self.export_via_blender("blend");
            }
            if ui.button(".glb").on_hover_text("Written natively at full resolution").clicked() {
                self.export_native("glb");
            }
            if ui.button(".3mf").on_hover_text("Multi-part 3MF for slicers, written natively at full resolution").clicked() {
                self.export_native("3mf");
            }
        });
        section(ui, "Project");
        ui.horizontal(|ui| {
            if ui.button("💾 Save project…").clicked() {
                self.save_project();
            }
            if ui.button("📂 Open project…").clicked() {
                self.load_project();
            }
        });
    }
}

impl App {
    /// Pins & craft rods: what goes through elbow / knee / shoulder / wrist hinges, for the whole figure
    /// (each joint can switch in Step 4).
    fn pins_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "Pins & craft rods");
        let (lo, hi) = if self.material == Material::Resin { (0.15, 0.25) } else { (0.25, 0.40) };
        let st = match self.material {
            Material::Resin => &mut self.resin,
            Material::Filament => &mut self.filament,
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("Pin source");
            for p in [crate::settings::PinSource::CraftRod, crate::settings::PinSource::Printed] {
                ui.selectable_value(&mut st.pin_source, p, p.label());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Nominal craft rod");
            ui.add(mm(&mut st.rod_mm, 0.8, 3.0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Printed hole");
            ui.add(egui::DragValue::new(&mut st.hole_mm).range(1.45..=2.20).speed(0.01).fixed_decimals(2).suffix(" mm"));
            for v in [1.55f32, 1.60, 1.65, 1.75] {
                if ui.selectable_label((st.hole_mm - v).abs() < 1e-3, format!("{v:.2}")).clicked() {
                    st.hole_mm = v;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Seal-cap recess");
            ui.add(mm(&mut st.seal_mm, 0.0, 1.5));
            ui.label("per side, Ø");
            ui.add(mm(&mut st.counterbore_mm, 1.6, 4.0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Printed pins");
            ui.add(egui::DragValue::new(&mut st.pin_print_clear).range(lo..=hi).speed(0.01).fixed_decimals(2).suffix(" mm"));
            ui.label(RichText::new(format!("thinner than the hole ({lo:.2}–{hi:.2})")).size(11.5).color(Color32::from_gray(150)));
        });
        let st = self.settings().clone();
        ui.label(
            RichText::new(format!(
                "Rod cut length = joint width − 2 × {:.2} mm seal caps − 0.15 mm end play (e.g. an 8.0 mm elbow takes a {:.2} mm rod). Snip the rod, push it in, then fill each recess with UV resin.",
                st.seal_mm,
                st.rod_length(8.0)
            ))
            .size(11.5)
            .color(Color32::from_gray(160)),
        );
        let pins = self.model.as_ref().map(|m| m.parts.iter().filter(|p| p.name.contains(" Pin")).count()).unwrap_or(0);
        if ui.add_enabled(pins > 0, egui::Button::new(format!("💾 Export printable pin pack ({pins} pins, one STL plate)"))).on_hover_text("All 3D-printed pins laid side by side on one build plate").clicked() {
            self.export_pin_pack();
        }
    }

    /// Lay every printed pin flat, side by side, on one plate and save it as an STL.
    fn export_pin_pack(&mut self) {
        let Some(m) = &self.model else { return };
        let pins: Vec<Part> = m.parts.iter().filter(|p| p.name.contains(" Pin")).cloned().collect();
        let Some(path) = rfd::FileDialog::new().set_file_name("pin_pack.stl").add_filter("STL", &["stl"]).save_file() else { return };
        let plate = pin_plate(&pins, self.material == Material::Resin);
        match mesh::save_stl(&[&plate], &path) {
            Ok(_) => self.good(format!("Saved {} printed pins on one plate: {}", pins.len(), path.display())),
            Err(e) => self.warn(format!("Could not save the pin pack: {e}")),
        }
    }

    /// Live Before / After triangle count for the opt-in remesh (imports are never remeshed or decimated).
    fn remesh_readout(&self, ui: &mut egui::Ui) {
        let now = self.model.as_ref().map(|m| m.tri_count()).unwrap_or(0);
        ui.label(
            RichText::new(format!("Before: {now} triangles · After (estimate at {:.2} mm): ≈ {} k triangles", self.voxel_mm, estimate_tris_k(self.voxel_mm)))
                .size(11.5)
                .color(Color32::from_gray(170)),
        );
    }
}

/// Rough triangle count (thousands) a voxel remesh gives a 140 mm figure (~25,000 mm² of surface).
fn estimate_tris_k(voxel_mm: f32) -> u32 {
    (50.0 / (voxel_mm * voxel_mm)).round() as u32
}

/// All printed pins on one build plate: upright for resin, lying flat for filament (stronger pins
/// along the layers), in a grid 4 mm apart, standing on the plate.
pub fn pin_plate(pins: &[Part], upright: bool) -> Part {
    let mut plate = Part::new("Pin pack", [230, 230, 235]);
    let target: V3 = if upright { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let cols = (pins.len() as f32).sqrt().ceil().max(1.0) as usize;
    for (k, pin) in pins.iter().enumerate() {
        let (c, axis, _) = crate::anatomy::part_axis(pin);
        let mut p = pin.clone();
        for v in p.positions.iter_mut() {
            *v = rotate_onto(sub(*v, c), axis, target);
        }
        let (lo, hi) = p.bounds();
        let size = sub(hi, lo);
        let shift = if upright {
            // a square grid of standing pins
            let step = 4.0 + size[0].max(size[2]);
            [(k % cols) as f32 * step - lo[0], -lo[1], (k / cols) as f32 * step - lo[2]]
        } else {
            // a row of pins lying side by side
            let step = 4.0 + size[2].max(size[1]);
            [-lo[0], -lo[1], k as f32 * step - lo[2]]
        };
        for v in p.positions.iter_mut() {
            *v = add(*v, shift);
        }
        plate.append(&p);
    }
    plate
}

/// Rotate `v` by the rotation that turns direction `from` onto `to`.
fn rotate_onto(v: V3, from: V3, to: V3) -> V3 {
    let (a, b) = (normalize(from), normalize(to));
    let c = dot(a, b);
    if c > 0.9999 {
        return v;
    }
    if c < -0.9999 {
        return scale(v, -1.0);
    }
    let axis = normalize(cross(a, b));
    rotate_axis(v, axis, c.clamp(-1.0, 1.0).acos())
}
