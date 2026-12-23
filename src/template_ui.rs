//! "Import Custom Joint Template" window, the "My Templates" list in Add Joints, and applying templates.

use crate::app::*;
use crate::blender::{self, Job, JobResult};
use crate::mesh::*;
use crate::render::{self, Camera, DrawOptions, Shading};
use crate::templates::{self, TemplateManifest};
use crate::ui::section;
use eframe::egui::{self, Color32, RichText, Sense, Stroke};
use serde_json::json;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportMode {
    /// one male mesh; Blender makes the socket cutter
    Single,
    /// separate male, cutter and optional insert meshes
    Paired,
    /// a .blend with objects named Male / Cutter / Insert
    Blend,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Handle {
    Pivot,
    Axis,
    Hinge,
}

pub struct TemplateDraft {
    pub mode: ImportMode,
    pub files: [Option<PathBuf>; 3],
    pub blend: Option<PathBuf>,
    pub model: Option<Model>,
    pub pivot: V3,
    pub axis: V3,
    pub hinge_deg: f32,
    pub name: String,
    pub motion: String,
    pub exact: bool,
    pub rom: [f32; 2],
    pub cam: Camera,
    pub show_cutter: bool,
    pub busy: bool,
    pub status: String,
    drag: Option<Handle>,
}

impl Default for TemplateDraft {
    fn default() -> Self {
        Self {
            mode: ImportMode::Single,
            files: [None, None, None],
            blend: None,
            model: None,
            pivot: [0.0; 3],
            axis: [0.0, 1.0, 0.0],
            hinge_deg: 0.0,
            name: "My joint".into(),
            motion: "swivel".into(),
            exact: false,
            rom: [0.0, 0.0],
            cam: Camera { yaw: 35.0, pitch: 20.0, distance: 40.0, target: [0.0; 3], fov_deg: 38.0 },
            show_cutter: true,
            busy: false,
            status: "Pick the joint mesh(es), then 'Load into preview'.".into(),
            drag: None,
        }
    }
}

impl TemplateDraft {
    /// Hinge axis: perpendicular to the insertion axis, spun by hinge_deg (same rule as placed joints).
    pub fn hinge_axis(&self) -> V3 {
        let n = normalize(self.axis);
        let base = if dot(n, [1.0, 0.0, 0.0]).abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let x = normalize(sub(base, scale(n, dot(base, n))));
        rotate_axis(x, n, self.hinge_deg.to_radians())
    }
    fn male(&self) -> Option<&Part> {
        self.model.as_ref()?.parts.iter().find(|p| p.name.starts_with("Male"))
    }
    /// Set Pivot Center: middle of the male part.
    pub fn pivot_center(&mut self) {
        if let Some(m) = self.male() {
            self.pivot = m.centroid();
        }
    }
    /// Pivot to the base of the male part along the insertion axis (where it meets the cut plane).
    pub fn pivot_base(&mut self) {
        let n = normalize(self.axis);
        let Some(m) = self.male() else { return };
        let lo = m.positions.iter().map(|p| dot(*p, n)).fold(f32::MAX, f32::min);
        let base: Vec<&V3> = m.positions.iter().filter(|p| dot(**p, n) < lo + 0.6).collect();
        if base.is_empty() {
            return;
        }
        let mut c = [0.0; 3];
        for p in &base {
            c = add(c, **p);
        }
        c = scale(c, 1.0 / base.len() as f32);
        self.pivot = add(c, scale(n, lo - dot(c, n)));
    }
    /// Point the insertion axis along the male part's longest direction (away from the pivot).
    pub fn auto_axis(&mut self) {
        let Some(m) = self.male() else { return };
        let (lo, hi) = m.bounds();
        let ext = sub(hi, lo);
        let k = (0..3).max_by(|a, b| ext[*a].partial_cmp(&ext[*b]).unwrap()).unwrap();
        let mut a = [0.0; 3];
        a[k] = 1.0;
        let c = m.centroid();
        if dot(sub(c, self.pivot), a) < 0.0 {
            a[k] = -1.0;
        }
        self.axis = a;
    }
}

impl App {
    pub fn open_template_importer(&mut self) {
        self.tpl_draft = Some(TemplateDraft::default());
    }

    fn load_draft_preview(&mut self) {
        let Some(d) = self.tpl_draft.as_mut() else { return };
        let Some(bridge) = self.bridge.as_mut() else {
            d.status = "Importing joint templates needs Blender (Find Blender… in the top bar).".into();
            return;
        };
        let out = bridge.temp("template_preview.obj");
        let s = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().to_string());
        let params = match d.mode {
            ImportMode::Blend => json!({"blend": s(&d.blend)}),
            _ => json!({"files": {"male": s(&d.files[0]), "cutter": if d.mode == ImportMode::Paired { s(&d.files[1]) } else { None }, "insert": s(&d.files[2])}}),
        };
        bridge.submit(Job { op: "template_import".into(), input: None, output: Some(out.to_string_lossy().into()), params }, "template_import");
        d.busy = true;
        d.status = "Blender is loading the joint…".into();
    }

    fn save_draft(&mut self) {
        let clearance = self.settings().swivel;
        let Some(d) = self.tpl_draft.as_mut() else { return };
        let (Some(model), Some(bridge)) = (d.model.as_ref(), self.bridge.as_mut()) else { return };
        let id = templates::new_id(&d.name);
        let dir = templates::library_dir().join(&id);
        let input = bridge.temp("template_draft.obj");
        if let Err(e) = save_obj(model, &input, false) {
            d.status = format!("Could not write the draft: {e}");
            return;
        }
        let mode = if d.mode == ImportMode::Single { "single" } else { "paired" };
        bridge.submit(
            Job {
                op: "template_save".into(),
                input: Some(input.to_string_lossy().into()),
                output: None,
                params: json!({
                    "out_dir": dir.to_string_lossy(), "name": d.name, "mode": mode,
                    "pivot": blender::to_blender(d.pivot), "axis": blender::to_blender(d.axis),
                    "hinge_axis": blender::to_blender(d.hinge_axis()), "clearance_mm": clearance,
                    "id": id,
                }),
            },
            "template_save",
        );
        d.busy = true;
        d.status = format!("Blender is saving '{}'…", d.name);
    }

    /// Results of the template_import / template_save jobs.
    pub fn template_result(&mut self, r: &JobResult) {
        let clearance = self.settings().swivel;
        let Some(d) = self.tpl_draft.as_mut() else { return };
        d.busy = false;
        if !r.ok {
            d.status = r.message.clone();
            self.warn(format!("Joint template: {}", r.message));
            return;
        }
        if r.tag == "template_import" {
            let Some(out) = r.output.clone() else { return };
            match load_obj(&out) {
                Ok(mut m) => {
                    for p in &mut m.parts {
                        p.color = match p.name.as_str() {
                            n if n.starts_with("Male") => [240, 170, 70],
                            n if n.starts_with("Cutter") => [150, 150, 170],
                            _ => [120, 200, 240],
                        };
                    }
                    let (lo, hi) = m.bounds();
                    d.cam.frame(lo, hi);
                    d.cam.distance = d.cam.distance.max(15.0);
                    d.model = Some(m);
                    d.auto_axis_and_pivot();
                    d.status = format!("{}. Set the pivot (on the cut plane), insertion axis and hinge axis, then save.", r.message);
                }
                Err(e) => d.status = format!("Couldn't read the loaded joint: {e}"),
            }
            return;
        }
        // template_save
        let rep = &r.report;
        let id = rep.get("dir").and_then(|v| v.as_str()).and_then(|p| PathBuf::from(p).file_name().map(|s| s.to_string_lossy().to_string())).unwrap_or_default();
        let m = TemplateManifest {
            id: id.clone(),
            name: d.name.clone(),
            mode: if d.mode == ImportMode::Single { "single".into() } else { "paired".into() },
            motion: d.motion.clone(),
            size_mode: if d.exact { "exact".into() } else { "auto".into() },
            clearance_mm: clearance,
            width_mm: rep.get("width_mm").and_then(|v| v.as_f64()).unwrap_or(5.0) as f32,
            length_mm: rep.get("length_mm").and_then(|v| v.as_f64()).unwrap_or(5.0) as f32,
            rom: if d.motion == "swivel" { [0.0, 0.0] } else { d.rom },
            has_insert: d.model.as_ref().map(|m| m.parts.iter().any(|p| p.name.starts_with("Insert"))).unwrap_or(false),
            created_unix: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_secs()).unwrap_or(0),
            source_files: d.files.iter().chain(std::iter::once(&d.blend)).flatten().map(|p| p.display().to_string()).collect(),
        };
        let saved = templates::save_manifest(&m).and_then(|_| templates::write_thumbnail(&m));
        match saved {
            Ok(()) => {
                d.status = format!("Saved to My Templates: {}", r.message);
                self.templates = templates::list();
                self.template_thumbs.remove(&id);
                self.joint_template = Some(id);
                self.joint_template_exact = m.size_mode == "exact";
                self.good(format!("{} It's in Add Joints → My Templates.", r.message));
            }
            Err(e) => {
                d.status = format!("Saved the meshes but not the manifest: {e}");
            }
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, m: &TemplateManifest) -> Option<egui::TextureHandle> {
        if let Some(t) = self.template_thumbs.get(&m.id) {
            return Some(t.clone());
        }
        let img = image::open(m.dir().join("thumb.png")).ok()?.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(format!("tpl-{}", m.id), ci, egui::TextureOptions::LINEAR);
        self.template_thumbs.insert(m.id.clone(), t.clone());
        Some(t)
    }

    /// "My Templates" in the Add Joints tab.
    pub fn my_templates_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "My Templates");
        if big_button_local(ui, "📥 Import Custom Joint Template…") {
            self.open_template_importer();
        }
        if self.templates.is_empty() {
            ui.label(RichText::new("Your own joint meshes (.stl, .obj, .glb, .blend) appear here once saved.").size(12.0).color(Color32::from_gray(150)));
            return;
        }
        let list = self.templates.clone();
        let mut delete = None;
        for m in &list {
            let tex = self.thumb(ui.ctx(), m);
            let chosen = self.joint_template.as_deref() == Some(m.id.as_str());
            let row = ui.horizontal(|ui| {
                match tex {
                    Some(t) => {
                        ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(40.0, 40.0)));
                    }
                    None => {
                        crate::icons::joint_icon(ui, m.behaves_like(), 40.0, ACCENT);
                    }
                }
                ui.vertical(|ui| {
                    if ui.radio(chosen, RichText::new(&m.name).strong()).clicked() {
                        self.joint_template = if chosen { None } else { Some(m.id.clone()) };
                        self.joint_template_exact = m.size_mode == "exact";
                    }
                    ui.label(RichText::new(format!("{} · {} · {:.1} mm wide · {}", m.motion, if m.mode == "single" { "auto cutter" } else { "own cutter" }, m.width_mm, if m.has_insert { "with insert" } else { "no insert" })).size(11.0).color(Color32::from_gray(150)));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("🗑").on_hover_text("Delete this template (asks first)").clicked() {
                        self.mouse.pending = Some(crate::mouse_ui::PendingDelete::Template(m.clone()));
                    }
                });
            });
            // click to select (the Delete key then acts on it), right-click for the menu
            let r = row.response.interact(egui::Sense::click());
            if r.clicked() {
                self.mouse.focus = crate::mouse_ui::DeleteFocus::Template(m.id.clone());
            }
            r.context_menu(|ui| {
                ui.label(RichText::new(&m.name).strong());
                ui.separator();
                if ui.button(if chosen { "Stop using this template" } else { "Use for new joints" }).clicked() {
                    self.joint_template = if chosen { None } else { Some(m.id.clone()) };
                    self.joint_template_exact = m.size_mode == "exact";
                    ui.close_menu();
                }
                if ui.button("Open its folder").clicked() {
                    let _ = crate::references::open_folder(&m.dir());
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(RichText::new("🗑 Delete…").color(Color32::from_rgb(255, 120, 110))).clicked() {
                    self.mouse.pending = Some(crate::mouse_ui::PendingDelete::Template(m.clone()));
                    ui.close_menu();
                }
            });
            let _ = &mut delete;
        }
        if self.joint_template.is_some() {
            ui.horizontal(|ui| {
                ui.label("Size:");
                ui.selectable_value(&mut self.joint_template_exact, false, "Auto-fit to limb (55–70%)");
                ui.selectable_value(&mut self.joint_template_exact, true, "Exact 1:1 mm");
            });
            ui.label(RichText::new("The template replaces the built-in joint in 'Build … here' and in joints you set to it.").size(11.5).color(Color32::from_gray(150)));
        }
        if let Some(m) = delete {
            match templates::delete(&m) {
                Ok(()) => {
                    if self.joint_template.as_deref() == Some(m.id.as_str()) {
                        self.joint_template = None;
                    }
                    self.templates = templates::list();
                    self.good(format!("Deleted template {}", m.name));
                }
                Err(e) => self.warn(format!("Couldn't delete {}: {e}", m.name)),
            }
        }
    }

    /// The import / setup window.
    pub fn template_window(&mut self, ctx: &egui::Context) {
        if self.tpl_draft.is_none() {
            return;
        }
        let mut open = true;
        let mut load = false;
        let mut save = false;
        let clearance = self.settings().swivel;
        let profile = format!("{:?}", self.material);
        egui::Window::new("📥 Import Custom Joint Template").open(&mut open).default_size([720.0, 620.0]).collapsible(false).show(ctx, |ui| {
            let d = self.tpl_draft.as_mut().unwrap();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.mode, ImportMode::Single, "Single mesh (auto cutter)");
                ui.selectable_value(&mut d.mode, ImportMode::Paired, "Male + cutter (+ insert)");
                ui.selectable_value(&mut d.mode, ImportMode::Blend, ".blend (Male / Cutter / Insert)");
            });
            let filter = ["stl", "obj", "glb", "gltf", "blend", "ply", "fbx"];
            let pick = |ui: &mut egui::Ui, label: &str, slot: &mut Option<PathBuf>| {
                ui.horizontal(|ui| {
                    if ui.button(label).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("3D model", &filter).pick_file() {
                            *slot = Some(p);
                        }
                    }
                    ui.label(RichText::new(slot.as_ref().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).unwrap_or_else(|| "—".into())).size(12.0));
                });
            };
            match d.mode {
                ImportMode::Blend => {
                    let mut b = d.blend.take();
                    pick(ui, ".blend file…", &mut b);
                    d.blend = b;
                }
                _ => {
                    let [mut m, mut c, mut i] = std::mem::take(&mut d.files);
                    pick(ui, "Male part…", &mut m);
                    if d.mode == ImportMode::Paired {
                        pick(ui, "Female socket / cutter…", &mut c);
                    }
                    pick(ui, "Centre insert / pin (optional)…", &mut i);
                    d.files = [m, c, i];
                }
            }
            if d.mode == ImportMode::Single {
                ui.label(RichText::new(format!("The socket cutter is made by growing the male part outward by the {profile} clearance ({clearance:.2} mm) plus a smooth entry chamfer.")).size(11.5).color(Color32::from_gray(160)));
            } else {
                ui.label(RichText::new("Your cutter and insert keep their exact alignment and built-in tolerances.").size(11.5).color(Color32::from_gray(160)));
            }
            let ready = match d.mode {
                ImportMode::Blend => d.blend.is_some(),
                ImportMode::Single => d.files[0].is_some(),
                ImportMode::Paired => d.files[0].is_some() && d.files[1].is_some(),
            };
            if ui.add_enabled(ready && !d.busy, egui::Button::new("Load into preview")).clicked() {
                load = true;
            }
            ui.separator();
            ui.horizontal_top(|ui| {
                draft_preview(ui, d);
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    ui.label(RichText::new("Pivot & axes").strong().color(ACCENT));
                    ui.label(RichText::new("White dot = pivot (sits on the cut plane) · yellow = insertion / swivel axis · cyan = hinge axis. Drag them in the preview.").size(11.0).color(Color32::from_gray(150)));
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Set Pivot Center").clicked() {
                            d.pivot_center();
                        }
                        if ui.small_button("Pivot to base").clicked() {
                            d.pivot_base();
                        }
                        if ui.small_button("Flip Insertion Axis").clicked() {
                            d.axis = scale(d.axis, -1.0);
                        }
                        if ui.small_button("Align Hinge Axis").on_hover_text("Turn the hinge axis 90°").clicked() {
                            d.hinge_deg = ((d.hinge_deg + 90.0 + 180.0).rem_euclid(360.0)) - 180.0;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Axis");
                        for (l, a) in [("+X", [1.0, 0.0, 0.0]), ("+Y", [0.0, 1.0, 0.0]), ("+Z", [0.0, 0.0, 1.0]), ("−Y", [0.0, -1.0, 0.0])] {
                            if ui.small_button(l).clicked() {
                                d.axis = a;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Pivot");
                        for k in 0..3 {
                            ui.add(egui::DragValue::new(&mut d.pivot[k]).speed(0.05).fixed_decimals(2));
                        }
                    });
                    ui.add(egui::Slider::new(&mut d.hinge_deg, -180.0..=180.0).text("Hinge axis").suffix("°"));
                    ui.separator();
                    ui.label(RichText::new("Template").strong().color(ACCENT));
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut d.name);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Moves like");
                        for m in ["swivel", "hinge", "ball"] {
                            ui.selectable_value(&mut d.motion, m.to_string(), m);
                        }
                    });
                    if d.motion != "swivel" {
                        ui.horizontal(|ui| {
                            ui.label("Range");
                            ui.add(egui::DragValue::new(&mut d.rom[0]).range(-180.0..=0.0).suffix("°"));
                            ui.label("to");
                            ui.add(egui::DragValue::new(&mut d.rom[1]).range(0.0..=180.0).suffix("°"));
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Default size");
                        ui.selectable_value(&mut d.exact, false, "Auto-fit");
                        ui.selectable_value(&mut d.exact, true, "Exact 1:1");
                    });
                    ui.checkbox(&mut d.show_cutter, "Show cutter");
                    if ui.add_enabled(d.model.is_some() && !d.busy && !d.name.trim().is_empty(), egui::Button::new(RichText::new("💾 Save to My Templates").strong())).clicked() {
                        save = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                if d.busy {
                    ui.spinner();
                }
                ui.label(RichText::new(&d.status).color(Color32::from_rgb(150, 200, 255)));
            });
        });
        if load {
            self.load_draft_preview();
        }
        if save {
            self.save_draft();
        }
        if !open {
            self.tpl_draft = None;
        }
    }
}

