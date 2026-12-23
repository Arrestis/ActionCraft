//! Exploded assembly sheet (Step 5), in the style of printed-figure kit sheets: a bold title, the parts
//! pulled apart, a colour-blocked zone and a big number for each step (left and right limbs share a
//! number), arrows showing where each part goes, red "+" marks at pin and rod points, and a legend with
//! exact rod / printed-pin lengths and the clamshell notes. Saved as a PNG or JPG picture.

use crate::app::App;
use crate::mesh::*;
use crate::render::{self, Camera, DrawOptions, Shading};
use crate::settings::JointKind;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SheetBg {
    Blue,
    White,
}

pub struct SheetState {
    pub open: bool,
    pub exploded: bool,
    pub smooth: bool,
    pub legend: bool,
    pub bg: SheetBg,
    pub yaw: f32,
    /// Saving: where, and how many frames the clean (control-free) sheet has been shown.
    pub save_to: Option<PathBuf>,
    pub frames: u32,
    pub requested: bool,
}

impl Default for SheetState {
    fn default() -> Self {
        Self { open: false, exploded: true, smooth: true, legend: true, bg: SheetBg::Blue, yaw: 0.0, save_to: None, frames: 0, requested: false }
    }
}

#[derive(Clone, Debug)]
pub struct Step {
    pub number: usize,
    pub text: String,
    /// Parts in this step (a left/right pair shares one step).
    pub parts: Vec<usize>,
}

fn is_hardware(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains(" pin") || n.contains("knuckle") || n.contains("insert") || n.contains("barbell")
}

fn base_name(name: &str) -> String {
    let n = name.trim();
    n.strip_suffix(" L").or_else(|| n.strip_suffix(" R")).unwrap_or(n).to_string()
}

fn depth_of(model: &Model, mut i: usize) -> usize {
    let mut d = 0;
    while let Some(p) = model.parts[i].parent.filter(|&p| p < model.parts.len() && p != i) {
        i = p;
        d += 1;
        if d > 32 {
            break;
        }
    }
    d
}

fn pinned(k: JointKind) -> bool {
    matches!(k, JointKind::Hinge | JointKind::DoublePin | JointKind::SwivelHinge)
}

/// The assembly order: pins and rods first, then each limb from the hands and feet inwards (left and
/// right share a step), then closing the clamshell shells around the pegs, then the head last.
pub fn assembly_steps(model: &Model, kinds: &HashMap<String, JointKind>, pins: &[serde_json::Value]) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    // 1. pins / rods
    let pin_parts: Vec<usize> = (0..model.parts.len()).filter(|&i| model.parts[i].name.contains(" Pin")).collect();
    let mut rods: Vec<String> = Vec::new();
    let mut printed: Vec<String> = Vec::new();
    for p in pins {
        let joint = p["joint"].as_str().unwrap_or("joint").to_string();
        let len = p["length_mm"].as_f64().unwrap_or(0.0);
        let item = format!("{} {:.1} mm", base_name(&joint), len);
        if p["source"].as_str() == Some("printed") {
            let d = p["pin_diameter_mm"].as_f64().unwrap_or(1.4);
            let item = format!("{} Ø{d:.2} × {len:.1} mm", base_name(&joint));
            if !printed.contains(&item) {
                printed.push(item);
            }
        } else if !rods.contains(&item) {
            rods.push(item);
        }
    }
    let rod_mm = pins.iter().find_map(|p| p["rod_mm"].as_f64()).unwrap_or(1.5);
    if !rods.is_empty() {
        steps.push(Step { number: 0, text: format!("Insert {rod_mm:.1} mm craft rods into the hinge joints, cut to: {}. Snip each rod slightly short, push it in, then seal both ends in the recesses with UV resin.", rods.join(", ")), parts: vec![] });
    }
    if !printed.is_empty() {
        steps.push(Step { number: 0, text: format!("Push the 3D-printed pins through the hinge joints: {}.", printed.join(", ")), parts: pin_parts.clone() });
    }
    if pins.is_empty() && model.parts.iter().any(|p| kinds.get(&p.name).copied().map(pinned).unwrap_or(false)) {
        steps.push(Step { number: 0, text: "Insert 1.5 mm craft rods (or the printed pins) into the hinge joints. Lengths appear here after the joints are built.".into(), parts: vec![] });
    }
    // 2. limbs, deepest first; mirrored parts share a step
    let main: Vec<usize> = (0..model.parts.len())
        .filter(|&i| {
            let n = &model.parts[i].name;
            model.parts[i].parent.is_some() && !is_hardware(n) && !n.contains(" Front")
        })
        .collect();
    let mut groups: Vec<(String, Vec<usize>, usize)> = Vec::new();
    for &i in &main {
        let b = base_name(&model.parts[i].name);
        let d = depth_of(model, i);
        match groups.iter_mut().find(|g| g.0 == b) {
            Some(g) => g.1.push(i),
            None => groups.push((b, vec![i], d)),
        }
    }
    let late = |n: &str| {
        let n = n.to_lowercase();
        if n.contains("head") {
            2
        } else if n.contains("neck") {
            1
        } else {
            0
        }
    };
    groups.sort_by(|a, b| late(&a.0).cmp(&late(&b.0)).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    let shells: Vec<usize> = (0..model.parts.len()).filter(|&i| model.parts[i].name.contains(" Front")).collect();
    let mut shells_done = shells.is_empty();
    for (name, parts, _) in &groups {
        if !shells_done && late(name) > 0 {
            push_shell_step(model, &shells, &mut steps);
            shells_done = true;
        }
        let parent = model.parts[parts[0]].parent.map(|p| base_name(&model.parts[p].name)).unwrap_or_default();
        let both = if parts.len() > 1 { " (left and right)" } else { "" };
        let verb = if name.to_lowercase().contains("head") { "Press the head onto the neck peg" } else { "Attach" };
        let text = if verb == "Attach" { format!("Attach the {name}{both} to the {parent}.") } else { format!("{verb} (heads are swappable).") };
        steps.push(Step { number: 0, text, parts: parts.clone() });
    }
    if !shells_done {
        push_shell_step(model, &shells, &mut steps);
    }
    for (k, s) in steps.iter_mut().enumerate() {
        s.number = k + 1;
    }
    steps
}

