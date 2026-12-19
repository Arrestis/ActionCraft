//! Shell splits that keep the outfit intact, the way printed collector figures are built:
//! front/back clamshell torsos and pelvises (the halves sandwich shoulder discs, neck posts and hip
//! T-bars, lined up by registration pins), and garment-preserving recesses (collars, cuffs, robes and
//! boot tops stay whole on their shell while the limb plugs into a well inside).

use crate::app::*;
use crate::settings::Material;
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};
use serde_json::json;

#[derive(Clone)]
pub struct ClamSettings {
    pub pins: u32,
    pub pin_d: f32,
    pub pin_h: f32,
    pub offset: f32,
    pub glue: bool,
    pub chosen: std::collections::BTreeSet<String>,
}

impl Default for ClamSettings {
    fn default() -> Self {
        Self { pins: 3, pin_d: 1.50, pin_h: 2.20, offset: 0.0, glue: true, chosen: Default::default() }
    }
}

/// Socket clearances for registration pins: (radial, axial) mm.
pub fn reg_pin_clearance(m: Material) -> (f32, f32) {
    match m {
        Material::Resin => (0.15, 0.25),
        Material::Filament => (0.25, 0.35),
    }
}

/// Parts that usually become clamshells (torso, chest, pelvis, hips, body).
fn shell_candidate(name: &str) -> bool {
    let n = name.to_lowercase();
    !n.contains("front") && !n.contains("back") && ["torso", "chest", "pelvis", "hips", "body", "abdomen"].iter().any(|w| n.contains(w))
}

impl App {
    /// Step 5: split torso / pelvis into front & back shells with registration pins.
    pub fn clamshell_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "Clamshell shells (front / back)");
        ui.label(
            RichText::new("Splits the torso or pelvis into a front and a back shell. The joint sockets inside stay as cavities, so the shoulder discs, neck post and hip T-bar are sandwiched when you close the shells. Registration pins on the back shell make the front fit only one way round. Do this after building the joints.")
                .size(11.5)
                .color(Color32::from_gray(160)),
        );
        let names: Vec<String> = self
            .model
            .as_ref()
            .map(|m| m.parts.iter().enumerate().filter(|(i, p)| shell_candidate(&p.name) || self.selected == Some(*i)).map(|(_, p)| p.name.clone()).collect())
            .unwrap_or_default();
        if names.is_empty() {
            ui.label(RichText::new("No torso or pelvis part yet (select a part to split it).").size(11.5));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for n in &names {
                let mut on = self.clam.chosen.contains(n);
                if ui.checkbox(&mut on, n).changed() {
                    if on {
                        self.clam.chosen.insert(n.clone());
                    } else {
                        self.clam.chosen.remove(n);
                    }
                }
            }
        });
        let (rad, axl) = reg_pin_clearance(self.material);
        ui.horizontal_wrapped(|ui| {
            ui.label("Registration pins");
            ui.add(egui::Slider::new(&mut self.clam.pins, 2..=4));
            ui.label("Ø");
            ui.add(crate::ui::mm(&mut self.clam.pin_d, 0.8, 3.0));
            ui.label("tall");
            ui.add(crate::ui::mm(&mut self.clam.pin_h, 1.0, 5.0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Seam");
            ui.add(egui::Slider::new(&mut self.clam.offset, -6.0..=6.0).suffix(" mm").text("forward / back"));
        });
        ui.checkbox(&mut self.clam.glue, "Glue relief ring around each socket");
        ui.label(RichText::new(format!("Pins: 45° bullet tips, {} placed asymmetrically so the shells only close one way. Sockets +{rad:.2} mm around, +{axl:.2} mm deeper, chamfered mouth.", self.clam.pins)).size(11.5).color(Color32::from_gray(160)));
        let n = self.clam.chosen.iter().filter(|c| names.contains(c)).count();
        if ui.add_enabled(n > 0 && self.blender_ready(), egui::Button::new(RichText::new(format!("🐚 Split {n} part(s) into front & back shells")).strong())).clicked() {
            self.run_clamshell();
        }
    }

    fn run_clamshell(&mut self) {
        let (rad, axl) = reg_pin_clearance(self.material);
        let c = self.clam.clone();
        let parts: Vec<serde_json::Value> = c
            .chosen
            .iter()
            .map(|n| {
                json!({
                    "part": n.replace(' ', "_"),
                    // the figure faces +Z in ActionCraft; Blender gets it in its own axes
                    "normal": crate::blender::to_blender([0.0, 0.0, 1.0]),
                    "offset_mm": c.offset, "pins": c.pins, "pin_d": c.pin_d, "pin_h": c.pin_h,
                    "radial": rad, "axial": axl, "glue_groove": c.glue,
                })
            })
            .collect();
        self.send_model_job("clamshell", json!({ "parts": parts }), "clamshell");
        self.clam.chosen.clear();
        self.info("Blender is splitting the shells and adding registration pins…");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::*;

    #[test]
    fn clamshell_back_takes_the_torsos_place() {
        let fig = test_figure();
        let torso = fig.parts.iter().position(|p| p.name == "Torso").unwrap();
        // what Blender sends back after a clamshell split: Torso_Back, Torso_Front, everything else as-is
        let mut new = fig.clone();
        let mut front = new.parts[torso].clone();
        front.name = "Torso_Front".into();
        new.parts[torso].name = "Torso_Back".into();
        new.parts.push(front);
        for p in new.parts.iter_mut() {
            p.name = p.name.replace(' ', "_");
            p.parent = None;
        }
        let merged = crate::app::merge_back(Some(&fig), new);
        let idx = |n: &str| merged.parts.iter().position(|p| p.name == n).unwrap_or_else(|| panic!("{n}"));
        let back = idx("Torso Back");
        assert_eq!(merged.parts[idx("Upper Arm L")].parent, Some(back), "arms hang from the back shell");
        assert_eq!(merged.parts[idx("Torso Front")].parent, Some(back), "front shell hangs from the back");
        assert_eq!(merged.parts[back].parent, fig.parts[torso].parent.map(|_| idx("Pelvis")));
        assert_eq!(reg_pin_clearance(Material::Filament), (0.25, 0.35));
        assert!(shell_candidate("Torso") && shell_candidate("Pelvis") && !shell_candidate("Torso Front"));
    }
}
