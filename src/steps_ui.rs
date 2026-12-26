//! The guided five-step workflow and its tools:
//!
//! 1. **Pics to 3D** - reference pictures, AI 3D generator, import, 5.5" scale, material, pose / outfit
//!    presets and anatomy canon. **Sculpt & Fix** is its own step.
//! 2. **Sculpt & Fix** - scale, stand upright, brushes, remesh and manifold repair
//! 3. **Cut** - separate body parts; the non-destructive plan: every cut line and joint is a light proxy
//!    in the view (drag, tilt, mute, add, mirror, delete) - nothing touches the mesh until Build
//! 4. **Add Joints** - place and customise joints on the separated parts, then build them
//! 5. **Test & Export** - pose test, print profile, Blender build in the background (progress, Cancel),
//!    pre-flight checklist, numbered STLs and the assembly sheet. **Check Clearances** is its second page.
//!
//! Also here: the Cut Lines sidebar, ball-joint placement, the reference-photo backdrop and canon height
//! lines in the 3D view, and the optional AI vision assistant (see brain::openai).

use crate::anatomy::{self, Region, Suggestion};

/// Shown on the Export button (same advice as the Silurian preset's print tip).
const EXPORT_PRINT_TIP: &str = "Resin (SLA/DLP): print loose hinge pins lying flat (horizontal), or use 1.5 mm steel dowels / brass rod instead. Mix 10–20% flexible resin (for example Siraya Tech Tenacious) into ABS-like resin so pegs and clevis cheeks don't snap.";
use crate::app::*;
use crate::brain::openai::{self, AiConfig, AiMode, AiTask, TestReport};
use crate::canon::{self, CanonPreset, TorsoSplit};
use crate::limbs::Asm;
use crate::mesh::*;
use crate::render::View;
use crate::settings::{JointKind, Material};
use crate::ui::big_button;
use crate::xform::{CutRole, SelItem};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::Receiver;

/// Colour for a wall margin: green = at least the minimum wall, amber = closer, red = through the skin.
pub fn safety_color(margin: f32, protrudes: bool, min_wall: f32) -> Color32 {
    if protrudes || margin < 0.0 {
        Color32::from_rgb(255, 60, 50)
    } else if margin < min_wall - 1e-3 {
        Color32::from_rgb(255, 185, 40)
    } else {
        Color32::from_rgb(80, 220, 110)
    }
}

/// "Building joint 3 of 15: Elbow L" → 0.17 (the share done before this one, plus half of it).
pub fn step_fraction(s: &str) -> Option<f32> {
    let i = s.find(" of ")?;
    let before: String = s[..i].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
    let after: String = s[i + 4..].chars().take_while(|c| c.is_ascii_digit()).collect();
    let (a, b) = (before.parse::<f32>().ok()?, after.parse::<f32>().ok()?);
    (b > 0.0).then(|| ((a - 0.5).max(0.0) / b).clamp(0.0, 1.0))
}

/// The five guided steps: (icon, name, the pages it holds).
pub const STEPS: [(&str, &str, &[(Tab, &str)]); 7] = [
    ("📥", "1. Pics to 3D", &[(Tab::Pics, "Pics to 3D")]),
    ("✏", "2. Sculpt & Fix", &[(Tab::Sculpt, "Sculpt & Fix")]),
    ("☑", "3. Cut Points", &[(Tab::Checkpoints, "Cut Points")]),
    ("✂", "4. Cut Whole Limbs", &[(Tab::Limbs, "Cut Whole Limbs"), (Tab::Cut, "Classic Cut")]),
    (
        "⚙",
        "5. Part Pages",
        &[
            (Tab::Part(Asm::Core), "Torso / Head / Hips"),
            (Tab::Part(Asm::LeftArm), "Left Arm"),
            (Tab::Part(Asm::RightArm), "Right Arm"),
            (Tab::Part(Asm::LeftLeg), "Left Leg"),
            (Tab::Part(Asm::RightLeg), "Right Leg"),
            (Tab::Joints, "Joint Map"),
        ],
    ),
    ("🔗", "6. Combine", &[(Tab::Combine, "Combine with Torso")]),
    ("✔", "7. Test & Export", &[(Tab::Test, "Test & Export"), (Tab::Check, "Check Clearances")]),
];

/// Pose / outfit presets for Step 1 (they set the scanner's pose mode and outfit preset together).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PosePreset {
    NeutralArmsDown,
    APoseTPose,
    ArmoredBulky,
}

impl PosePreset {
    pub const ALL: [PosePreset; 3] = [PosePreset::NeutralArmsDown, PosePreset::APoseTPose, PosePreset::ArmoredBulky];
    pub fn label(self) -> &'static str {
        match self {
            PosePreset::NeutralArmsDown => "Neutral / Arms Down",
            PosePreset::APoseTPose => "A-Pose / T-Pose",
            PosePreset::ArmoredBulky => "Armored / Bulky Outfit",
        }
    }
}

pub struct StepsState {
    pub canon: CanonPreset,
    pub canon_blend: bool,
    pub pose_preset: Option<PosePreset>,
    pub ai: AiConfig,
    pub ai_task: Option<AiTask>,
    pub ai_test: Option<Receiver<TestReport>>,
    pub ai_report: Option<TestReport>,
    pub ai_note: String,
    /// The offline joints before the AI suggestions were applied, and the AI version (for the toggle).
    pub ai_offline: Option<Vec<Suggestion>>,
    pub ai_applied: Option<Vec<Suggestion>>,
    pub use_ai: bool,
    /// Ghost mesh: 0 = solid, 1 = see-through.
    pub ghost: f32,
    /// Left / right symmetry lock: editing one side mirrors it onto the other.
    pub symmetry: bool,
    /// The Place Ball Joint tool is armed: the next click on the model places one.
    pub place_ball: bool,
    pub barbell: bool,
    /// Canon height lines and the reference-photo backdrop in the 3D view.
    pub canon_lines: bool,
    /// da Vinci guide lines drawn in the Cut and Joint 3D views (synced with the selected cut / joint).
    pub davinci_overlay: bool,
    /// Torso policy: locked (continuous clamshell) unless the user enables a valid split.
    pub torso_split: canon::TorsoSplit,
    /// Humanoid torso rule (Cut Checkpoints): on a humanoid, no cut may cross the torso except
    /// the neck and the waist. When on, the Diaphragm / Ab Crunch split is treated as locked.
    pub humanoid_torso_rule: bool,
    pub backdrop: bool,
    pub backdrop_alpha: f32,
    pub backdrop_scale: f32,
    pub backdrop_dy: f32,
    /// A linked cut line the user asked to delete: Delete Both / Keep Joint.
    pub cut_delete: Option<usize>,
    /// The pre-flight checklist: (ok, warning) lines and what to export afterwards.
    pub preflight: Option<(Vec<(bool, String)>, ExportKind)>,
    pub numbered: bool,
    /// Last full clearance check: (joint index, margin, protrudes).
    pub check: Vec<(usize, f32, bool)>,
}

impl Default for StepsState {
    fn default() -> Self {
        Self {
            canon: CanonPreset::ClassicalAdult,
            canon_blend: true,
            pose_preset: None,
            ai: AiConfig::load(),
            ai_task: None,
            ai_test: None,
            ai_report: None,
            ai_note: String::new(),
            ai_offline: None,
            ai_applied: None,
            use_ai: false,
            ghost: 0.0,
            symmetry: true,
            place_ball: false,
            barbell: false,
            canon_lines: false,
            davinci_overlay: true,
            torso_split: canon::TorsoSplit::Locked,
            humanoid_torso_rule: true,
            backdrop: false,
            backdrop_alpha: 0.35,
            backdrop_scale: 1.0,
            backdrop_dy: 0.0,
            cut_delete: None,
            preflight: None,
            numbered: true,
            check: Vec::new(),
        }
    }
}

impl StepsState {
    /// The torso mode the cut plan actually obeys. With the humanoid torso rule on, a
    /// Diaphragm / Ab Crunch split is treated as Locked, because on a humanoid no cut may
    /// cross the torso except the neck and the waist.
    pub fn effective_torso_split(&self) -> canon::TorsoSplit {
        if self.humanoid_torso_rule && self.torso_split == canon::TorsoSplit::Diaphragm {
            canon::TorsoSplit::Locked
        } else {
            self.torso_split
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportKind {
    StlParts,
    StlOne,
}

/// Where a joint came from, for the Auto / AI / Manual tag.
pub fn source_tag(s: &Suggestion) -> (&'static str, Color32) {
    if s.source.starts_with("AI") {
        ("AI", Color32::from_rgb(190, 140, 255))
    } else if s.locked || s.source.contains("hand") || s.source.contains("placed") {
        ("Manual", Color32::from_rgb(120, 200, 255))
    } else {
        ("Auto", Color32::from_gray(170))
    }
}

/// Anatomical export order: head, neck, torso, pelvis, arms (upper → hand, left then right), legs.
pub fn part_rank(name: &str) -> (u32, String) {
    let n = name.to_lowercase();
    let side = if n.contains(" l") || n.contains("_l") || n.contains("left") { 0 } else { 1 };
    let base = if n.contains("head") {
        0
    } else if n.contains("neck") {
        10
    } else if n.contains("torso") || n.contains("chest") {
        20 + if n.contains("back") { 1 } else { 0 }
    } else if n.contains("pelvis") || n.contains("waist") {
        30
    } else if n.contains("shoulder") || n.contains("upper arm") || n.contains("bicep") {
        40 + side * 5
    } else if n.contains("forearm") || n.contains("elbow") {
        41 + side * 5
    } else if n.contains("hand") || n.contains("wrist") {
        42 + side * 5
    } else if n.contains("thigh") || n.contains("hip") {
        60 + side * 5
    } else if n.contains("shin") || n.contains("knee") || n.contains("leg") {
        61 + side * 5
    } else if n.contains("foot") || n.contains("boot") || n.contains("ankle") {
        62 + side * 5
    } else {
        90
    };
    (base, n)
}

/// "Upper Arm L" → "Upper_Arm_L" (safe in every file system).
pub fn file_safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let mut out = String::new();
    for part in s.split('_').filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push('_');
        }
        out.push_str(part);
    }
    if out.is_empty() { "part".into() } else { out }
}

/// Numbered file names in anatomical order: ["01_Head.stl", "02_Torso.stl", ...] for these part names.
pub fn numbered_names(names: &[String]) -> Vec<(usize, String)> {
    let mut idx: Vec<usize> = (0..names.len()).collect();
    idx.sort_by_key(|&i| part_rank(&names[i]));
    idx.iter().enumerate().map(|(k, &i)| (i, format!("{:02}_{}.stl", k + 1, file_safe(&names[i])))).collect()
}

impl App {
    // ------------------------------------------------------------------ the step bar

    pub fn step_of(&self, tab: Tab) -> usize {
        STEPS.iter().position(|s| s.2.iter().any(|t| t.0 == tab)).unwrap_or(0)
    }