fn push_shell_step(model: &Model, shells: &[usize], steps: &mut Vec<Step>) {
    let names: Vec<String> = shells.iter().map(|&i| model.parts[i].name.replace(" Front", "")).collect();
    steps.push(Step {
        number: 0,
        text: format!("Sandwich the {} front and back shells around the shoulder, neck and hip pegs. The registration pins only fit one way; a drop of glue in the rings around them holds the shells shut.", names.join(" and ")),
        parts: shells.to_vec(),
    });
}

const ZONES: [Color32; 6] = [
    Color32::from_rgba_premultiplied(150, 40, 140, 120),
    Color32::from_rgba_premultiplied(30, 90, 200, 120),
    Color32::from_rgba_premultiplied(40, 150, 90, 120),
    Color32::from_rgba_premultiplied(150, 60, 190, 120),
    Color32::from_rgba_premultiplied(200, 120, 30, 120),
    Color32::from_rgba_premultiplied(30, 150, 160, 120),
];

fn outlined(p: &egui::Painter, at: Pos2, align: Align2, text: &str, size: f32, fill: Color32) {
    let font = FontId::proportional(size);
    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.5, -1.5), (1.5, 1.5), (-1.5, 1.5), (1.5, -1.5)] {
        p.text(at + vec2(dx, dy), align, text, font.clone(), Color32::BLACK);
    }
    p.text(at, align, text, font, fill);
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, col: Color32) {
    let d = b - a;
    if d.length() < 12.0 {
        return;
    }
    let dir = d.normalized();
    let n = vec2(-dir.y, dir.x);
    let tip = b - dir * 4.0;
    p.line_segment([a, tip - dir * 10.0], Stroke::new(6.0_f32, col));
    p.add(egui::Shape::convex_polygon(vec![tip, tip - dir * 16.0 + n * 10.0, tip - dir * 16.0 - n * 10.0], col, Stroke::NONE));
}