impl App {
    /// Scripted end-to-end check (--template-demo): import a sample custom peg, set its pivot/axis,
    /// save it to My Templates, then apply it to the left bicep of a one-piece figure.
    pub fn start_template_demo(&mut self, keep_window: bool) {
        let dir = std::env::temp_dir().join("ac_template_demo");
        let _ = std::fs::create_dir_all(&dir);
        let stl = dir.join("star_peg.stl");
        let peg = templates::sample_custom_peg();
        if let Err(e) = save_stl(&[&peg], &stl) {
            self.warn(format!("Template demo: {e}"));
            return;
        }
        let mut d = TemplateDraft { name: "Star Peg (demo)".into(), ..Default::default() };
        d.files[0] = Some(stl);
        self.tpl_draft = Some(d);
        self.tab = Tab::Joints;
        self.demo_stage = if keep_window { 11 } else { 1 };
        self.load_draft_preview();
    }

    pub fn template_demo_step(&mut self, r: &JobResult) {
        if self.demo_stage == 0 || !r.ok {
            return;
        }
        let keep = self.demo_stage >= 10;
        match (self.demo_stage % 10, r.tag.as_str()) {
            (1, "template_import") => {
                if let Some(d) = self.tpl_draft.as_mut() {
                    // the sample stands on its base pointing up: pivot on the base, insert along +Y
                    d.axis = [0.0, 1.0, 0.0];
                    d.pivot_base();
                    d.hinge_deg = 0.0;
                }
                self.demo_stage += 1;
                self.save_draft();
            }
            (2, "template_save") => {
                self.demo_stage += 1;
                let mut fig = crate::mesh::test_figure();
                let mut one = Part::new("Figure", [200, 180, 160]);
                for p in &fig.parts {
                    one.append(p);
                }
                fig.parts = vec![one];
                fig.name = "Test Figure, one piece (140 mm)".into();
                self.load_model(fig, "One-piece Test Figure");
                self.scan_method = crate::scan_ui::ScanMethod::BuiltIn;
                self.start_scan();
                self.tab = Tab::Joints;
                let id = self.joint_template.clone();
                if let Some(i) = self.suggestions.iter().position(|s| s.name() == "Bicep L") {
                    if let Some(t) = id.as_ref().and_then(|id| self.templates.iter().find(|t| &t.id == id)).cloned() {
                        self.suggestions[i].template = Some(t.id.clone());
                        self.suggestions[i].kind = t.behaves_like();
                        self.suggestions[i].template_exact = false;
                        self.sugg_sel = Some(i);
                        let p = self.suggestions[i].point;
                        self.apply_one(i);
                        self.cam.target = p;
                        self.cam.distance = 60.0;
                        self.cam.yaw = 60.0;
                        self.cam.pitch = 10.0;
                        self.explode = 0.35;
                    }
                }
                if !keep {
                    self.tpl_draft = None;
                }
            }
            _ => {}
        }
    }
}