    pub fn steps_bar(&mut self, ui: &mut egui::Ui) {
        let n = STEPS.len() as f32;
        let w = ((ui.available_width() - (n - 1.0) * 26.0) / n).clamp(118.0, 250.0);
        let cur = self.step_of(self.tab);
        for (i, (icon, name, pages)) in STEPS.iter().enumerate() {
            if i > 0 {
                ui.label(RichText::new("›").size(18.0).color(Color32::from_gray(110)));
            }
            let active = cur == i;
            let text = RichText::new(format!("{icon}  {name}")).size(15.0).strong().color(if active { Color32::BLACK } else { Color32::from_gray(225) });
            let btn = egui::Button::new(text).fill(if active { ACCENT } else { Color32::from_rgb(46, 50, 60) }).corner_radius(8.0);
            // Clicking the active step while on its second page (Cut Checkpoints, Check Clearances)
            // returns to the step's first page; clicking another step switches to it.
            if ui.add_sized([w, 34.0], btn).clicked() && self.tab != pages[0].0 {
                self.tab = pages[0].0;
                self.brush_on = false;
                self.steps.place_ball = false;
            }
        }
    }

    /// The page switch at the top of the left panel (steps 2 and 5 hold two pages each).
    pub fn subpage_bar(&mut self, ui: &mut egui::Ui) {
        let pages = STEPS[self.step_of(self.tab)].2;
        if pages.len() < 2 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (t, label) in pages.iter() {
                if ui.selectable_label(self.tab == *t, RichText::new(*label).strong()).clicked() {
                    self.tab = *t;
                    if *t != Tab::Sculpt {
                        self.brush_on = false;
                    }
                }
            }
        });
        ui.separator();
    }

    // ------------------------------------------------------------------ step 1: presets

    pub fn step1_presets(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "1 · Pics to 3D — import & scale");
        ui.horizontal_wrapped(|ui| {
            if ui.button("📥 Import model…").on_hover_text("STL, OBJ, GLB, BLEND, 3MF (PLY / FBX through Blender)").clicked() {
                self.import_dialog();
            }
            if ui.button("📏 Scale to 5.5 in (140 mm)").clicked() {
                self.resize_to(FIGURE_HEIGHT_MM);
            }
        });
        ui.add_space(2.0);
        ui.label(RichText::new(self.profile_summary()).size(12.0).color(Color32::from_gray(175)));
        ui.label(RichText::new("Pose / outfit preset").strong());
        ui.horizontal_wrapped(|ui| {
            for p in PosePreset::ALL {
                if ui.selectable_label(self.steps.pose_preset == Some(p), p.label()).clicked() {
                    self.steps.pose_preset = Some(p);
                    let (pose, outfit) = match p {
                        PosePreset::NeutralArmsDown => (anatomy::PoseMode::ArmsDown, anatomy::OutfitPreset::Standard),
                        PosePreset::APoseTPose => (anatomy::PoseMode::ArmsApart, anatomy::OutfitPreset::Standard),
                        PosePreset::ArmoredBulky => (anatomy::PoseMode::Auto, anatomy::OutfitPreset::Armored),
                    };
                    self.pose_mode = pose;
                    self.outfit = outfit;
                    if p == PosePreset::ArmoredBulky {
                        self.steps.canon = CanonPreset::StylizedBulky;
                    }
                }
            }
        });
        ui.label(RichText::new("Anatomy canon (offline, no AI)").strong());
        egui::ComboBox::from_id_salt("canon").selected_text(self.steps.canon.label()).width(300.0).show_ui(ui, |ui| {
            for c in CanonPreset::ALL {
                ui.selectable_value(&mut self.steps.canon, c, c.label()).on_hover_text(c.tip());
            }
        });
        ui.checkbox(&mut self.steps.canon_blend, "Blend the scan with the canon (pull stray joints into their anatomical band)");
        egui::CollapsingHeader::new("Classical landmark table (da Vinci / Gray's Anatomy)").id_salt("canon_table").show(ui, |ui| {
            egui::Grid::new("canon_grid").striped(true).num_columns(3).show(ui, |ui| {
                for l in canon::table(self.steps.canon) {
                    ui.label(RichText::new(l.name).size(11.5));
                    ui.label(RichText::new(if l.lo == l.hi { format!("{:.0}%", l.lo * 100.0) } else { format!("{:.1}–{:.1}%", l.lo * 100.0, l.hi * 100.0) }).size(11.5));
                    ui.label(RichText::new(l.source).size(10.5).color(Color32::from_gray(160)));
                    ui.end_row();
                }
            });
            ui.label(RichText::new("Joint axes follow Gray's Anatomy: the shoulder pivot sits medially in the armpit pocket, the elbow carries a 5–10° outward angle, and the knee hinge sits a little behind the kneecap (room for a floating one).").size(11.0).color(Color32::from_gray(160)));
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.steps.canon_lines, "Show canon height lines in the view");
            ui.checkbox(&mut self.steps.backdrop, "Front reference photo behind the model");
        });
        if self.steps.backdrop {
            ui.add(egui::Slider::new(&mut self.steps.backdrop_alpha, 0.05..=1.0).text("Photo opacity"));
            ui.add(egui::Slider::new(&mut self.steps.backdrop_scale, 0.5..=1.6).text("Photo size"));
            ui.add(egui::Slider::new(&mut self.steps.backdrop_dy, -0.3..=0.3).text("Photo up / down"));
            if self.refs.images.is_empty() {
                ui.label(RichText::new("Add reference pictures in 📚 References first (the selected one is shown).").size(11.0).color(WARN));
            }
        }
        if ui.add_enabled(self.model.is_some(), egui::Button::new(RichText::new("Next: Sculpt & Fix ›").strong())).clicked() {
            self.tab = Tab::Sculpt;
        }
        ui.separator();
    }

    // ------------------------------------------------------------------ the 3D-view guides

    /// The reference-photo backdrop (behind the model) and the canon height lines.
    pub fn draw_guides(&mut self, painter: &egui::Painter, view: &View, rect: egui::Rect, ctx: &egui::Context) {
        let Some(m) = &self.model else { return };
        let (lo, hi) = m.bounds();
        let h = hi[1] - lo[1];
        let cx = (lo[0] + hi[0]) * 0.5;
        if self.steps.backdrop {
            if self.refs.images.is_empty() && !self.refs.loaded {
                self.refs.open = true; // loads the folder; the window can be closed again
            }
            if let (Some(img), Some((top, _)), Some((bottom, _))) = (self.refs.images.get(self.refs.sel), view.project([cx, hi[1], 0.0]), view.project([cx, lo[1], 0.0])) {
                let ph = (bottom.y - top.y).abs() * self.steps.backdrop_scale * 1.08;
                let aspect = img.native[0] as f32 / img.native[1].max(1) as f32;
                let c = egui::pos2((top.x + bottom.x) * 0.5, (top.y + bottom.y) * 0.5 + self.steps.backdrop_dy * ph);
                let r = egui::Rect::from_center_size(c, egui::vec2(ph * aspect, ph));
                let a = (self.steps.backdrop_alpha * 255.0) as u8;
                painter.image(img.tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(a));
            }
            let _ = ctx;
        }
        if self.steps.canon_lines {
            for l in canon::table(self.steps.canon) {
                let y = lo[1] + l.mid() * h;
                let (Some((a, _)), Some((b, _))) = (view.project([lo[0] - 0.25 * h, y, 0.0]), view.project([hi[0] + 0.25 * h, y, 0.0])) else { continue };
                let col = Color32::from_rgba_unmultiplied(120, 200, 255, 150);
                painter.add(egui::Shape::dashed_line(&[a, b], egui::Stroke::new(1.0_f32, col), 6.0, 4.0));
                painter.text(egui::pos2(a.x.max(rect.left() + 4.0), a.y - 2.0), egui::Align2::LEFT_BOTTOM, format!("{} {:.0}%", l.name, l.mid() * 100.0), egui::FontId::proportional(11.0), col);
            }
        }
        if self.steps.davinci_overlay && matches!(self.tab, Tab::Cut | Tab::Joints) {
            self.draw_davinci_overlay(painter, view, rect, lo, hi);
        }
    }

    /// Synchronised 2D da Vinci overlay lines for the Cut / Joint 3D view. Draws every landmark
    /// line of the active preset, plus the target band, actual height line and mm delta of the
    /// selected cut or joint (updates live while dragging). Sits over any reference-photo backdrop.
    fn draw_davinci_overlay(&self, painter: &egui::Painter, view: &View, rect: egui::Rect, lo: V3, hi: V3) {
        let h = (hi[1] - lo[1]).max(1e-3);
        let cx = (lo[0] + hi[0]) * 0.5;
        let span = 0.34 * h;
        let x0 = cx - span;
        let x1 = cx + span;
        let selected = self.selected_davinci_target();
        let sel_lm = selected.as_ref().map(|s| s.0);
        let preset = self.steps.canon;
        // faint target band for the selected landmark (drawn first, under the lines)
        if let Some((lm, actual_y, _)) = &selected {
            if let Some(l) = canon::line_for(preset, *lm) {
                let y_hi = lo[1] + l.hi * h;
                let y_lo = lo[1] + l.lo * h;
                let pts: Vec<egui::Pos2> = [view.project([x0, y_lo, 0.0]), view.project([x1, y_lo, 0.0]), view.project([x1, y_hi, 0.0]), view.project([x0, y_hi, 0.0])]
                    .into_iter()
                    .filter_map(|p| p.map(|q| q.0))
                    .collect();
                if pts.len() == 4 {
                    painter.add(egui::Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(90, 220, 140, 34), egui::Stroke::NONE));
                }
                // actual selected cut / joint height line and its mm delta
                if let (Some((a, _)), Some((b, _))) = (view.project([x0, *actual_y, 0.0]), view.project([x1, *actual_y, 0.0])) {
                    let in_range = canon::evaluate(preset, lo, hi, *actual_y, *lm).map(|r| r.in_range).unwrap_or(false);
                    let col = if in_range { OK } else { Color32::from_rgb(255, 190, 80) };
                    painter.line_segment([a, b], egui::Stroke::new(2.2_f32, col));
                    if let Some(r) = canon::evaluate(preset, lo, hi, *actual_y, *lm) {
                        let anchor = egui::pos2(b.x.min(rect.right() - 8.0), b.y + 4.0);
                        painter.text(anchor, egui::Align2::RIGHT_TOP, format!("Actual {:.1}% · {} · {}", r.actual_pct * 100.0, r.delta_label(), lm.short()), egui::FontId::proportional(11.5), col);
                    }
                }
            }
        }
        // all ten landmark lines of the active preset
        for l in canon::table(preset) {
            let lm = l.landmark;
            let y = lo[1] + l.mid() * h;
            let (Some((a, _)), Some((b, _))) = (view.project([x0, y, 0.0]), view.project([x1, y, 0.0])) else { continue };
            let is_sel = lm.is_some() && lm == sel_lm;
            let col = if is_sel {
                Color32::from_rgb(255, 220, 110)
            } else if l.landmark == Some(canon::DaVinciLandmark::DiaphragmCut) {
                Color32::from_rgba_unmultiplied(110, 230, 190, 150)
            } else if l.landmark == Some(canon::DaVinciLandmark::PelvicBeltline) {
                Color32::from_rgba_unmultiplied(180, 170, 255, 150)
            } else {
                Color32::from_rgba_unmultiplied(120, 200, 255, 145)
            };
            if is_sel {
                let hi_y = lo[1] + l.hi * h;
                let lo_y = lo[1] + l.lo * h;
                if let (Some((c, _)), Some((d, _))) = (view.project([x0, lo_y, 0.0]), view.project([x1, hi_y, 0.0])) {
                    painter.line_segment([c, d], egui::Stroke::new(1.4_f32, col));
                }
            } else {
                painter.add(egui::Shape::dashed_line(&[a, b], egui::Stroke::new(1.0_f32, col), 6.0, 4.0));
            }
            let label = format!("{}  {}", l.name, l.range_label());
            // the diaphragm (63–65%) and beltline (58–60%) lines sit close together: label them on
            // opposite sides so the text never collides
            let right_side = matches!(l.landmark, Some(canon::DaVinciLandmark::DiaphragmCut) | Some(canon::DaVinciLandmark::PelvicBeltline));
            let (pos, align) = if right_side {
                (egui::pos2((b.x - 6.0).min(rect.right() - 6.0), a.y - 2.0), egui::Align2::RIGHT_BOTTOM)
            } else {
                (egui::pos2((a.x + 6.0).max(rect.left() + 6.0), a.y - 2.0), egui::Align2::LEFT_BOTTOM)
            };
            painter.text(pos, align, label, egui::FontId::proportional(if is_sel { 11.5 } else { 10.5 }), col);
        }
        painter.text(rect.left_bottom() + egui::vec2(12.0, -34.0), egui::Align2::LEFT_BOTTOM, format!("da Vinci guide · {}", preset.label()), egui::FontId::proportional(11.0), Color32::from_rgb(150, 200, 255));
    }

    // ------------------------------------------------------------------ ball joints

    /// Place Ball Joint: a ball-and-socket (or barbell) where the model was clicked, centred in the
    /// limb's cross-section (or on the selected cut line), sized and kept inside the figure.
    pub fn place_ball_at(&mut self, view: &View, pos: egui::Pos2) {
        let Some(model) = self.model.clone() else { return };
        let (lo, hi) = model.bounds();
        let h = (hi[1] - lo[1]).max(1e-3);
        let cx = (lo[0] + hi[0]) * 0.5;
        // snapped to the selected cut line, if there is one
        let on_cut = match self.sel_item {
            Some(SelItem::Cut(i)) => self.suggestions.get(i).map(|s| s.cut_plane()),
            Some(SelItem::Manual(i)) => self.manual_cuts.get(i).map(|c| (c.point, c.normal)),
            _ => None,
        };
        let (o, d) = view.ray(pos);
        let (point, normal) = match (on_cut, raycast(&model, o, d)) {
            (Some((p, n)), _) => (p, n),
            (None, Some((pi, hit))) => {
                let part = &model.parts[pi];
                let (centre, axis, _) = anatomy::part_axis(part);
                // the limb piece is the side away from the body's middle
                let mid = [cx, lo[1] + 0.55 * h, (lo[2] + hi[2]) * 0.5];
                let axis = if dot(sub(hit, mid), axis) >= 0.0 { axis } else { scale(axis, -1.0) };
                let p = anatomy::snap_to_center(part, hit, axis, 0.0).map(|c| c.0).unwrap_or(hit);
                let _ = centre;
                (p, axis)
            }
            (None, None) => {
                self.info("Click on the model to place the ball joint.");
                return;
            }
        };
        // which body area: the nearest canon height, and the side by X
        let f = (point[1] - lo[1]) / h;
        let region = canon::table(self.steps.canon)
            .into_iter()
            .filter_map(|l| l.region.map(|r| (r, (l.mid() - f).abs())))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|r| r.0)
            .unwrap_or(Region::Hip);
        let side = if matches!(region, Region::Neck | Region::Waist) { 0 } else if point[0] >= cx { 1 } else { -1 };
        self.snapshot_edit();
        let mut s = Suggestion::new(region, side, point, normal, 5.0, "placed (ball joint)");
        s.kind = JointKind::Ball;
        s.locked = true;
        s.rom = s.default_rom();
        s.rom2 = s.default_rom2();
        // a barbell / double ball: two balls on one printed bar, sockets in both parts
        if self.steps.barbell {
            s.source = "placed (barbell)";
        }
        let st = self.settings().clone();
        let _ = crate::scan_ui::measure_and_size(&model, &mut s, st.min_wall, ball_clearance(self.material), crate::scan_ui::fig_scale(&model));
        self.suggestions.push(s);
        let i = self.suggestions.len() - 1;
        let fixed = self.enforce_containment(Some(vec![i]));
        self.sugg_sel = Some(i);
        self.sel_item = Some(SelItem::Joint(i));
        self.steps.place_ball = false;
        let s = &self.suggestions[i];
        self.good(format!(
            "Placed a ball joint ({}, {:.1} mm ball){}. Build makes the socket with a {:.2} mm gap and chamfered lip, swept movement relief and the stem.",
            s.name(),
            s.diameter,
            if fixed.is_empty() { String::new() } else { format!(", kept inside: {}", fixed.join("; ")) },
            ball_clearance(self.material)
        ));
    }

    /// Convert a joint to a ball-and-socket.
    pub fn convert_to_ball(&mut self, i: usize) {
        if i >= self.suggestions.len() {
            return;
        }
        self.snapshot_edit();
        let s = &mut self.suggestions[i];
        s.kind = JointKind::Ball;
        s.rom = s.default_rom();
        s.rom2 = s.default_rom2();
        let n = s.name();
        self.after_joint_edit(i);
        self.good(format!("{n} is now a ball-and-socket joint"));
    }

    /// Reset a joint (and its cut line) to where the scanner first put it.
    pub fn reset_to_auto(&mut self, i: usize) {
        let Some(auto) = self.suggestions.get(i).and_then(|s| s.auto) else {
            self.info("This joint was placed by hand, so there's no auto-detected spot to go back to.");
            return;
        };
        self.snapshot_edit();
        let s = &mut self.suggestions[i];
        s.point = auto.0;
        s.normal = auto.1;
        s.kind = auto.2;
        s.cut_free = None;
        s.cut_offset = 0.0;
        s.linked = true;
        s.cut_removed = false;
        s.locked = false;
        let n = s.name();
        self.after_joint_edit(i);
        self.good(format!("{n}: back to the auto-detected spot"));
    }

    /// Symmetry lock: copy joint `i` onto its partner on the other side (or add one).
    pub fn mirror_partner(&mut self, i: usize) {
        if self.steps.symmetry && self.suggestions.get(i).map(|s| s.side != 0).unwrap_or(false) {
            let keep = self.sel_item;
            self.sel_item = Some(SelItem::Joint(i));
            self.mirror_selected();
            self.sel_item = keep;
        }
    }

    // ------------------------------------------------------------------ da Vinci Engine & Anatomy Info

    fn davinci_bounds(&self) -> Option<(V3, V3)> {
        self.model.as_ref().map(|m| m.bounds())
    }

    /// The da Vinci landmark, actual height (Y in mm) and label of the selected cut / joint, if it
    /// has a direct guide line.
    pub fn selected_davinci_target(&self) -> Option<(canon::DaVinciLandmark, f32, String)> {
        let (lo, hi) = self.davinci_bounds()?;
        let preset = self.steps.canon;
        let mode = self.steps.effective_torso_split();
        let item = self.sel_item.or_else(|| self.sugg_sel.map(SelItem::Cut))?;
        match item {
            SelItem::Joint(i) => {
                let s = self.suggestions.get(i)?;
                let lm = canon::DaVinciLandmark::of_region(s.region)?;
                Some((lm, s.point[1], format!("Joint · {}", s.name())))
            }
            SelItem::Cut(i) => {
                let s = self.suggestions.get(i)?;
                let lm = canon::DaVinciLandmark::of_region(s.region)?;
                let (p, _) = s.cut_plane();
                Some((lm, p[1], format!("Cut plane · {}", s.name())))
            }
            SelItem::Manual(i) => {
                let c = self.manual_cuts.get(i)?;
                let lm = canon::manual_cut_landmark(c, lo, hi, preset, mode)?;
                Some((lm, c.point[1], format!("Cut plane · {}", c.name)))
            }
        }
    }

    fn current_guide_notes(&mut self, lo: V3, hi: V3, preset: CanonPreset, mode: TorsoSplit) -> Vec<String> {
        let cx = (lo[0] + hi[0]) * 0.5;
        if let Some(seg) = self.autoseg.as_mut() {
            let mut notes = canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, preset, mode);
            notes.extend(canon::guard_suggestions(&mut seg.suggestions, lo, hi, preset, mode));
            let _ = notes;
        }
        let mut notes = canon::sync_torso_suggestions(&mut self.suggestions, lo, hi, preset, mode);
        notes.extend(canon::guard_suggestions(&mut self.suggestions, lo, hi, preset, mode));
        notes.extend(canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx));
        notes
    }

    /// Switch the torso policy (Locked / Diaphragm / Beltline) and bring the plan and auto-split
    /// preview into line with it.
    pub fn apply_torso_mode(&mut self, mode: TorsoSplit) {
        // The humanoid rule forbids the Ab Crunch split, so asking for it becomes Locked.
        let mode = if self.steps.humanoid_torso_rule && mode == TorsoSplit::Diaphragm {
            TorsoSplit::Locked
        } else {
            mode
        };
        if self.steps.torso_split == mode {
            return;
        }
        self.snapshot_edit();
        self.steps.torso_split = mode;
        let Some((lo, hi)) = self.davinci_bounds() else {
            self.info(format!("Torso policy: {} (load a figure to apply it to cuts)", mode.short()));
            return;
        };
        let (preset, cx) = (self.steps.canon, (lo[0] + hi[0]) * 0.5);
        let mut notes: Vec<String> = Vec::new();
        if self.autoseg.is_some() {
            // regenerate the preview cut planes for the chosen torso policy, keeping hand-added cuts
            let mut planes = Vec::new();
            let mut seg_notes = Vec::new();
            if let Some(seg) = self.autoseg.as_mut() {
                seg_notes.extend(canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, preset, mode));
                seg_notes.extend(canon::guard_suggestions(&mut seg.suggestions, lo, hi, preset, mode));
                planes = crate::separate_ui::separation_planes_guided(&seg.suggestions, lo, hi, preset, mode);
                seg.notes.extend(seg_notes.iter().cloned());
            }
            notes.extend(seg_notes);
            let customs: Vec<crate::xform::CutPlane> = self.manual_cuts.iter().filter(|c| !c.auto).cloned().collect();
            self.manual_cuts = planes;
            self.manual_cuts.extend(customs);
            notes.extend(canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx));
            notes.extend(canon::sync_torso_suggestions(&mut self.suggestions, lo, hi, preset, mode));
            notes.extend(canon::guard_suggestions(&mut self.suggestions, lo, hi, preset, mode));
        } else {
            notes = self.current_guide_notes(lo, hi, preset, mode);
        }
        self.contain_cache.clear();
        let msg = if notes.is_empty() {
            format!("Torso policy: {}. The plan matches the da Vinci guard.", mode.short())
        } else {
            format!("Torso policy: {}. {}", mode.short(), notes.join("; "))
        };
        self.good(msg);
    }

    /// Toggle the humanoid torso rule (Cut Checkpoints). Turning it on mutes and turns off any
    /// Diaphragm / Ab Crunch checkpoint and re-runs the da Vinci guard on the plan.
    pub fn set_humanoid_torso_rule(&mut self, on: bool) {
        if self.steps.humanoid_torso_rule == on {
            return;
        }
        self.steps.humanoid_torso_rule = on;
        self.snapshot_edit();
        if on {
            if let Some((lo, hi)) = self.davinci_bounds() {
                let mode = self.steps.effective_torso_split();
                let cx = (lo[0] + hi[0]) * 0.5;
                let mut notes = crate::canon::enforce_humanoid_torso_rule(&mut self.suggestions);
                notes.extend(crate::canon::sync_torso_suggestions(&mut self.suggestions, lo, hi, self.steps.canon, mode));
                notes.extend(crate::canon::guard_suggestions(&mut self.suggestions, lo, hi, self.steps.canon, mode));
                notes.extend(crate::canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, self.steps.canon, mode, cx));
                self.contain_cache.clear();
                let msg = if notes.is_empty() {
                    "🧍 Humanoid torso rule on: only the neck and the waist may cut across the torso.".to_string()
                } else {
                    format!("🧍 Humanoid torso rule on — {}", notes.join("; "))
                };
                self.good(msg);
            } else {
                self.info("🧍 Humanoid torso rule on: only the neck and the waist may cut across the torso (load a figure to apply it).");
            }
        } else {
            self.info("🧍 Humanoid torso rule off: the Diaphragm / Ab Crunch split is available again in the da Vinci Anatomy Guide.");
        }
    }

    /// One-click "Lock Torso / Fix Waist & Shoulder Cuts": flags and snaps every invalid flat
    /// horizontal waist or shoulder cut back to a valid anatomical boundary (or turns it off while
    /// the torso clamshell is locked), and anchors shoulder cuts as arm-socket planes.
    pub fn lock_torso_fix_cuts(&mut self) -> String {
        self.snapshot_edit();
        let Some((lo, hi)) = self.davinci_bounds() else {
            let msg = "Load a figure first, then the da Vinci guard can check its cuts.".to_string();
            self.warn(msg.clone());
            return msg;
        };
        let (preset, mode) = (self.steps.canon, self.steps.effective_torso_split());
        let notes = self.current_guide_notes(lo, hi, preset, mode);
        self.contain_cache.clear();
        let msg = if notes.is_empty() {
            format!(
                "✔ da Vinci guard: the torso is {}, every shoulder cut is a vertical/angled arm-socket plane, and no flat cut crosses the deltoids or waist.",
                mode.short().to_lowercase()
            )
        } else {
            format!("✔ da Vinci guard fixed {} cut(s): {}", notes.len(), notes.join("; "))
        };
        self.good(msg.clone());
        msg
    }

    /// One-click "Apply da Vinci Guide to All": snaps every joint / cut with a da Vinci line to its
    /// target height and runs the torso + shoulder guard.
    pub fn apply_davinci_to_all(&mut self) -> String {
        self.snapshot_edit();
        let Some((lo, hi)) = self.davinci_bounds() else {
            let msg = "Load a figure first, then the da Vinci guide can snap its cuts.".to_string();
            self.warn(msg.clone());
            return msg;
        };
        let (preset, mode) = (self.steps.canon, self.steps.effective_torso_split());
        let cx = (lo[0] + hi[0]) * 0.5;
        let mut notes = canon::sync_torso_suggestions(&mut self.suggestions, lo, hi, preset, mode);
        notes.extend(canon::snap_all_suggestions(&mut self.suggestions, lo, hi, preset, mode));
        notes.extend(canon::guard_suggestions(&mut self.suggestions, lo, hi, preset, mode));
        notes.extend(canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx));
        let mut cut_snaps = 0;
        for c in self.manual_cuts.iter_mut() {
            if !c.enabled {
                continue;
            }
            if canon::manual_cut_landmark(c, lo, hi, preset, mode).is_some() {
                if let Some(n) = canon::snap_manual_cut(c, lo, hi, preset, mode, cx) {
                    notes.push(n);
                    cut_snaps += 1;
                }
            }
        }
        let _ = canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx);
        if let Some(seg) = self.autoseg.as_mut() {
            let _ = canon::sync_torso_suggestions(&mut seg.suggestions, lo, hi, preset, mode);
            let _ = canon::snap_all_suggestions(&mut seg.suggestions, lo, hi, preset, mode);
            let _ = canon::guard_suggestions(&mut seg.suggestions, lo, hi, preset, mode);
        }
        self.contain_cache.clear();
        let msg = if notes.is_empty() && cut_snaps == 0 {
            format!("✔ da Vinci guide applied: every joint and cut already sits on its anatomical ratio ({}).", preset.label())
        } else {
            format!("✔ da Vinci guide applied ({}): {}", preset.label(), if notes.is_empty() { "all cuts already on ratio".to_string() } else { notes.join("; ") })
        };
        self.good(msg.clone());
        msg
    }

    /// Snap one cut line or joint to its da Vinci ratio. Waist / beltline and diaphragm cuts
    /// explicitly switch on the matching torso split when the torso was locked.
    pub fn davinci_snap_item(&mut self, item: SelItem) -> Option<String> {
        let (lo, hi) = self.davinci_bounds()?;
        let (preset, mut mode) = (self.steps.canon, self.steps.effective_torso_split());
        let cx = (lo[0] + hi[0]) * 0.5;
        self.snapshot_edit();
        match item {
            SelItem::Joint(i) | SelItem::Cut(i) => {
                let region = self.suggestions.get(i)?.region;
                let want_mode = match region {
                    Region::Waist => match mode {
                        TorsoSplit::Locked => Some(TorsoSplit::Beltline),
                        TorsoSplit::Diaphragm => Some(TorsoSplit::Diaphragm),
                        TorsoSplit::Beltline => None,
                    },
                    Region::Diaphragm => match mode {
                        TorsoSplit::Locked => Some(TorsoSplit::Diaphragm),
                        TorsoSplit::Beltline => Some(TorsoSplit::Beltline),
                        TorsoSplit::Diaphragm => None,
                    },
                    _ => None,
                };
                if let Some(m) = want_mode.filter(|m| !(self.steps.humanoid_torso_rule && *m == TorsoSplit::Diaphragm)) {
                    self.steps.torso_split = m;
                    mode = m;
                }
                let note = {
                    let s = &mut self.suggestions[i];
                    if matches!(s.region, Region::Waist | Region::Diaphragm) {
                        s.region = if mode == TorsoSplit::Diaphragm { Region::Diaphragm } else { Region::Waist };
                    }
                    let n = canon::snap_suggestion(s, lo, hi, preset, mode)?;
                    s.source = "da Vinci ratio";
                    s.locked = true;
                    n
                };
                let _ = canon::guard_suggestions(&mut self.suggestions, lo, hi, preset, mode);
                let _ = canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx);
                Some(note)
            }
            SelItem::Manual(i) => {
                let (role, frac, horizontal, torso_cut) = {
                    let c = self.manual_cuts.get(i)?;
                    let h = (hi[1] - lo[1]).max(1e-3);
                    (c.role, (c.point[1] - lo[1]) / h, canon::is_horizontal_cut(c.normal), canon::is_torso_cut(c, lo, hi, cx))
                };
                let want_mode = match role {
                    CutRole::Beltline if mode != TorsoSplit::Beltline => Some(TorsoSplit::Beltline),
                    CutRole::Diaphragm if mode != TorsoSplit::Diaphragm => Some(TorsoSplit::Diaphragm),
                    CutRole::General if torso_cut && horizontal && !canon::in_shoulder_zone(frac) => match mode {
                        TorsoSplit::Locked => {
                            if (frac - 0.59).abs() <= (frac - 0.64).abs() {
                                Some(TorsoSplit::Beltline)
                            } else {
                                Some(TorsoSplit::Diaphragm)
                            }
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(m) = want_mode.filter(|m| !(self.steps.humanoid_torso_rule && *m == TorsoSplit::Diaphragm)) {
                    self.steps.torso_split = m;
                    mode = m;
                    let _ = canon::sync_torso_suggestions(&mut self.suggestions, lo, hi, preset, mode);
                    let _ = canon::guard_suggestions(&mut self.suggestions, lo, hi, preset, mode);
                }
                let note = {
                    let c = &mut self.manual_cuts[i];
                    canon::snap_manual_cut(c, lo, hi, preset, mode, cx)?
                };
                let _ = canon::guard_manual_cuts(&mut self.manual_cuts, lo, hi, preset, mode, cx);
                Some(note)
            }
        }
    }

    pub fn snap_davinci_selected(&mut self) {
        let item = self.sel_item.or_else(|| self.sugg_sel.map(SelItem::Cut));
        let Some(item) = item else {
            self.info("Select a cut line or joint first, then click Snap to da Vinci Ratio.");
            return;
        };
        match self.davinci_snap_item(item) {
            Some(note) => {
                if let SelItem::Joint(i) | SelItem::Cut(i) = item {
                    self.after_joint_edit(i);
                }
                self.good(note);
            }
            None => self.warn("This cut has no direct da Vinci landmark to snap to (bicep, upper thigh and boot sit between table lines)."),
        }
    }

    /// The collapsible live "da Vinci Anatomy Guide" shown inside both the Cut and Joint tabs.
    pub fn davinci_guide_ui(&mut self, ui: &mut egui::Ui) {
        let header = egui::CollapsingHeader::new(RichText::new("📐 da Vinci Anatomy Guide").strong().color(ACCENT))
            .id_salt("davinci_guide")
            .default_open(false);
        header.show(ui, |ui| {
            ui.label(RichText::new("Built in and always offline: the Vitruvian Man / 8-head canon and Gray's Anatomy skeletal landmarks. Target %, actual %, delta in mm and placement notes update live for whichever cut or joint you select.").size(11.0).color(Color32::from_gray(165)));
            egui::ComboBox::from_id_salt("davinci_preset").selected_text(self.steps.canon.label()).width(ui.available_width().min(316.0)).show_ui(ui, |ui| {
                for c in CanonPreset::ALL {
                    ui.selectable_value(&mut self.steps.canon, c, c.label()).on_hover_text(c.tip());
                }
            });
            ui.label(RichText::new(self.steps.canon.tip()).size(11.0).color(Color32::from_gray(155)));
            if self.steps.canon == CanonPreset::HeroicFigure {
                ui.label(RichText::new("Heroic preset: shoulders sit 12% broader while every height stays on the da Vinci lines.").size(11.0).color(Color32::from_rgb(150, 200, 255)));
            }
            ui.checkbox(&mut self.steps.davinci_overlay, "Show da Vinci overlay lines in the 3D view").on_hover_text("Synchronised 2D guide lines at every landmark, plus the target band and actual height of the selected cut or joint. Also drawn over reference photos in the Reference Viewer.");
            ui.label(RichText::new("Torso policy").strong());
            let mut rule = self.steps.humanoid_torso_rule;
            ui.checkbox(&mut rule, "🧍 Humanoid torso rule — only the neck & waist may cut across the torso")
                .on_hover_text("On a humanoid, a cut may not cross the torso except at the neck and the waist. Turning this on locks the Ab Crunch / diaphragm split off (the same choice lives in Cut Checkpoints).");
            if rule != self.steps.humanoid_torso_rule {
                self.set_humanoid_torso_rule(rule);
            }
            let humanoid_rule = self.steps.humanoid_torso_rule;
            let mut chosen = self.steps.torso_split;
            for m in TorsoSplit::ALL {
                if humanoid_rule && m == TorsoSplit::Diaphragm {
                    continue;
                }
                ui.radio_value(&mut chosen, m, m.label()).on_hover_text(m.blurb());
            }
            ui.label(RichText::new(chosen.blurb()).size(11.0).color(Color32::from_gray(160)));
            if chosen != self.steps.torso_split {
                self.apply_torso_mode(chosen);
            }
            if big_button(ui, "🔒 Lock Torso / Fix Waist & Shoulder Cuts").on_hover_text("Flags every flat horizontal cut that would slice the deltoid / acromion (78–85%) or cut the waist improperly, turns it off while the torso is locked, snaps it to the Diaphragm (64%) or Beltline (59%) boundary when enabled, and anchors shoulder cuts as vertical / angled arm-socket planes").clicked() {
                self.lock_torso_fix_cuts();
            }
            if ui.add(egui::Button::new(RichText::new("🪄 Apply da Vinci Guide to All").strong()).min_size(egui::vec2(ui.available_width(), 26.0))).on_hover_text("Snap every joint and cut line that has a da Vinci landmark to its target height, and run the torso / shoulder guard").clicked() {
                self.apply_davinci_to_all();
            }
            ui.separator();
            // ---- live reading for the selected cut / joint
            let reading = self.selected_davinci_target().and_then(|(lm, y, label)| {
                let (lo, hi) = self.davinci_bounds()?;
                canon::evaluate(self.steps.canon, lo, hi, y, lm).map(|r| (r, label))
            });
            if let Some((r, label)) = reading {
                ui.group(|ui| {
                    ui.label(RichText::new(label).strong().color(ACCENT));
                    ui.label(RichText::new(format!("Guide: {}", r.landmark.label())).size(11.5).color(Color32::from_gray(190)));
                    let col = if r.in_range { OK } else { WARN };
                    egui::Grid::new("davinci_reading").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                        ui.label(RichText::new("Target % height").size(12.0));
                        ui.label(RichText::new(r.target_label()).strong().size(12.0));
                        ui.end_row();
                        ui.label(RichText::new("Actual % height").size(12.0));
                        ui.label(RichText::new(r.actual_label()).strong().size(12.0).color(col));
                        ui.end_row();
                        ui.label(RichText::new("Delta").size(12.0));
                        ui.label(RichText::new(r.delta_label()).strong().size(12.0).color(col));
                        ui.end_row();
                        ui.label(RichText::new("Status").size(12.0));
                        ui.label(RichText::new(r.status()).strong().size(12.0).color(col));
                        ui.end_row();
                    });
                    ui.label(RichText::new(format!("Anatomical placement: {}", r.note)).size(11.0).color(Color32::from_gray(180)));
                    if ui.add(egui::Button::new(RichText::new("📐 Snap to da Vinci Ratio").strong()).min_size(egui::vec2(ui.available_width(), 26.0))).on_hover_text("Move this cut line or joint to the middle of its da Vinci target window (shoulder cuts also get a vertical/angled arm-socket plane)").clicked() {
                        self.snap_davinci_selected();
                    }
                });
            } else {
                ui.label(RichText::new("Select a cut line or joint (in the list or the 3D view) to see its target %, actual %, delta in mm and anatomical note here.").size(11.5).color(Color32::from_gray(160)));
            }
            // ---- full landmark table
            egui::CollapsingHeader::new("All 10 da Vinci landmarks").id_salt("davinci_table_full").default_open(false).show(ui, |ui| {
                egui::Grid::new("davinci_table_grid").striped(true).num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
                    for l in canon::table(self.steps.canon) {
                        let name = ui.label(RichText::new(l.name).size(11.5));
                        let tip = format!("{}\n{}", l.source, l.note);
                        name.on_hover_text(&tip);
                        ui.label(RichText::new(l.range_label()).size(11.5).color(Color32::from_rgb(150, 200, 255))).on_hover_text(tip);
                        ui.end_row();
                    }
                });
                ui.label(RichText::new("Shoulder cuts (81–83%) are strictly vertical / angled axillary-to-acromion arm-socket planes: the upper chest and trapezius stay whole and no flat plane crosses the deltoids. The torso clamshell stays continuous unless you enable one of the two valid splits.").size(10.5).color(Color32::from_gray(155)));
            });
        });
    }

    // ------------------------------------------------------------------ step 2: cut lines

    /// The Cut Lines sidebar: every cut line in the plan (joint cuts and extra cut planes).
    pub fn cut_lines_panel(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "Cut Lines");
        ui.label(RichText::new("The plan: nothing touches the mesh until you build the joints in Step 4 or export in Step 5. Click to select, untick to mute, right-click for more.").size(11.5).color(Color32::from_gray(160)));
        ui.horizontal_wrapped(|ui| {
            if ui.button("🔍 Auto-detect cuts & joints").on_hover_text("Offline scanner + classical anatomy canon (hand-placed joints are kept)").clicked() {
                self.start_scan();
            }
            if ui.button("➕ Add Cut").on_hover_text("A new cut line across the selected part (or the view centre)").clicked() {
                self.add_cut_line();
            }
            let ball = egui::Button::new(RichText::new("⚪ Place Ball Joint").color(if self.steps.place_ball { Color32::BLACK } else { Color32::WHITE })).fill(if self.steps.place_ball { ACCENT } else { Color32::from_rgb(52, 56, 68) });
            if ui.add(ball).on_hover_text("Then click on the model (or select a cut line first to snap the ball to it)").clicked() {
                self.steps.place_ball = !self.steps.place_ball;
            }
            ui.checkbox(&mut self.steps.barbell, "Barbell (double ball)");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.steps.symmetry, "Symmetry lock L ↔ R").on_hover_text("Moving, tilting or resizing a joint on one side copies it onto the other");
            if ui.button("Clear All Auto-Placed Lines").on_hover_text("Removes every auto-detected and AI-suggested cut line and its joint, and the auto-split planes (hand-placed ones stay). Undo brings them back.").clicked() {
                self.snapshot_edit();
                let before = self.suggestions.len() + self.manual_cuts.len();
                self.suggestions.retain(|s| source_tag(s).0 == "Manual");
                self.manual_cuts.retain(|c| !c.auto);
                self.sel_item = None;
                self.sugg_sel = None;
                self.contain_cache.clear();
                let n = before - self.suggestions.len() - self.manual_cuts.len();
                self.good(format!("Cleared {n} auto-placed cut line(s) (Undo brings them back)"));
            }
            if ui.button("Remove Unlinked Lines").on_hover_text("Removes the extra cut planes that have no joint").clicked() {
                self.snapshot_edit();
                let n = self.manual_cuts.len();
                self.manual_cuts.clear();
                if matches!(self.sel_item, Some(SelItem::Manual(_))) {
                    self.sel_item = None;
                }
                self.good(format!("Removed {n} unlinked cut line(s) (Undo brings them back)"));
            }
        });
        let min_wall = self.settings().min_wall;
        let guide_bounds = self.model.as_ref().map(|m| m.bounds());
        let (guide_preset, guide_mode) = (self.steps.canon, self.steps.effective_torso_split());
        let mut act: Option<(SelItem, CutAction)> = None;
        egui::ScrollArea::vertical().id_salt("cutlines").max_height(240.0).show(ui, |ui| {
            for i in 0..self.suggestions.len() {
                let (tag, tcol) = source_tag(&self.suggestions[i]);
                let contain = self.containment_of(i);
                let s = &mut self.suggestions[i];
                ui.horizontal(|ui| {
                    let mut on = s.enabled && !s.cut_removed;
                    if ui.checkbox(&mut on, "").on_hover_text("Mute / unmute: a muted line is skipped by Build and kept for later").changed() {
                        act = Some((SelItem::Cut(i), CutAction::Toggle));
                    }
                    ui.label(RichText::new(tag).size(10.5).color(tcol));
                    let dot = contain.map(|c| safety_color(c.margin, c.protrudes, min_wall)).unwrap_or(Color32::from_gray(90));
                    let (r, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, dot);
                    let label = if s.cut_removed { format!("{} (joint only, no cut)", s.name()) } else { format!("{} · {}", s.name(), s.kind.label()) };
                    let sel = self.sel_item == Some(SelItem::Cut(i)) || self.sel_item == Some(SelItem::Joint(i));
                    let r = ui.selectable_label(sel, label);
                    if r.clicked() {
                        act = Some((SelItem::Cut(i), CutAction::Select));
                    }
                    if let Some(c) = contain {
                        ui.label(RichText::new(format!("{:.2} mm", c.margin)).size(10.5).color(dot));
                    }
                    let guide_lm = canon::DaVinciLandmark::of_region(s.region);
                    let can_snap = guide_lm.is_some() && guide_bounds.is_some();
                    let tip = match guide_lm {
                        Some(lm) => format!("Snap {} to the da Vinci {} ratio", s.name(), lm.short()),
                        None => format!("{} sits between table lines (no direct da Vinci landmark)", s.name()),
                    };
                    if ui.add_enabled(can_snap, egui::Button::new("📐").small()).on_hover_text(tip).clicked() {
                        act = Some((SelItem::Cut(i), CutAction::DaVinci));
                    }
                    r.context_menu(|ui| {
                        if let Some(a) = cut_menu(ui, true, s.enabled) {
                            act = Some((SelItem::Cut(i), a));
                        }
                    });
                });
            }
            for i in 0..self.manual_cuts.len() {
                let c = &self.manual_cuts[i];
                ui.horizontal(|ui| {
                    let mut on = c.enabled;
                    if ui.checkbox(&mut on, "").changed() {
                        act = Some((SelItem::Manual(i), CutAction::Toggle));
                    }
                    ui.label(RichText::new(if c.auto { "Auto" } else { "Manual" }).size(10.5).color(if c.auto { Color32::from_gray(170) } else { Color32::from_rgb(120, 200, 255) }));
                    let r = ui.selectable_label(self.sel_item == Some(SelItem::Manual(i)), format!("{} · cut only", c.name));
                    if r.clicked() {
                        act = Some((SelItem::Manual(i), CutAction::Select));
                    }
                    let can_snap = guide_bounds.map(|(lo, hi)| canon::manual_cut_landmark(c, lo, hi, guide_preset, guide_mode).is_some()).unwrap_or(false);
                    if ui.add_enabled(can_snap, egui::Button::new("📐").small()).on_hover_text("Snap this cut plane to its da Vinci ratio (torso cuts switch on the matching split if locked)").clicked() {
                        act = Some((SelItem::Manual(i), CutAction::DaVinci));
                    }
                    r.context_menu(|ui| {
                        if let Some(a) = cut_menu(ui, false, c.enabled) {
                            act = Some((SelItem::Manual(i), a));
                        }
                    });
                });
            }
        });
        if let Some((item, a)) = act {
            self.cut_action(item, a);
        }
    }

    pub fn add_cut_line(&mut self) {
        let (point, name) = match (self.selected, &self.model) {
            (Some(i), Some(m)) if i < m.parts.len() => (m.parts[i].centroid(), format!("Cut across {}", m.parts[i].name)),
            _ => (self.cam.target, format!("Cut {}", self.manual_cuts.len() + 1)),
        };
        self.snapshot_edit();
        self.manual_cuts.push(crate::xform::CutPlane { name, point, normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 6.0, enabled: true, auto: false, role: crate::xform::CutRole::General });
        self.select_item(Some(SelItem::Manual(self.manual_cuts.len() - 1)));
        self.gizmo_mode = crate::xform::Mode::Move;
        self.info("Added a cut line: drag it with the Move / Rotate gizmo, or right-click it for more.");
    }

    pub fn cut_action(&mut self, item: SelItem, a: CutAction) {
        use crate::mouse_ui::JointAction;
        let joint = match item {
            SelItem::Cut(i) | SelItem::Joint(i) => Some(i),
            SelItem::Manual(_) => None,
        };
        match a {
            CutAction::Select => {
                self.select_item(Some(item));
                if let Some(i) = joint {
                    self.sugg_sel = Some(i);
                }
            }
            CutAction::Move | CutAction::Rotate => {
                self.select_item(Some(item));
                self.gizmo_mode = if a == CutAction::Move { crate::xform::Mode::Move } else { crate::xform::Mode::Rotate };
                self.draw.active = false;
            }
            CutAction::Toggle => {
                self.snapshot_edit();
                match item {
                    SelItem::Manual(i) => {
                        if let Some(c) = self.manual_cuts.get_mut(i) {
                            c.enabled = !c.enabled;
                        }
                    }
                    _ => {
                        if let Some(s) = joint.and_then(|i| self.suggestions.get_mut(i)) {
                            if s.cut_removed {
                                s.cut_removed = false;
                                s.enabled = true;
                            } else {
                                s.enabled = !s.enabled;
                            }
                        }
                    }
                }
            }
            CutAction::Mirror => {
                self.snapshot_edit();
                self.sel_item = Some(item);
                self.mirror_selected();
            }
            CutAction::Duplicate => match item {
                SelItem::Manual(i) => {
                    self.snapshot_edit();
                    let mut c = self.manual_cuts[i].clone();
                    c.name = format!("{} copy", c.name);
                    c.point[1] -= 4.0;
                    c.auto = false;
                    self.manual_cuts.push(c);
                }
                _ => {
                    if let Some(i) = joint {
                        self.joint_action(i, JointAction::Duplicate);
                    }
                }
            },
            CutAction::Ball => {
                if let Some(i) = joint {
                    self.convert_to_ball(i);
                }
            }
            CutAction::Preview => {
                if let Some(i) = joint {
                    if self.blender_ready() {
                        self.apply_one(i);
                        self.info("Building just this joint in the background to preview it (Undo puts the figure back).");
                    } else {
                        self.warn("Blender isn't ready yet, so the joint can't be previewed.");
                    }
                }
            }
            CutAction::AutoFix => {
                if let Some(i) = joint {
                    self.snapshot_edit();
                    let notes = self.enforce_containment(Some(vec![i]));
                    self.good(if notes.is_empty() { "This joint already keeps its wall.".to_string() } else { notes.join("; ") });
                }
            }
            CutAction::DaVinci => match self.davinci_snap_item(item) {
                Some(note) => {
                    if let Some(i) = joint {
                        self.after_joint_edit(i);
                    }
                    self.good(note);
                }
                None => self.warn("This cut has no direct da Vinci landmark to snap to."),
            },
            CutAction::Reset => match item {
                SelItem::Manual(_) => self.info("Extra cut lines have no auto-detected spot; delete it and add a new one instead."),
                _ => {
                    if let Some(i) = joint {
                        self.reset_to_auto(i);
                    }
                }
            },
            CutAction::Delete => self.delete_cut_line(item),
        }
    }

    /// Delete a cut line: an extra plane goes at once; a joint's cut line asks Delete Both / Keep Joint.
    pub fn delete_cut_line(&mut self, item: SelItem) {
        match item {
            SelItem::Manual(_) => self.delete_item(item),
            SelItem::Cut(i) | SelItem::Joint(i) => {
                if i < self.suggestions.len() {
                    self.steps.cut_delete = Some(i);
                }
            }
        }
    }

    // ------------------------------------------------------------------ step 3: clearances

    pub fn tab_check(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "5 · Check Clearances");
        let st = self.settings().clone();
        ui.label(format!("Every joint's socket, disc, pin bosses and ball must stay at least {:.1} mm inside the outer skin ({}), through its whole swing.", st.min_wall, if self.material == Material::Resin { "Resin" } else { "Filament" }));
        ui.add(egui::Slider::new(&mut self.steps.ghost, 0.0..=1.0).text("X-Ray / Ghost Mesh").custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text("See the shoulder discs, ball sockets and 1.5 mm pin channels inside the torso and limbs");
        ui.horizontal(|ui| {
            for (c, t) in [(Color32::from_rgb(80, 220, 110), "wall OK"), (Color32::from_rgb(255, 185, 40), "close to the wall"), (Color32::from_rgb(255, 60, 50), "through the skin")] {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, c);
                ui.label(RichText::new(t).size(11.5));
            }
        });
        if self.suggestions.is_empty() {
            ui.label("No joints planned yet: go back to Step 4 (Add Joints) and suggest or place them.");
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(RichText::new("🔎 Run the clearance check").strong()).on_hover_text("Checks every joint through its full swing (a few seconds on big meshes)").clicked() {
                self.run_clearance_check();
            }
            if ui.button("🛠 Auto-Fix Containment (all)").on_hover_text("Moves joints inwards (shoulders into the armpit pocket) and shrinks them until every one keeps its wall").clicked() {
                self.snapshot_edit();
                let notes = self.enforce_containment(None);
                self.run_clearance_check();
                self.good(if notes.is_empty() { "Every joint already keeps its wall.".to_string() } else { format!("Fixed {} joint(s): {}", notes.len(), notes.join("; ")) });
            }
        });
        if self.steps.check.is_empty() {
            ui.label(RichText::new("Run the check to see each joint's smallest wall.").size(11.5).color(Color32::from_gray(160)));
        }
        let rows = self.steps.check.clone();
        let mut fix = None;
        egui::ScrollArea::vertical().id_salt("checklist").max_height(320.0).show(ui, |ui| {
            egui::Grid::new("check_grid").striped(true).num_columns(4).show(ui, |ui| {
                for (i, margin, protrudes) in rows {
                    let Some(s) = self.suggestions.get(i) else { continue };
                    let col = safety_color(margin, protrudes, st.min_wall);
                    if ui.selectable_label(self.sugg_sel == Some(i), RichText::new(s.name()).color(col)).clicked() {
                        self.sugg_sel = Some(i);
                        self.sel_item = Some(SelItem::Joint(i));
                    }
                    ui.label(RichText::new(format!("{margin:.2} mm")).color(col).strong());
                    ui.label(RichText::new(if protrudes { "through the skin" } else if margin < st.min_wall { "too close" } else { "OK" }).size(11.5).color(col));
                    if (protrudes || margin < st.min_wall) && ui.small_button("Auto-Fix").clicked() {
                        fix = Some(i);
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(i) = fix {
            self.snapshot_edit();
            let n = self.enforce_containment(Some(vec![i]));
            self.run_clearance_check();
            self.good(n.join("; "));
        }
        let all_ok = !self.steps.check.is_empty() && self.steps.check.iter().all(|c| !c.2 && c.1 >= st.min_wall - 1e-3);
        if all_ok {
            ui.label(RichText::new("✔ Every joint keeps its wall: ready to build.").color(OK));
        }
        if ui.button(RichText::new("Next: build & export ›").strong()).clicked() {
            self.tab = Tab::Test;
        }
    }

    pub fn run_clearance_check(&mut self) {
        let Some(model) = self.model.clone() else { return };
        let clearance = self.settings().swivel;
        self.steps.check = self
            .suggestions
            .iter()
            .enumerate()
            .filter(|(_, s)| s.enabled)
            .map(|(i, s)| {
                let c = anatomy::check_containment(&model, s, clearance, true);
                (i, c.margin, c.protrudes)
            })
            .collect();
    }

    // ------------------------------------------------------------------ step 4: pre-flight

    /// Open the pre-flight checklist before writing STLs.
    pub fn preflight(&mut self, kind: ExportKind) {
        let st = self.settings().clone();
        let mut lines: Vec<(bool, String)> = Vec::new();
        match &self.manifold {
            Some(r) if r.is_watertight() => lines.push((true, "Every part is watertight (closed, manifold).".into())),
            Some(r) => lines.push((false, format!("Not watertight: {}. Run Fix manifold in Step 2 (Sculpt & Fix) or rebuild the joints.", r.summary()))),
            None => lines.push((false, "The mesh hasn't been checked yet.".into())),
        }
        let parts = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
        lines.push((parts > 1, if parts > 1 { format!("{parts} separate parts.") } else { "Only one part: build the cuts and joints in Steps 3 & 4 first (or export the whole figure as one STL).".into() }));
        if self.steps.check.is_empty() {
            self.run_clearance_check();
        }
        let thin: Vec<String> = self.steps.check.iter().filter(|c| c.2 || c.1 < st.min_wall - 1e-3).filter_map(|c| self.suggestions.get(c.0).map(|s| format!("{} {:.2} mm", s.name(), c.1))).collect();
        lines.push((thin.is_empty(), if thin.is_empty() { format!("Every joint keeps at least {:.1} mm of wall.", st.min_wall) } else { format!("Walls under {:.1} mm: {} (Check Clearances → Auto-Fix).", st.min_wall, thin.join(", ")) }));
        let pinned = self.suggestions.iter().filter(|s| s.enabled && s.kind.is_hinge()).count();
        let built = !self.joint_kinds.is_empty();
        lines.push((
            pinned == 0 || built,
            if pinned == 0 {
                "No pinned hinges, so no pin channels are needed.".into()
            } else if built {
                format!("{pinned} pinned hinge(s) built with {:.1} mm pin channels.", st.pin_hole)
            } else {
                format!("{pinned} pinned hinge(s) planned but not built yet: their {:.1} mm pin channels are missing until you click Build.", st.pin_hole)
            },
        ));
        self.steps.preflight = Some((lines, kind));
    }

    /// The pre-flight window, the linked cut-line prompt and the AI result polling.
    pub fn steps_windows(&mut self, ctx: &egui::Context) {
        self.poll_ai();
        if let Some((lines, kind)) = self.steps.preflight.clone() {
            let mut go = None;
            egui::Window::new("Pre-flight export checklist").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
                for (ok, t) in &lines {
                    ui.label(RichText::new(format!("{} {t}", if *ok { "✔" } else { "⚠" })).color(if *ok { OK } else { WARN }));
                }
                ui.checkbox(&mut self.steps.numbered, "Numbered file names (01_Head.stl, 02_Torso.stl …)");
                ui.horizontal(|ui| {
                    let all_ok = lines.iter().all(|l| l.0);
                    if ui.button(RichText::new(if all_ok { "💾 Export" } else { "💾 Export anyway" }).strong()).on_hover_text(EXPORT_PRINT_TIP).clicked() {
                        go = Some(true);
                    }
                    ui.label(RichText::new("ℹ Print tip").color(ACCENT)).on_hover_text(EXPORT_PRINT_TIP);
                    // the hinge pins the last joint build used
                    #[cfg(feature = "manifold")]
                    {
                        let pins = crate::engine::joints::silurian::LAST_PINS.lock().map(|l| l.clone()).unwrap_or_default();
                        if !pins.is_empty() {
                            let mut sizes: Vec<(String, usize)> = Vec::new();
                            for (_, d) in &pins {
                                let k = format!("Ø{d:.1} mm");
                                match sizes.iter_mut().find(|s| s.0 == k) {
                                    Some(s) => s.1 += 1,
                                    None => sizes.push((k, 1)),
                                }
                            }
                            let txt = sizes.iter().map(|(k, n)| format!("{n} × {k}")).collect::<Vec<_>>().join(", ");
                            ui.label(RichText::new(format!("Pins: {txt}")).color(Color32::from_gray(190))).on_hover_text(pins.iter().map(|(j, d)| format!("{j}: Ø{d:.1} mm pin (print flat, or a steel dowel)")).collect::<Vec<_>>().join("\n"));
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        go = Some(false);
                    }
                });
            });
            match go {
                Some(true) => {
                    self.steps.preflight = None;
                    self.export_stl(kind == ExportKind::StlParts);
                }
                Some(false) => self.steps.preflight = None,
                None => {}
            }
        }
        if let Some(i) = self.steps.cut_delete {
            let name = self.suggestions.get(i).map(|s| s.name()).unwrap_or_default();
            let mut ans = None;
            egui::Window::new("Delete cut line").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
                ui.label(format!("The cut line at {name} has a joint linked to it."));
                ui.horizontal(|ui| {
                    if ui.button("🗑 Delete Both").clicked() {
                        ans = Some(1);
                    }
                    if ui.button("Keep Joint (Unlinked)").on_hover_text("The joint stays in the plan but makes no cut (use it where the parts are already separate)").clicked() {
                        ans = Some(2);
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(0);
                    }
                });
            });
            match ans {
                Some(1) => {
                    self.steps.cut_delete = None;
                    self.delete_item(SelItem::Joint(i));
                }
                Some(2) => {
                    self.steps.cut_delete = None;
                    self.snapshot_edit();
                    if let Some(s) = self.suggestions.get_mut(i) {
                        s.cut_removed = true;
                        s.linked = true;
                        s.cut_free = None;
                    }
                    self.sel_item = Some(SelItem::Joint(i));
                    self.good(format!("Deleted the cut line at {name}; the joint is kept (unlinked). Undo brings the line back."));
                }
                Some(_) => self.steps.cut_delete = None,
                None => {}
            }
        }
    }

    // ------------------------------------------------------------------ the AI assistant

    pub fn ai_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("🤖 AI Assistant Mode").strong()).id_salt("ai_panel").default_open(self.steps.ai.mode != AiMode::Offline).show(ui, |ui| {
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                for m in AiMode::ALL {
                    changed |= ui.selectable_value(&mut self.steps.ai.mode, m, m.label()).on_hover_text(m.tip()).changed();
                }
            });
            ui.label(RichText::new(self.steps.ai.mode.tip()).size(11.0).color(Color32::from_gray(160)));
            if self.steps.ai.mode != AiMode::Offline {
                egui::Grid::new("ai_grid").num_columns(2).show(ui, |ui| {
                    ui.label("Base URL");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.steps.ai.base_url).hint_text("http://localhost:11434/v1").desired_width(240.0)).changed();
                    ui.end_row();
                    ui.label("Model");
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::TextEdit::singleline(&mut self.steps.ai.model).hint_text("llava, qwen2.5vl, gpt-4o-mini…").desired_width(160.0)).changed();
                        let models = self.steps.ai_report.as_ref().map(|r| r.models.clone()).unwrap_or_default();
                        if !models.is_empty() {
                            egui::ComboBox::from_id_salt("ai_models").selected_text("pick").width(60.0).show_ui(ui, |ui| {
                                for m in models {
                                    if ui.selectable_label(self.steps.ai.model == m, &m).clicked() {
                                        self.steps.ai.model = m;
                                        changed = true;
                                    }
                                }
                            });
                        }
                    });
                    ui.end_row();
                    ui.label("API key");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.steps.ai.api_key).password(true).hint_text(if self.steps.ai.mode == AiMode::Local { "(not needed for Ollama)" } else { "sk-…" }).desired_width(240.0)).changed();
                    ui.end_row();
                    ui.label("Timeout");
                    changed |= ui.add(egui::Slider::new(&mut self.steps.ai.timeout_s, 30..=120).suffix(" s")).changed();
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut self.steps.ai.send_references, "Also send the reference photos").changed();
                ui.label(RichText::new(format!("Saved on this PC only: {}", openai::config_file().display())).size(10.5).color(Color32::from_gray(140)));
                ui.horizontal(|ui| {
                    let testing = self.steps.ai_test.is_some();
                    if ui.add_enabled(!testing, egui::Button::new(if testing { "Testing…" } else { "🔌 Test AI Connection" })).clicked() {
                        self.steps.ai_test = Some(openai::spawn_test(self.steps.ai.clone()));
                    }
                    let busy = self.steps.ai_task.is_some();
                    if ui.add_enabled(!busy && self.model.is_some(), egui::Button::new(RichText::new("🤖 Find joints with AI").strong())).clicked() {
                        self.start_ai_locate();
                    }
                    if busy {
                        ui.spinner();
                        if ui.button("Cancel").clicked() {
                            if let Some(t) = self.steps.ai_task.take() {
                                t.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                            self.steps.ai_note = "Cancelled; the offline result is kept.".into();
                        }
                    }
                });
                if let Some(r) = &self.steps.ai_report {
                    for l in &r.lines {
                        let c = if l.starts_with("PASS") { OK } else if l.starts_with("FAIL") { BAD } else { WARN };
                        ui.label(RichText::new(l).size(11.0).color(c));
                    }
                }
            }
            if self.steps.ai_offline.is_some() && self.steps.ai_applied.is_some() {
                ui.horizontal(|ui| {
                    let before = self.steps.use_ai;
                    ui.selectable_value(&mut self.steps.use_ai, true, "Use AI Suggestions");
                    ui.selectable_value(&mut self.steps.use_ai, false, "Revert to Offline Classical Auto-Detect");
                    if before != self.steps.use_ai {
                        self.snapshot_edit();
                        let v = if self.steps.use_ai { self.steps.ai_applied.clone() } else { self.steps.ai_offline.clone() };
                        if let Some(v) = v {
                            self.suggestions = v;
                            self.contain_cache.clear();
                        }
                    }
                });
            }
            if !self.steps.ai_note.is_empty() {
                ui.label(RichText::new(&self.steps.ai_note).size(11.5).color(Color32::from_rgb(150, 200, 255)));
            }
            if changed {
                self.steps.ai.save();
            }
        });
    }

    /// Front and side orthographic pictures of the model (plus the reference photos if asked), as PNG
    /// data URLs, and the front picture's pixel → model map.
    fn ai_pictures(&self) -> Option<(Vec<String>, (f32, f32, f32), u32)> {
        let model = self.model.as_ref()?;
        let size = 768u32;
        let png = |img: &image::RgbImage| {
            let mut b = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).ok().map(|_| b)
        };
        let (front, map) = anatomy::render_front(model, size);
        let mut side_model = model.clone();
        for p in side_model.parts.iter_mut() {
            for v in p.positions.iter_mut() {
                *v = [v[2], v[1], -v[0]];
            }
        }
        let (side, _) = anatomy::render_front(&side_model, size);
        let mut out = vec![openai::data_url_png(&png(&front)?), openai::data_url_png(&png(&side)?)];
        if self.steps.ai.send_references {
            for r in self.refs.images.iter().take(3) {
                if let Ok(b) = std::fs::read(&r.path) {
                    if let Ok(img) = image::load_from_memory(&b) {
                        let img = img.thumbnail(1024, 1024).to_rgb8();
                        if let Some(p) = png(&img) {
                            out.push(openai::data_url_png(&p));
                        }
                    }
                }
            }
        }
        Some((out, map, size))
    }

    pub fn start_ai_locate(&mut self) {
        if self.steps.ai.mode == AiMode::Offline {
            self.steps.ai_note = "Offline Only is selected: the classical canon + geometric scanner is used (no network).".into();
            self.start_scan();
            return;
        }
        let Some((imgs, map, size)) = self.ai_pictures() else { return };
        if self.suggestions.is_empty() {
            self.start_scan(); // the offline result is the fallback and the base the AI refines
        }
        self.steps.ai_note = format!("Asking {} at {}…", self.steps.ai.model, self.steps.ai.base_url);
        self.steps.ai_task = Some(openai::spawn_locate(self.steps.ai.clone(), imgs, map, size));
    }

    /// Results of Test AI Connection and Find joints with AI.
    pub fn poll_ai(&mut self) {
        if let Some(rx) = &self.steps.ai_test {
            if let Ok(r) = rx.try_recv() {
                self.steps.ai_test = None;
                if r.ok {
                    self.good("AI connection test passed");
                } else {
                    self.warn("AI connection test failed: see the AI Assistant panel");
                }
                self.steps.ai_report = Some(r);
            }
        }
        let Some(t) = &self.steps.ai_task else { return };
        if t.started.elapsed() > self.steps.ai.timeout() + std::time::Duration::from_secs(10) {
            t.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.steps.ai_task = None;
            self.steps.ai_note = "The AI didn't answer in time; the offline classical result is kept.".into();
            return;
        }
        let Ok(r) = t.rx.try_recv() else { return };
        let (map, size) = (t.map, t.size);
        self.steps.ai_task = None;
        match r {
            Ok(l) => {
                let note = self.apply_ai_landmarks(&l, map, size);
                self.steps.ai_note = note.clone();
                self.good(note);
            }
            Err(e) => {
                self.steps.ai_note = format!("AI vision unavailable ({e}); the offline classical anatomy result is kept.");
                self.warn(self.steps.ai_note.clone());
            }
        }
    }

    /// Project the AI's landmarks onto the mesh, move the matching (not hand-placed) joints there, size
    /// them and keep them inside the figure. Never overwrites hand-placed joints. Returns a summary.
    pub fn apply_ai_landmarks(&mut self, l: &openai::AiLandmarks, map: (f32, f32, f32), size: u32) -> String {
        let Some(model) = self.model.clone() else { return String::new() };
        let (lo, hi) = model.bounds();
        let h = hi[1] - lo[1];
        let cx = (lo[0] + hi[0]) * 0.5;
        let mut pts: Vec<(Region, V3)> = Vec::new();
        for (key, [u, v]) in &l.points {
            let Some((region, _)) = openai::region_of(key) else { continue };
            if let Some(p) = anatomy::keypoint_to_3d(&model, map, size, *u, *v) {
                pts.push((region, p));
            }
        }
        if pts.is_empty() {
            return "The AI's landmarks didn't land on the model; the offline result is kept.".into();
        }
        self.snapshot_edit();
        let offline = self.suggestions.clone();
        self.steps.ai_offline = Some(offline.clone());
        // heights from the AI; sideways only within the joint's own limb (see blend_ai_points)
        let moved = blend_ai_points(&mut self.suggestions, &pts, cx, 0.10 * h);
        let n = moved.len();
        let st = self.settings().clone();
        let fs = crate::scan_ui::fig_scale(&model);
        for &i in &moved {
            let _ = crate::scan_ui::measure_and_size(&model, &mut self.suggestions[i], st.min_wall, st.swivel, fs);
        }
        let fixed = self.enforce_containment(Some(moved.clone()));
        let clearance = st.swivel;
        // the AI may never make it worse: a joint that ends up through the skin goes back
        let reverted = keep_no_worse(&model, &mut self.suggestions, &offline, &moved, clearance);
        self.contain_cache.clear();
        let margins: Vec<String> = moved
            .iter()
            .filter(|&&i| matches!(self.suggestions[i].region, Region::Shoulder | Region::Hip))
            .map(|&i| {
                let c = anatomy::check_containment(&model, &self.suggestions[i], clearance, true);
                format!("{} {:.2} mm", self.suggestions[i].name(), c.margin)
            })
            .collect();
        self.steps.ai_applied = Some(self.suggestions.clone());
        self.steps.use_ai = true;
        format!(
            "AI vision: {} landmarks, {n} joints moved{}{}{}{}{}. They're editable suggestions (hand-placed joints untouched).",
            l.points.len(),
            if reverted > 0 { format!(" ({reverted} kept at the offline spot: the AI's would break through)") } else { String::new() },
            l.pose.as_ref().map(|p| format!(", pose {p}")).unwrap_or_default(),
            l.garment_notes.as_ref().map(|g| format!(", outfit: {g}")).unwrap_or_default(),
            if margins.is_empty() { String::new() } else { format!(", walls through the swing: {}", margins.join(", ")) },
            if l.clamped > 0 || !fixed.is_empty() { format!(" ({} value(s) clamped to 0–1, {} joint(s) refitted inside)", l.clamped, fixed.len()) } else { String::new() }
        )
    }
}

