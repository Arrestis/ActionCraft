//! Window layout: a compact top bar (Resin/Filament toggle, menus, Blender status), the five guided
//! workflow step buttons, the left step panel, the right Scene panel (parts), the 3D viewport with
//! its floating movable icon toolbar (see `toolbar.rs`) and the `--screenshot` capture.

use crate::app::*;
use crate::mesh;
use crate::render::{self, DrawOptions, Shading};
use crate::settings::Material;
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use std::path::PathBuf;

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.visuals.selection.bg_fill = Color32::from_rgb(36, 88, 190);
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

/// Test hook `ACTIONCRAFT_DRAG_TEST="x0,y0,x1,y1,start_frame[,shift]"`: a real mouse drag (press at
/// x0,y0, glide to x1,y1 over 30 frames, release) fed into the window, so pin dragging can be checked.
fn drag_test_events(raw: &mut egui::RawInput, ready: bool) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static FRAME: AtomicU32 = AtomicU32::new(0);
    let Ok(spec) = std::env::var("ACTIONCRAFT_DRAG_TEST") else { return };
    let v: Vec<f32> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    if v.len() < 5 {
        return;
    }
    if !ready {
        return;
    }
    let n = FRAME.fetch_add(1, Ordering::Relaxed) as i64;
    let s = v[4] as i64;
    let (p0, p1) = (egui::pos2(v[0], v[1]), egui::pos2(v[2], v[3]));
    let mods = egui::Modifiers { shift: v.get(5).copied().unwrap_or(0.0) > 0.5, ..Default::default() };
    raw.focused = true;
    raw.modifiers = mods;
    let t = n - s;
    if t == 0 {
        raw.events.push(egui::Event::PointerMoved(p0));
    } else if t == 2 {
        raw.events.push(egui::Event::PointerButton { pos: p0, button: egui::PointerButton::Primary, pressed: true, modifiers: mods });
    } else if (3..=33).contains(&t) {
        let k = (t - 3) as f32 / 30.0;
        raw.events.push(egui::Event::PointerMoved(p0 + (p1 - p0) * k));
    } else if t == 36 {
        raw.events.push(egui::Event::PointerButton { pos: p1, button: egui::PointerButton::Primary, pressed: false, modifiers: mods });
    }
    if t == 45 {
        DRAG_TEST_DONE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if t == -1 || t == 40 {
        DRAG_TEST_REPORT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

static DRAG_TEST_REPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DRAG_TEST_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if std::env::var_os("ACTIONCRAFT_DRAG_TEST").is_some() {
            _ctx.request_repaint();
        }
        let n_before = raw_input.events.len();
        drag_test_events(raw_input, !self.suggestions.is_empty() && self.scan_job.is_none());
        if std::env::var_os("ACTIONCRAFT_DRAG_DEBUG").is_some() && raw_input.events.len() > n_before {
            let st = _ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.is_decidedly_dragging()));
            eprintln!("drag debug: events {:?} | prev state {:?} dragged {:?} ckpt_drag {:?} xdrag {} grab {:?}", &raw_input.events[n_before..], st, _ctx.dragged_id(), self.checkpoints_drag, self.xdrag.is_some(), self.pin_grab.map(|g| g.0));
        }
        if DRAG_TEST_REPORT.swap(false, std::sync::atomic::Ordering::Relaxed) {
            let pts: Vec<String> = self.suggestions.iter().map(|s| format!("{} ({:.2},{:.2},{:.2})", s.name(), s.point[0], s.point[1], s.point[2])).collect();
            eprintln!("drag test: {}", pts.join(" | "));
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.gpu.gl_renderer.is_empty() {
            // which graphics chip draws this window (the desktop counterpart of WebGL's UNMASKED_RENDERER)
            self.gpu.gl_renderer = match frame.gl() {
                Some(gl) => {
                    use eframe::glow::HasContext;
                    let (vendor, renderer) = unsafe { (gl.get_parameter_string(eframe::glow::VENDOR), gl.get_parameter_string(eframe::glow::RENDERER)) };
                    format!("{renderer} ({vendor})")
                }
                None => "not OpenGL (wgpu)".into(),
            };
        }
        if self.shot.is_some() && std::env::var_os("ACTIONCRAFT_DRAG_TEST").is_none() {
            // Automated screenshots should show the app, not whatever button the pointer happens to rest on.
            ctx.input_mut(|i| {
                i.pointer = Default::default();
                i.raw.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_)));
            });
        }
        // No unconditional repaint loop: draw continuously only for scripted checks or while
        // background work is running (to pick up its result); otherwise a slow tick is enough to
        // notice finished Blender / AI jobs. Input repaints by itself.
        if self.shot.is_some() || std::env::var_os("ACTIONCRAFT_DRAG_TEST").is_some() {
            ctx.request_repaint();
        } else if self.background_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let frame_t = std::time::Instant::now();
        if let Some(p) = crate::app::STARTUP_OPEN.lock().unwrap().take() {
            self.import_path(&p);
        }
        self.poll_blender();
        self.poll_brain();
        let t = std::time::Instant::now();
        self.poll_loading();
        crate::app::time_log("finishing the import", t);
        let t = std::time::Instant::now();
        self.poll_scan();
        crate::app::time_log("applying the scan", t);
        let cutting = self.cut_job.is_some();
        if let Some(x) = std::env::var("ACTIONCRAFT_EXPLODE").ok().and_then(|s| s.parse::<f32>().ok()) {
            if self.is_separated() {
                self.explode = x;
            }
        }
        self.poll_auto_cut();
        #[cfg(feature = "manifold")]
        if cutting && self.cut_job.is_none() && std::env::var_os("ACTIONCRAFT_JOINT_TEST").is_some() {
            // check: build the joints on every seam straight after the cut
            if let Some(m) = &self.model {
                let st = self.settings().clone();
                let joints = crate::anatomy::seam_joints(m, st.min_wall, st.swivel, crate::scan_ui::fig_scale(m));
                self.suggestions = joints.clone();
                self.start_native_joints(joints);
            }
        }
        // check hook ACTIONCRAFT_SCULPT_TEST=<Smooth|PushPull|Flatten|Crease|Grab|arms|legs>: once the
        // scan is done, open Sculpt with that brush on (or widen the arm / leg gap and time it)
        if let Ok(which) = std::env::var("ACTIONCRAFT_SCULPT_TEST") {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.model.is_some() && self.scan_job.is_none() && !self.suggestions.is_empty() && !DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
                self.tab = Tab::Sculpt;
                let t = std::time::Instant::now();
                match which.as_str() {
                    "arms" => self.widen_gap(false, 12.0),
                    "legs" => self.widen_gap(true, 6.0),
                    b => {
                        self.brush_on = true;
                        self.brush = match b {
                            "PushPull" => mesh::Brush::PushPull,
                            "Flatten" => mesh::Brush::Flatten,
                            "Crease" => mesh::Brush::Crease,
                            "Grab" => mesh::Brush::Grab,
                            _ => mesh::Brush::Smooth,
                        };
                    }
                }
                crate::app::time_log(&format!("sculpt test {which}"), t);
            }
        }
        if cutting && self.cut_job.is_none() && std::env::var("ACTIONCRAFT_OPEN_TAB").as_deref() == Ok("joints") {
            // check: show the Joint Map after the cut
            self.tab = Tab::Joints;
            self.joint_panel = crate::body_map::JointPanel::Map;
        }
        if cutting && self.cut_job.is_none() && std::env::var_os("ACTIONCRAFT_COMPLETE_TEST").is_some() {
            // check: the real buttons — open Add Joints (the Joint Map finds the joints) and press Complete
            self.tab = Tab::Joints;
            self.joint_panel = crate::body_map::JointPanel::Map;
            self.ensure_body_map_joints();
            self.complete_body_map();
        }
        let jointing = self.joint_job.is_some();
        self.poll_joints();
        if jointing && self.joint_job.is_none() {
            if let Some(n) = std::env::var("ACTIONCRAFT_STANCE").ok().and_then(|s| s.parse::<usize>().ok()) {
                self.set_stance(Some(n));
            }
        }
        #[cfg(feature = "manifold")]
        if cutting && self.cut_job.is_none() && std::env::var_os("ACTIONCRAFT_SHELL_TEST").is_some() {
            // timing check: hollow and split the torso straight after the cut
            self.tab = Tab::Test;
            let names: Vec<String> = self.clam.chosen.iter().cloned().collect();
            eprintln!("ActionCraft: clamshell parts chosen: {names:?}");
            self.run_builtin_shells(names);
        }
        if cutting && self.cut_job.is_none() && std::env::var_os("ACTIONCRAFT_POSE_TEST").is_some() {
            // timing check: bend a forearm and an upper arm, then check for collisions
            self.tab = Tab::Test;
            if let Some(m) = self.model.as_mut() {
                for p in m.parts.iter_mut() {
                    if p.name.starts_with("Forearm") {
                        p.pose = [-70.0, 0.0, 0.0];
                    } else if p.name.starts_with("Upper Arm") {
                        p.pose = [-40.0, 0.0, 20.0];
                    }
                }
            }
            let t = std::time::Instant::now();
            self.check_collisions();
            crate::app::time_log("posing (window thread)", t);
        }
        self.poll_collisions();
        self.poll_fit_jobs();
        self.poll_shells();
        self.poll_sculpt_jobs();
        self.ensure_neck_scan();
        self.poll_joints();
        if self.model.is_some() && self.loading.is_none() && self.scan_job.is_none() && crate::app::STARTUP_OPEN.lock().map(|o| o.is_none()).unwrap_or(true) && crate::app::CUT_AFTER_OPEN.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.tab = Tab::Cut;
            let t = std::time::Instant::now();
            match std::env::var("ACTIONCRAFT_CUT_MODE").as_deref() {
                // show the simple Cut page with the approved spots (nothing pressed)
                Ok("page") => {}
                // press the big red button
                Ok("red") => {
                    match std::env::var("ACTIONCRAFT_CUT_STYLE").as_deref() {
                        Ok("classic") => self.apply_cut_preset(true),
                        Ok("simple") => self.apply_cut_preset(false),
                        _ => {}
                    }
                    if let Ok(names) = std::env::var("ACTIONCRAFT_UNTICK") {
                        for s in self.suggestions.iter_mut() {
                            if names.split(',').any(|n| n.trim() == s.name()) {
                                s.enabled = false;
                            }
                        }
                    }
                    self.cut_approved_now()
                }
                // move a checkpoint pin like a mouse drag and let go (timing check)
                Ok("drag") => {
                    self.tab = Tab::Checkpoints;
                    if !self.suggestions.is_empty() {
                        self.snapshot_edit();
                        self.suggestions[0].point[0] += 4.0;
                        self.suggestions[0].point[1] -= 3.0;
                        eprintln!("ActionCraft: pin 0 dropped at {:?}", self.suggestions[0].point);
                        self.suggestions[0].locked = true;
                        let t = std::time::Instant::now();
                        self.after_joint_edit(0);
                        crate::app::time_log("letting go of a moved pin (window thread)", t);
                        eprintln!("ActionCraft: pin let go after {} ms on the window thread", t.elapsed().as_millis());
                    }
                }
                _ => self.auto_cut_now(),
            }
            crate::app::time_log("cut (started)", t);
        }
        self.poll_vision();
        self.poll_learning();
        if self.auto_cut_demo_pending {
            let blender_waiting = matches!(self.blender_state, BlenderState::Starting)
                || (self.startup_check_pending && matches!(self.blender_state, BlenderState::Connected(_)));
            if !blender_waiting {
                self.auto_cut_demo_pending = false;
                self.auto_cut_now();
            }
        }
        if self.draw_demo_pending && self.blender_ready() && !self.startup_check_pending {
            self.draw_demo_pending = false;
            self.apply_draw_cut();
            self.explode = 0.35;
        }
        // the draw tool takes Enter / Esc / Ctrl+Z while it has a line
        let draw_undo = self.draw_cut_keys(ctx);
        if !self.draw.active {
            self.xform_keys(ctx);
        }
        self.delete_keys(ctx);
        let (undo, redo, frame_key) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                cmd && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                i.key_pressed(egui::Key::F) && !cmd,
            )
        });
        if !ctx.wants_keyboard_input() {
            if undo && !draw_undo {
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

        if self.sheet.open {
            // the assembly sheet takes the whole window while it is open (and while it is being saved)
            self.sheet_ui(ctx);
            return;
        }
        self.limbs_frame(ctx);
        self.top_bar(ctx);
        self.status_bar(ctx);
        // The Cut Checkpoints tab is full-window: it replaces the 3D viewport (and hides the side
        // panels) so the two big Front & Side snapshots have room to breathe and zoom.
        // Cut Points and the limb-first steps (Split, Choose a Part, Work on Part, Combine & Test,
        // Export) take the whole window: no side panels, nothing crowding the part
        let checkpoints_full = matches!(self.tab, Tab::Checkpoints | Tab::Split | Tab::Limbs | Tab::Work | Tab::Combine | Tab::Export);
        if self.show_left && !checkpoints_full {
            egui::SidePanel::left("tools").resizable(true).default_width(340.0).min_width(290.0).max_width(370.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.subpage_bar(ui);
                    match self.tab {
                        Tab::Pics => {
                            self.split_panel(ui);
                            self.step1_presets(ui);
                            self.tab_pics(ui)
                        }
                        Tab::Checkpoints => { /* full window in the central panel */ }
                        Tab::Sculpt => self.tab_sculpt(ui),
                        Tab::Cut => self.tab_separate(ui),
                        Tab::Joints => self.joint_step_ui(ui),
                        Tab::Check => self.tab_check(ui),
                        Tab::Test => self.tab_test(ui),
                        // the limb-first steps are full-window pages (central panel)
                        Tab::Split | Tab::Limbs | Tab::Work | Tab::Combine | Tab::Export => {}
                    }
                });
            });
        }
        if self.show_right && !checkpoints_full {
            egui::SidePanel::right("scene").resizable(true).default_width(255.0).min_width(225.0).show(ctx, |ui| self.scene_panel(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(18, 20, 26))).show(ctx, |ui| {
            if checkpoints_full {
                let margin = egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 10));
                match self.tab {
                    Tab::Split => {
                        margin.show(ui, |ui| self.split_page(ui));
                    }
                    Tab::Limbs => {
                        margin.show(ui, |ui| self.choose_page(ui));
                    }
                    Tab::Work => self.work_page(ui),
                    Tab::Combine => self.combine_page(ui),
                    Tab::Export => {
                        margin.show(ui, |ui| self.export_page(ui));
                    }
                    _ => self.tab_checkpoints(ui),
                }
            } else {
                self.viewport(ui);
            }
        });

        self.brain_window(ctx);
        self.manual_window(ctx);
        self.reference_window(ctx);
        self.template_window(ctx);
        self.learn_window(ctx);
        self.mouse_windows(ctx);
        self.steps_windows(ctx);
        self.about_window(ctx);
        if std::env::var_os("ACTIONCRAFT_FRAME_STATS").is_some() {
            // average time the program spends per frame, every 60 frames
            thread_local!(static ACC: std::cell::Cell<(f64, u32)> = const { std::cell::Cell::new((0.0, 0)) });
            ACC.with(|a| {
                let (s, n) = a.get();
                let (s, n) = (s + frame_t.elapsed().as_secs_f64() * 1000.0, n + 1);
                if n == 60 {
                    eprintln!("ActionCraft frame stats: {:.1} ms per frame on the {:?} page", s / 60.0, self.tab);
                    a.set((0.0, 0));
                } else {
                    a.set((s, n));
                }
            });
        }
        if frame_t.elapsed().as_millis() >= 250 {
            // a frame this slow freezes the window: say which one so it can be fixed
            crate::app::time_log("one frame (window busy)", frame_t);
        }
        self.handle_screenshot(ctx);
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header").exact_height(44.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("ActionCraft").size(20.0).strong().color(ACCENT)).on_hover_text(concat!("ActionCraft v", env!("CARGO_PKG_VERSION"), " · GPL-3.0-or-later"));
                ui.label(RichText::new("5.5\" / 140 mm action figure maker").size(12.5).color(Color32::from_gray(140)));
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Print with").size(12.5).color(Color32::from_gray(170)));
                let before = self.material;
                ui.selectable_value(&mut self.material, Material::Resin, RichText::new("💧 Resin").size(14.5))
                    .on_hover_text("Resin profile: gap 0.15–0.30 mm · swivel 0.20 mm · hinge 0.25 mm · 1.5 mm pin holes · walls ≥ 1.5 mm");
                ui.selectable_value(&mut self.material, Material::Filament, RichText::new("🔥 Filament").size(14.5))
                    .on_hover_text("Filament profile: gap 0.25–0.45 mm · swivel 0.30 mm · hinge 0.35 mm · minimum walls 1.6–2.0 mm");
                if before != self.material {
                    let s = self.settings().clone();
                    self.info(format!("{:?} profile: gaps {:.2}–{:.2} mm, swivel {:.2} mm, hinge {:.2} mm", self.material, s.clearance_min, s.clearance_max, s.swivel, s.hinge));
                    self.contain_cache.clear();
                    self.save_config();
                }
                ui.add_space(4.0);
                ui.separator();
                // everything that is not part of the drawing workflow lives in these four menus
                ui.menu_button(RichText::new("File").size(14.0), |ui| self.menu_file(ui));
                ui.menu_button(RichText::new("View").size(14.0), |ui| self.menu_view(ui));
                ui.menu_button(RichText::new("Tools").size(14.0), |ui| self.menu_tools(ui));
                ui.menu_button(RichText::new("Help").size(14.0), |ui| self.menu_help(ui));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let help = egui::Button::new(RichText::new(" ? ").size(15.0).strong().color(if self.manual.open { Color32::BLACK } else { Color32::WHITE }))
                        .fill(if self.manual.open { ACCENT } else { Color32::from_rgb(52, 56, 68) })
                        .corner_radius(12.0);
                    if ui.add(help).on_hover_text("Help / User Manual (F1): step-by-step guide, works offline").clicked() {
                        self.manual.open = !self.manual.open;
                    }
                    let busy = self.bridge.as_ref().map(|b| b.busy).unwrap_or(0);
                    if busy > 0 {
                        ui.label(RichText::new(format!("{busy} job(s)")).color(WARN));
                        ui.spinner();
                    }
                    self.blender_pill(ui);
                });
            });
        });
        egui::TopBottomPanel::top("steps").exact_height(46.0).show(ctx, |ui| {
            // the five guided steps (step 5 holds Test & Export and Check Clearances, switched in the left panel)
            ui.horizontal_centered(|ui| self.steps_bar(ui));
        });
    }

    /// File menu: import, the one-click samples, projects and quit.
    fn menu_file(&mut self, ui: &mut egui::Ui) {
        if ui.button("📥 Import model…").on_hover_text("STL, OBJ, GLB, BLEND, 3MF (PLY / FBX through Blender)").clicked() {
            ui.close_menu();
            self.import_dialog();
        }
        ui.separator();
        ui.menu_button("✨ Samples", |ui| {
            if ui.button("👤 Test Figure — 140 mm, 16 parts").on_hover_text("One-click 140 mm articulated test mannequin").clicked() {
                ui.close_menu();
                self.new_test_figure();
            }
            if ui.button("🔧 Limb Block — peg and socket at the current gap").on_hover_text("Two blocks with a peg and socket at the current gap").clicked() {
                ui.close_menu();
                self.new_limb_block();
            }
            if ui.button("📏 Tolerance Strip — test your printer's gaps").on_hover_text("Pegs and rings stepping through gaps, to test your printer").clicked() {
                ui.close_menu();
                self.new_tolerance_strip();
            }
        });
        ui.separator();
        if ui.button("📂 Open project…").clicked() {
            ui.close_menu();
            self.load_project();
        }
        if ui.button("💾 Save project…").clicked() {
            ui.close_menu();
            self.save_project();
        }
        ui.separator();
        if ui.button("🚪 Quit").clicked() {
            ui.close_menu();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// View menu: camera, shading, explode, panel switches and toolbar customization.
    fn menu_view(&mut self, ui: &mut egui::Ui) {
        if ui.button("⛶ Frame all  (F)").clicked() {
            ui.close_menu();
            self.frame_model();
        }
        if ui.button("Frame selected").clicked() {
            ui.close_menu();
            self.frame_selected();
        }
        ui.menu_button("Camera", |ui| {
            for (label, yaw, pitch) in [("Front", 0.0, 5.0), ("Side", 90.0, 5.0), ("Back", 180.0, 5.0), ("Top", 0.0, 89.0)] {
                if ui.button(label).clicked() {
                    self.cam.yaw = yaw;
                    self.cam.pitch = pitch;
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        ui.label(RichText::new("Shading").size(12.0).color(Color32::from_gray(160)));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.shading, Shading::Solid, "Solid");
            ui.selectable_value(&mut self.shading, Shading::Wireframe, "Wireframe");
            ui.selectable_value(&mut self.shading, Shading::XRay, "X-Ray");
        });
        ui.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).text("Explode"));
        ui.separator();
        ui.checkbox(&mut self.show_left, "Step panel (left)");
        ui.checkbox(&mut self.show_right, "Scene panel (right)");
        ui.separator();
        let cust = if self.mouse.toolbar.customize { "✔ Close Customize Toolbar" } else { "🧰 Customize Toolbar…" };
        if ui.button(cust).on_hover_text("Drag the icons in the 3D view to move them; click an icon there to show or hide it").clicked() {
            self.mouse.toolbar.customize = !self.mouse.toolbar.customize;
            ui.close_menu();
        }
        if ui.button("↺ Reset Toolbar to Default").clicked() {
            self.reset_toolbar();
            ui.close_menu();
        }
    }

    /// Tools menu: the optional side windows.
    fn menu_tools(&mut self, ui: &mut egui::Ui) {
        let brain_label = if self.brain_task.is_some() { "💡 AI Brain (working…)" } else { "💡 AI Brain" };
        if ui.selectable_label(self.brain_open, brain_label).on_hover_text("Download free offline AI agents that make 3D models from pictures").clicked() {
            self.brain_open = !self.brain_open;
            ui.close_menu();
        }
        if ui.selectable_label(self.refs.open, "📚 References").on_hover_text("Joint & Shell Reference Viewer: your assembly sheets and breakdowns at full resolution, beside the 3D view").clicked() {
            self.refs.open = !self.refs.open;
            ui.close_menu();
        }
        let learn_label = if self.learn.task.is_some() { "🎓 Design Learner (working…)" } else { "🎓 Design Learner" };
        if ui.selectable_label(self.learn.open, learn_label).on_hover_text("Import & Learn from 3D Model: learn joints, split patterns, torsos and heads from model files, natively").clicked() {
            self.learn.open = !self.learn.open;
            ui.close_menu();
        }
    }

    /// Help menu: the built-in manual and the About window.
    fn menu_help(&mut self, ui: &mut egui::Ui) {
        if ui.button("📖 User Manual  (F1)").clicked() {
            self.manual.open = !self.manual.open;
            ui.close_menu();
        }
        if ui.button("ℹ About ActionCraft").clicked() {
            self.about_open = true;
            ui.close_menu();
        }
    }

    /// Blender status in the top bar: a coloured pill that opens the Blender menu when clicked.
    fn blender_pill(&mut self, ui: &mut egui::Ui) {
        let (text, col) = match &self.blender_state {
            BlenderState::NotFound => ("Blender not found".to_string(), BAD),
            BlenderState::Starting => ("Connecting to Blender…".to_string(), WARN),
            BlenderState::Connected(v) => (format!("Blender Ready ({v})"), OK),
            BlenderState::Failed(_) => ("Blender failed to start".to_string(), BAD),
        };
        let mark = if matches!(self.blender_state, BlenderState::Connected(_)) { "✔" } else { "⚠" };
        let tip = match (&self.blender_state, &self.blender_path) {
            (BlenderState::Failed(e), _) => e.clone(),
            (_, Some(p)) => format!("{}\nClick for Blender options", p.display()),
            _ => "No Blender yet — click to find it".into(),
        };
        let bundled = crate::blender::bundled();
        let current = self.blender_path.clone();
        let pill = ui.menu_button(RichText::new(format!("{mark} {text}")).color(col).strong().size(13.5), |ui| {
            ui.label(RichText::new("Background Blender").strong());
            match &self.blender_state {
                BlenderState::Connected(v) => ui.label(format!("Connected, version {v}. Mesh checks, imports, cuts and joints run here in the background.")),
                BlenderState::Starting => ui.label("Starting up…"),
                BlenderState::NotFound => ui.label("Not found. Pick Blender below, or use the built-in sculpt, cut and export tools without it."),
                BlenderState::Failed(e) => ui.label(RichText::new(e.clone()).color(BAD)),
            };
            if let Some(p) = &self.blender_path {
                ui.label(RichText::new(p.display().to_string()).size(11.0).color(Color32::from_gray(150)));
            }
            ui.separator();
            if ui.button("📂 Find Blender…").on_hover_text("Use another Blender you have installed (custom path override)").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("Pick the Blender program").pick_file() {
                    self.connect_blender(Some(p));
                }
                ui.close_menu();
            }
            if let Some(b) = bundled.as_ref().filter(|b| current.as_ref() != Some(*b)) {
                if ui.button("↺ Use bundled Blender").on_hover_text(format!("Switch back to the Blender that came with ActionCraft:\n{}", b.display())).clicked() {
                    self.config.blender_path = None;
                    self.connect_blender(Some(b.clone()));
                    ui.close_menu();
                }
            }
            if ui.button("🔄 Reconnect").clicked() {
                let saved = self.config.blender_path.clone().map(PathBuf::from);
                self.connect_blender(saved);
                ui.close_menu();
            }
        });
        pill.response.on_hover_text(tip);
    }

    /// Help › About ActionCraft.
    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new("About ActionCraft").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(RichText::new("ActionCraft").size(22.0).strong().color(ACCENT));
            ui.label(format!("Version {} · 5.5\" (140 mm) action figure maker", env!("CARGO_PKG_VERSION")));
            ui.add_space(4.0);
            ui.label("Turns reference pictures into articulated, print-ready action figures for resin and filament 3D printing.");
            ui.add_space(4.0);
            ui.label("Free and open source under the GNU GPL-3.0-or-later.");
            ui.hyperlink_to("github.com/Arrestis/ActionCraft", "https://github.com/Arrestis/ActionCraft");
            ui.add_space(4.0);
            ui.label(RichText::new("Blender runs headless in the background and keeps its own GPL licence.").size(11.5).color(Color32::from_gray(160)));
        });
        self.about_open = open;
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        // what the system is doing right now: Blender jobs (oldest first) and the AI Brain
        let mut work: Vec<(String, f32, Option<f32>)> = Vec::new();
        if let Some(b) = &self.bridge {
            // the step Blender reports (read a few times a second, not every frame)
            let step = if (ctx.input(|i| i.time) * 4.0) as u64 != self.step_tick {
                self.step_tick = (ctx.input(|i| i.time) * 4.0) as u64;
                self.blender_step = b.current_step();
                self.blender_step.clone()
            } else {
                self.blender_step.clone()
            };
            for (i, (what, t)) in b.running.iter().enumerate() {
                let label = match (i, &step) {
                    (0, Some(s)) => format!("{what} · {s}"),
                    (0, None) => what.clone(),
                    _ => format!("{what} (waiting)"),
                };
                // "Building joint 3 of 15 …" → a real progress bar
                let frac = if i == 0 { step.as_deref().and_then(crate::steps_ui::step_fraction) } else { None };
                work.push((label, t.elapsed().as_secs_f32(), frac));
            }
            if let Some(t) = &self.steps.ai_task {
                work.push(("AI vision: finding the joints".into(), t.started.elapsed().as_secs_f32(), None));
            }
        }
        if let Some((name, t, _, _)) = &self.loading {
            work.insert(0, (format!("Loading {name} (full quality)"), t.elapsed().as_secs_f32(), None));
        }
        if let Some(j) = &self.cut_job {
            work.push((format!("Auto Cut: finding joints and cutting body parts (all {} CPU cores)", rayon::current_num_threads()), j.started.elapsed().as_secs_f32(), None));
        }
        if let Some((_, t, _)) = &self.scan_job {
            work.push((format!("Scanning the anatomy for joints (all {} CPU cores)", rayon::current_num_threads()), t.elapsed().as_secs_f32(), None));
        }
        if let Some(t) = &self.vision_task {
            work.push((format!("Local vision helper ({})", t.what), t.started.elapsed().as_secs_f32(), None));
        }
        if matches!(self.blender_state, BlenderState::Starting) && work.is_empty() {
            work.push(("Starting Blender".into(), 0.0, None));
        }
        if let Some(t) = &self.brain_task {
            let (i, n, s) = &t.step;
            let frac = (*n > 0).then(|| ((*i as f32 - 0.5).max(0.0) / *n as f32).clamp(0.0, 1.0));
            let mut what = if s.is_empty() { format!("AI Brain: {}", t.kind) } else { format!("AI Brain: {s}") };
            if !t.progress.is_empty() {
                what = format!("{what} · {}", t.progress.chars().take(60).collect::<String>());
            }
            work.insert(0, (what, t.started.elapsed().as_secs_f32(), frac));
        }
        egui::TopBottomPanel::bottom("status").exact_height(26.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                // Reserve the engine / GPU / licence badge on the right first, then fill the rest with
                // the status message. The message is truncated instead of drawing over the badge.
                let sel = crate::gpu::selected();
                let gl = self.gpu.gl_renderer.clone();
                let adapter = self
                    .gpu
                    .probes
                    .as_ref()
                    .and_then(|p| p.iter().find(|x| x.found && x.source.starts_with("NVIDIA driver")))
                    .map(|p| p.detail.clone());
                let gpu = match &sel {
                    Some(s) => s.compact(),
                    None if gl.is_empty() => "GPU: detecting…".to_string(),
                    None => format!("GPU: {}", adapter.unwrap_or(gl)),
                };
                let badge = format!("Engine: {} | {gpu} | GPL-3.0 · v{}", crate::engine::engine_badge(), env!("CARGO_PKG_VERSION"));
                let badge_tip = sel.as_ref().map(|s| s.tooltip());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.label(RichText::new(badge).color(Color32::from_rgb(120, 200, 160)).size(12.0));
                    if let Some(tip) = badge_tip {
                        r.on_hover_text(tip);
                    }
                    ui.separator();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if let Some((what, secs, frac)) = work.first() {
                            ui.spinner();
                            let more = if work.len() > 1 { format!(" · +{} more", work.len() - 1) } else { String::new() };
                            ui.label(RichText::new(format!("Working: {what} · {:.0} s{more}", secs)).color(Color32::from_rgb(255, 205, 120)).strong());
                            let bar = match frac {
                                Some(f) => egui::ProgressBar::new(*f).show_percentage(),
                                None => egui::ProgressBar::new(((secs * 0.35).sin() * 0.5 + 0.5).clamp(0.05, 0.95)).animate(true),
                            };
                            ui.add_sized([150.0, 14.0], bar);
                            let blender_busy = self.bridge.as_ref().map(|b| b.busy > 0).unwrap_or(false);
                            if (blender_busy || self.steps.ai_task.is_some()) && ui.small_button("✖ Cancel").on_hover_text("Stop what's running now (the figure is left as it was)").clicked() {
                                if let Some(b) = &self.bridge {
                                    b.cancel_current();
                                }
                                if let Some(t) = self.steps.ai_task.take() {
                                    t.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                                    self.steps.ai_note = "AI request cancelled; the offline result is kept.".into();
                                }
                            }
                            ui.separator();
                        }
                        if let Some((c, msg)) = self.log.last() {
                            ui.add(egui::Label::new(RichText::new(msg).color(*c).size(12.5)).truncate());
                        }
                    });
                });
            });
        });
    }

    fn scene_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Scene").strong().size(15.0).color(ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("📥 Import").on_hover_text("STL, OBJ, GLB, BLEND (and PLY / FBX through Blender)").clicked() {
                    self.import_dialog();
                }
                ui.menu_button("+ New", |ui| {
                    if ui.button("👤 Test Figure  (140 mm)").on_hover_text("One-click 140 mm articulated test mannequin").clicked() {
                        ui.close_menu();
                        self.new_test_figure();
                    }
                    if ui.button("🔧 Limb Block").on_hover_text("Two blocks with a peg and socket at the current gap").clicked() {
                        ui.close_menu();
                        self.new_limb_block();
                    }
                    if ui.button("📏 Tolerance Strip").on_hover_text("Pegs and rings stepping through gaps, to test your printer").clicked() {
                        ui.close_menu();
                        self.new_tolerance_strip();
                    }
                });
            });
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
        // One-click sample generators: instant test models for the viewport and the printer.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Samples:").size(11.5).color(Color32::from_gray(160)));
            if ui.small_button("👤 Test Figure").on_hover_text("One-click 140 mm (5.5 in) articulated test mannequin").clicked() {
                self.new_test_figure();
            }
            if ui.small_button("🔧 Limb Block").on_hover_text("Two blocks with a peg and socket at the current print profile's gap").clicked() {
                self.new_limb_block();
            }
            if ui.small_button("📏 Tolerance Strip").on_hover_text("Pegs and rings stepping through gaps, to calibrate your printer").clicked() {
                self.new_tolerance_strip();
            }
        });
        // Scale / rotate lives in Step 2 and in this fold-out, so the Scene panel stays calm by default.
        egui::CollapsingHeader::new(RichText::new("📐 Resize & Orient").strong().color(ACCENT)).default_open(false).show(ui, |ui| self.transform_ui(ui));
        let Some(model) = &mut self.model else { return };
        ui.label(RichText::new(format!("Parts ({})", model.parts.len())).strong());
        let list_h = (ui.available_height() - 8.0).max(80.0);
        let mut menu_action: Option<(usize, crate::mouse_ui::PartAction)> = None;
        let mut clicked_list = false;
        egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
            for (i, p) in model.parts.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    // eye toggle: every part and every standalone joint hardware item can be shown alone
                    let eye = RichText::new(if p.visible { "👁" } else { "—" }).size(13.0).color(if p.visible { Color32::from_gray(230) } else { Color32::from_gray(110) });
                    if ui.add(egui::Button::new(eye).frame(false).min_size(Vec2::new(18.0, 16.0))).on_hover_text("Show / hide").clicked() {
                        p.visible = !p.visible;
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(p.color[0], p.color[1], p.color[2]));
                    let mut label = RichText::new(&p.name);
                    if collisions.contains(&i) {
                        label = label.color(BAD);
                    } else if p.name.starts_with("HW ") {
                        label = label.color(Color32::from_rgb(225, 205, 150));
                    }
                    let r = ui.selectable_label(self.selected == Some(i), label).on_hover_text("Click to select · right-click for more (rename, duplicate, mirror, delete…)");
                    let n = p.tris.len();
                    let tris = if n >= 10_000 { format!("{:.1}k", n as f32 / 1000.0) } else { n.to_string() };
                    ui.label(RichText::new(format!("{tris} tris")).size(10.5).color(Color32::from_gray(130)));
                    if r.clicked() {
                        self.selected = if self.selected == Some(i) { None } else { Some(i) };
                        self.sel_item = None;
                        clicked_list = true;
                    }
                    let name = p.name.clone();
                    r.context_menu(|ui| {
                        if let Some(a) = crate::mouse_ui::part_menu(ui, &name) {
                            menu_action = Some((i, a));
                        }
                    });
                });
            }
        });
        if clicked_list {
            self.mouse.focus = crate::mouse_ui::DeleteFocus::Scene;
        }
        if let Some((i, a)) = menu_action {
            self.part_action(i, a);
        }
    }

    pub fn viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let alt = ui.input(|i| i.modifiers.alt);
        // the primary button is held down on the view (a click as well as a drag)
        let pressing = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        // limb posing (Sculpt step): a left-drag swings the chosen limb about its joint
        let posing = self.tab == Tab::Sculpt && self.pose_view && self.pose_joint.is_some() && !alt;
        if posing {
            let v0 = self.cam.view(rect);
            self.pose_view_drag(&v0, &resp);
        }
        let sculpting = self.tab == Tab::Sculpt && self.brush_on && !posing;
        // joints and cut planes: click to select, drag the gizmo handles (camera orbit is off while dragging one)
        // the draw tool owns the primary drag while it is on (pen / touch / mouse); Alt+drag still orbits
        let drawing = self.draw_cut_viewport(ui, &resp, rect) || (self.draw.active && !alt);
        let ghost_clicked = if drawing { false } else { self.xform_viewport(ui, &resp, rect, sculpting) };
        // the selected part's move / rotate / scale gizmo takes the pointer before the camera
        let part_used = !alt && !drawing && !sculpting && self.classic_gizmo_input(ui, &resp, rect);
        // mouse navigation: right-drag orbits, middle-drag or Shift+right-drag pans, and a left-drag
        // on empty space does what the toolbar's Orbit / Pan toggle says (Alt+left-drag always orbits)
        let shift = ui.input(|i| i.modifiers.shift);
        let left_nav = resp.dragged_by(egui::PointerButton::Primary) && (!sculpting || alt) && !posing && self.xdrag.is_none() && !drawing && !part_used;
        let orbit = (left_nav && (self.mouse.nav == crate::mouse_ui::NavMode::Orbit || alt)) || (resp.dragged_by(egui::PointerButton::Secondary) && !shift);
        let pan = (left_nav && self.mouse.nav == crate::mouse_ui::NavMode::Pan && !alt)
            || resp.dragged_by(egui::PointerButton::Middle)
            || (resp.dragged_by(egui::PointerButton::Secondary) && shift);
        // full, smooth orbit: no limit at the poles (upside down the side-to-side drag turns the other
        // way, so it still follows the hand), and a spin keeps coasting a moment after letting go
        let wrap = |a: f32| (a + 180.0).rem_euclid(360.0) - 180.0;
        let upside_down = self.cam.pitch.to_radians().cos() < 0.0;
        if orbit {
            let d = resp.drag_delta();
            let dyaw = if upside_down { d.x * 0.4 } else { -d.x * 0.4 };
            self.cam.yaw = wrap(self.cam.yaw + dyaw);
            self.cam.pitch = wrap(self.cam.pitch + d.y * 0.4);
            self.orbit_spin = (dyaw, d.y * 0.4);
        } else if !resp.dragged() && (self.orbit_spin.0.abs() > 0.02 || self.orbit_spin.1.abs() > 0.02) {
            self.cam.yaw = wrap(self.cam.yaw + self.orbit_spin.0);
            self.cam.pitch = wrap(self.cam.pitch + self.orbit_spin.1);
            self.orbit_spin = (self.orbit_spin.0 * 0.90, self.orbit_spin.1 * 0.90);
        } else if !resp.dragged() {
            self.orbit_spin = (0.0, 0.0);
        }
        if pan {
            self.orbit_spin = (0.0, 0.0);
        }
        if orbit {
        } else if pan {
            let d = resp.drag_delta();
            self.cam.pan(d.x, d.y, rect);
        }
        if resp.clicked() {
            self.mouse.focus = crate::mouse_ui::DeleteFocus::Scene;
        }
        // right-click (not drag): a menu for whatever is under the pointer
        if resp.secondary_clicked() {
            let view = self.cam.view(rect);
            self.mouse.ctx_target = Some(match resp.interact_pointer_pos().and_then(|p| self.pick(&view, p)) {
                Some(item) => {
                    self.sel_item = Some(item);
                    crate::mouse_ui::CtxTarget::Item(item)
                }
                None => match (resp.interact_pointer_pos(), &self.model) {
                    (Some(p), Some(model)) => {
                        let (o, d) = view.ray(p);
                        match mesh::raycast(model, o, d) {
                            Some((pi, _)) => {
                                self.selected = Some(pi);
                                crate::mouse_ui::CtxTarget::Part(pi)
                            }
                            None => crate::mouse_ui::CtxTarget::Empty,
                        }
                    }
                    _ => crate::mouse_ui::CtxTarget::Empty,
                },
            });
            self.mouse.focus = crate::mouse_ui::DeleteFocus::Scene;
        }
        resp.context_menu(|ui| self.viewport_menu(ui));
        let mut user_moved = orbit || pan;
        if resp.hovered() || resp.contains_pointer() {
            // mouse wheel and pinch-to-zoom (trackpad pinch / two-finger touch / Ctrl+wheel)
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if (pinch - 1.0).abs() > 1e-4 {
                self.cam.distance = (self.cam.distance / pinch).clamp(5.0, 2000.0);
                user_moved = true;
            } else if scroll != 0.0 {
                self.cam.distance = (self.cam.distance * (1.0 - scroll * 0.0015)).clamp(5.0, 2000.0);
                user_moved = true;
            }
        }
        // focus: a clicked joint (or a double-clicked limb) glides into the middle of the view; any
        // orbit / pan / zoom by hand takes over at once, so nothing snaps back while editing
        if ghost_clicked {
            if let Some(crate::xform::SelItem::Joint(i)) | Some(crate::xform::SelItem::Cut(i)) = self.sel_item {
                if let Some(s) = self.suggestions.get(i) {
                    self.cam_goal = Some((s.point, (s.diameter * 9.0).clamp(30.0, 90.0)));
                }
            }
        }
        if resp.double_clicked() && !drawing {
            if let (Some(pos), Some(model)) = (resp.interact_pointer_pos(), &self.model) {
                let (o, d) = self.cam.view(rect).ray(pos);
                if let Some((pi, _)) = mesh::raycast(model, o, d) {
                    let xfs = render::part_transforms(model, self.explode);
                    let (lo, hi) = model.parts[pi].bounds();
                    let c = xfs[pi].apply(mesh::scale(mesh::add(lo, hi), 0.5));
                    let size = mesh::length(mesh::sub(hi, lo));
                    self.cam_goal = Some((c, (size * 1.6).clamp(30.0, 160.0)));
                    self.selected = Some(pi);
                }
            }
        }
        if user_moved {
            self.cam_goal = None;
        }
        if let Some((goal, dist)) = self.cam_goal {
            let k = 0.22;
            self.cam.target = mesh::add(self.cam.target, mesh::scale(mesh::sub(goal, self.cam.target), k));
            self.cam.distance += (dist - self.cam.distance) * k;
            if mesh::length(mesh::sub(goal, self.cam.target)) < 0.05 && (dist - self.cam.distance).abs() < 0.1 {
                self.cam_goal = None;
            }
        }
        let view = self.cam.view(rect);
        self.brush_hover = None;
        let hover = resp.hover_pos().or(resp.interact_pointer_pos());
        // Place Ball Joint tool: the click places a ball joint instead of selecting
        let ball_click = self.steps.place_ball && resp.clicked() && !drawing;
        if ball_click {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.place_ball_at(&view, pos);
            }
        }
        // Grab brush: once a grab has started, the picked surface follows the pointer (no ray-cast)
        let grabbing = sculpting && self.brush == mesh::Brush::Grab && self.grab_pick.is_some() && resp.dragged_by(egui::PointerButton::Primary) && !alt;
        if grabbing {
            let d = resp.drag_delta();
            if d != egui::Vec2::ZERO {
                // move in the screen plane at the grabbed point's depth, so it stays under the pointer
                let at = self.grab_pick.as_ref().map(|g| g.3).unwrap_or(self.cam.target);
                let depth = mesh::dot(mesh::sub(at, view.eye), view.fwd).max(1.0);
                let k = depth / view.focal;
                let delta = mesh::add(mesh::scale(view.right, d.x * k), mesh::scale(view.up, -d.y * k));
                self.grab_move(delta);
            }
        }
        if let (Some(pos), Some(model)) = (hover, &self.model) {
            if !drawing && !ball_click && !grabbing && !part_used && (sculpting || (resp.clicked() && !ghost_clicked)) {
                let xfs = render::part_transforms(model, self.explode);
                let (o, d) = view.ray(pos);
                // rest pose: ray-cast the model directly (no copy, all cores) so brushes stay responsive on big meshes
                let rest = self.explode == 0.0 && model.parts.iter().all(|p| p.pose == [0.0; 3]);
                let hit = if rest {
                    crate::sculpt::raycast(model, o, d)
                } else {
                    let mut posed = model.clone();
                    for (i, p) in posed.parts.iter_mut().enumerate() {
                        for v in p.positions.iter_mut() {
                            *v = xfs[i].apply(*v);
                        }
                    }
                    crate::sculpt::raycast(&posed, o, d)
                };
                match hit {
                    Some((pi, hit)) => {
                        if resp.clicked() && !sculpting {
                            self.selected = if self.selected == Some(pi) { None } else { Some(pi) };
                        }
                        if sculpting {
                            // brush size: millimetres, or screen pixels turned into mm at the hit's depth
                            let radius = if self.sculpt_px_mode {
                                let depth = mesh::dot(mesh::sub(hit, view.eye), view.fwd).max(1.0);
                                (self.sculpt_px * depth / view.focal).clamp(0.2, 60.0)
                            } else {
                                self.radius
                            };
                            self.brush_hover = Some((hit, radius));
                            // a click dabs too (not only a drag), so a single tap carves
                            if (resp.dragged_by(egui::PointerButton::Primary) || pressing) && !alt {
                                if !self.stroke {
                                    self.push_undo();
                                    self.stroke = true;
                                }
                                let local = inverse_apply(&xfs[pi], hit);
                                if self.brush == mesh::Brush::Grab {
                                    // first frame of a grab: pick the surface under the brush
                                    if self.grab_pick.is_none() {
                                        self.grab_begin(pi, local, radius);
                                        if let Some(g) = self.grab_pick.as_mut() {
                                            g.3 = hit;
                                        }
                                    }
                                } else {
                                    // space dabs along the stroke (an eighth of the brush) so holding still doesn't keep piling up
                                    let spaced = self.last_dab.map(|p| mesh::length(mesh::sub(p, local)) >= radius * 0.125).unwrap_or(true);
                                    if spaced {
                                        self.last_dab = Some(local);
                                        // pen / touch pressure scales the strength (a mouse reports none)
                                        let pressure = ui.input(|i| i.raw.events.iter().rev().find_map(|e| if let egui::Event::Touch { force, .. } = e { *force } else { None })).unwrap_or(1.0);
                                        // only the vertices under the brush are touched, and only they are
                                        // re-sent to the graphics card
                                        self.fast_dab(pi, local, radius, pressure);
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
        if self.stroke && !resp.dragged() && !pressing {
            self.stroke = false;
            self.last_dab = None;
            // brushes only move vertices, so the watertight report can't change: no re-check (it
            // took seconds on multi-million-triangle figures)
            self.sculpt_stroke_end();
        }

        // live Mesh Containment for joints moved, scaled or mirrored (cheap: only changed ones)
        self.refresh_containment();
        let painter = ui.painter_at(rect);
        let cut_plane = (self.tab == Tab::Cut && self.oneoff_open).then_some((self.cut_point, self.cut_normal));
        let joint_marker = if self.tab == Tab::Joints { self.selected.and_then(|s| self.joint_list().into_iter().find(|j| j.1 == s)).map(|j| j.2) } else { None };
        let ghost = if self.joint_preview && matches!(self.tab, Tab::Joints | Tab::Test | Tab::Check) { 0.65 } else if matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check) { self.steps.ghost } else { 0.0 };
        let opts = DrawOptions { shading: self.shading, explode: self.explode, selected: self.selected, highlight: self.collisions.clone(), cut_plane, joint_marker, brush: self.brush_hover, ghosts: vec![], section: self.section_plane(), smooth: self.smooth_shading, sheet: false, ghost, gpu: Some(0) };
        let drawn = if self.steps.backdrop {
            // backdrop + grid first, then the reference photo, then the model on top of it
            let bg = DrawOptions { ghosts: vec![], highlight: vec![], ..opts.clone() };
            render::draw_scene(&painter, &self.cam, rect, None, &bg);
            let ctx = ui.ctx().clone();
            self.draw_guides(&painter, &view, rect, &ctx);
            render::draw_scene(&painter, &self.cam, rect, self.model.as_ref(), &DrawOptions { sheet: true, ..opts })
        } else {
            let n = render::draw_scene(&painter, &self.cam, rect, self.model.as_ref(), &opts);
            let ctx = ui.ctx().clone();
            self.draw_guides(&painter, &view, rect, &ctx);
            n
        };
        let tq = std::time::Instant::now();
        self.draw_joint_overlays(&painter, &view);
        let t1 = tq.elapsed().as_millis();
        self.draw_joint_preview(&painter, &view);
        let t2 = tq.elapsed().as_millis();
        if !self.draw.active {
            self.draw_xform_overlays(&painter, &view);
        }
        self.draw_classic_gizmo(ui, &painter, rect);
        let t3 = tq.elapsed().as_millis();
        self.draw_autoseg_overlay(&painter, &view);
        let t4 = tq.elapsed().as_millis();
        self.draw_cut_overlay(&painter, &view);
        let t5 = tq.elapsed().as_millis();
        if t5 > 100 {
            eprintln!("ActionCraft timing: viewport overlays slow (ms): joints {t1} preview {} handles {} autoseg {} cut {}", t2 - t1, t3 - t2, t4 - t3, t5 - t4);
        }

        // where the view info line goes: just below where the floating toolbar sits by default,
        // so the text never hides behind the icons (even when the toolbar has been moved)
        // embedded in the Cut Points page: a clean view (no toolbar, short hint)
        let embedded = self.tab == Tab::Checkpoints;
        let n_icons = if self.mouse.toolbar.customize { crate::toolbar::ToolId::ALL.len() } else { self.config.toolbar.visible().len() };
        let bar_lay = crate::toolbar::compute_layout(n_icons, self.mouse.toolbar.customize, (rect.width() - 20.0).max(240.0));
        let info_y = if embedded { rect.top() + 8.0 } else { rect.top() + 8.0 + bar_lay.bar_h + 6.0 };
        if embedded {
            painter.text(rect.left_top() + egui::vec2(8.0, 6.0), egui::Align2::LEFT_TOP, "3D · right-drag rotate · scroll zoom", egui::FontId::proportional(11.0), Color32::from_gray(150));
            return;
        }
        let hint = if self.draw.active {
            "Draw on the model (mouse, pen or touch) · drag a node to refine · Enter apply · Esc clear · Alt+drag orbit"
        } else if sculpting {
            "Drag on the model to sculpt · right-drag orbit · middle / Shift+right-drag pan · scroll zoom"
        } else {
            "Left-drag: orbit (or pan) · right-drag: orbit · middle / Shift+right-drag: pan · scroll: zoom · right-click: menu"
        };
        painter.text(rect.right_bottom() + egui::vec2(-12.0, -10.0), egui::Align2::RIGHT_BOTTOM, hint, egui::FontId::proportional(12.0), Color32::from_gray(150));
        painter.text(egui::pos2(rect.left() + 14.0, info_y), egui::Align2::LEFT_TOP, format!("{:?} view · {} triangles", self.shading, drawn), egui::FontId::proportional(12.0), Color32::from_gray(140));
        if let Some(sel) = self.selected.and_then(|s| self.model.as_ref().and_then(|m| m.parts.get(s))) {
            painter.text(egui::pos2(rect.left() + 14.0, info_y + 18.0), egui::Align2::LEFT_TOP, format!("Selected: {}", sel.name), egui::FontId::proportional(13.0), ACCENT);
        }
        if let Some(m) = &self.model {
            let (lo, hi) = m.bounds();
            let x = lo[0] - 12.0;
            if let (Some(a), Some(b)) = (view.project([x, lo[1], 0.0]), view.project([x, hi[1], 0.0])) {
                let col = Color32::from_rgb(140, 182, 248);
                painter.line_segment([a.0, b.0], egui::Stroke::new(1.5_f32, col));
                for p in [a.0, b.0] {
                    painter.line_segment([p - egui::vec2(5.0, 0.0), p + egui::vec2(5.0, 0.0)], egui::Stroke::new(1.5_f32, col));
                }
                // label at the middle of the height line, kept inside the viewport and clear of the toolbar
                let mid = egui::pos2((a.0.x + b.0.x) * 0.5, (a.0.y + b.0.y) * 0.5);
                let min_x = rect.left() + 60.0;
                let pos = egui::pos2((mid.x - 8.0).max(min_x), mid.y.clamp(info_y + 18.0, rect.bottom() - 30.0));
                painter.text(pos, egui::Align2::RIGHT_CENTER, format!("{:.0} mm", hi[1] - lo[1]), egui::FontId::proportional(13.0), col);
            }
        }
        // the floating, movable icon toolbar (painted last so it sits above the model and info text)
        self.viewport_toolbar(ui, rect, &painter);
    }

    /// Something runs in the background whose result the window must pick up soon.
    fn background_busy(&self) -> bool {
        self.loading.is_some()
            || self.scan_job.is_some()
            || self.cut_job.is_some()
            || self.shell_job.is_some()
            || self.joint_job.is_some()
            || self.collide_job.is_some()
            || self.collide_dirty.is_some()
            || self.contain_job.is_some()
            || !self.fit_jobs.is_empty()
            || self.sym_job.is_some()
            || self.manifold_job.is_some()
            || self.brain_task.is_some()
            || self.vision_task.is_some()
            || self.steps.ai_task.is_some()
            || self.steps.ai_test.is_some()
            || self.cam_goal.is_some()
            || self.orbit_spin != (0.0, 0.0)
            || matches!(self.blender_state, BlenderState::Starting)
            || self.bridge.as_ref().map(|b| b.busy > 0).unwrap_or(false)
            || self.limbs.split_job.is_some()
    }

    /// `--screenshot`: after ~120 frames (and once the Blender check is done), save the window and quit.
    ///
    /// A minimised window (or one whose first resize has not arrived yet) has a 0×0 framebuffer.
    /// Asking egui_glow for a screenshot in that state panics inside `read_screen_rgba`, so restore
    /// and size the window first, and only ask for the picture once a real framebuffer exists.
    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let blender_busy = matches!(self.blender_state, BlenderState::Starting) || self.startup_check_pending || self.loading.is_some() || self.scan_job.is_some() || self.cut_job.is_some() || self.shell_job.is_some() || self.joint_job.is_some() || self.collide_job.is_some() || self.collide_dirty.is_some() || crate::app::STARTUP_OPEN.lock().map(|o| o.is_some()).unwrap_or(false) || self.bridge.as_ref().map(|b| b.busy > 0).unwrap_or(false);
        let Some(shot) = self.shot.as_mut() else { return };
        shot.frames += 1;
        let waited = shot.started.elapsed().as_secs_f32();
        let (viewport_size, minimized) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.inner_rect.map(|r| r.size()), vp.minimized)
        });
        let sized = viewport_size.map(|s| s.x >= 2.0 && s.y >= 2.0).unwrap_or(false);
        if !shot.requested && (!sized || minimized == Some(true)) {
            // Only nudge the window occasionally, so we never fight the window manager.
            if shot.frames == 1 || shot.frames % 30 == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)));
            }
            ctx.request_repaint();
        }
        let drag_wait = std::env::var_os("ACTIONCRAFT_DRAG_TEST").is_some() && !DRAG_TEST_DONE.load(std::sync::atomic::Ordering::Relaxed);
        if !shot.requested && !drag_wait && shot.frames >= 120 && sized && minimized != Some(true) && (!blender_busy || waited > std::env::var("ACTIONCRAFT_SHOT_WAIT").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(50.0)) {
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
            if img.size[0] == 0 || img.size[1] == 0 {
                // Never write an empty PNG; wait for the next real frame instead.
                shot.requested = false;
                ctx.request_repaint();
                return;
            }
            if std::env::var_os("ACTIONCRAFT_PRINT_PARTS").is_some() {
                if let Some(m) = &self.model {
                    for p in &m.parts {
                        let (a, b) = p.bounds();
                        eprintln!("ActionCraft part {:<16} x {:6.1}..{:6.1}  y {:6.1}..{:6.1}  {} tris", p.name, a[0], b[0], a[1], b[1], p.tris.len());
                    }
                }
            }
            if std::env::var("ACTIONCRAFT_CUT_MODE").as_deref() == Ok("drag") {
                if let Some(s) = self.suggestions.first() {
                    eprintln!("ActionCraft: pin 0 ({}) ends at {:?}", s.name(), s.point);
                }
            }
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
        // Finish before the 90-second watchdog used by automated checks, even if the window never
        // becomes drawable or a background job is still running.
        if (shot.requested || !sized) && waited > 25.0 + std::env::var("ACTIONCRAFT_SHOT_WAIT").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(50.0) {
            eprintln!("ActionCraft: screenshot timed out (window {}×{}, minimised {:?})", viewport_size.map(|s| s.x).unwrap_or(0.0), viewport_size.map(|s| s.y).unwrap_or(0.0), minimized);
            std::process::exit(2);
        }
    }
}
