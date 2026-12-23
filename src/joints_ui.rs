//! Built-in joint building (Blender not needed), the Joint & Clearance Preview, the martial-arts
//! test stances and the Undo / Redo buttons.

use crate::app::*;
use crate::engine::stances::STANCES;
use crate::mesh::*;
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};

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
    pub fn joint_knowledge_ui(&mut self, ui: &mut egui::Ui) {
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
        let Ok((model, report)) = rx.try_recv() else { return };
        let secs = started.elapsed().as_secs_f32();
        self.joint_job = None;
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