impl App {
    /// The sheet view (replaces the normal window while open). Returns nothing; saving is handled here.
    pub fn sheet_ui(&mut self, ctx: &egui::Context) {
        let saving = self.sheet.save_to.is_some();
        if !saving {
            egui::TopBottomPanel::top("sheet_bar").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("🗺 Assembly sheet").strong().size(16.0));
                    ui.separator();
                    ui.selectable_value(&mut self.sheet.exploded, true, "Exploded");
                    ui.selectable_value(&mut self.sheet.exploded, false, "Assembled");
                    ui.separator();
                    ui.checkbox(&mut self.sheet.smooth, "Smooth shading");
                    ui.checkbox(&mut self.sheet.legend, "Step list");
                    ui.selectable_value(&mut self.sheet.bg, SheetBg::Blue, "Blue");
                    ui.selectable_value(&mut self.sheet.bg, SheetBg::White, "White");
                    ui.add(egui::Slider::new(&mut self.sheet.yaw, -60.0..=60.0).text("Turn").suffix("°"));
                    ui.separator();
                    for ext in ["png", "jpg"] {
                        if ui.button(format!("💾 Save .{ext}")).clicked() {
                            let name = format!("{} assembly.{ext}", self.model.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| "figure".into()));
                            if let Some(p) = rfd::FileDialog::new().set_file_name(&name).add_filter(ext, &[ext]).save_file() {
                                self.sheet.save_to = Some(p);
                                self.sheet.frames = 0;
                                self.sheet.requested = false;
                            }
                        }
                    }
                    if ui.button("✖ Close").clicked() {
                        self.sheet.open = false;
                    }
                });
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
            let rect = ui.max_rect();
            self.paint_sheet(ui.painter_at(rect), rect);
        });
        if saving {
            self.sheet.frames += 1;
            if self.sheet.frames >= 3 && !self.sheet.requested {
                self.sheet.requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
            if let Some(img) = shot {
                let path = self.sheet.save_to.take().unwrap();
                let rgb: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
                let res = image::RgbImage::from_raw(img.size[0] as u32, img.size[1] as u32, rgb).map(|b| b.save(&path));
                match res {
                    Some(Ok(())) => self.good(format!("Assembly sheet saved: {} ({} × {} px)", path.display(), img.size[0], img.size[1])),
                    other => self.warn(format!("Could not save the assembly sheet: {other:?}")),
                }
                if self.sheet_exit_after_save {
                    std::process::exit(0);
                }
            }
        }
    }

    fn paint_sheet(&mut self, p: egui::Painter, rect: Rect) {
        let (bg, ink) = match self.sheet.bg {
            SheetBg::Blue => (Color32::from_rgb(18, 38, 120), Color32::WHITE),
            SheetBg::White => (Color32::WHITE, Color32::from_rgb(20, 24, 32)),
        };
        p.rect_filled(rect, 0.0, bg);
        let Some(model) = self.model.clone() else {
            p.text(rect.center(), Align2::CENTER_CENTER, "Load or build a figure first", FontId::proportional(24.0), ink);
            return;
        };
        let steps = assembly_steps(&model, &self.joint_kinds, &self.pins_built);
        let legend_w = if self.sheet.legend { (rect.width() * 0.34).clamp(260.0, 480.0) } else { 0.0 };
        let art = Rect::from_min_max(rect.min + vec2(legend_w, 70.0), rect.max - vec2(10.0, 10.0));
        // camera: front view, framed on the (exploded) figure
        let explode = if self.sheet.exploded { 0.85 } else { 0.0 };
        let xs = render::part_transforms(&model, explode);
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (part, x) in model.parts.iter().zip(&xs) {
            let (a, b) = part.bounds();
            for c in [a, b, [a[0], b[1], a[2]], [b[0], a[1], b[2]]] {
                let q = x.apply(c);
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
        }
        let mut cam = Camera { yaw: self.sheet.yaw, pitch: 6.0, ..Camera::default() };
        cam.frame(lo, hi);
        // back off until the whole (exploded) figure fits the art area, with a margin
        let t = (cam.fov_deg.to_radians() * 0.5).tan();
        let (ex, ey, ez) = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
        let fit_h = 0.5 * ey / t;
        let fit_w = 0.5 * ex.max(ez) / (t * art.width() / art.height());
        cam.distance = 1.12 * fit_h.max(fit_w) + 0.5 * ez;
        let view = cam.view(art);
        let screen_of = |i: usize| -> Option<(Rect, Pos2)> {
            let part = &model.parts[i];
            let step = (part.positions.len() / 300).max(1);
            let mut r = Rect::NOTHING;
            for v in part.positions.iter().step_by(step) {
                if let Some((q, _)) = view.project(xs[i].apply(*v)) {
                    r = r.union(Rect::from_min_size(q, vec2(0.0, 0.0)));
                }
            }
            (r.is_finite() && r.width() >= 0.0).then(|| (r, r.center()))
        };
        // colour-blocked zones behind each step's parts
        for s in &steps {
            if s.parts.is_empty() {
                continue;
            }
            let col = ZONES[(s.number - 1) % ZONES.len()];
            for &i in &s.parts {
                if let Some((r, _)) = screen_of(i) {
                    p.rect_filled(r.expand(14.0), 10.0, col);
                }
            }
        }
        let opts = DrawOptions { shading: Shading::Solid, explode, selected: None, highlight: vec![], cut_plane: None, joint_marker: None, brush: None, ghosts: vec![], section: None, smooth: self.sheet.smooth, sheet: true, ghost: 0.0, gpu: None };
        render::draw_scene(&p, &cam, art, Some(&model), &opts);
        // arrows: from where a part waits to where it goes
        if self.sheet.exploded {
            let home = render::part_transforms(&model, 0.0);
            for s in &steps {
                for &i in &s.parts {
                    let c = model.parts[i].centroid();
                    if let (Some((a, _)), Some((b, _))) = (view.project(xs[i].apply(c)), view.project(home[i].apply(c))) {
                        // a short arrow from the part towards where it fits (like the kit sheets)
                        let d = b - a;
                        let len = (d.length() * 0.5).min(70.0);
                        if len > 14.0 {
                            let start = a + d.normalized() * 8.0;
                            arrow(&p, start, start + d.normalized() * len, Color32::from_rgb(40, 220, 210));
                        }
                    }
                }
            }
        }
        // red + where pins and rods go
        for (i, part) in model.parts.iter().enumerate() {
            let is_pin = part.name.contains(" Pin");
            let rod_here = kinds_pinned(&self.joint_kinds, &part.name);
            if !(is_pin || rod_here) {
                continue;
            }
            let at = if is_pin { part.centroid() } else { part.pivot };
            if let Some((q, _)) = view.project(xs[i].apply(at)) {
                for (w, c) in [(7.0_f32, Color32::BLACK), (4.0_f32, Color32::from_rgb(235, 30, 30))] {
                    p.line_segment([q - vec2(9.0, 0.0), q + vec2(9.0, 0.0)], Stroke::new(w, c));
                    p.line_segment([q - vec2(0.0, 9.0), q + vec2(0.0, 9.0)], Stroke::new(w, c));
                }
            }
        }
        // big step numbers on the parts
        for s in &steps {
            for &i in &s.parts {
                if let Some((r, _)) = screen_of(i) {
                    outlined(&p, r.left_top() - vec2(6.0, 6.0), Align2::RIGHT_BOTTOM, &format!("{}.", s.number), 34.0, Color32::WHITE);
                }
            }
        }
        // title and step list
        let title = format!("{} Assembly", model.name.split(" (").next().unwrap_or("Figure"));
        outlined(&p, rect.left_top() + vec2(18.0, 12.0), Align2::LEFT_TOP, &title, 40.0, Color32::from_rgb(255, 196, 30));
        if self.sheet.legend {
            let mut y = rect.top() + 80.0;
            for s in &steps {
                let galley = p.layout(format!("{}. {}", s.number, s.text), FontId::proportional(17.0), ink, legend_w - 34.0);
                let h = galley.size().y;
                p.galley(pos2(rect.left() + 18.0, y), galley, ink);
                y += h + 12.0;
            }
            if !self.sheet_ranges.is_empty() {
                let lim = format!("Movement limits ({}, {}): {}", self.arch.short(), self.restraint.label().to_lowercase(), self.sheet_ranges.join(" · "));
                let g = p.layout(lim, FontId::proportional(12.5), ink, legend_w - 34.0);
                let h = g.size().y;
                p.galley(pos2(rect.left() + 18.0, y), g, ink);
                y += h + 12.0;
            }
            let _ = y;
            let st = self.settings();
            let foot = format!("Pins: {:.1} mm craft rod in {:.2} mm holes, {:.2} mm seal caps · Gaps {:.2}–{:.2} mm ({}) · 5.5\" / 140 mm figure · made with ActionCraft",
                st.rod_mm, st.hole_mm, st.seal_mm, st.clearance_min, st.clearance_max, if self.material == crate::settings::Material::Resin { "resin" } else { "filament" });
            let g = p.layout(foot, FontId::proportional(12.5), ink.gamma_multiply(0.8), legend_w - 34.0);
            p.galley(pos2(rect.left() + 18.0, rect.bottom() - 16.0 - g.size().y), g, ink);
        }
    }
}