impl TemplateDraft {
    pub fn auto_axis_and_pivot(&mut self) {
        // a first guess the user can adjust: base of the male part, pointing along its length
        self.pivot = self.male().map(|m| m.centroid()).unwrap_or([0.0; 3]);
        self.auto_axis();
        self.pivot_base();
    }
}

fn big_button_local(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add_sized([ui.available_width(), 28.0], egui::Button::new(RichText::new(text).strong())).clicked()
}

/// Small 3D preview of the draft with draggable pivot / insertion-axis / hinge-axis handles.
fn draft_preview(ui: &mut egui::Ui, d: &mut TemplateDraft) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(420.0, 360.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut shown = d.model.clone();
    if let Some(m) = shown.as_mut() {
        for p in &mut m.parts {
            if p.name.starts_with("Cutter") {
                p.visible = d.show_cutter;
            }
        }
    }
    let opts = DrawOptions {
        shading: if d.show_cutter { Shading::XRay } else { Shading::Solid },
        explode: 0.0,
        selected: None,
        highlight: vec![],
        cut_plane: None,
        joint_marker: None,
        brush: None,
        ghosts: vec![],
        section: None,
        smooth: true,
        sheet: false,
        ghost: 0.0,
        gpu: Some(1),
    };
    render::draw_scene(&painter, &d.cam, rect, shown.as_ref(), &opts);
    if d.model.is_none() {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "No joint loaded yet", egui::FontId::proportional(14.0), Color32::from_gray(150));
        return;
    }
    let view = d.cam.view(rect);
    let size = d.model.as_ref().map(|m| {
        let (lo, hi) = m.bounds();
        length(sub(hi, lo))
    }).unwrap_or(10.0);
    let len = size * 0.6;
    let pv = view.project(d.pivot).map(|p| p.0);
    let ax = view.project(add(d.pivot, scale(normalize(d.axis), len))).map(|p| p.0);
    let hx = view.project(add(d.pivot, scale(d.hinge_axis(), len * 0.7))).map(|p| p.0);
    // cut plane hint through the pivot
    let n = normalize(d.axis);
    let u = perpendicular(n);
    let v = cross(n, u);
    let ring: Vec<egui::Pos2> = (0..24).filter_map(|i| {
        let t = i as f32 / 24.0 * std::f32::consts::TAU;
        view.project(add(d.pivot, add(scale(u, t.cos() * len * 0.5), scale(v, t.sin() * len * 0.5)))).map(|p| p.0)
    }).collect();
    if ring.len() == 24 {
        painter.add(egui::Shape::convex_polygon(ring, Color32::from_rgba_unmultiplied(255, 90, 60, 35), Stroke::new(1.0_f32, Color32::from_rgb(255, 120, 80))));
    }
    if let (Some(p), Some(a)) = (pv, ax) {
        painter.arrow(p, a - p, Stroke::new(2.5_f32, Color32::from_rgb(255, 220, 90)));
        painter.circle(a, 6.0, Color32::from_rgb(255, 220, 90), Stroke::new(1.5_f32, Color32::BLACK));
    }
    if let (Some(p), Some(h)) = (pv, hx) {
        painter.line_segment([p, h], Stroke::new(2.0_f32, Color32::from_rgb(90, 230, 230)));
        painter.circle_stroke(h, 6.5, Stroke::new(2.5_f32, Color32::from_rgb(90, 230, 230)));
    }
    if let Some(p) = pv {
        painter.circle(p, 6.0, Color32::WHITE, Stroke::new(1.5_f32, Color32::BLACK));
    }
    painter.text(rect.left_bottom() + egui::vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, "drag: orbit · scroll: zoom · drag handles to set pivot/axes", egui::FontId::proportional(11.0), Color32::from_gray(150));
    // interaction
    if resp.drag_started_by(egui::PointerButton::Primary) {
        if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
            let near = |q: Option<egui::Pos2>| q.map(|q| (q - o).length() < 11.0).unwrap_or(false);
            d.drag = if near(pv) { Some(Handle::Pivot) } else if near(ax) { Some(Handle::Axis) } else if near(hx) { Some(Handle::Hinge) } else { None };
        }
    }
    if !resp.dragged() {
        d.drag = None;
    }
    let dd = resp.drag_delta();
    if resp.dragged_by(egui::PointerButton::Primary) {
        let depth = dot(sub(d.pivot, view.eye), view.fwd).max(1.0);
        let k = depth / view.focal;
        let mv = add(scale(view.right, dd.x * k), scale(view.up, -dd.y * k));
        match d.drag {
            Some(Handle::Pivot) => d.pivot = add(d.pivot, mv),
            Some(Handle::Axis) => {
                let tip = add(add(d.pivot, scale(normalize(d.axis), len)), mv);
                d.axis = normalize(sub(tip, d.pivot));
            }
            Some(Handle::Hinge) => {
                if let (Some(p), Some(pp)) = (pv, resp.interact_pointer_pos()) {
                    let prev = pp - dd;
                    let a1 = (prev.y - p.y).atan2(prev.x - p.x);
                    let a2 = (pp.y - p.y).atan2(pp.x - p.x);
                    let mut da = (a2 - a1).to_degrees();
                    if da > 180.0 {
                        da -= 360.0;
                    }
                    if da < -180.0 {
                        da += 360.0;
                    }
                    let toward = dot(d.axis, sub(view.eye, d.pivot)) > 0.0;
                    d.hinge_deg = ((d.hinge_deg + if toward { -da } else { da }) + 540.0).rem_euclid(360.0) - 180.0;
                }
            }
            None => {
                d.cam.yaw -= dd.x * 0.4;
                d.cam.pitch = (d.cam.pitch + dd.y * 0.4).clamp(-89.0, 89.0);
            }
        }
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            d.cam.distance = (d.cam.distance * (1.0 - scroll * 0.0015)).clamp(3.0, 500.0);
        }
    }
}

