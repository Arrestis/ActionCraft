//! Step 3 · Separate Body Parts: split the figure into named, watertight body-part meshes (Head, Neck,
//! Torso, Pelvis, Upper Arm, Forearm, Hand, Thigh, Shin, Foot, left and right) before any joint is
//! placed, with visual cut planes or one-click anatomical auto-split, and the Body Parts Tree (eye,
//! solo, explode, measured thickness).

use crate::anatomy::{self, Region, Suggestion};
use crate::app::*;
use crate::mesh::*;
use crate::ui::{big_button, section};
use crate::xform::CutPlane;
use eframe::egui::{self, Color32, RichText};

/// Body-part names the auto-split gives the piece each anatomical cut takes off.
fn piece_name(region: Region, side: i8) -> Option<String> {
    let s = match side {
        1 => " L",
        -1 => " R",
        _ => "",
    };
    let base = match region {
        Region::Shoulder => "Upper Arm",
        Region::Elbow => "Forearm",
        Region::Wrist => "Hand",
        Region::Waist => "Pelvis",
        Region::Hip => "Thigh",
        Region::Knee => "Shin",
        Region::Ankle => "Foot",
        _ => return None,
    };
    Some(format!("{base}{s}"))
}

/// Separation cut planes from an anatomy scan, in cutting order (body outwards). The neck gives two:
/// "Neck" at mid-neck and "Head" just under the skull. Bicep / upper-thigh / boot spots are joints
/// inside a part, so they don't split anything here.
pub fn separation_planes(sugg: &[Suggestion], height: f32) -> Vec<CutPlane> {
    let reach = (0.03 * height).clamp(2.0, 8.0);
    let mut order: Vec<&Suggestion> = sugg.iter().collect();
    order.sort_by_key(|s| (s.region.order(), -s.side));
    let mut out = Vec::new();
    for s in order {
        let n = normalize(s.normal);
        let r = if s.cut_reach > 0.0 { s.cut_reach } else { reach.max(s.diameter * 0.8) };
        let plane = |name: String, point: V3| CutPlane { name, point, normal: n, hinge_deg: s.hinge_deg, reach: r, enabled: true };
        if s.region == Region::Neck {
            // the scan puts the head ball at the skull base: the Head comes off just under it, and the
            // Neck piece runs from there down to where the neck meets the shoulders (at least 4% of the
            // figure's height, so it's a real part)
            let skull = add(s.point, scale(n, (s.effective_depth() - 0.03 * height).max(0.0)));
            let neck_len = dot(sub(skull, s.point), n).max(0.04 * height);
            out.push(plane("Neck".into(), sub(skull, scale(n, neck_len))));
            out.push(plane("Head".into(), sub(skull, scale(n, 0.5))));
        } else if let Some(name) = piece_name(s.region, s.side) {
            out.push(plane(name, s.point));
        }
    }
    out
}

/// Apply separation planes: each cut-off piece is named after its plane (and remembers the part it
/// came from and the seam point, for joints later). The leftover body becomes "Torso".
/// Returns (separated model, parts made, planes skipped).
pub fn separate_model(model: &Model, planes: &[CutPlane]) -> (Model, Vec<String>, Vec<String>) {
    let mut m = model.clone();
    let (mut made, mut skipped) = (Vec::new(), Vec::new());
    for c in planes.iter().filter(|c| c.enabled) {
        let Some(ti) = crate::scan_ui::find_target(&m, c.point, c.reach) else {
            skipped.push(c.name.clone());
            continue;
        };
        match crate::app::cut_into(&mut m, ti, c.point, normalize(c.normal), c.reach) {
            Some(ci) => {
                let mut name = c.name.clone();
                let mut k = 2;
                while m.parts.iter().enumerate().any(|(j, p)| j != ci && p.name == name) {
                    name = format!("{} {k}", c.name);
                    k += 1;
                }
                m.parts[ci].name = name.clone();
                made.push(name);
            }
            None => skipped.push(c.name.clone()),
        }
    }
    // the piece everything else hangs from is the torso, once the pelvis and limbs are off it
    let body_names = ["head", "neck", "torso", "pelvis", "arm", "hand", "thigh", "shin", "foot"];
    if !made.is_empty() {
        if let Some(root) = m.parts.iter_mut().filter(|p| p.parent.is_none()).max_by_key(|p| p.tris.len()) {
            if !body_names.iter().any(|w| root.name.to_lowercase().contains(w)) {
                root.name = "Torso".into();
            }
        }
        // a clear colour per body area, so every separated part is easy to tell apart
        for p in m.parts.iter_mut() {
            if let Some(c) = part_colour(&p.name) {
                p.color = c;
            }
        }
    }
    (m, made, skipped)
}

