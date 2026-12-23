//! Step 4's Joint Map and the single-part workflow.
//!
//! The Joint Map shows a small front picture of the model with a checkbox at every discovered
//! joint. Each joint has a joint-type dropdown and can be verified, moved (drag its box on the
//! picture or use the nudge buttons / 3D handles) or deleted. One big Complete button builds the
//! verified joints. A limb or other single body part can be cut and given joints by itself, without
//! loading the rest of the figure.

use crate::anatomy::{self, Region, Suggestion};
use crate::app::*;
use crate::mesh::*;
use crate::settings::JointKind;
use crate::ui::section;
use crate::xform::SelItem;
use eframe::egui::{self, Align2, Color32, Pos2, RichText, Sense};
use std::hash::{Hash, Hasher};

/// Size of the rendered body picture in pixels (square).
pub const BODY_MAP_PX: u32 = 240;

/// The two tabs inside Step 4.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JointPanel {
    /// The friendly body picture with joint checkboxes, dropdowns and Complete.
    Map,
    /// The existing 3D tools: joint list, gizmo, range-of-motion, templates and Build.
    Adjust,
}

/// A stable fingerprint of the model's shape, so the body picture is redrawn only when the shape
/// changes (not when a joint is moved or its type changes).
fn model_fingerprint(model: &Model) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    model.parts.len().hash(&mut h);
    for p in &model.parts {
        p.name.hash(&mut h);
        p.positions.len().hash(&mut h);
        p.tris.len().hash(&mut h);
        let (lo, hi) = p.bounds();
        for v in lo.iter().chain(hi.iter()) {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

fn other_axes(ax: usize) -> (usize, usize) {
    match ax {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

/// Find the narrowest cross-section in the middle of a part: returns (centre point, long axis,
/// average width across that section). Used to cut a standalone part in half and to place a
/// sensible first joint on it.
pub fn narrowest_section(part: &Part) -> (V3, usize, f32) {
    let (lo, hi) = part.bounds();
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let ax = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0
    } else if ext[1] >= ext[2] {
        1
    } else {
        2
    };
    let (o0, o1) = other_axes(ax);
    let centre = part.centroid();
    let mut best = (centre, ax, ext[o0].min(ext[o1]));
    let mut best_w = f32::MAX;
    let steps = 28;
    for k in 0..=steps {
        let t = 0.30 + 0.40 * k as f32 / steps as f32;
        let c = lo[ax] + ext[ax] * t;
        let band = (ext[ax] * 0.055).max(0.15);
        let (mut mn0, mut mx0, mut mn1, mut mx1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        let mut count = 0usize;
        for p in &part.positions {
            if (p[ax] - c).abs() <= band {
                mn0 = mn0.min(p[o0]);
                mx0 = mx0.max(p[o0]);
                mn1 = mn1.min(p[o1]);
                mx1 = mx1.max(p[o1]);
                count += 1;
            }
        }
        if count >= 6 {
            let w = ((mx0 - mn0) + (mx1 - mn1)) * 0.5;
            if w > 0.2 && w < best_w {
                best_w = w;
                let mut pt = centre;
                pt[ax] = c;
                pt[o0] = (mn0 + mx0) * 0.5;
                pt[o1] = (mn1 + mx1) * 0.5;
                best = (pt, ax, w);
            }
        }
    }
    best
}

/// The cut plane that splits one part into two across its narrow middle: (point, normal, reach).
pub fn mid_cut_plane(part: &Part) -> (V3, V3, f32) {
    let (pt, ax, _) = narrowest_section(part);
    let (lo, hi) = part.bounds();
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut n = [0.0f32; 3];
    n[ax] = 1.0;
    (pt, n, ext[0].max(ext[1]).max(ext[2]) + 2.0)
}

fn friendly_part_name(name: &str) -> String {
    let base = name.split(" (").next().unwrap_or(name).trim();
    let base = base.trim_end_matches(" Base").trim_end_matches(" Upper").trim_end_matches(" Lower").trim();
    if base.is_empty() {
        "Limb".into()
    } else {
        base.to_string()
    }
}

/// A first joint for a standalone single part, placed at its narrowest middle cross-section.
pub fn discover_single_part_joint(model: &Model) -> Suggestion {
    let part = &model.parts[0];
    let (pt, ax, width) = narrowest_section(part);
    let (lo, hi) = part.bounds();
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let lower = part.name.to_lowercase();
    let region = if lower.contains("arm") || lower.contains("forearm") || lower.contains("bicep") || lower.contains("wrist") {
        Region::Elbow
    } else if lower.contains("leg") || lower.contains("thigh") || lower.contains("shin") || lower.contains("calf") || lower.contains("knee") {
        Region::Knee
    } else if lower.contains("neck") {
        Region::Neck
    } else if lower.contains("torso") || lower.contains("waist") {
        Region::Waist
    } else {
        Region::Elbow
    };
    let mut normal = [0.0f32; 3];
    normal[ax] = 1.0;
    let diameter = anatomy::auto_diameter(region, width, 1.0, 1.5, 0.20, 1.0).0;
    let mut s = Suggestion::new(region, 0, pt, normal, diameter, "single part");
    s.custom_name = Some(format!("{} Joint", friendly_part_name(&part.name)));
    s.host_len = ext[ax];
    s.depth = anatomy::fifth_depth(s.host_len);
    s.measured = Some((width, 0.0));
    s.verified = true;
    let kind = s.kind;
    s.auto = Some((pt, normal, kind));
    s
}

/// Pure model cut used by both the button and the tests: split one part at its narrow middle.
/// Returns the new model, the body part index, the new child index, the body name and child name.
pub fn cut_single_part_model(model: &Model, part_idx: usize) -> Result<(Model, usize, usize, String, String), String> {
    if part_idx >= model.parts.len() {
        return Err("That part isn't in the model any more.".into());
    }
    let original = model.clone();
    let (pt, n, reach) = mid_cut_plane(&original.parts[part_idx]);
    let mut m = original.clone();
    let Some(ci) = cut_into(&mut m, part_idx, pt, n, reach) else {
        return Err("This part couldn't be cut through its middle. Try a manual cut plane or draw a cut line.".into());
    };
    let old_name = m.parts[part_idx].name.clone();
    let base = friendly_part_name(&old_name);
    let vertical = n[1].abs() > 0.5;
    let (body_name, child_name) = if vertical {
        (format!("{base} Base"), format!("{base} Upper"))
    } else {
        (format!("{base} Half A"), format!("{base} Half B"))
    };
    m.parts[part_idx].name = body_name.clone();
    m.parts[ci].name = child_name.clone();
    if original.parts.len() == 1 {
        m.name = format!("{base} (single part, cut in two)");
    }
    Ok((m, part_idx, ci, body_name, child_name))
}

fn world_to_screen(map: (f32, f32, f32), img: egui::Rect, x: f32, y: f32) -> Pos2 {
    let px = (x - map.0) / map.2.max(1e-6);
    let py = (map.1 - y) / map.2.max(1e-6);
    let u = px / BODY_MAP_PX as f32;
    let v = py / BODY_MAP_PX as f32;
    egui::pos2(img.left() + u * img.width(), img.top() + v * img.height())
}

fn screen_to_world(map: (f32, f32, f32), img: egui::Rect, p: Pos2) -> (f32, f32) {
    let u = ((p.x - img.left()) / img.width().max(1e-6)).clamp(0.0, 1.0);
    let v = ((p.y - img.top()) / img.height().max(1e-6)).clamp(0.0, 1.0);
    (map.0 + u * BODY_MAP_PX as f32 * map.2, map.1 - v * BODY_MAP_PX as f32 * map.2)
}

impl App {
    /// Discover the joints that belong in the Joint Map (once per model). Separated figures get a
    /// joint on every seam; a lone body part gets one joint at its narrow middle.
    pub fn ensure_body_map_joints(&mut self) {
        // Undo / redo can bring back a model with different part names: drop seam joints that no
        // longer point at real parts, then discover again for the restored figure.
        if let Some(m) = &self.model {
            let stale = self.suggestions.iter().any(|s| match &s.parts {
                Some((a, b)) => !m.parts.iter().any(|p| &p.name == a) || !m.parts.iter().any(|p| &p.name == b),
                None => false,
            });
            if stale {
                self.suggestions.clear();
                self.sugg_sel = None;
                self.sel_item = None;
                self.map_seeded = false;
            }
        }
        if self.map_seeded {
            return;
        }
        let Some(m) = self.model.clone() else { return };
        self.map_seeded = true;
        if self.suggestions.is_empty() {
            if self.is_separated() {
                self.suggest_seam_joints();
            } else if m.parts.len() == 1 {
                let s = discover_single_part_joint(&m);
                let name = s.name();
                self.suggestions.push(s);
                self.sugg_sel = None;
                self.sel_item = None;
                self.good(format!("🔎 Found 1 joint on {}: {name}. Tick, change its type, move or delete it, then click Complete.", m.parts[0].name));
            }
        }
        for s in &mut self.suggestions {
            s.verified = true;
            s.enabled = true;
        }
    }

    /// Draw (or refresh) the small front picture of the body for the Joint Map.
    pub fn ensure_body_map_texture(&mut self, ctx: &egui::Context) {
        let Some(model) = self.model.as_ref() else {
            self.body_map_tex = None;
            self.body_map_key = 0;
            return;
        };
        let key = model_fingerprint(model);
        if self.body_map_tex.is_some() && self.body_map_key == key {
            return;
        }
        let (img, map) = anatomy::render_front(model, BODY_MAP_PX);
        // White background becomes transparent; the grey shading is tinted a soft blue-steel so the
        // figure reads clearly on the dark panel.
        let mut rgba = Vec::with_capacity((BODY_MAP_PX * BODY_MAP_PX * 4) as usize);
        for px in img.pixels() {
            let (r, g, b) = (px[0], px[1], px[2]);
            if r >= 250 && g >= 250 && b >= 250 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let v = (r as f32 / 238.0).clamp(0.0, 1.0);
                let rr = (66.0 + 128.0 * v) as u8;
                let gg = (92.0 + 128.0 * v) as u8;
                let bb = (126.0 + 118.0 * v) as u8;
                rgba.extend_from_slice(&[rr, gg, bb, 255]);
            }
        }
        let ci = egui::ColorImage::from_rgba_unmultiplied([BODY_MAP_PX as usize, BODY_MAP_PX as usize], &rgba);
        self.body_map_tex = Some(ctx.load_texture(format!("body-map-{key}"), ci, egui::TextureOptions::LINEAR));
        self.body_map_key = key;
        self.body_map_map = map;
    }

    /// Split one part (a lone limb, or the selected part) in half across its narrow middle.
    /// The two halves are closed, watertight and linked parent -> child, ready for a joint.
    pub fn cut_part_by_itself(&mut self, part_idx: usize) {
        let Some(m) = self.model.clone() else {
            self.warn("Load a model first.");
            return;
        };
        let single = m.parts.len() == 1;
        match cut_single_part_model(&m, part_idx) {
            Ok((new_model, body, child, body_name, child_name)) => {
                self.push_undo();
                self.model = Some(new_model);
                self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                self.selected = Some(body);
                self.suggestions.clear();
                self.manual_cuts.clear();
                self.autoseg = None;
                self.sel_item = None;
                self.sugg_sel = None;
                self.part_thick.clear();
                self.map_seeded = false;
                self.joint_panel = JointPanel::Map;
                let _ = child;
                let extra = if single { " Your limb can now be worked on by itself: add joints in Step 4." } else { "" };
                self.good(format!("✂ Cut {body_name} and {child_name}: 2 closed, print-ready parts (Undo brings the whole part back).{extra}"));
            }
            Err(e) => self.warn(e),
        }
    }

    /// Step 3 helper: a lone limb (or the selected part) can be cut or given a joint on its own.
    pub fn single_part_tools_ui(&mut self, ui: &mut egui::Ui) {
        let Some(m) = &self.model else { return };
        let single = m.parts.len() == 1;
        let selected = self.selected.filter(|&i| !single && i < m.parts.len());
        if !single && selected.is_none() {
            return;
        }
        let name = if single { m.parts[0].name.clone() } else { m.parts[selected.unwrap()].name.clone() };
        let mut cut: Option<usize> = None;
        let mut add_joint = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(30, 36, 48))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(72, 96, 142)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                if single {
                    ui.label(RichText::new("🧍 Working on one body part?").strong().size(15.0).color(Color32::WHITE));
                    ui.label(RichText::new("A limb or other part uploaded on its own can be cut and given a joint by itself — you don't need the rest of the figure.").size(11.5).color(Color32::from_gray(185)));
                    ui.add_space(4.0);
                    if ui.add_sized([ui.available_width(), 32.0], egui::Button::new(RichText::new("✂ Cut this part in half").strong())).on_hover_text("Splits this one part across its narrow middle into two closed, watertight halves ready for a joint").clicked() {
                        cut = Some(0);
                    }
                    if ui.add_sized([ui.available_width(), 30.0], egui::Button::new("⚙ Add a joint to this part")).on_hover_text("Opens the Joint Map with a joint at the narrow middle of this part").clicked() {
                        add_joint = true;
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("🧩 Selected part only: {name}")).strong().size(13.0).color(Color32::WHITE));
                        if ui.small_button("✂ Cut this part only").on_hover_text("Cuts only the selected part across its narrow middle; every other part stays untouched").clicked() {
                            cut = selected;
                        }
                        if ui.small_button("⚙ Add joint at this part").on_hover_text("Opens the Joint Map at the joint on this part's seam").clicked() {
                            add_joint = true;
                        }
                    });
                }
            });
        if let Some(i) = cut {
            self.cut_part_by_itself(i);
        }
        if add_joint {
            self.add_joint_to_part();
        }
    }

    /// Open Step 4 on the Joint Map and add a joint to the selected / lone body part.
    pub fn add_joint_to_part(&mut self) {
        let Some(m) = self.model.clone() else { return };
        self.tab = Tab::Joints;
        self.joint_panel = JointPanel::Map;
        if m.parts.len() == 1 {
            self.map_seeded = true;
            if self.suggestions.is_empty() {
                let s = discover_single_part_joint(&m);
                let name = s.name();
                self.suggestions.push(s);
                self.sugg_sel = Some(0);
                self.sel_item = Some(SelItem::Joint(0));
                self.good(format!("➕ Added {name} to {} — tick it, choose its type, drag it on the map, then Complete.", m.parts[0].name));
            } else if self.sugg_sel.is_none() {
                self.sugg_sel = Some(0);
                self.sel_item = Some(SelItem::Joint(0));
            }
            return;
        }
        if let Some(part) = self.selected.filter(|&i| i < m.parts.len()) {
            self.map_seeded = true;
            let hit = m.parts[part].pivot;
            let before = self.suggestions.len();
            self.place_joint_at(part, hit);
            if self.suggestions.len() > before {
                if let Some(s) = self.suggestions.last_mut() {
                    s.verified = true;
                    s.enabled = true;
                }
            } else if let Some(i) = self.sugg_sel {
                if let Some(s) = self.suggestions.get_mut(i) {
                    s.verified = true;
                    s.enabled = true;
                }
            }
        } else {
            self.info("Select a body part in the 3D view or Parts list first, then click Add joint at this part.");
        }
    }

    /// The Step 4 panel: a two-tab strip (Joint Map / Adjust & Build) and whichever page is open.
    pub fn joint_step_ui(&mut self, ui: &mut egui::Ui) {
        self.ensure_body_map_joints();
        let half = ((ui.available_width() - 6.0) * 0.5).max(110.0);
        ui.horizontal(|ui| {
            let map = egui::Button::new(RichText::new("🗺 Joint Map").strong()).selected(self.joint_panel == JointPanel::Map);
            if ui.add_sized([half, 34.0], map).on_hover_text("Body picture with a checkbox at every discovered joint, a joint-type dropdown for each, and the big Complete button").clicked() {
                self.joint_panel = JointPanel::Map;
            }
            let adjust = egui::Button::new(RichText::new("🛠 Adjust & Build").strong()).selected(self.joint_panel == JointPanel::Adjust);
            if ui.add_sized([half, 34.0], adjust).on_hover_text("The 3D tools: move joints with handles, change size, depth, ranges, templates and build").clicked() {
                self.joint_panel = JointPanel::Adjust;
            }
        });
        ui.add_space(2.0);
        match self.joint_panel {
            JointPanel::Map => {
                self.joint_map_ui(ui);
                ui.add_space(6.0);
                self.joint_knowledge_ui(ui);
            }
            JointPanel::Adjust => {
                self.davinci_guide_ui(ui);
                ui.separator();
                self.tab_place_joints(ui);
            }
        }
    }

    /// The Joint Map page.
    pub fn joint_map_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "4 · Add Joints — Joint Map");
        // only a few facts about the model are needed each frame: never copy the whole mesh
        let Some((n_parts, first_name, model_bounds)) = self.model.as_ref().map(|m| (m.parts.len(), m.parts.first().map(|p| p.name.clone()).unwrap_or_default(), m.bounds())) else {
            ui.label("Load a model first (File › Import or a sample in the Scene panel).");
            return;
        };
        let single = n_parts == 1 && !self.is_separated();
        if !single && !self.is_separated() {
            ui.label(RichText::new("⚠ This model has several loose parts but no cut body yet. Cut it into body parts first, then come back to add joints.").color(WARN));
            if ui.add_sized([ui.available_width(), 34.0], egui::Button::new(RichText::new("◀ Go to 3. Cut").strong())).clicked() {
                self.tab = Tab::Cut;
            }
            return;
        }
        ui.label(
            RichText::new("Tick each joint you've checked, pick its type, drag a box on the picture to move it (or nudge it), or delete it. The big Complete button builds every ticked joint.")
                .size(12.0)
                .color(Color32::from_gray(185)),
        );
        if single {
            let part_name = first_name.clone();
            let mut add = false;
            let mut cut = false;
            egui::Frame::new()
                .fill(Color32::from_rgb(27, 39, 62))
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(70, 112, 182)))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("🧍 Working on {part_name} by itself")).strong().color(Color32::WHITE));
                    ui.label(RichText::new("This is one body part (for example a limb uploaded on its own). You can give it a joint or cut it, without loading the rest of the figure.").size(11.5).color(Color32::from_gray(190)));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("➕ Add joint to this part").clicked() {
                            add = true;
                        }
                        if ui.button("✂ Cut this part in half").clicked() {
                            cut = true;
                        }
                    });
                });
            if add {
                self.add_joint_to_part();
                return;
            }
            if cut {
                self.cut_part_by_itself(0);
                return;
            }
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| self.pin_snap_ui(ui));
        self.ensure_body_map_texture(ui.ctx());
        let map = self.body_map_map;
        let mut hovered_after: Option<usize> = None;

        let mut toggle: Option<(usize, bool)> = None;
        let mut begin_drag: Option<usize> = None;
        let mut drag_apply: Option<(usize, f32, f32)> = None;
        let mut drag_done: Option<usize> = None;

        egui::Frame::new()
            .fill(Color32::from_rgb(22, 26, 35))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_gray(70)))
            .corner_radius(12.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                let avail = ui.available_width();
                let side = (avail).min(286.0).max(150.0);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(avail, side), Sense::click_and_drag());
                let img = egui::Rect::from_center_size(rect.center(), egui::vec2(side, side));
                let painter = ui.painter_at(rect);
                // soft backdrop + faint grid + actual front picture of the body
                painter.rect_filled(img, 9.0, Color32::from_rgb(16, 20, 28));
                for k in 1..8 {
                    let t = k as f32 / 8.0;
                    let col = Color32::from_rgba_unmultiplied(120, 150, 200, 22);
                    painter.line_segment([egui::pos2(img.left() + img.width() * t, img.top()), egui::pos2(img.left() + img.width() * t, img.bottom())], egui::Stroke::new(1.0_f32, col));
                    painter.line_segment([egui::pos2(img.left(), img.top() + img.height() * t), egui::pos2(img.right(), img.top() + img.height() * t)], egui::Stroke::new(1.0_f32, col));
                }
                if let Some(tex) = &self.body_map_tex {
                    painter.image(tex.id(), img.shrink(4.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }

                // hit-test the joint boxes on the picture (in the picture's coordinates)
                let hit_at = |p: Pos2, suggestions: &[Suggestion]| -> Option<usize> {
                    let mut best: Option<(usize, f32)> = None;
                    for (i, s) in suggestions.iter().enumerate() {
                        let q = world_to_screen(map, img, s.point[0], s.point[1]);
                        let q = egui::pos2(q.x.clamp(img.left() + 10.0, img.right() - 10.0), q.y.clamp(img.top() + 10.0, img.bottom() - 10.0));
                        let d = q.distance(p);
                        if d <= 13.0 && best.map(|b| d < b.1).unwrap_or(true) {
                            best = Some((i, d));
                        }
                    }
                    best.map(|b| b.0)
                };
                let press = resp.interact_pointer_pos();
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(i) = press.and_then(|p| hit_at(p, &self.suggestions)) {
                        begin_drag = Some(i);
                    }
                } else if resp.dragged_by(egui::PointerButton::Primary) {
                    if let (Some(i), Some(p)) = (self.body_map_drag, press) {
                        let (x, y) = screen_to_world(map, img, p);
                        drag_apply = Some((i, x, y));
                    }
                } else if resp.clicked() {
                    if let Some(p) = press {
                        if let Some(i) = hit_at(p, &self.suggestions) {
                            let now = !(self.suggestions[i].verified && self.suggestions[i].enabled);
                            toggle = Some((i, now));
                        }
                    }
                }
                if self.body_map_drag.is_some() && !resp.dragged() {
                    drag_done = self.body_map_drag;
                }

                // markers: a checkbox at every discovered joint
                let hover_pos = resp.hover_pos();
                let hovered_now = if self.body_map_drag.is_none() { hover_pos.and_then(|p| hit_at(p, &self.suggestions)) } else { None };
                hovered_after = hovered_now;
                for (i, s) in self.suggestions.iter().enumerate() {
                    let checked = s.verified && s.enabled;
                    let col = if checked { anatomy::joint_color(s.kind) } else { Color32::from_gray(150) };
                    let raw = world_to_screen(map, img, s.point[0], s.point[1]);
                    let pos = egui::pos2(raw.x.clamp(img.left() + 11.0, img.right() - 11.0), raw.y.clamp(img.top() + 11.0, img.bottom() - 11.0));
                    let selected = self.sugg_sel == Some(i);
                    let hovered = hovered_now == Some(i);
                    let size = if hovered || selected { 19.0 } else { 17.0 };
                    let r = egui::Rect::from_center_size(pos, egui::vec2(size, size));
                    // little leader dot + line so close joints stay readable
                    painter.circle_stroke(pos, if hovered || selected { 12.0 } else { 10.5 }, egui::Stroke::new(1.0_f32, if selected { ACCENT } else { col.gamma_multiply(0.75) }));
                    if selected {
                        painter.circle_stroke(pos, 14.5, egui::Stroke::new(1.6_f32, Color32::WHITE));
                    }
                    painter.rect_filled(r, 4.0, if checked { col } else { Color32::from_rgb(23, 27, 36) });
                    painter.rect_stroke(r, 4.0, egui::Stroke::new(2.0_f32, if selected { Color32::WHITE } else { col }), egui::StrokeKind::Inside);
                    if checked {
                        let tick = vec![
                            egui::pos2(pos.x - 4.0, pos.y + 0.2),
                            egui::pos2(pos.x - 1.2, pos.y + 3.0),
                            egui::pos2(pos.x + 4.3, pos.y - 3.2),
                        ];
                        painter.add(egui::Shape::line(tick, egui::Stroke::new(2.0_f32, Color32::from_rgb(16, 20, 28))));
                    }
                    if let Some(sel_i) = self.body_map_drag.or(self.sugg_sel) {
                        if sel_i == i {
                            painter.text(egui::pos2(pos.x + 14.0, pos.y - 13.0), Align2::LEFT_BOTTOM, s.name(), egui::FontId::proportional(11.5), Color32::WHITE);
                        }
                    }
                }
                // tiny corner caption inside the picture
                painter.text(egui::pos2(img.left() + 8.0, img.top() + 6.0), Align2::LEFT_TOP, "FRONT", egui::FontId::proportional(9.5), Color32::from_gray(130));
            });

        if let Some(i) = begin_drag {
            if i < self.suggestions.len() {
                self.snapshot_edit();
                self.body_map_drag = Some(i);
                self.sugg_sel = Some(i);
                self.sel_item = Some(SelItem::Joint(i));
            }
        }
        if let Some((i, x, y)) = drag_apply {
            if let Some(s) = self.suggestions.get_mut(i) {
                let (lo, hi) = model_bounds;
                let nx = x.clamp(lo[0], hi[0]);
                let ny = y.clamp(lo[1], hi[1]);
                if (s.point[0] - nx).abs() > 1e-4 || (s.point[1] - ny).abs() > 1e-4 {
                    s.point[0] = nx;
                    s.point[1] = ny;
                    s.locked = true;
                    s.source = "hand-placed";
                    s.verified = false;
                }
            }
        }
        if let Some(i) = drag_done {
            self.body_map_drag = None;
            if i < self.suggestions.len() {
                self.after_joint_edit(i);
                let s = &self.suggestions[i];
                self.good(format!("✥ Moved {} to X {:.1} mm, Y {:.1} mm — tick it again to verify before Complete.", s.name(), s.point[0], s.point[1]));
            }
        }
        if let Some((i, now)) = toggle {
            if let Some(s) = self.suggestions.get_mut(i) {
                s.verified = now;
                s.enabled = now;
                let name = s.name();
                if now {
                    self.good(format!("✔ {name} verified"));
                } else {
                    self.info(format!("◻ {name} unticked — it will be skipped by Complete"));
                }
                self.mouse.focus = crate::mouse_ui::DeleteFocus::Scene;
            }
        }

        // one-line hover / summary under the picture
        let hover_text = hovered_after.and_then(|i| self.suggestions.get(i)).map(|s| {
            format!("{} · {} · {}", s.name(), s.kind.label(), if s.verified && s.enabled { "verified" } else { "needs a tick" })
        });
        ui.label(RichText::new(hover_text.unwrap_or_else(|| "Click a box on the body to verify or untick it; drag a box to move that joint.".into())).size(11.0).color(Color32::from_gray(155)));

        let total = self.suggestions.len();
        let verified = self.suggestions.iter().filter(|s| s.verified && s.enabled).count();
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("✓ Verify all").on_hover_text("Tick every joint").clicked() {
                self.snapshot_edit();
                for s in &mut self.suggestions {
                    s.verified = true;
                    s.enabled = true;
                }
                self.good(format!("✔ All {total} joints verified — ready for Complete"));
            }
            if ui.small_button("◻ Untick all").on_hover_text("Untick every joint (Complete will skip them)").clicked() {
                self.snapshot_edit();
                for s in &mut self.suggestions {
                    s.verified = false;
                }
                self.info("All joints unticked — tick the ones you want, then Complete");
            }
            ui.label(RichText::new(format!("{verified} of {total} checked")).size(11.5).color(if verified == total && total > 0 { OK } else { Color32::from_gray(165) }));
        });

        // The big Complete button sits right under the body picture so it is always visible.
        ui.add_space(8.0);
        let label = if verified > 0 {
            format!("✅ Complete — Build {verified} Joint{}", if verified == 1 { "" } else { "s" })
        } else {
            "✅ Complete — tick a joint first".to_string()
        };
        let complete_btn = egui::Button::new(RichText::new(label).size(18.0).strong().color(Color32::WHITE))
            .fill(if verified > 0 { Color32::from_rgb(34, 154, 88) } else { Color32::from_rgb(56, 66, 62) })
            .stroke(egui::Stroke::new(1.5_f32, if verified > 0 { Color32::from_rgb(140, 235, 170) } else { Color32::from_gray(90) }))
            .corner_radius(12.0)
            .min_size(egui::vec2(ui.available_width(), 56.0));
        let clicked = ui
            .add_enabled(verified > 0, complete_btn)
            .on_hover_text("Build every ticked joint. Unticked joints are skipped. The verified joint types and places are sent to Blender; you can undo the build afterwards.")
            .on_disabled_hover_text("Tick at least one joint (on the picture or in the list) to complete.")
            .clicked();
        ui.label(
            RichText::new(format!("{verified} of {total} joint(s) checked. Unticked joints are skipped. Drag boxes on the picture to move joints, or use Move for the 3D handles."))
                .size(11.0)
                .color(Color32::from_gray(155)),
        );
        if clicked {
            self.complete_body_map();
        }

        section(ui, "Discovered joints");
        if self.suggestions.is_empty() {
            ui.label(RichText::new("No joints yet. Add one above, or go back to Cut.").size(12.0).color(Color32::from_gray(165)));
        }
        let templates = self.templates.clone();
        let mut action: Option<RowAction> = None;
        egui::ScrollArea::vertical().id_salt("body_map_joints").max_height(345.0).show(ui, |ui| {
            for i in 0..self.suggestions.len() {
                if action.is_some() {
                    break;
                }
                let name = self.suggestions[i].name();
                let mut checked = self.suggestions[i].verified && self.suggestions[i].enabled;
                let cur_kind = self.suggestions[i].kind;
                let cur_template = self.suggestions[i].template.clone();
                let is_sel = self.sugg_sel == Some(i);
                let col = anatomy::joint_color(cur_kind);
                let cur_label = match cur_template.as_ref().and_then(|id| templates.iter().find(|t| &t.id == id)) {
                    Some(t) => format!("★ {}", t.name),
                    None => cur_kind.label().to_string(),
                };
                let mut picked: Option<KindPick> = None;
                let mut toggle = false;
                let mut select = false;
                let mut move_it = false;
                let mut del = false;
                let mut verify_btn = false;
                let mut nudge_dir: Option<(f32, f32)> = None;
                egui::Frame::new()
                    .fill(if is_sel { Color32::from_rgb(36, 48, 74) } else { Color32::from_rgb(33, 37, 46) })
                    .stroke(egui::Stroke::new(1.0_f32, if is_sel { ACCENT } else { Color32::from_gray(62) }))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").on_hover_text("Tick to verify this joint and include it when you click Complete").changed() {
                                toggle = true;
                            }
                            crate::icons::joint_icon(ui, cur_kind, 18.0, col);
                            if ui.selectable_label(is_sel, RichText::new(&name).strong()).on_hover_text("Select this joint").clicked() {
                                select = true;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("🗑").on_hover_text("Delete this joint (Undo brings it back)").clicked() {
                                    del = true;
                                }
                                if ui.small_button("✥ Move").on_hover_text("Open the 3D handles to move this joint").clicked() {
                                    move_it = true;
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            // a cut-away picture of the joint this type builds
                            let design = crate::engine::joints::design_for_joint(self.suggestions[i].region, cur_kind);
                            if let Some(t) = crate::joints_ui::joint_thumb(ui.ctx(), design) {
                                ui.add(egui::Image::new((t, egui::vec2(40.0, 40.0)))).on_hover_ui(|ui| {
                                    ui.add(egui::Image::new((t, egui::vec2(160.0, 160.0))));
                                    ui.label(design);
                                });
                            }
                            ui.label(RichText::new("Type").size(11.5).color(Color32::from_gray(165)));
                            egui::ComboBox::from_id_salt(("body_map_kind", i))
                                .selected_text(cur_label)
                                .width((ui.available_width() - 2.0).max(120.0))
                                .show_ui(ui, |ui| {
                                    for k in JointKind::ALL {
                                        let design = crate::engine::joints::design_for(k);
                                        let clicked = ui
                                            .horizontal(|ui| {
                                                if let Some(t) = crate::joints_ui::joint_thumb(ui.ctx(), design) {
                                                    ui.add(egui::Image::new((t, egui::vec2(56.0, 56.0))));
                                                }
                                                ui.vertical(|ui| {
                                                    let c = ui.selectable_label(cur_template.is_none() && cur_kind == k, RichText::new(k.label()).strong()).clicked();
                                                    ui.label(RichText::new(format!("builds: {design}")).size(10.5).color(Color32::from_gray(150)));
                                                    c
                                                })
                                                .inner
                                            })
                                            .inner;
                                        if clicked {
                                            picked = Some(KindPick::BuiltIn(k));
                                        }
                                    }
                                    if !templates.is_empty() {
                                        ui.separator();
                                        ui.label(RichText::new("My templates").small().color(Color32::from_gray(140)));
                                        for t in &templates {
                                            if ui.selectable_label(cur_template.as_deref() == Some(t.id.as_str()), format!("★ {}", t.name)).clicked() {
                                                picked = Some(KindPick::Template(t.id.clone(), t.size_mode == "exact", t.rom));
                                            }
                                        }
                                    }
                                });
                        });
                        if is_sel {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Nudge").size(11.0).color(Color32::from_gray(155)));
                                if ui.small_button("←").on_hover_text("Move 0.5 mm left on the map").clicked() {
                                    nudge_dir = Some((-0.5, 0.0));
                                }
                                if ui.small_button("→").on_hover_text("Move 0.5 mm right on the map").clicked() {
                                    nudge_dir = Some((0.5, 0.0));
                                }
                                if ui.small_button("↑").on_hover_text("Move 0.5 mm up on the map").clicked() {
                                    nudge_dir = Some((0.0, 0.5));
                                }
                                if ui.small_button("↓").on_hover_text("Move 0.5 mm down on the map").clicked() {
                                    nudge_dir = Some((0.0, -0.5));
                                }
                                if !checked && ui.small_button("✓ Verify").clicked() {
                                    verify_btn = true;
                                }
                                if checked {
                                    ui.label(RichText::new("✔ Verified").size(11.0).color(OK));
                                } else {
                                    ui.label(RichText::new("◻ Needs a tick").size(11.0).color(WARN));
                                }
                            });
                        }
                    });
                if toggle || verify_btn {
                    action = Some(RowAction::Toggle(i, toggle && checked || verify_btn));
                } else if let Some(p) = picked {
                    action = Some(RowAction::Kind(i, p));
                } else if del {
                    action = Some(RowAction::Delete(i));
                } else if move_it {
                    action = Some(RowAction::Move3D(i));
                } else if let Some((dx, dy)) = nudge_dir {
                    action = Some(RowAction::Nudge(i, dx, dy));
                } else if select {
                    action = Some(RowAction::Select(i));
                }
                ui.add_space(4.0);
            }
        });
        if let Some(act) = action {
            self.apply_map_action(act);
        }
    }

    fn apply_map_action(&mut self, act: RowAction) {
        match act {
            RowAction::Toggle(i, now) => {
                if let Some(s) = self.suggestions.get_mut(i) {
                    s.verified = now;
                    s.enabled = now;
                    let name = s.name();
                    if now {
                        self.good(format!("✔ {name} verified"));
                    } else {
                        self.info(format!("◻ {name} unticked — it will be skipped by Complete"));
                    }
                }
            }
            RowAction::Kind(i, pick) => {
                if i >= self.suggestions.len() {
                    return;
                }
                self.snapshot_edit();
                let s = &mut self.suggestions[i];
                match pick {
                    KindPick::BuiltIn(k) => {
                        s.kind = k;
                        s.template = None;
                        s.template_exact = false;
                        s.rom = s.default_rom();
                        s.rom2 = s.default_rom2();
                    }
                    KindPick::Template(id, exact, rom) => {
                        if let Some(t) = self.templates.iter().find(|t| t.id == id).cloned() {
                            s.kind = t.behaves_like();
                            s.rom = rom;
                            s.rom2 = s.default_rom2();
                            s.template_exact = exact;
                            s.template = Some(id);
                        }
                    }
                }
                s.verified = false;
                let msg = format!("{} → {} (tick it again to verify)", s.name(), s.kind.label());
                self.good(msg);
            }
            RowAction::Select(i) => {
                if self.sugg_sel == Some(i) {
                    self.sugg_sel = None;
                    self.sel_item = None;
                } else if i < self.suggestions.len() {
                    self.sugg_sel = Some(i);
                    self.sel_item = Some(SelItem::Joint(i));
                }
            }
            RowAction::Move3D(i) => {
                if i < self.suggestions.len() {
                    self.sugg_sel = Some(i);
                    self.sel_item = Some(SelItem::Joint(i));
                    self.joint_panel = JointPanel::Adjust;
                    self.good(format!("✥ Moving {}: drag the arrows in the 3D view, or use Precision Transform. Tick it again in Joint Map when happy.", self.suggestions[i].name()));
                }
            }
            RowAction::Delete(i) => {
                if i < self.suggestions.len() {
                    self.delete_item(SelItem::Joint(i));
                }
            }
            RowAction::Nudge(i, dx, dy) => {
                if i < self.suggestions.len() {
                    self.snapshot_edit();
                    let s = &mut self.suggestions[i];
                    s.point[0] += dx;
                    s.point[1] += dy;
                    s.locked = true;
                    s.source = "hand-placed";
                    s.verified = false;
                    self.after_joint_edit(i);
                    let s = &self.suggestions[i];
                    let msg = format!("✥ Moved {} to X {:.1} mm, Y {:.1} mm — tick it again to verify", s.name(), s.point[0], s.point[1]);
                    self.good(msg);
                }
            }
        }
    }

    /// The big Complete button: build every ticked joint (and skip the unticked ones).
    pub fn complete_body_map(&mut self) {
        let Some(model) = self.model.clone() else {
            self.warn("Load a model first.");
            return;
        };
        let ready: Vec<usize> = self.suggestions.iter().enumerate().filter(|(_, s)| s.verified && s.enabled).map(|(i, _)| i).collect();
        if ready.is_empty() {
            self.warn("Tick at least one joint (on the body picture or in the list) before clicking Complete.");
            return;
        }
        let n = ready.len();
        let skipped = self.suggestions.len() - n;
        for (i, s) in self.suggestions.iter_mut().enumerate() {
            s.enabled = ready.contains(&i);
        }
        let single = model.parts.len() == 1 && !self.is_separated();
        let blender_ready = self.blender_ready();
        // no Blender: build the joints in ActionCraft itself (pegs, sockets, gaps, hinge pins)
        #[cfg(feature = "manifold")]
        if !blender_ready && self.is_separated() {
            let mut joints: Vec<crate::anatomy::Suggestion> = self.suggestions.iter().filter(|s| s.enabled && s.parts.is_some()).cloned().collect();
            if joints.is_empty() {
                // ticked spots that aren't tied to cut parts: use the joints found on the seams
                let st = self.settings().clone();
                joints = crate::anatomy::seam_joints(&model, st.min_wall, st.swivel, crate::scan_ui::fig_scale(&model));
            }
            if !joints.is_empty() {
                self.start_native_joints(joints);
                return;
            }
        }
        self.apply_suggestions(true);
        if self.suggestions.is_empty() {
            self.joint_panel = JointPanel::Map;
            self.map_seeded = true;
            self.tab = Tab::Test;
            let what = format!(
                "{n} verified joint{}{}",
                if n == 1 { "" } else { "s" },
                if skipped > 0 { format!(" ({skipped} unticked skipped)") } else if single { " on your single part".into() } else { String::new() }
            );
            if blender_ready {
                self.good(format!("✅ Complete: Blender is building {what}. Next: Step 5 Test & Export."));
            } else {
                self.warn(format!("✅ Complete: {what} checked and prepared, but Blender isn't connected, so the joints weren't built yet. Click the Blender button in the top bar, then complete again."));
            }
        } else {
            self.warn("Complete couldn't build the ticked joints: check the joint markers sit inside their parts, then try again.");
        }
    }
}

