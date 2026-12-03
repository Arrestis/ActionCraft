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
            ui.horizontal(|ui| {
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
                    if ui.small_button("🗑").on_hover_text("Delete this template").clicked() {
                        delete = Some(m.clone());
                    }
                });
            });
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
