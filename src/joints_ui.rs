//! Built-in joint building (Blender not needed), the Joint & Clearance Preview, the martial-arts
//! test stances and the Undo / Redo buttons.

use crate::app::*;
use crate::engine::stances::STANCES;
use crate::mesh::*;
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};

/// Draw a small model in colour (each part its own colour), seen slightly from the side and above.
pub fn render_thumb(model: &Model, size: usize) -> egui::ColorImage {
    let (yaw, pitch) = (28f32.to_radians(), 14f32.to_radians());
    let rot = |p: V3| {
        let (x, z) = (p[0] * yaw.cos() - p[2] * yaw.sin(), p[0] * yaw.sin() + p[2] * yaw.cos());
        let (y, z) = (p[1] * pitch.cos() - z * pitch.sin(), p[1] * pitch.sin() + z * pitch.cos());
        [x, y, z]
    };
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in model.parts.iter().flat_map(|p| p.positions.iter()) {
        let q = rot(*p);
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-3) * 1.1;
    let (cx, cy) = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5);
    let s = size as f32 / span;
    let mut img = egui::ColorImage::new([size, size], Color32::from_rgb(28, 32, 40));
    let mut zb = vec![f32::MIN; size * size];
    let light = normalize([0.4, 0.6, 0.7]);
    for part in &model.parts {
        for t in &part.tris {
            let v = t.map(|i| rot(part.positions[i as usize]));
            let n = normalize(cross(sub(v[1], v[0]), sub(v[2], v[0])));
            if n[2] <= 0.0 {
                continue;
            }
            let k = 0.35 + 0.65 * dot(n, light).max(0.0);
            let col = Color32::from_rgb((part.color[0] as f32 * k) as u8, (part.color[1] as f32 * k) as u8, (part.color[2] as f32 * k) as u8);
            let sp = v.map(|p| ((p[0] - cx) * s + size as f32 * 0.5, (cy - p[1]) * s + size as f32 * 0.5, p[2]));
            let area = (sp[1].0 - sp[0].0) * (sp[2].1 - sp[0].1) - (sp[2].0 - sp[0].0) * (sp[1].1 - sp[0].1);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = sp.iter().map(|p| p.0).fold(f32::MAX, f32::min).max(0.0) as usize;
            let x1 = (sp.iter().map(|p| p.0).fold(f32::MIN, f32::max).min(size as f32 - 1.0)) as usize;
            let y0 = sp.iter().map(|p| p.1).fold(f32::MAX, f32::min).max(0.0) as usize;
            let y1 = (sp.iter().map(|p| p.1).fold(f32::MIN, f32::max).min(size as f32 - 1.0)) as usize;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((sp[1].0 - x) * (sp[2].1 - y) - (sp[2].0 - x) * (sp[1].1 - y)) / area;
                    let w1 = ((sp[2].0 - x) * (sp[0].1 - y) - (sp[0].0 - x) * (sp[2].1 - y)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * sp[0].2 + w1 * sp[1].2 + w2 * sp[2].2;
                    let i = py * size + px;
                    if z > zb[i] {
                        zb[i] = z;
                        img.pixels[i] = col;
                    }
                }
            }
        }
    }
    img
}