fn kinds_pinned(kinds: &HashMap<String, JointKind>, name: &str) -> bool {
    kinds.get(name).copied().map(pinned).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_the_kit_sheet_order() {
        let fig = test_figure();
        let kinds: HashMap<String, JointKind> = [("Forearm L", JointKind::DoublePin), ("Forearm R", JointKind::DoublePin)].iter().map(|(n, k)| (n.to_string(), *k)).collect();
        let pins = vec![
            serde_json::json!({"joint": "Elbow L", "length_mm": 7.11, "source": "rod", "rod_mm": 1.5}),
            serde_json::json!({"joint": "Elbow R", "length_mm": 7.11, "source": "rod", "rod_mm": 1.5}),
        ];
        let steps = assembly_steps(&fig, &kinds, &pins);
        assert!(steps[0].text.contains("1.5 mm craft rods") && steps[0].text.contains("Elbow 7.1 mm") && steps[0].text.contains("UV resin"), "{}", steps[0].text);
        // hands and feet before forearms and shins; left and right share a step; the head is last
        let pos = |w: &str| steps.iter().position(|s| s.text.contains(w)).unwrap_or_else(|| panic!("{w}"));
        assert!(pos("Attach the Hand (left and right)") < pos("Attach the Forearm"));
        assert!(pos("Attach the Foot") < pos("Attach the Shin"));
        assert!(steps.last().unwrap().text.contains("head"));
        assert_eq!(steps.iter().map(|s| s.number).collect::<Vec<_>>(), (1..=steps.len()).collect::<Vec<_>>());
    }
}
