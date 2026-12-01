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
        Self { clearance_min: 0.15, clearance_max: 0.30, swivel: 0.20, hinge: 0.25, pin_hole: 1.5, min_wall: 1.2 }
    }
    /// Filament defaults: 0.25-0.45 mm gaps, walls at least 1.6-2.0 mm.
    pub fn filament() -> Self {
        Self { clearance_min: 0.25, clearance_max: 0.45, swivel: 0.30, hinge: 0.35, pin_hole: 1.75, min_wall: 1.8 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum JointKind {
    Peg,
    Hinge,
    SwivelHinge,
    TBar,
    Ball,
}

impl JointKind {
    pub const ALL: [JointKind; 5] = [JointKind::Peg, JointKind::Hinge, JointKind::SwivelHinge, JointKind::TBar, JointKind::Ball];
    pub fn label(self) -> &'static str {
        match self {
            JointKind::Peg => "Universal Peg",
            JointKind::Hinge => "Clevis Hinge",
            JointKind::SwivelHinge => "Swivel-Hinge",
            JointKind::TBar => "T-Bar Hip / Thigh",
            JointKind::Ball => "Ball / Barbell",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            JointKind::Peg => "Round peg and socket: twists all the way round. Good for wrists, waist and neck.",
            JointKind::Hinge => "Flat tab, slot and a pin: bends one way. Good for elbows and knees.",
            JointKind::SwivelHinge => "A swivel with a lip that clicks in, then bends. Good for shoulders and biceps.",
            JointKind::TBar => "A T-shaped bar that slides into a slot. Classic hip and thigh joint.",
            JointKind::Ball => "Ball and cup: moves a little in every direction. Good for the head and ankles.",
        }
    }
    pub fn bridge_name(self) -> &'static str {
        match self {
            JointKind::Peg => "peg",
            JointKind::Hinge => "hinge",
            JointKind::SwivelHinge => "swivel",
            JointKind::TBar => "tbar",
            JointKind::Ball => "ball",
        }
    }
    /// Default (diameter, depth) in mm for a 140 mm figure.
    pub fn defaults(self) -> (f32, f32) {
        match self {
            JointKind::Peg => (5.0, 6.0),
            JointKind::Hinge => (4.0, 6.0),
            JointKind::SwivelHinge => (5.0, 6.0),
            JointKind::TBar => (5.0, 6.0),
            JointKind::Ball => (7.0, 6.0),
        }
    }
    /// Pose limits in degrees: (bend, twist, side).
    pub fn limits(self) -> [f32; 3] {
        match self {
            JointKind::Peg => [10.0, 180.0, 10.0],
            JointKind::Hinge => [150.0, 0.0, 0.0],
            JointKind::SwivelHinge => [150.0, 180.0, 0.0],
            JointKind::TBar => [100.0, 30.0, 60.0],
            JointKind::Ball => [45.0, 60.0, 45.0],
        }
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
    Hunyuan,
    Trellis,
    Comfy,
    Meshy,
    Tripo,
    Rodin,
}

impl Generator {
    pub const ALL: [Generator; 6] = [Generator::Hunyuan, Generator::Trellis, Generator::Comfy, Generator::Meshy, Generator::Tripo, Generator::Rodin];
    pub fn label(self) -> &'static str {
        match self {
            Generator::Hunyuan => "Hunyuan3D 2.1 (local, shape only)",
            Generator::Trellis => "TRELLIS.2 4B (local)",
            Generator::Comfy => "Custom local endpoint (ComfyUI)",
            Generator::Meshy => "Meshy (cloud)",
            Generator::Tripo => "Tripo AI (cloud)",
            Generator::Rodin => "Rodin AI (cloud)",
        }
    }
    /// Rough graphics-memory need in GB (estimate).
    pub fn min_vram_gb(self) -> Option<f32> {
        match self {
            Generator::Hunyuan => Some(10.0),
            Generator::Trellis => Some(16.0),
            _ => None,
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
