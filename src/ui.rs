//! Window layout: top bar with the Resin/Filament toggle and Blender status,
//! the five workflow step buttons, the scene panel, the 3D viewport and the
//! `--screenshot` capture.

use crate::app::*;
use crate::mesh::{self, FIGURE_HEIGHT_MM};
use crate::render::{self, DrawOptions, Shading};
use crate::settings::Material;
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use serde_json::json;
use std::path::PathBuf;

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.visuals.selection.bg_fill = Color32::from_rgb(200, 110, 30);
        s.visuals.selection.stroke.color = Color32::WHITE;
        s.visuals.widgets.hovered.bg_stroke.color = ACCENT;
        s.visuals.panel_fill = Color32::from_rgb(30, 32, 38);
        s.visuals.window_fill = Color32::from_rgb(34, 36, 42);
        s.visuals.extreme_bg_color = Color32::from_rgb(22, 24, 29);
        for (style, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Heading, 18.0), (egui::TextStyle::Small, 11.5)] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size;
            }
        }
    });
}

pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().size(15.0).color(ACCENT));
    ui.add_space(2.0);
}

pub fn big_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add_sized([ui.available_width(), 30.0], egui::Button::new(RichText::new(text).strong()))
}

pub fn wide_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 26.0))).clicked()
}