enum KindPick {
    BuiltIn(JointKind),
    Template(String, bool, [f32; 2]),
}

enum RowAction {
    Toggle(usize, bool),
    Kind(usize, KindPick),
    Select(usize),
    Move3D(usize),
    Delete(usize),
    Nudge(usize, f32, f32),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_limb(name: &str) -> Model {
        let fig = test_figure();
        let part = fig.parts.iter().find(|p| p.name == name).expect("sample limb").clone();
        let mut m = Model { name: format!("{name} (single part)"), parts: vec![part] };
        m.parts[0].parent = None;
        m
    }

    #[test]
    fn a_lone_limb_can_be_cut_and_given_a_joint_by_itself() {
        let limb = single_limb("Forearm L");
        assert_eq!(limb.parts.len(), 1);
        // 1) cut the lone part into two closed halves
        let (cut, body, child, body_name, child_name) = cut_single_part_model(&limb, 0).expect("cut lone limb");
        assert_eq!(cut.parts.len(), 2, "{body_name} / {child_name}");
        assert!(cut.manifold_report().is_watertight(), "both halves stay closed");
        assert_eq!(cut.parts[child].parent, Some(body), "the upper half hangs from the base");
        assert!(cut.parts[body].tris.len() > 10 && cut.parts[child].tris.len() > 10);
        // 2) a seam joint appears between the two halves, ready for the Joint Map
        let seams = anatomy::seam_joints(&cut, 1.5, 0.2, 1.0);
        assert_eq!(seams.len(), 1, "{:?}", seams.iter().map(|s| s.name()).collect::<Vec<_>>());
        assert_eq!(seams[0].parts.as_ref().map(|p| (p.0.as_str(), p.1.as_str())), Some((body_name.as_str(), child_name.as_str())));
        // 3) building that joint keeps the cut halves and sends joint work for them
        let plan = crate::scan_ui::plan_cuts_and_joints(&cut, &seams, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan.model.parts.len(), 2);
        assert_eq!(plan.joints.len(), 1, "skipped {:?}", plan.skipped);
        assert_eq!(plan.joints[0]["part_a"], "Forearm_L_Base");
        assert_eq!(plan.joints[0]["part_b"], "Forearm_L_Upper");
    }