/// Blend AI landmarks into the joints. Vision models are good at *heights* (where along the body a
/// joint is) and rough at the exact spot, so: every matching (not hand-placed) joint takes the AI's
/// height; it only takes the AI's sideways / depth position when that lies in its own limb (within its
/// own width), and never for the shoulder, whose cut follows the armpit seam the scanner measured.
/// Side is decided by where the point is, not the label. Returns the indices of the joints moved.
pub fn blend_ai_points(sugg: &mut [Suggestion], pts: &[(Region, V3)], cx: f32, max_dy: f32) -> Vec<usize> {
    let mut moved = Vec::new();
    for (r, p) in pts {
        let side = if matches!(r, Region::Neck | Region::Waist) { 0 } else if p[0] >= cx { 1 } else { -1 };
        let Some(i) = sugg.iter().position(|s| s.region == *r && s.side == side && !s.locked) else { continue };
        let s = &mut sugg[i];
        if (p[1] - s.point[1]).abs() > max_dy {
            continue; // too far from anything the mesh supports: ignore it
        }
        s.point[1] = p[1];
        let near = ((p[0] - s.point[0]).powi(2) + (p[2] - s.point[2]).powi(2)).sqrt() <= s.diameter.max(3.0);
        if near && *r != Region::Shoulder {
            s.point[0] = p[0];
            s.point[2] = p[2];
        }
        s.source = "AI vision";
        if !moved.contains(&i) {
            moved.push(i);
        }
    }
    moved
}

