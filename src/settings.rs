//! Print profiles, joint types, fit presets, AI generator choices, saved config.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Material {
    Resin,
    Filament,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrintSettings {
    pub clearance_min: f32,
    pub clearance_max: f32,
    pub swivel: f32,
    pub hinge: f32,
    pub pin_hole: f32,
    pub min_wall: f32,
}

impl PrintSettings {
    /// Resin defaults: 0.15-0.30 mm gaps, ~0.20 mm swivel, 0.25 mm hinge, 1.5 mm pin holes.
    pub fn resin() -> Self {
        Self { clearance_min: 0.15, clearance_max: 0.30, swivel: 0.20, hinge: 0.25, pin_hole: 1.5, min_wall: 1.5 }
    }
    /// Filament defaults: 0.25-0.45 mm gaps, walls at least 1.6-2.0 mm.
    pub fn filament() -> Self {
        Self { clearance_min: 0.25, clearance_max: 0.45, swivel: 0.30, hinge: 0.35, pin_hole: 1.5, min_wall: 2.0 }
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
    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args(["--query-gpu=name,memory.total", "--format=csv,noheader"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn vram_gb(s: &str) -> Option<f32> {
    let mib: f32 = s.split(',').nth(1)?.split_whitespace().next()?.parse().ok()?;
    Some(mib / 1024.0)
}
