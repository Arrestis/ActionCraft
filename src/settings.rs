//! Print profiles, joint types, fit presets, AI generator choices, saved config.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Material {
    Resin,
    Filament,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrintSettings {
    pub clearance_min: f32,
    pub clearance_max: f32,
    pub swivel: f32,
    pub hinge: f32,
    pub pin_hole: f32,
    pub min_wall: f32,
    /// Pinned hinges: a 1.5 mm craft rod (snipped and sealed) or 3D-printed pins.
    #[serde(default)]
    pub pin_source: PinSource,
    /// Nominal craft rod size (mm).
    #[serde(default = "d_rod")]
    pub rod_mm: f32,
    /// Printed hole diameter for the rod (mm): a little over the rod to make up for print shrinkage.
    #[serde(default = "d_hole")]
    pub hole_mm: f32,
    /// Seal-cap recess depth on each outer side (mm), filled with UV resin over the rod's ends.
    #[serde(default = "d_seal")]
    pub seal_mm: f32,
    /// Seal-cap counterbore diameter (mm).
    #[serde(default = "d_cb")]
    pub counterbore_mm: f32,
    /// Printed pins are this much thinner than the hole (mm).
    #[serde(default = "d_pin_clear")]
    pub pin_print_clear: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum PinSource {
    #[default]
    CraftRod,
    Printed,
}

impl PinSource {
    pub fn label(self) -> &'static str {
        match self {
            PinSource::CraftRod => "Craft Rod (1.5 mm)",
            PinSource::Printed => "3D Printed Pins",
        }
    }
    pub fn bridge(self) -> &'static str {
        match self {
            PinSource::CraftRod => "rod",
            PinSource::Printed => "printed",
        }
    }
}

fn d_rod() -> f32 {
    1.5
}
fn d_hole() -> f32 {
    1.60
}
fn d_seal() -> f32 {
    0.40
}
fn d_cb() -> f32 {
    2.40
}
fn d_pin_clear() -> f32 {
    0.20
}

/// End play left when cutting a rod or printing a pin (mm).
pub const PIN_END_PLAY: f32 = 0.15;