/// Display colour for a body part by name (skin, shirt, trousers, boots…).
fn part_colour(name: &str) -> Option<[u8; 3]> {
    let n = name.to_lowercase();
    let has = |w: &str| n.contains(w);
    Some(if has("head") || has("hand") {
        [214, 170, 140]
    } else if has("neck") {
        [196, 150, 122]
    } else if has("torso") {
        [70, 120, 200]
    } else if has("upper arm") {
        [96, 146, 222]
    } else if has("forearm") {
        [200, 160, 132]
    } else if has("pelvis") {
        [60, 66, 80]
    } else if has("thigh") {
        [82, 90, 108]
    } else if has("shin") {
        [120, 84, 60]
    } else if has("foot") {
        [90, 60, 45]
    } else {
        return None;
    })
}

impl App {
    /// True once the figure is in separate body parts that joints can link.
    pub fn is_separated(&self) -> bool {
        self.model.as_ref().map(|m| m.parts.iter().filter(|p| p.parent.is_some()).count() >= 1).unwrap_or(false)
    }

    /// Auto-split: scan the anatomy and show named separation planes (nothing is cut yet).
    pub fn auto_split_planes(&mut self) {
        let Some(m) = &self.model else { return };
        // landmarks from the chosen scanner if it has run (Blender / AI), else the instant built-in scan
        let scanned = (!self.suggestions.is_empty() && self.suggestions.iter().all(|s| s.parts.is_none())).then(|| self.suggestions.clone());
        let found = match scanned {
            Some(s) => Ok(s),
            None => anatomy::scan_geometric(m).map(|r| r.suggestions),
        };
        match found {
            Ok(sugg) => {
                let (lo, hi) = m.bounds();
                let planes = separation_planes(&sugg, hi[1] - lo[1]);
                let n = planes.len();
                self.manual_cuts = planes;
                self.suggestions.clear();
                self.sugg_sel = None;
                self.sel_item = None;
                self.good(format!("Auto-split: {n} cut planes placed (Head, Neck, Pelvis, arms, hands, legs, feet). Adjust any of them, then click Separate Parts."));
            }
            Err(e) => self.warn(format!("Auto-split: {e}")),
        }
    }