thread_local! {
    static THUMBS: std::cell::RefCell<std::collections::HashMap<&'static str, Option<egui::TextureHandle>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The cut-away picture of a joint design (made once, then kept).
pub fn joint_thumb(ctx: &egui::Context, design: &'static str) -> Option<egui::TextureId> {
    if let Some(t) = THUMBS.with(|m| m.borrow().get(design).cloned()) {
        return t.map(|t| t.id());
    }
    #[cfg(feature = "manifold")]
    let tex = crate::engine::joints::demo_joint(design).map(|m| ctx.load_texture(format!("joint-thumb-{design}"), render_thumb(&m, 128), egui::TextureOptions::LINEAR));
    #[cfg(not(feature = "manifold"))]
    let tex: Option<egui::TextureHandle> = { let _ = ctx; None };
    let id = tex.as_ref().map(|t| t.id());
    THUMBS.with(|m| m.borrow_mut().insert(design, tex));
    id
}

impl App {
    /// Undo / Redo buttons (disabled when there's nothing to undo / redo). Ctrl+Z / Cmd+Z undo,
    /// Ctrl+Y / Ctrl+Shift+Z redo.
    pub fn undo_redo_buttons(&mut self, ui: &mut egui::Ui) {
        let can_undo = !self.history.undo.is_empty() || !self.mouse.edit_undo.is_empty();
        let can_redo = !self.history.redo.is_empty() || !self.mouse.edit_redo.is_empty();
        if ui.add_enabled(can_undo, egui::Button::new("↶ Undo")).on_hover_text("Undo (Ctrl+Z)").clicked() {
            self.do_undo();
        }
        if ui.add_enabled(can_redo, egui::Button::new("↷ Redo")).on_hover_text("Redo (Ctrl+Y or Ctrl+Shift+Z)").clicked() {
            self.do_redo();
        }
    }

    /// Test Stances: classic martial-arts poses turn the limbs around their joints; collisions are
    /// shown red and moves beyond a joint's range are listed.
    pub fn stances_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "🥋 Test stances");
        ui.label(RichText::new("Turn the limbs around their joints to check movement and clearance. Parts that bump into each other turn red.").size(11.5).color(Color32::from_gray(165)));
        let mut pick: Option<Option<usize>> = None;
        ui.horizontal_wrapped(|ui| {
            for (i, st) in STANCES.iter().enumerate().skip(1) {
                if ui.selectable_label(self.stance == Some(i), st.name).on_hover_text(st.blurb).clicked() {
                    pick = Some(Some(i));
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("⟲ Reset to Neutral").clicked() {
                pick = Some(None);
            }
            self.undo_redo_buttons(ui);
        });
        if let Some(choice) = pick {
            self.set_stance(choice);
        }
        if let (Some(i), Some(m)) = (self.stance, self.model.as_ref()) {
            let warn = crate::engine::stances::limit_warnings(m);
            ui.label(RichText::new(STANCES[i].blurb).size(11.5).color(Color32::from_gray(175)));
            if warn.is_empty() {
                ui.label(RichText::new("✔ Every limb stays inside its joint's range.").color(OK));
            } else {
                for w in warn.iter().take(6) {
                    ui.label(RichText::new(format!("⚠ {w}")).size(11.5).color(WARN));
                }
            }
        }
    }

    /// Put the figure in a stance (None = neutral), as one Undo step, and check collisions.
    pub fn set_stance(&mut self, choice: Option<usize>) {
        if self.model.is_none() {
            return;
        }
        self.snapshot_edit();
        let idx = choice.unwrap_or(0);
        let moved = self.model.as_mut().map(|m| crate::engine::stances::apply(m, idx)).unwrap_or(0);
        self.stance = choice;
        self.check_collisions();
        match choice {
            Some(i) if moved == 0 => self.warn(format!("{}: no limbs to move — cut the figure into body parts first (Classic cut style).", STANCES[i].name)),
            Some(i) => self.info(format!("🥋 {}: {moved} limbs turned around their joints", STANCES[i].name)),
            None => self.info("Back to the neutral stance"),
        }
    }

    /// Joint & Clearance Preview toggle and the last build report.
    pub fn joint_preview_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "🔩 Joint & clearance preview");
        self.joint_knowledge_ui(ui);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.joint_preview, "Show pegs, sockets and gaps (see-through parts)")
                .on_hover_text("Parts turn see-through, and every built joint shows thin rings for its hardware (green) and socket clearance (orange), and its hinge pin (yellow)");
            ui.checkbox(&mut self.joint_labels, "Labels");
        });
        if let Some((_, t)) = &self.joint_job {
            ui.label(RichText::new(format!("Building joints… {:.0} s", t.elapsed().as_secs_f32())).color(ACCENT));
        }
        if !self.joint_report.is_empty() {
            let ok = self.joint_report.iter().filter(|r| r.ok).count();
            ui.label(RichText::new(format!("{ok} of {} joints built", self.joint_report.len())).strong());
            egui::CollapsingHeader::new("Joint report").id_salt("joint_report").default_open(false).show(ui, |ui| {
                for r in &self.joint_report {
                    ui.label(RichText::new(format!("{} {} — {}", if r.ok { "✔" } else { "✖" }, r.name, r.note)).size(11.5).color(if r.ok { Color32::from_gray(200) } else { BAD }));
                }
            });
        }
    }

    /// The Joint Knowledge Base: what the joint builder has learned from real kit joints, and a button
    /// to add more JointCraft profiles.
    /// Character Options 5" "Silurian" preset: on/off, a picture of each piece and every size as a slider.
    #[cfg(feature = "manifold")]
    pub fn silurian_ui(&mut self, ui: &mut egui::Ui) {
        use crate::engine::joints::silurian::{self, SilurianParams, DESIGNS, PRINT_TIP};
        let mut p = silurian::params();
        let before = p;
        egui::CollapsingHeader::new(RichText::new(format!("🦎 Silurian preset (Character Options 5\") · {}", if p.enabled { "ON" } else { "off" })).strong())
            .id_salt("silurian_preset")
            .default_open(false)
            .show(ui, |ui| {
                ui.checkbox(&mut p.enabled, "Use the Silurian joints")
                    .on_hover_text("Knees & elbows: hinge tongue in a round clevis with a pin. Shoulders & hips: disc-and-peg hub. Neck & waist: double-peg ball. Ankles: flanged snap peg. Wrists and swivels keep their usual joints.");
                ui.horizontal_wrapped(|ui| {
                    for d in DESIGNS {
                        if let Some(t) = joint_thumb(ui.ctx(), d) {
                            ui.vertical(|ui| {
                                ui.add(egui::Image::new((t, egui::vec2(64.0, 64.0)))).on_hover_ui(|ui| {
                                    ui.add(egui::Image::new((t, egui::vec2(180.0, 180.0))));
                                });
                                ui.label(RichText::new(d).size(10.0).color(Color32::from_gray(170)));
                            });
                        }
                    }
                });
                ui.checkbox(&mut p.auto_size, "Auto-size from the mesh").on_hover_text("Every joint is sized from the cross-section at its own cut (disc Ø 70% of the depth, disc width 38% of the width, pegs 42% of the narrowest span, balls 62%), shrunk until every wall is at least 0.8 mm; the print clearances are then added as fixed millimetres. The joint report shows the sizes and the percentages. Off: the sliders below.");
                ui.checkbox(&mut p.contour, "Disc edges follow the figure's surface").on_hover_text("Where a hinge disc shows on the outside, its rim is trimmed to the sculpt's own surface so it blends in; the pivot core stays perfectly round.");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Shoulders");
                    ui.selectable_value(&mut p.shoulder_mode, 0, "Slotted ball (default)").on_hover_text("A ball in a torso socket, slotted to hold a disc-and-peg hub on a centre pin");
                    ui.selectable_value(&mut p.shoulder_mode, 1, "Disc-and-peg hub");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Wrists");
                    ui.selectable_value(&mut p.wrist_mode, 0, "Cut swivel (default)");
                    ui.selectable_value(&mut p.wrist_mode, 1, "Mini ball");
                    ui.selectable_value(&mut p.wrist_mode, 2, "Hinge");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Neck");
                    ui.selectable_value(&mut p.neck_mode, 0, "Trapped collar (default)");
                    ui.selectable_value(&mut p.neck_mode, 1, "Ball joint");
                });
                let mm = |ui: &mut egui::Ui, v: &mut f32, lo: f32, hi: f32, label: &str| {
                    ui.add(egui::Slider::new(v, lo..=hi).step_by(0.01).suffix(" mm").text(label));
                };
                egui::CollapsingHeader::new(if p.auto_size { "Knee / elbow block (manual sizes — auto-size is on)" } else { "Knee / elbow block" }).id_salt("sil_knee").default_open(!p.auto_size).show(ui, |ui| {
                    mm(ui, &mut p.tongue_d, 3.0, 9.0, "hinge tongue Ø");
                    mm(ui, &mut p.tongue_w, 1.5, 5.0, "tongue width");
                    mm(ui, &mut p.pocket_d, 3.1, 9.5, "clevis pocket Ø");
                    mm(ui, &mut p.pocket_w, 1.6, 5.5, "pocket width");
                    mm(ui, &mut p.pin_hole_d, 0.8, 3.0, "pin hole Ø");
                    mm(ui, &mut p.dowel_d, 0.8, 3.0, "dowel / pin Ø");
                    ui.add(egui::Slider::new(&mut p.relief_deg, 30.0..=60.0).suffix("°").text("rear relief (bend ≈ 2×)"));
                    ui.add(egui::Slider::new(&mut p.segments, 32..=128).text("round segments"));
                    ui.checkbox(&mut p.pin_caps, "Make knee pin caps (loose parts)");
                });
                egui::CollapsingHeader::new("Swivel pegs (wrists, biceps, ankles)").id_salt("sil_ankle").default_open(false).show(ui, |ui| {
                    ui.checkbox(&mut p.ankle_peg, "Flanged snap pegs at biceps, thigh / sock swivels and ankles");
                    mm(ui, &mut p.ankle_peg_d, 2.0, 2.5, "peg Ø");
                    mm(ui, &mut p.ankle_peg_len, 2.5, 7.0, "peg length");
                    mm(ui, &mut p.ankle_clr, 0.05, 0.3, "socket clearance (on Ø)");
                });
                egui::CollapsingHeader::new("Shoulder / hip hub").id_salt("sil_hub").default_open(false).show(ui, |ui| {
                    mm(ui, &mut p.hub_peg_d, 3.0, 3.2, "shoulder peg Ø");
                    mm(ui, &mut p.hub_peg_len, 3.0, 9.0, "peg depth");
                    mm(ui, &mut p.hub_clr, 0.10, 0.12, "peg clearance (on Ø)");
                    mm(ui, &mut p.hub_disc_w, 1.5, 5.0, "disc thickness");
                });
                egui::CollapsingHeader::new("Ball & collar pegs (neck, waist, hips)").id_salt("sil_ball").default_open(false).show(ui, |ui| {
                    mm(ui, &mut p.ball_d, 4.8, 5.0, "ball Ø");
                    mm(ui, &mut p.collar_peg_d, 2.0, 3.5, "post / hip peg Ø");
                    mm(ui, &mut p.collar_clr, 0.05, 0.3, "clearance");
                    mm(ui, &mut p.fillet_r, 0.0, 1.0, "root fillet");
                });
                ui.horizontal(|ui| {
                    if ui.button("Reset sizes").clicked() {
                        p = SilurianParams { enabled: p.enabled, ..SilurianParams::DEFAULT };
                    }
                    ui.label(RichText::new("ℹ Print tip").color(ACCENT)).on_hover_text(PRINT_TIP);
                });
                ui.label(RichText::new("Changes apply the next time you build joints.").size(11.0).color(Color32::from_gray(150)));
            });
        // pocket never smaller than its tongue
        p.pocket_d = p.pocket_d.max(p.tongue_d + 0.1);
        p.pocket_w = p.pocket_w.max(p.tongue_w + 0.1);
        if p != before {
            silurian::set_params(p);
        }
    }

    pub fn joint_knowledge_ui(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "manifold")]
        self.silurian_ui(ui);
        let kb = crate::joint_kb::get();
        let t = kb.tuning();
        egui::CollapsingHeader::new(RichText::new(format!("📚 Joint knowledge base · {} kit parts, {} joints", kb.sources.len(), t.samples)).strong())
            .id_salt("joint_kb")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(RichText::new("Measured joints from real printed figure kits. The joint builder uses what they teach: the pin-hole fits, knuckle size and swivel-peg length.").size(11.5).color(Color32::from_gray(170)));
                let f = |v: Option<f32>| v.map(|x| format!("{x:.3} mm")).unwrap_or_else(|| "not enough samples".into());
                egui::Grid::new("kb_rules").num_columns(2).show(ui, |ui| {
                    ui.label("Snap / snug pin fit (radial)");
                    ui.label(f(t.snap_radial));
                    ui.end_row();
                    ui.label("Running pin fit (radial)");
                    ui.label(f(t.running_radial));
                    ui.end_row();
                    ui.label("Thinnest pin collar");
                    ui.label(f(t.min_collar_wall));
                    ui.end_row();
                    ui.label("Knuckle Ø / bore Ø");
                    ui.label(t.od_over_hole.map(|x| format!("{x:.2}×")).unwrap_or_else(|| "—".into()));
                    ui.end_row();
                    ui.label("Swivel peg length / Ø");
                    ui.label(t.peg_len_over_d.map(|x| format!("{x:.2}×")).unwrap_or_else(|| "—".into()));
                    ui.end_row();
                    ui.label("Rods the kits use");
                    ui.label(t.rods.iter().take(5).map(|(d, n)| format!("Ø{d:.2} ×{n}")).collect::<Vec<_>>().join(", "));
                    ui.end_row();
                });
                egui::CollapsingHeader::new("Construction techniques by body area").id_salt("kb_tech").default_open(false).show(ui, |ui| {
                    for (area, kinds) in kb.techniques() {
                        ui.label(RichText::new(format!("{area}: {}", kinds.iter().map(|(k, n)| format!("{k} ×{n}")).collect::<Vec<_>>().join(", "))).size(11.5));
                    }
                });
                if ui.button("➕ Add JointCraft profiles… (a folder of *_joint_presets.json)").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Folder of JointCraft joint profiles").pick_folder() {
                        match crate::joint_kb::ingest_and_save(&dir) {
                            Ok((files, added, problems)) => {
                                let msg = format!("📚 {files} profiles read, {added} new joints learned{}", if problems.is_empty() { String::new() } else { format!(" ({} files skipped)", problems.len()) });
                                self.good(msg);
                            }
                            Err(e) => self.warn(format!("Couldn't save the joint knowledge base: {e}")),
                        }
                    }
                }
            });
    }

    /// Build the ticked joints in ActionCraft itself (no Blender), on a background thread.
    #[cfg(feature = "manifold")]
    pub fn start_native_joints(&mut self, joints: Vec<crate::anatomy::Suggestion>) {
        let Some(model) = self.model.clone() else { return };
        let st = self.settings().clone();
        let rom = self.rom_relief;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let out = crate::engine::joints::build_joints(&model, &joints, &st, rom);
            time_log("building joints (background)", t);
            let _ = tx.send(out);
        });
        self.joint_job = Some((rx, std::time::Instant::now()));
        self.info("🔩 Building the joints in ActionCraft (pegs, sockets, movement gaps, hinge pins)…");
    }

    /// Put finished built-in joints into the figure (one Undo step).
    pub fn poll_joints(&mut self) {
        let Some((rx, started)) = &self.joint_job else { return };
        let Ok((model, mut report)) = rx.try_recv() else { return };
        let secs = started.elapsed().as_secs_f32();
        self.joint_job = None;
        // no fake success: a joint only counts when its parts really changed shape and stayed closed
        if let Some(old) = &self.model {
            let changed = |name: &str| match (old.parts.iter().find(|p| p.name == name), model.parts.iter().find(|p| p.name == name)) {
                (Some(a), Some(b)) => crate::limbs::shape_changed(a, b),
                (a, b) => a.is_some() != b.is_some(),
            };
            let closed = |name: &str| model.parts.iter().find(|p| p.name == name).map(|p| crate::mesh::Model { name: String::new(), parts: vec![p.clone()] }.manifold_report().is_watertight()).unwrap_or(true);
            for r in report.iter_mut().filter(|r| r.ok) {
                let names: Vec<String> = [r.child.clone(), r.host.clone()].into_iter().filter(|n| !n.is_empty()).collect();
                if !names.iter().any(|n| changed(n)) {
                    r.ok = false;
                    r.note = format!("reported built, but {} didn't change shape - not counted (move the joint onto the seam and build again)", names.join(" / "));
                } else if let Some(open) = names.iter().find(|n| !closed(n)) {
                    r.ok = false;
                    r.note = format!("{open} came out not watertight - not counted");
                }
            }
        }
        let ok = report.iter().filter(|r| r.ok).count();
        if ok > 0 {
            self.push_undo();
            for r in report.iter().filter(|r| r.ok) {
                // the child part's joint type, for the pose limits in Test & Export
                if let Some(s) = self.suggestions.iter().find(|s| s.name() == r.name) {
                    if let Some((_, child)) = &s.parts {
                        self.joint_kinds.insert(child.clone(), s.kind);
                    }
                }
            }
            self.model = Some(model);
            self.manifold = self.model.as_ref().map(|m| m.manifold_report());
            // the displayed buffers are rebuilt from the new parts at once, and drawn this frame
            #[cfg(feature = "wgpu")]
            crate::gpu_view::invalidate();
            self.egui_ctx.request_repaint();
            self.suggestions.clear();
            self.map_seeded = true;
            self.joint_preview = true;
            // spread the parts a little so the balls, pegs and knuckles are plainly visible
            self.explode = self.explode.max(0.3);
            self.tab = Tab::Test;
        }
        let failed: Vec<String> = report.iter().filter(|r| !r.ok).map(|r| format!("{}: {}", r.name, r.note)).collect();
        let msg = format!("🔩 {ok} of {} joints built in {secs:.1} s (pegs, sockets, gaps{}). Preview is on — try a test stance.", report.len(), if report.iter().any(|r| r.hinge != [0.0; 3]) { ", hinge pins" } else { "" });
        if std::env::var_os("ACTIONCRAFT_COMPLETE_TEST").is_some() {
            for r in &report {
                eprintln!("ActionCraft joint: {} {} — {}", if r.ok { "OK" } else { "FAILED" }, r.name, r.note);
            }
        }
        self.joint_report = report;
        if failed.is_empty() {
            self.good(msg);
        } else {
            self.warn(format!("{msg} Not built: {}", failed.join("; ")));
        }
    }

    /// Preview overlay: each built joint's peg, socket clearance and hinge pin, drawn over the
    /// see-through parts.
    pub fn draw_joint_preview(&self, painter: &egui::Painter, view: &crate::render::View) {
        if !self.joint_preview {
            return;
        }
        let Some(m) = &self.model else { return };
        let xfs = crate::render::part_transforms(m, self.explode);
        for r in self.joint_report.iter().filter(|r| r.ok) {
            // follow the limb the peg is on, so posing keeps the marker on the joint
            let xf = m.parts.iter().position(|p| p.name == r.child).map(|i| xfs[i]).unwrap_or(crate::render::Xf::ID);
            let [rp, rs, depth, gap] = r.sizes;
            let a = xf.apply(r.at);
            let b = xf.apply(add(r.at, scale(r.dir, depth)));
            // thin outlines only, so the joint itself stays visible through them: the socket ring
            // (orange), the hardware ring (green), the axis and a centre dot
            if let (Some((pa, za)), Some((pb, _))) = (view.project(a), view.project(b)) {
                let px_per_mm = view.focal / za.max(1.0);
                painter.circle_stroke(pa, (rs * px_per_mm).max(3.0), egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 170, 80, 200)));
                painter.circle_stroke(pa, (rp * px_per_mm).max(2.0), egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 235, 130, 200)));
                painter.line_segment([pa, pb], egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 235, 130, 160)));
                painter.circle_filled(pa, 1.8, Color32::from_rgb(90, 235, 130));
                if self.joint_labels {
                    painter.text(pa + egui::vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, format!("{} · {:.2}", r.name, gap), egui::FontId::proportional(10.0), Color32::from_rgba_unmultiplied(230, 230, 230, 200));
                }
            }
            if r.hinge != [0.0; 3] {
                let mid = add(r.at, scale(r.dir, 0.5 * depth));
                let (h0, h1) = (xf.apply(sub(mid, scale(r.hinge, 6.0))), xf.apply(add(mid, scale(r.hinge, 6.0))));
                if let (Some((p0, _)), Some((p1, _))) = (view.project(h0), view.project(h1)) {
                    painter.line_segment([p0, p1], egui::Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 225, 90, 210)));
                }
            }
        }
    }
}