// ================================================================ Design Learner (native Rust)

use crate::learn::{self, LearnMode, LearnedItem};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Import & Learn from 3D Model: window state and the background learning job.
pub struct LearnState {
    pub open: bool,
    pub mode: LearnMode,
    pub name: String,
    pub items: Vec<LearnedItem>,
    pub thumbs: std::collections::HashMap<String, egui::TextureHandle>,
    pub rename: Option<(String, String)>,
    /// (receiver, cancel flag, started, file name)
    pub task: Option<(std::sync::mpsc::Receiver<Result<LearnedItem, String>>, Arc<AtomicBool>, std::time::Instant, String)>,
    pub loaded: bool,
}

impl Default for LearnState {
    fn default() -> Self {
        Self { open: false, mode: LearnMode::Joint, name: String::new(), items: Vec::new(), thumbs: Default::default(), rename: None, task: None, loaded: false }
    }
}

impl App {
    /// Load a model file natively and learn from it on a background thread (the window stays live).
    pub fn start_learning(&mut self, path: PathBuf) {
        let mode = self.learn.mode;
        let name = if self.learn.name.trim().is_empty() { crate::mesh::file_stem(&path) } else { self.learn.name.trim().to_string() };
        let clearance = self.settings().swivel;
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let src = file.clone();
        std::thread::spawn(move || {
            let res = crate::formats::load_any(&path).and_then(|m| {
                if c2.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                learn::learn(&m, mode, &name, &src, clearance)
            });
            if c2.load(Ordering::Relaxed) {
                if let Ok(item) = &res {
                    let _ = learn::delete(item);
                }
                let _ = tx.send(Err("Cancelled".into()));
                return;
            }
            let _ = tx.send(res);
        });
        self.learn.task = Some((rx, cancel, std::time::Instant::now(), file.clone()));
        self.info(format!("Learning from {file} ({}) at full resolution…", mode.label()));
    }