    /// Cut along every enabled plane and name the pieces.
    pub fn separate_now(&mut self) {
        let Some(m) = &self.model else { return };
        if self.manual_cuts.iter().all(|c| !c.enabled) {
            self.warn("No cut planes yet: click Auto-split into body parts, or add a cut plane.");
            return;
        }
        let (sep, made, skipped) = separate_model(m, &self.manual_cuts);
        if made.is_empty() {
            self.warn("None of the cut planes passed through the model. Move them onto the figure and try again.");
            return;
        }
        self.push_undo();
        self.manifold = Some(sep.manifold_report());
        self.model = Some(sep);
        self.manual_cuts.clear();
        self.suggestions.clear();
        self.sugg_sel = None;
        self.sel_item = None;
        self.selected = None;
        self.part_thick.clear();
        let mut msg = format!("Separated into {} body parts: {}", self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0), made.join(", "));
        if !skipped.is_empty() {
            msg += &format!(" ({} plane(s) missed: {})", skipped.len(), skipped.join(", "));
        }
        self.good(msg);
    }

    /// A part's measured local thickness, cached (recomputed when the part changes).
    fn thickness_of(&mut self, i: usize) -> f32 {
        let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(i)) else { return 0.0 };
        let key = (p.name.clone(), p.tris.len());
        if let Some(t) = self.part_thick.get(&key) {
            return *t;
        }
        let t = anatomy::part_thickness(p);
        self.part_thick.insert(key, t);
        t
    }

    /// Body Parts Tree: each part under the part it hangs from, with a visibility eye, solo, its
    /// measured thickness, and the explode slider.
    pub fn parts_tree(&mut self, ui: &mut egui::Ui) {
        section(ui, "🧍 Body Parts Tree");
        let Some(m) = &self.model else {
            ui.label("Nothing loaded yet.");
            return;
        };
        let n = m.parts.len();
        let parents: Vec<Option<usize>> = m.parts.iter().map(|p| p.parent.filter(|&q| q < n)).collect();
        // depth-first order from the roots
        let mut rows: Vec<(usize, usize)> = Vec::new();
        fn walk(i: usize, depth: usize, parents: &[Option<usize>], rows: &mut Vec<(usize, usize)>) {
            if rows.iter().any(|r| r.0 == i) || depth > 16 {
                return;
            }
            rows.push((i, depth));
            for (j, p) in parents.iter().enumerate() {
                if *p == Some(i) {
                    walk(j, depth + 1, parents, rows);
                }
            }
        }
        for i in 0..n {
            if parents[i].is_none() {
                walk(i, 0, &parents, &mut rows);
            }
        }
        for i in 0..n {
            if !rows.iter().any(|r| r.0 == i) {
                rows.push((i, 0));
            }
        }
        ui.horizontal(|ui| {
            ui.label("Explode");
            ui.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).show_value(false));
            if ui.small_button("Show all").clicked() {
                if let Some(m) = self.model.as_mut() {
                    m.parts.iter_mut().for_each(|p| p.visible = true);
                }
                self.solo = None;
            }
        });
        egui::ScrollArea::vertical().id_salt("parts_tree").max_height(300.0).show(ui, |ui| {
            for (i, depth) in rows {
                let thick = self.thickness_of(i);
                let Some(p) = self.model.as_ref().and_then(|m| m.parts.get(i)) else { continue };
                let (name, visible, color) = (p.name.clone(), p.visible, p.color);
                ui.horizontal(|ui| {
                    ui.add_space(14.0 * depth as f32);
                    let eye = if visible { "👁" } else { "—" };
                    if ui.small_button(eye).on_hover_text("Show / hide this part").clicked() {
                        if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(i)) {
                            p.visible = !p.visible;
                        }
                    }
                    let solo_on = self.solo == Some(i);
                    if ui.selectable_label(solo_on, "◎").on_hover_text("Solo: show only this part (click again to show all)").clicked() {
                        self.solo = if solo_on { None } else { Some(i) };
                        if let Some(m) = self.model.as_mut() {
                            for (j, p) in m.parts.iter_mut().enumerate() {
                                p.visible = self.solo.map(|s| s == j).unwrap_or(true);
                            }
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(color[0], color[1], color[2]));
                    if ui.selectable_label(self.selected == Some(i), &name).clicked() {
                        self.selected = Some(i);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{thick:.1} mm")).size(11.5).color(Color32::from_gray(160)))
                            .on_hover_text("Measured local thickness (narrowest width across the middle of the part)");
                    });
                });
            }
        });
    }

    /// Step 3 panel.
    pub fn tab_separate(&mut self, ui: &mut egui::Ui) {
        section(ui, "3 · Separate Body Parts");
        ui.label(
            RichText::new("Split the figure into separate body parts first: Head, Neck, Torso, Pelvis, Upper Arms, Forearms, Hands, Thighs, Shins and Feet. Joints are placed between these parts in the next step.")
                .size(12.5),
        );
        let n_parts = self.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
        if self.is_separated() {
            ui.label(RichText::new(format!("✔ The figure is in {n_parts} parts. Add more cut planes to split further, or go on to Place Joints.")).color(OK).size(12.5));
        }
        egui::CollapsingHeader::new("Landmark scanner").default_open(false).show(ui, |ui| {
            self.scan_controls_ui(ui);
        });
        if big_button(ui, "🔍 Auto-split into body parts").on_hover_text("Finds the neck, shoulders, elbows, wrists, waist, hips, knees and ankles and places a named cut plane at each").clicked() {
            self.auto_split_planes();
        }
        self.precision_panel(ui);
        self.pending_cuts_ui(ui);
        ui.add_space(4.0);
        let enabled = self.manual_cuts.iter().filter(|c| c.enabled).count();
        if ui.add_enabled(enabled > 0, egui::Button::new(RichText::new(format!("✂ Separate Parts ({enabled} cut planes)")).strong()).min_size(egui::vec2(ui.available_width(), 30.0))).clicked() {
            self.separate_now();
        }
        ui.label(RichText::new("Every cut face is filled in, so each part stays a closed, printable solid.").size(11.5).color(Color32::from_gray(150)));
        ui.separator();
        self.parts_tree(ui);
        if self.is_separated() && ui.button("Next: Place Joints ▶").clicked() {
            self.tab = Tab::Joints;
        }
        ui.add_space(6.0);
        let open = egui::CollapsingHeader::new("Advanced: preset cut planes & one-off cuts").default_open(false).show(ui, |ui| {
            self.tab_cut(ui);
        });
        self.oneoff_open = open.body_returned.is_some();
    }

    /// Put a joint proxy on the seam of a separated part nearest to where the part was clicked (or
    /// select the one already there), centred in that part's own cross-section.
    pub fn place_joint_at(&mut self, part: usize, hit: V3) {
        let Some(m) = &self.model else { return };
        // seams touching the clicked part: its own (to its parent) and its children's
        let seams: Vec<usize> = (0..m.parts.len())
            .filter(|&c| m.parts[c].parent.is_some() && (c == part || m.parts[c].parent == Some(part)))
            .collect();
        let Some(&child) = seams.iter().min_by(|&&a, &&b| {
            let da = length(sub(m.parts[a].pivot, hit));
            let db = length(sub(m.parts[b].pivot, hit));
            da.partial_cmp(&db).unwrap()
        }) else {
            self.warn(format!("{} has no seam to another part yet. Separate the body parts first (Step 3).", m.parts[part].name));
            return;
        };
        let parent = m.parts[child].parent.unwrap();
        let key = (m.parts[parent].name.clone(), m.parts[child].name.clone());
        if let Some(i) = self.suggestions.iter().position(|s| s.parts.as_ref() == Some(&key)) {
            self.sugg_sel = Some(i);
            self.sel_item = Some(crate::xform::SelItem::Joint(i));
            self.good(format!("Selected the joint between {} and {}", key.0, key.1));
            return;
        }
        let st = self.settings().clone();
        let fs = crate::scan_ui::fig_scale(m);
        match anatomy::seam_joint(m, child, st.min_wall, st.swivel, fs) {
            Some(mut s) => {
                s.locked = true;
                s.source = "placed";
                let msg = format!(
                    "Placed a {} between {} and {}: centred in the part, {:.2} mm across ({:.0}% of {:.1} mm), {:.2} mm deep (1/5 of {:.1} mm)",
                    s.kind.label(), key.0, key.1, s.diameter, 100.0 * s.diameter / s.measured.map(|m| m.0).unwrap_or(1.0).max(1e-3),
                    s.measured.map(|m| m.0).unwrap_or(0.0), s.depth, s.host_len
                );
                self.suggestions.push(s);
                let i = self.suggestions.len() - 1;
                self.sugg_sel = Some(i);
                self.sel_item = Some(crate::xform::SelItem::Joint(i));
                self.good(msg);
            }
            None => self.warn(format!("Couldn't tell what kind of joint {} needs. Use 'Add joint at selected part' and pick the type.", key.1)),
        }
    }

    /// Joint proxies on every seam (keeps any you've already moved by hand).
    pub fn suggest_seam_joints(&mut self) {
        let Some(m) = &self.model else { return };
        let st = self.settings().clone();
        let fresh = anatomy::seam_joints(m, st.min_wall, st.swivel, crate::scan_ui::fig_scale(m));
        let n = fresh.len();
        let (merged, kept) = crate::scan_ui::merge_rescan(&self.suggestions, fresh);
        self.suggestions = merged;
        self.sugg_sel = None;
        self.sel_item = None;
        let thin: Vec<String> = self.suggestions.iter().filter(|s| s.diameter <= 2.0 + 1e-3).map(|s| s.name()).collect();
        let mut msg = format!("{n} joints placed on the seams, each centred in its own part, 50–60% of the part's width, 1/5 deep");
        if kept > 0 {
            msg += &format!(" ({kept} hand-placed kept)");
        }
        if !thin.is_empty() {
            msg += &format!(". Thin spots: {}", thin.join(", "));
        }
        self.good(msg);
    }

    /// Step 4 panel: place and customise joints on the separated parts, then build them.
    pub fn tab_place_joints(&mut self, ui: &mut egui::Ui) {
        section(ui, "4 · Place & Customize Joints");
        if !self.is_separated() {
            ui.label(RichText::new("⚠ Separate the body parts first. Joints go between separate parts, so they can be centred inside each part and sized from it.").color(WARN));
            if big_button(ui, "◀ Go to 3. Separate Parts").clicked() {
                self.tab = Tab::Cut;
            }
            return;
        }
        ui.label(RichText::new("Click a body part (or the seam between two parts) to drop a joint, or suggest one on every seam. Each joint is centred inside its own part, 50–60% of the part's width and 1/5 of its thickness deep.").size(12.5));
        ui.horizontal_wrapped(|ui| {
            if ui.button(RichText::new("🔩 Suggest joints at every seam").strong()).clicked() {
                self.suggest_seam_joints();
            }
            ui.toggle_value(&mut self.place_mode, "➕ Click a part to place a joint")
                .on_hover_text("While this is on, clicking a body part in the 3D view drops a joint on its nearest seam");
        });
        self.precision_panel(ui);
        if !self.suggestions.is_empty() {
            self.joint_list_ui(ui);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Moving and sizing joints is only a preview. Nothing is cut or rebuilt until you build.").size(11.5).color(Color32::from_gray(150)));
        let on = self.suggestions.iter().filter(|s| s.enabled).count();
        if ui.add_enabled(on > 0, egui::Button::new(RichText::new(format!("🛠 Build Joints & Relief Cuts ({on})")).strong()).min_size(egui::vec2(ui.available_width(), 32.0)))
            .on_hover_text("Blender builds each joint inside its parts at the set depth, then swings it through its bend and twist limits and carves relief wherever it would bind")
            .clicked()
        {
            self.apply_suggestions(true);
            self.tab = Tab::Test;
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new("Advanced: build one joint by hand").default_open(false).show(ui, |ui| {
            self.tab_joints(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_split_makes_named_watertight_body_parts() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let scan = anatomy::scan_geometric(&fig).unwrap();
        let planes = separation_planes(&scan.suggestions, 140.0);
        let (sep, made, skipped) = separate_model(&fig, &planes);
        let names: Vec<&str> = sep.parts.iter().map(|p| p.name.as_str()).collect();
        for want in ["Head", "Neck", "Torso", "Pelvis", "Upper Arm L", "Upper Arm R", "Forearm L", "Forearm R", "Hand L", "Hand R", "Thigh L", "Thigh R", "Shin L", "Shin R", "Foot L", "Foot R"] {
            assert!(names.contains(&want), "missing {want}: {names:?} (skipped {skipped:?})");
        }
        assert_eq!(made.len(), 15, "{made:?}");
        assert!(sep.manifold_report().is_watertight());
        // every piece knows the part it came off, so joints go on the seams
        let joints = anatomy::seam_joints(&sep, 1.5, 0.2, 1.0);
        assert!(joints.len() >= 15, "{:?}", joints.iter().map(|s| s.name()).collect::<Vec<_>>());
        let pelvis = sep.parts.iter().position(|p| p.name == "Pelvis").unwrap();
        let thigh = sep.parts.iter().find(|p| p.name == "Thigh L").unwrap();
        assert_eq!(thigh.parent, Some(pelvis));
        // each limb piece hangs from the one above it (shin from thigh, hand from forearm)
        let idx = |n: &str| sep.parts.iter().position(|p| p.name == n).unwrap();
        for (child, parent) in [("Shin L", "Thigh L"), ("Foot R", "Shin R"), ("Hand L", "Forearm L"), ("Forearm R", "Upper Arm R"), ("Head", "Neck"), ("Pelvis", "Torso")] {
            assert_eq!(sep.parts[idx(child)].parent, Some(idx(parent)), "{child} should hang from {parent}");
        }
        // building joints on separated parts makes no new cuts: each joint links two existing parts,
        // at the 1/5 depth, centred where Rust put it
        let plan = crate::scan_ui::plan_cuts_and_joints(&sep, &joints, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan.model.parts.len(), sep.parts.len());
        assert_eq!(plan.joints.len(), joints.len(), "skipped {:?}", plan.skipped);
        for (j, s) in plan.joints.iter().zip(joints.iter()) {
            let (pa, pc) = s.parts.clone().unwrap();
            assert_eq!(j["part_a"], pa.replace(' ', "_"));
            assert_eq!(j["part_b"], pc.replace(' ', "_"));
            assert!(j["depth_exact"].as_bool().unwrap() && j["trim_seam"].as_bool().unwrap() && !j["recenter"].as_bool().unwrap());
            assert!((j["length_mm"].as_f64().unwrap() as f32 - anatomy::fifth_depth(s.host_len)).abs() < 1e-3);
        }
        let dir = std::env::temp_dir().join("ac_sep_test");
        std::fs::create_dir_all(&dir).unwrap();
        save_obj(&plan.model, &dir.join("figure.obj"), false).unwrap();
        std::fs::write(dir.join("joints.json"), serde_json::to_string_pretty(&plan.joints).unwrap()).unwrap();
        // the ready-made 16-part Test Figure (parts that overlap, as many imports do) works the same way
        let fig16 = test_figure();
        let j16 = anatomy::seam_joints(&fig16, 1.5, 0.2, 1.0);
        let plan16 = crate::scan_ui::plan_cuts_and_joints(&fig16, &j16, &crate::settings::PrintSettings::resin(), true, &[], &[]);
        assert_eq!(plan16.joints.len(), 15);
        let dir16 = std::env::temp_dir().join("ac_seam16_test");
        std::fs::create_dir_all(&dir16).unwrap();
        save_obj(&plan16.model, &dir16.join("figure.obj"), false).unwrap();
        std::fs::write(dir16.join("joints.json"), serde_json::to_string_pretty(&plan16.joints).unwrap()).unwrap();
    }
}