pub fn mm(v: &mut f32, lo: f32, hi: f32) -> egui::DragValue<'_> {
    egui::DragValue::new(v).speed(0.01).range(lo..=hi).suffix(" mm").fixed_decimals(2)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint();
        self.poll_blender();
        self.poll_brain();
        let (undo, redo, frame_key) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                cmd && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                i.key_pressed(egui::Key::F) && !cmd,
            )
        });
        if !ctx.wants_keyboard_input() {
            if undo {
                self.do_undo();
            }
            if redo {
                self.do_redo();
            }
            if frame_key {
                self.frame_model();
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            self.import_path(&p);
        }

        self.top_bar(ctx);
        self.status_bar(ctx);
        egui::SidePanel::left("tools").resizable(true).default_width(340.0).min_width(290.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                Tab::Pics => self.tab_pics(ui),
                Tab::Sculpt => self.tab_sculpt(ui),
                Tab::Cut => self.tab_cut(ui),
                Tab::Joints => self.tab_joints(ui),
                Tab::Test => self.tab_test(ui),
            });
        });
        egui::SidePanel::right("scene").resizable(true).default_width(260.0).min_width(230.0).show(ctx, |ui| self.scene_panel(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(18, 20, 26))).show(ctx, |ui| self.viewport(ui));

        self.brain_window(ctx);
        self.handle_screenshot(ctx);
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header").exact_height(46.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("ActionCraft").size(21.0).strong().color(ACCENT));
                ui.label(RichText::new("5.5\" / 140 mm action figure maker").color(Color32::from_gray(150)));
                ui.add_space(14.0);
                ui.separator();
                ui.label(RichText::new("Print with:").strong());
                let before = self.material;
                ui.selectable_value(&mut self.material, Material::Resin, RichText::new("💧 Resin").size(15.0));
                ui.selectable_value(&mut self.material, Material::Filament, RichText::new("🔥 Filament").size(15.0));
                if before != self.material {
                    let s = self.settings().clone();
                    self.info(format!("{:?} profile: gaps {:.2}–{:.2} mm, swivel {:.2} mm, hinge {:.2} mm", self.material, s.clearance_min, s.clearance_max, s.swivel, s.hinge));
                    self.save_config();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let brain_label = if self.brain_task.is_some() { "💡 AI Brain (working…)" } else { "💡 AI Brain" };
                    if ui.selectable_label(self.brain_open, RichText::new(brain_label).strong()).on_hover_text("Download free offline AI agents that make 3D models from pictures").clicked() {
                        self.brain_open = !self.brain_open;
                    }
                    ui.separator();
                    if ui.button("📂 Find Blender…").on_hover_text("Pick the Blender program by hand").clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_title("Pick the Blender program").pick_file() {
                            self.connect_blender(Some(p));
                        }
                    }
                    let (text, col) = match &self.blender_state {
                        BlenderState::NotFound => ("Blender not found".to_string(), BAD),
                        BlenderState::Starting => ("Connecting to Blender…".to_string(), WARN),
                        BlenderState::Connected(v) => (format!("Blender {v} connected"), OK),
                        BlenderState::Failed(_) => ("Blender failed to start".to_string(), BAD),
                    };
                    let tip = match (&self.blender_state, &self.blender_path) {
                        (BlenderState::Failed(e), _) => e.clone(),
                        (_, Some(p)) => p.display().to_string(),
                        _ => "No Blender yet".into(),
                    };
                    ui.label(RichText::new(format!("{} {text}", if matches!(self.blender_state, BlenderState::Connected(_)) { "✔" } else { "⚠" })).color(col).strong()).on_hover_text(tip);
                    let busy = self.bridge.as_ref().map(|b| b.busy).unwrap_or(0);
                    if busy > 0 {
                        ui.label(RichText::new(format!("{busy} job(s)")).color(WARN));
                        ui.spinner();
                    }
                });
            });
        });
        egui::TopBottomPanel::top("steps").exact_height(50.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let w = ((ui.available_width() - 4.0 * 30.0) / 5.0).clamp(120.0, 230.0);
                for (i, (tab, icon, name)) in TABS.iter().enumerate() {
                    if i > 0 {
                        ui.label(RichText::new("›").size(18.0).color(Color32::from_gray(110)));
                    }
                    let active = self.tab == *tab;
                    let text = RichText::new(format!("{icon}  {name}")).size(15.0).strong().color(if active { Color32::BLACK } else { Color32::from_gray(225) });
                    let btn = egui::Button::new(text).fill(if active { ACCENT } else { Color32::from_rgb(46, 50, 60) }).corner_radius(8.0);
                    if ui.add_sized([w, 34.0], btn).clicked() {
                        self.tab = *tab;
                        self.brush_on = false;
                    }
                }
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").exact_height(26.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if let Some((c, msg)) = self.log.last() {
                    ui.label(RichText::new(msg).color(*c));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("GPL-3.0 · v0.3").color(Color32::from_gray(120)));
                    if let Some(m) = &self.model {
                        let (lo, hi) = m.bounds();
                        ui.label(format!("{:.1} × {:.1} × {:.1} mm · {} triangles", hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2], m.tri_count()));
                    }
                });
            });
        });
    }

    fn scene_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Scene");
        ui.horizontal_wrapped(|ui| {
            if ui.button("📥 Import…").on_hover_text("STL, OBJ, GLB, BLEND (and PLY / FBX through Blender)").clicked() {
                self.import_dialog();
            }
            if ui.button("👤 Test Figure").on_hover_text("One-click 140 mm articulated test mannequin").clicked() {
                self.push_undo();
                self.load_model(mesh::test_figure(), "Test Figure ready (140 mm / 5.5 in)");
                if self.blender_ready() {
                    self.send_model_job("check", json!({"normalize": true, "height_mm": FIGURE_HEIGHT_MM}), "check");
                }
            }
            if ui.button("🔧 Limb Block").on_hover_text("Two blocks with a peg and socket at the current gap").clicked() {
                let c = self.clearance();
                self.push_undo();
                self.load_model(mesh::limb_block(c, 5.0), &format!("Limb Block ready: 5 mm peg, {c:.2} mm gap"));
            }
            if ui.button("📏 Tolerance Strip").on_hover_text("Pegs and rings stepping through gaps, to test your printer").clicked() {
                let (a, b) = (self.calib_from, self.calib_to);
                self.push_undo();
                self.load_model(mesh::calibration_strip(5.0, a, b, 0.05), &format!("Calibration strip ready: {a:.2}–{b:.2} mm in 0.05 mm steps"));
            }
        });
        ui.separator();
        let collisions = self.collisions.clone();
        let Some(model) = &mut self.model else {
            ui.label("Nothing loaded yet.");
            return;
        };
        ui.label(RichText::new(&model.name).strong());
        if let Some(r) = &self.manifold {
            let (c, t) = if r.is_watertight() { (OK, "✔ ") } else { (WARN, "⚠ ") };
            ui.label(RichText::new(format!("{t}{}", r.summary())).color(c).size(12.5));
        }
        if let Some(n) = &self.blender_note {
            ui.label(RichText::new(n).color(Color32::from_rgb(150, 200, 255)).size(12.5));
        }
        ui.horizontal(|ui| {
            if ui.small_button("Show all").clicked() {
                model.parts.iter_mut().for_each(|p| p.visible = true);
            }
            if ui.small_button("Hide all").clicked() {
                model.parts.iter_mut().for_each(|p| p.visible = false);
            }
            if ui.small_button("Deselect").clicked() {
                self.selected = None;
            }
        });
        let n_parts = model.parts.len();
        let _ = n_parts;
        egui::CollapsingHeader::new(RichText::new("📐 Resize & Orient").strong().color(ACCENT)).default_open(true).show(ui, |ui| self.transform_ui(ui));
        let Some(model) = &mut self.model else { return };
        ui.label(RichText::new(format!("Parts ({})", model.parts.len())).strong());
        let list_h = (ui.available_height() - 110.0).max(80.0);
        egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
            for (i, p) in model.parts.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut p.visible, "").on_hover_text("Show / hide");
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(p.color[0], p.color[1], p.color[2]));
                    let mut label = RichText::new(&p.name);
                    if collisions.contains(&i) {
                        label = label.color(BAD);
                    }
                    if ui.selectable_label(self.selected == Some(i), label).clicked() {
                        self.selected = if self.selected == Some(i) { None } else { Some(i) };
                    }
                });
            }
        });
        ui.separator();
        section(ui, "View");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.shading, Shading::Solid, "Solid");
            ui.selectable_value(&mut self.shading, Shading::Wireframe, "Wireframe");
            ui.selectable_value(&mut self.shading, Shading::XRay, "X-Ray");
        });
        ui.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).text("Explode"));
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let sculpting = self.tab == Tab::Sculpt && self.brush_on;
        let alt = ui.input(|i| i.modifiers.alt);
        // suggested-joint markers: click to select, drag to move
        let ghost_mode = matches!(self.tab, Tab::Cut | Tab::Joints) && !self.suggestions.is_empty() && !sculpting;
        let mut ghost_clicked = false;
        if ghost_mode {
            let v0 = self.cam.view(rect);
            let nearest = |p: egui::Pos2, s: &Self| {
                s.suggestions.iter().enumerate().filter_map(|(i, g)| v0.project(g.point).map(|q| (i, (q.0 - p).length()))).filter(|x| x.1 < 14.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|x| x.0)
            };
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                    self.drag_sugg = nearest(p, self);
                    if self.drag_sugg.is_some() {
                        self.sugg_sel = self.drag_sugg;
                    }
                }
            }
            if resp.clicked() {
                if let Some(i) = resp.interact_pointer_pos().and_then(|p| nearest(p, self)) {
                    self.sugg_sel = Some(i);
                    ghost_clicked = true;
                }
            }
            if let Some(i) = self.drag_sugg {
                if resp.dragged_by(egui::PointerButton::Primary) && i < self.suggestions.len() {
                    let d = resp.drag_delta();
                    let depth = mesh::dot(mesh::sub(self.suggestions[i].point, v0.eye), v0.fwd).max(1.0);
                    let k = depth / v0.focal;
                    let s = &mut self.suggestions[i];
                    s.point = mesh::add(s.point, mesh::add(mesh::scale(v0.right, d.x * k), mesh::scale(v0.up, -d.y * k)));
                }
            }
        }
        if !resp.dragged() {
            self.drag_sugg = None;
        }
        if resp.dragged_by(egui::PointerButton::Primary) && (!sculpting || alt) && self.drag_sugg.is_none() {
            let d = resp.drag_delta();
            self.cam.yaw -= d.x * 0.4;
            self.cam.pitch = (self.cam.pitch + d.y * 0.4).clamp(-89.0, 89.0);
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.cam.pan(d.x, d.y, rect);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.cam.distance = (self.cam.distance * (1.0 - scroll * 0.0015)).clamp(20.0, 2000.0);
            }
        }
        let view = self.cam.view(rect);
        self.brush_hover = None;
        let hover = resp.hover_pos().or(resp.interact_pointer_pos());
        if let (Some(pos), Some(model)) = (hover, &self.model) {
            if sculpting || (resp.clicked() && !ghost_clicked) {
                let xfs = render::part_transforms(model, self.explode);
                let mut posed = model.clone();
                for (i, p) in posed.parts.iter_mut().enumerate() {
                    for v in p.positions.iter_mut() {
                        *v = xfs[i].apply(*v);
                    }
                }
                let (o, d) = view.ray(pos);
                match mesh::raycast(&posed, o, d) {
                    Some((pi, hit)) => {
                        if resp.clicked() && !sculpting {
                            self.selected = if self.selected == Some(pi) { None } else { Some(pi) };
                        }
                        if sculpting {
                            self.brush_hover = Some((hit, self.radius));
                            if resp.dragged_by(egui::PointerButton::Primary) && !alt {
                                if !self.stroke {
                                    self.push_undo();
                                    self.stroke = true;
                                }
                                let local = inverse_apply(&xfs[pi], hit);
                                let (brush, r, s, inv, sym) = (self.brush, self.radius, self.strength * 0.35, self.invert, self.symmetry);
                                if let Some(m) = self.model.as_mut() {
                                    mesh::apply_brush(&mut m.parts[pi], local, brush, r, s, inv);
                                    if sym && local[0].abs() > r * 0.5 {
                                        let mirror = [-local[0], local[1], local[2]];
                                        for p in m.parts.iter_mut().filter(|p| p.visible) {
                                            mesh::apply_brush(p, mirror, brush, r, s, inv);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None => {
                        if resp.clicked() && !sculpting {
                            self.selected = None;
                        }
                    }
                }
            }
        }
        if self.stroke && !resp.dragged() {
            self.stroke = false;
            self.manifold = self.model.as_ref().map(|m| m.manifold_report());
        }

        let painter = ui.painter_at(rect);
        let cut_plane = (self.tab == Tab::Cut).then_some((self.cut_point, self.cut_normal));
        let joint_marker = if self.tab == Tab::Joints { self.selected.and_then(|s| self.joint_list().into_iter().find(|j| j.1 == s)).map(|j| j.2) } else { None };
        let opts = DrawOptions { shading: self.shading, explode: self.explode, selected: self.selected, highlight: self.collisions.clone(), cut_plane, joint_marker, brush: self.brush_hover, ghosts: self.ghosts() };
        let drawn = render::draw_scene(&painter, &self.cam, rect, self.model.as_ref(), &opts);

        // overlay toolbar
        let bar = egui::Rect::from_min_size(rect.left_top() + egui::vec2(10.0, 8.0), egui::vec2(rect.width() - 20.0, 30.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)));
        for (s, label) in [(Shading::Solid, "⬛ Solid"), (Shading::Wireframe, "◻ Wireframe"), (Shading::XRay, "◈ X-Ray")] {
            if child.selectable_label(self.shading == s, label).clicked() {
                self.shading = s;
            }
        }
        child.separator();
        if child.button("⛶ Frame").on_hover_text("Fit the model in view (F)").clicked() {
            self.frame_model();
        }
        for (label, yaw, pitch) in [("Front", 0.0, 5.0), ("Side", 90.0, 5.0), ("Back", 180.0, 5.0), ("Top", 0.0, 89.0)] {
            if child.small_button(label).clicked() {
                self.cam.yaw = yaw;
                self.cam.pitch = pitch;
            }
        }
        child.separator();
        child.label("Explode");
        child.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).show_value(false));

        let hint = if sculpting { "Drag on the model to sculpt · Alt+drag orbit · right-drag pan · scroll zoom" } else { "Drag: orbit · right-drag: pan · scroll: zoom · click a part to select · F: frame" };
        painter.text(rect.right_bottom() + egui::vec2(-12.0, -10.0), egui::Align2::RIGHT_BOTTOM, hint, egui::FontId::proportional(12.0), Color32::from_gray(150));
        painter.text(rect.left_top() + egui::vec2(14.0, 46.0), egui::Align2::LEFT_TOP, format!("{:?} view · {} triangles", self.shading, drawn), egui::FontId::proportional(12.0), Color32::from_gray(140));
        if let Some(sel) = self.selected.and_then(|s| self.model.as_ref().and_then(|m| m.parts.get(s))) {
            painter.text(rect.left_top() + egui::vec2(14.0, 64.0), egui::Align2::LEFT_TOP, format!("Selected: {}", sel.name), egui::FontId::proportional(13.0), ACCENT);
        }
        if let Some(m) = &self.model {
            let (lo, hi) = m.bounds();
            let x = lo[0] - 12.0;
            if let (Some(a), Some(b)) = (view.project([x, lo[1], 0.0]), view.project([x, hi[1], 0.0])) {
                let col = Color32::from_rgb(255, 200, 120);
                painter.line_segment([a.0, b.0], egui::Stroke::new(1.5_f32, col));
                for p in [a.0, b.0] {
                    painter.line_segment([p - egui::vec2(5.0, 0.0), p + egui::vec2(5.0, 0.0)], egui::Stroke::new(1.5_f32, col));
                }
                painter.text(b.0 + egui::vec2(-8.0, -6.0), egui::Align2::RIGHT_BOTTOM, format!("{:.0} mm", hi[1] - lo[1]), egui::FontId::proportional(13.0), col);
            }
        }
    }

    /// `--screenshot`: after ~120 frames (and once the Blender check is done), save the window and quit.
    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let blender_busy = matches!(self.blender_state, BlenderState::Starting) || self.startup_check_pending || self.bridge.as_ref().map(|b| b.busy > 0).unwrap_or(false);
        let Some(shot) = self.shot.as_mut() else { return };
        shot.frames += 1;
        let waited = shot.started.elapsed().as_secs_f32();
        if !shot.requested && shot.frames >= 120 && (!blender_busy || waited > 60.0) {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let path = shot.path.clone();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let raw: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
            match image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, raw).map(|b| b.save(&path)) {
                Some(Ok(())) => eprintln!("ActionCraft: screenshot saved to {}", path.display()),
                other => eprintln!("ActionCraft: screenshot failed: {other:?}"),
            }
            std::process::exit(0);
        }
        if shot.requested && waited > 150.0 {
            eprintln!("ActionCraft: screenshot timed out");
            std::process::exit(2);
        }
    }
}