    #[test]
    fn a_single_part_gets_a_discovered_joint_and_can_be_jointed_whole() {
        let limb = single_limb("Forearm L");
        let s = discover_single_part_joint(&limb);
        assert!(s.name().contains("Forearm L"), "{}", s.name());
        assert!(s.verified && s.enabled);
        let (lo, hi) = limb.bounds();
        for k in 0..3 {
            assert!(s.point[k] >= lo[k] - 1e-3 && s.point[k] <= hi[k] + 1e-3, "joint inside part axis {k}");
        }
        assert!(s.diameter > 1.5 && s.diameter < 8.0, "joint diameter {:.2} mm", s.diameter);
        // Completing with this one joint cuts the lone part and builds the joint across the new seam.
        let plan = crate::scan_ui::plan_cuts_and_joints(&limb, std::slice::from_ref(&s), &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan.model.parts.len(), 2, "one joint splits a lone part into two");
        assert!(plan.model.manifold_report().is_watertight());
        assert_eq!(plan.joints.len(), 1, "skipped {:?}", plan.skipped);
        assert!(!plan.joints[0]["depth_exact"].as_bool().unwrap(), "a lone joint cuts its own seam");
        assert!((plan.joints[0]["length_mm"].as_f64().unwrap() as f32 - anatomy::fifth_depth(s.host_len)).abs() < 1e-3);
    }

    #[test]
    fn mid_cut_plane_follows_the_long_axis_of_the_part() {
        let limb = single_limb("Upper Arm L");
        let (pt, n, reach) = mid_cut_plane(&limb.parts[0]);
        assert!(n[1].abs() > 0.9, "an upright arm is cut across its height: {n:?}");
        let (lo, hi) = limb.bounds();
        assert!(pt[1] > lo[1] + 0.15 * (hi[1] - lo[1]) && pt[1] < hi[1] - 0.15 * (hi[1] - lo[1]));
        assert!(reach > (hi[1] - lo[1]));
    }
}