impl PrintSettings {
    /// Resin defaults: 0.15-0.30 mm gaps, ~0.20 mm swivel, 0.25 mm hinge, 1.60 mm holes for a 1.5 mm rod.
    pub fn resin() -> Self {
        Self {
            clearance_min: 0.15,
            clearance_max: 0.30,
            swivel: 0.20,
            hinge: 0.25,
            pin_hole: 1.5,
            min_wall: 1.5,
            pin_source: PinSource::CraftRod,
            rod_mm: 1.5,
            hole_mm: 1.60,
            seal_mm: 0.40,
            counterbore_mm: 2.40,
            pin_print_clear: 0.20,
        }
    }
    /// Filament defaults: 0.25-0.45 mm gaps, walls at least 1.6-2.0 mm, 1.75 mm holes (filament holes
    /// print small), printed pins 0.30 mm under the hole.
    pub fn filament() -> Self {
        Self {
            clearance_min: 0.25,
            clearance_max: 0.45,
            swivel: 0.30,
            hinge: 0.35,
            pin_hole: 1.5,
            min_wall: 2.0,
            pin_source: PinSource::CraftRod,
            rod_mm: 1.5,
            hole_mm: 1.75,
            seal_mm: 0.40,
            counterbore_mm: 2.60,
            pin_print_clear: 0.30,
        }
    }
    /// Rod (or printed pin) length for a joint `width` mm across its outer faces.
    pub fn rod_length(&self, width: f32) -> f32 {
        (width - 2.0 * self.seal_mm - PIN_END_PLAY).max(1.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum JointKind {
    Peg,
    Hinge,
    SwivelHinge,
    TBar,
    Ball,
    DoublePin,
}

impl JointKind {
    pub const ALL: [JointKind; 6] = [JointKind::Peg, JointKind::Ball, JointKind::SwivelHinge, JointKind::Hinge, JointKind::DoublePin, JointKind::TBar];
    pub fn label(self) -> &'static str {
        match self {
            JointKind::Peg => "Mushroom Swivel Peg",
            JointKind::Ball => "Flex-Petal Ball Socket",
            JointKind::SwivelHinge => "Disc-and-Peg Swivel Hinge",
            JointKind::Hinge => "Single-Pin Clevis Hinge",
            JointKind::DoublePin => "Double-Pin Knuckle Hinge",
            JointKind::TBar => "Barbell Pelvis (hips)",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            JointKind::Peg => "Flat-plane swivel: a narrow shaft with a flared mushroom head that snaps past a lip into an undercut groove and turns 360°. Biceps, thighs, shins, boots, waist.",
            JointKind::Ball => "Ball peg (hollow centre bore) in a cup with 4–6 relief slots and a flex gap, so resin or filament can spread over the ball without splitting. Neck/head, torso rocker.",
            JointKind::SwivelHinge => "Three pieces: a U-slot with a pin hole in the shoulder ball, a separate disc-and-peg insert, and a swivel socket in the torso. Shoulders and disc wrists.",
            JointKind::Hinge => "A deep U-shaped pocket in the upper limb (cheeks ≥ 1.5 mm), a rounded tongue on the lower limb, and one 1.5 mm pin through all three layers. Elbows, knees, rocker ankles.",
            JointKind::DoublePin => "Pockets in both limbs plus a separate double-disc knuckle with two pins, for bends past 135°. Deep-bend elbows and knees.",
            JointKind::TBar => "Hollows the pelvis, cuts leg openings and adds an internal double-ball barbell that both thighs snap onto: full kick and spread.",
        }
    }
    pub fn bridge_name(self) -> &'static str {
        match self {
            JointKind::Peg => "peg",
            JointKind::Hinge => "hinge",
            JointKind::SwivelHinge => "swivelhinge",
            JointKind::TBar => "tbar",
            JointKind::Ball => "ball",
            JointKind::DoublePin => "doublepin",
        }
    }
    /// Starting (diameter, depth) in mm; Blender re-sizes to 55-70% of the limb.
    pub fn defaults(self) -> (f32, f32) {
        match self {
            JointKind::Peg => (5.0, 6.0),
            JointKind::Hinge | JointKind::DoublePin => (4.0, 6.0),
            JointKind::SwivelHinge => (5.0, 6.0),
            JointKind::TBar => (5.0, 6.0),
            JointKind::Ball => (6.0, 6.0),
        }
    }
    /// Pose limits in degrees: (bend, twist, side).
    pub fn limits(self) -> [f32; 3] {
        match self {
            JointKind::Peg => [5.0, 180.0, 5.0],
            JointKind::Hinge => [120.0, 0.0, 0.0],
            JointKind::DoublePin => [160.0, 0.0, 0.0],
            JointKind::SwivelHinge => [150.0, 180.0, 0.0],
            JointKind::TBar => [100.0, 30.0, 60.0],
            JointKind::Ball => [35.0, 60.0, 35.0],
        }
    }
    /// Uses the hinge gap (0.20-0.25 mm side clearance) rather than the swivel gap.
    pub fn is_hinge(self) -> bool {
        matches!(self, JointKind::Hinge | JointKind::DoublePin | JointKind::SwivelHinge)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Fit {
    Tight,
    Smooth,
    Loose,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Generator {
    Brain,
    Comfy,
    Meshy,
    Tripo,
    Rodin,
}

impl Generator {
    pub const ALL: [Generator; 5] = [Generator::Brain, Generator::Comfy, Generator::Meshy, Generator::Tripo, Generator::Rodin];
    pub fn label(self) -> &'static str {
        match self {
            Generator::Brain => "💡 AI Brain: free offline agent on this PC",
            Generator::Comfy => "Custom local endpoint (ComfyUI)",
            Generator::Meshy => "Meshy (cloud)",
            Generator::Tripo => "Tripo AI (cloud)",
            Generator::Rodin => "Rodin AI (cloud)",
        }
    }
    pub fn cloud_slot(self) -> Option<usize> {
        match self {
            Generator::Meshy => Some(0),
            Generator::Tripo => Some(1),
            Generator::Rodin => Some(2),
            _ => None,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Config {
    pub blender_path: Option<String>,
    pub comfy_url: String,
    pub cloud_tokens: [String; 3],
    pub material: Option<Material>,
    #[serde(default)]
    pub brain_dir: Option<String>,
    #[serde(default)]
    pub brain_agent: Option<String>,
    #[serde(default)]
    pub hf_token: String,
    /// AI Brain: graphics card only, share with RAM, several cards, or processor only.
    #[serde(default)]
    pub brain_memory: crate::brain::MemoryMode,
    /// Body & outfit preset of the offline Anatomical Auto-Splitter.
    #[serde(default)]
    pub outfit: crate::anatomy::OutfitPreset,
    /// Optional local vision helper (off by default; never downloads anything).
    #[serde(default)]
    pub vision: crate::vision::VisionConfig,
    /// Arrangement of the 3D-view icon toolbar (order, hidden icons, position), like a Photoshop toolbar.
    #[serde(default)]
    pub toolbar: crate::toolbar::ToolbarLayout,
    /// Moving joint / cut pins: snap them into the limb after you let go (None = off, the pin stays
    /// exactly where it was dropped), or Some(px) = may pull it at most that many screen pixels.
    #[serde(default)]
    pub pin_snap_px: Option<f32>,
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("ActionCraft").join("config.json")
}

impl Config {
    pub fn load() -> Self {
        std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = config_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, serde_json::to_string_pretty(self).unwrap_or_default());
    }
}

/// Ask nvidia-smi for the graphics card name and memory, if there is one.
pub fn detect_vram() -> Option<String> {
    // the driver's own report (nvidia-smi on PATH or in its install folders), so a hybrid laptop's NVIDIA
    // card is found even when the screen runs on the built-in graphics
    crate::gpu::nvidia().first().map(|g| format!("{}, {} MiB, driver {}", g.name, g.vram_mib, g.driver))
}

pub fn vram_gb(s: &str) -> Option<f32> {
    let mib: f32 = s.split(',').nth(1)?.split_whitespace().next()?.parse().ok()?;
    Some(mib / 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_profiles_have_the_requested_defaults() {
        let resin = PrintSettings::resin();
        assert_eq!((resin.clearance_min, resin.clearance_max), (0.15, 0.30));
        assert_eq!((resin.swivel, resin.hinge), (0.20, 0.25));
        assert_eq!((resin.pin_hole, resin.rod_mm), (1.5, 1.5));
        assert_eq!(resin.min_wall, 1.5);

        let filament = PrintSettings::filament();
        assert_eq!((filament.clearance_min, filament.clearance_max), (0.25, 0.45));
        assert!((1.6..=2.0).contains(&filament.min_wall));
        assert!((filament.clearance_min..=filament.clearance_max).contains(&filament.swivel));
        assert!((filament.clearance_min..=filament.clearance_max).contains(&filament.hinge));
    }
}