    pub fn poll_learning(&mut self) {
        let Some((rx, _, t0, _)) = &self.learn.task else { return };
        let Ok(res) = rx.try_recv() else { return };
        let secs = t0.elapsed().as_secs_f32();
        self.learn.task = None;
        match res {
            Ok(item) => {
                self.good(format!(
                    "Learned \"{}\" as a {} from {} part(s), {} triangles (all kept) in {secs:.1} s. {}",
                    item.name,
                    item.mode.saves_as(),
                    item.parts,
                    item.triangles,
                    item.notes.first().cloned().unwrap_or_default()
                ));
                self.templates = crate::templates::list();
                self.learn.items = learn::list();
            }
            Err(e) => self.warn(format!("Design Learner: {e}")),
        }
    }

    fn learned_thumb(&mut self, ctx: &egui::Context, item: &LearnedItem) -> Option<egui::TextureHandle> {
        if let Some(t) = self.learn.thumbs.get(&item.id) {
            return Some(t.clone());
        }
        let img = image::open(item.dir().join("thumb.png")).ok()?.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(format!("learn-{}", item.id), ci, egui::TextureOptions::LINEAR);
        self.learn.thumbs.insert(item.id.clone(), t.clone());
        Some(t)
    }

    /// Apply Learned Style to Current Figure.
    pub fn apply_learned(&mut self, item: &LearnedItem) {
        let Some(m) = self.model.clone() else { return };
        let (lo, hi) = m.bounds();
        let h = hi[1] - lo[1];
        let cx = (lo[0] + hi[0]) * 0.5;
        let zc = (lo[2] + hi[2]) * 0.5;
        match item.mode {
            LearnMode::Joint => {
                let Some(t) = self.templates.iter().find(|t| Some(&t.id) == item.template_id.as_ref()).cloned() else {
                    self.warn("This learned joint's template is missing.");
                    return;
                };
                let like = t.behaves_like();
                let mut n = 0;
                for s in self.suggestions.iter_mut().filter(|s| s.kind == like || (like == crate::settings::JointKind::Hinge && s.kind == crate::settings::JointKind::DoublePin)) {
                    s.template = Some(t.id.clone());
                    s.template_exact = false;
                    n += 1;
                }
                self.good(if n > 0 {
                    format!("\"{}\" is now used for {n} {} joint(s), auto-scaled to each limb", t.name, like.label())
                } else {
                    format!("\"{}\" is in My Templates; suggest joints (Step 4) to use it on every {} joint", t.name, like.label())
                });
            }
            LearnMode::LimbSplit => {
                self.manual_cuts.clear();
                for c in &item.cuts {
                    let mut p = [cx + c.side * h, lo[1] + c.height * h, zc];
                    if let Some(ti) = crate::scan_ui::find_target(&m, p, 0.05 * h) {
                        if let Some((cc, _, _)) = crate::anatomy::snap_to_center(&m.parts[ti], p, c.normal, 5.0) {
                            p = cc;
                        }
                    }
                    self.manual_cuts.push(crate::xform::CutPlane { name: c.name.clone(), point: p, normal: normalize(c.normal), hinge_deg: 0.0, reach: (0.03 * h).clamp(2.0, 8.0), enabled: true, auto: true, role: crate::xform::CutRole::General });
                }
                self.tab = Tab::Cut;
                self.good(format!("{} learned cut plane(s) placed on this figure. Check them, then click ✂ Cut Parts Now.", item.cuts.len()));
            }
            LearnMode::Torso => {
                if item.dims.get("clamshell").copied().unwrap_or(0.0) > 0.5 {
                    self.clam.chosen.insert("Torso".into());
                }
                if let Some(p) = item.dims.get("registration_pins") {
                    self.clam.pins = (*p as u32).clamp(2, 4);
                }
                let width = m.parts.iter().find(|p| p.name.to_lowercase().contains("torso")).map(|p| {
                    let (a, b) = p.bounds();
                    (b[0] - a[0]).max(b[2] - a[2])
                }).unwrap_or(0.25 * h);
                let mut n = 0;
                for sock in &item.sockets {
                    let region = if sock.name.starts_with("Neck") { crate::anatomy::Region::Neck } else if sock.name.starts_with("Shoulder") { crate::anatomy::Region::Shoulder } else { crate::anatomy::Region::Hip };
                    for s in self.suggestions.iter_mut().filter(|s| s.region == region && !s.locked) {
                        s.diameter = (sock.diameter_ratio * width).max(2.0);
                        s.size_exact = true;
                        n += 1;
                    }
                }
                self.good(format!("Torso style applied: {} clamshell, {} registration pins, {n} socket size(s) set", if item.dims.get("clamshell").copied().unwrap_or(0.0) > 0.5 { "front/back" } else { "no" }, self.clam.pins));
            }
            LearnMode::HeadNeck => {
                let head = m.parts.iter().find(|p| p.name.to_lowercase().contains("head")).map(|p| p.bounds()).unwrap_or(([lo[0], lo[1] + 0.86 * h, lo[2]], hi));
                let (hw, hh) = ((head.1[0] - head.0[0]).max(head.1[2] - head.0[2]), head.1[1] - head.0[1]);
                let mut n = 0;
                if let Some(sock) = item.sockets.first() {
                    for s in self.suggestions.iter_mut().filter(|s| s.region == crate::anatomy::Region::Neck) {
                        s.diameter = (sock.diameter_ratio * hw).max(2.0);
                        s.size_exact = true;
                        if let Some(r) = item.dims.get("pivot_height_ratio") {
                            s.depth = (r * hh).max(3.0);
                        }
                        n += 1;
                    }
                }
                self.good(if n > 0 { "Head & neck style applied to the neck joint (socket size and pivot height)".to_string() } else { "No neck socket was learned from that head, or the figure has no neck joint yet".to_string() });
            }
        }
        let fixed = self.enforce_containment(None);
        if !fixed.is_empty() {
            self.info(format!("Containment: {}", fixed.join("; ")));
        }
    }