/// After fitting: any AI-moved joint that breaks through the skin where the offline one didn't goes
/// back to the offline placement (the AI may never make the result worse). Returns how many.
pub fn keep_no_worse(model: &Model, ai: &mut [Suggestion], offline: &[Suggestion], moved: &[usize], clearance: f32) -> usize {
    let mut reverted = 0;
    for &i in moved {
        let (Some(a), Some(o)) = (ai.get(i), offline.get(i)) else { continue };
        let ca = anatomy::check_containment(model, a, clearance, true);
        if ca.protrudes || ca.margin < anatomy::check_containment(model, o, clearance, true).margin - 0.25 {
            ai[i] = o.clone();
            reverted += 1;
        }
    }
    reverted
}

/// The socket gap for ball joints: 0.20-0.30 mm resin (0.25), 0.30-0.45 mm filament (0.35).
pub fn ball_clearance(m: Material) -> f32 {
    match m {
        Material::Resin => 0.25,
        Material::Filament => 0.35,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CutAction {
    Select,
    Move,
    Rotate,
    Toggle,
    Mirror,
    Duplicate,
    Ball,
    Preview,
    AutoFix,
    DaVinci,
    Reset,
    Delete,
}

/// Right-click menu for a cut line (`joint`: it belongs to a joint).
pub fn cut_menu(ui: &mut egui::Ui, joint: bool, enabled: bool) -> Option<CutAction> {
    let mut out = None;
    let items: Vec<(CutAction, &str)> = if joint {
        vec![
            (CutAction::Move, "Move"),
            (CutAction::Rotate, "Rotate / tilt"),
            (CutAction::Toggle, if enabled { "Disable (mute)" } else { "Enable" }),
            (CutAction::Mirror, "Mirror L ↔ R"),
            (CutAction::Duplicate, "Duplicate"),
            (CutAction::Ball, "Convert to Ball Joint"),
            (CutAction::Preview, "Preview This Joint"),
            (CutAction::AutoFix, "Auto-Fix containment"),
            (CutAction::Reset, "Reset to auto-detect"),
        ]
    } else {
        vec![
            (CutAction::Move, "Move"),
            (CutAction::Rotate, "Rotate / tilt"),
            (CutAction::Toggle, if enabled { "Disable (mute)" } else { "Enable" }),
            (CutAction::Mirror, "Mirror L ↔ R"),
            (CutAction::Duplicate, "Duplicate"),
        ]
    };
    for (a, label) in items {
        if ui.button(label).clicked() {
            out = Some(a);
        }
    }
    ui.separator();
    if ui.button(RichText::new("🗑 Delete Cut Line").color(Color32::from_rgb(255, 120, 110))).clicked() {
        out = Some(CutAction::Delete);
    }
    if out.is_some() {
        ui.close_menu();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_export_names_follow_anatomy() {
        let names: Vec<String> = ["Hand L", "Torso Back", "Head", "Upper Arm L", "Torso Front", "Foot R", "Pelvis"].iter().map(|s| s.to_string()).collect();
        let out = numbered_names(&names);
        let files: Vec<&str> = out.iter().map(|o| o.1.as_str()).collect();
        assert_eq!(files[0], "01_Head.stl");
        assert_eq!(files[1], "02_Torso_Front.stl");
        assert_eq!(files[2], "03_Torso_Back.stl");
        assert_eq!(files[3], "04_Pelvis.stl");
        assert_eq!(files[4], "05_Upper_Arm_L.stl");
        assert_eq!(files[5], "06_Hand_L.stl");
        assert_eq!(files[6], "07_Foot_R.stl");
    }

    #[test]
    fn safety_colours_and_progress() {
        assert_eq!(safety_color(2.0, false, 1.5), Color32::from_rgb(80, 220, 110));
        assert_eq!(safety_color(1.0, false, 1.5), Color32::from_rgb(255, 185, 40));
        assert_eq!(safety_color(-0.2, true, 1.5), Color32::from_rgb(255, 60, 50));
        assert!((step_fraction("Building joint 3 of 15: Elbow L").unwrap() - 2.5 / 15.0).abs() < 1e-4);
        assert_eq!(step_fraction("Measuring cross-section"), None);
    }

    #[test]
    fn five_guided_steps_match_the_workflow() {
        let names: Vec<&str> = STEPS.iter().map(|s| s.1).collect();
        assert_eq!(names, ["1. Pics to 3D", "2. Sculpt & Fix", "3. Cut Points", "4. Cut Whole Limbs", "5. Part Pages", "6. Combine", "7. Test & Export"]);
        assert_eq!(STEPS[0].2[0].0, Tab::Pics);
        assert_eq!(STEPS[1].2[0].0, Tab::Sculpt);
        assert_eq!(STEPS[2].2[0].0, Tab::Checkpoints);
        assert_eq!(STEPS[3].2[0].0, Tab::Limbs);
        assert_eq!(STEPS[3].2[1].0, Tab::Cut);
        assert_eq!(STEPS[4].2[0].0, Tab::Part(Asm::Core));
        assert_eq!(STEPS[4].2.len(), 6, "five part pages plus the classic Joint Map");
        assert!(STEPS[4].2.iter().any(|p| p.0 == Tab::Joints));
        assert_eq!(STEPS[5].2[0].0, Tab::Combine);
        assert_eq!(STEPS[6].2[0].0, Tab::Test);
        assert_eq!(STEPS[6].2[1].0, Tab::Check);
    }
}