    pub fn learn_window(&mut self, ctx: &egui::Context) {
        if !self.learn.open {
            return;
        }
        if !self.learn.loaded {
            self.learn.items = learn::list();
            self.learn.loaded = true;
        }
        let mut open = true;
        let mut apply: Option<LearnedItem> = None;
        let remove: Option<LearnedItem> = None; // deletions go through the confirmation box (mouse_ui)
        let mut view: Option<LearnedItem> = None;
        let mut pick = false;
        egui::Window::new("Import & Learn from 3D Model").open(&mut open).default_width(460.0).default_height(560.0).show(ctx, |ui| {
            ui.label(RichText::new("Reads STL, OBJ, GLB, GLTF and 3MF files natively at full resolution (nothing is simplified) and learns a reusable pattern on this PC. No Blender, Python or AI needed.").size(12.0));
            for m in LearnMode::ALL {
                ui.radio_value(&mut self.learn.mode, m, m.label()).on_hover_text(m.help());
            }
            ui.label(RichText::new(format!("{} Saved as a {}.", self.learn.mode.help(), self.learn.mode.saves_as())).size(11.5).color(Color32::from_gray(165)));
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.learn.name).hint_text("(the file's name)").desired_width(200.0));
            });
            match &self.learn.task {
                Some((_, cancel, t0, file)) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Learning from {file}… {:.0} s", t0.elapsed().as_secs_f32()));
                        if ui.button("Cancel").clicked() {
                            cancel.store(true, Ordering::Relaxed);
                        }
                    });
                }
                None => {
                    if ui.button(RichText::new("📂 Import & Learn from 3D Model…").strong()).clicked() {
                        pick = true;
                    }
                }
            }
            ui.separator();
            section(ui, &format!("Learned Library ({})", self.learn.items.len()));
            ui.label(RichText::new(format!("Kept on this PC in {}", learn::library_dir().display())).size(11.0).color(Color32::from_gray(140)));
            let items = self.learn.items.clone();
            egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                for item in &items {
                    let focused = self.mouse.focus == crate::mouse_ui::DeleteFocus::Learned(item.id.clone());
                    let frame = egui::Frame::group(ui.style()).stroke(if focused { egui::Stroke::new(1.5_f32, ACCENT) } else { ui.style().visuals.widgets.noninteractive.bg_stroke });
                    let g = frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if let Some(t) = self.learned_thumb(ctx, item) {
                                ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(64.0, 64.0)));
                            }
                            ui.vertical(|ui| {
                                let editing = self.learn.rename.as_ref().map(|r| r.0 == item.id).unwrap_or(false);
                                if editing {
                                    let mut saved = None;
                                    if let Some((_, text)) = self.learn.rename.as_mut() {
                                        ui.horizontal(|ui| {
                                            ui.text_edit_singleline(text);
                                            if ui.small_button("Save").clicked() {
                                                saved = Some(text.trim().to_string());
                                            }
                                        });
                                    }
                                    if let Some(new_name) = saved {
                                        let mut it = item.clone();
                                        it.name = new_name;
                                        let _ = learn::save(&it);
                                        self.learn.rename = None;
                                        self.learn.items = learn::list();
                                    }
                                } else {
                                    ui.label(RichText::new(&item.name).strong());
                                }
                                ui.label(RichText::new(format!("{} · {} part(s) · {} triangles", item.mode.saves_as(), item.parts, item.triangles)).size(11.0).color(Color32::from_gray(160)));
                                let dims: Vec<String> = item.dims.iter().take(6).map(|(k, v)| format!("{} {v:.2}", k.replace('_', " "))).collect();
                                ui.label(RichText::new(dims.join(" · ")).size(10.5).color(Color32::from_gray(150)));
                                for n in item.notes.iter().take(2) {
                                    ui.label(RichText::new(n).size(10.5).color(Color32::from_rgb(150, 200, 255)));
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Apply Learned Style to Current Figure").clicked() {
                                        apply = Some(item.clone());
                                    }
                                    if ui.small_button("View").on_hover_text("Open the learned model (full resolution) in the 3D view").clicked() {
                                        view = Some(item.clone());
                                    }
                                    if ui.small_button("Rename").clicked() {
                                        self.learn.rename = Some((item.id.clone(), item.name.clone()));
                                    }
                                    if ui.small_button("Delete").clicked() {
                                        self.mouse.pending = Some(crate::mouse_ui::PendingDelete::Learned(item.clone()));
                                    }
                                });
                            });
                        });
                    });
                    // click to select (the Delete key then acts on it), right-click for the menu
                    let r = g.response.interact(egui::Sense::click());
                    if r.clicked() {
                        self.mouse.focus = crate::mouse_ui::DeleteFocus::Learned(item.id.clone());
                    }
                    r.context_menu(|ui| {
                        ui.label(RichText::new(&item.name).strong());
                        ui.separator();
                        if ui.button("Open (view in 3D)").clicked() {
                            view = Some(item.clone());
                            ui.close_menu();
                        }
                        if ui.button("Apply Learned Style to Current Figure").clicked() {
                            apply = Some(item.clone());
                            ui.close_menu();
                        }
                        if ui.button("Rename…").clicked() {
                            self.learn.rename = Some((item.id.clone(), item.name.clone()));
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(RichText::new("🗑 Delete…").color(Color32::from_rgb(255, 120, 110))).clicked() {
                            self.mouse.pending = Some(crate::mouse_ui::PendingDelete::Learned(item.clone()));
                            ui.close_menu();
                        }
                    });
                }
            });
        });
        self.learn.open = open;
        if pick {
            if let Some(p) = rfd::FileDialog::new().set_title("Pick a 3D model to learn from").add_filter("3D models", &["stl", "obj", "glb", "gltf", "3mf"]).pick_file() {
                self.start_learning(p);
            }
        }
        if let Some(it) = apply {
            self.apply_learned(&it);
        }
        if let Some(it) = view {
            match learn::read_mesh(&it.dir().join("mesh.acm")) {
                Ok(mut m) => {
                    m.name = format!("{} (learned)", it.name);
                    self.push_undo();
                    let n = m.tri_count();
                    self.load_model(m, &format!("Opened learned model \"{}\" ({n} triangles, full resolution)", it.name));
                }
                Err(e) => self.warn(format!("Couldn't open the learned model: {e}")),
            }
        }
        if let Some(it) = remove {
            match learn::delete(&it) {
                Ok(()) => {
                    self.learn.thumbs.remove(&it.id);
                    self.learn.items = learn::list();
                    self.templates = crate::templates::list();
                    self.good(format!("Deleted \"{}\" from the learned library", it.name));
                }
                Err(e) => self.warn(e),
            }
        }
    }
}
