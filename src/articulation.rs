//! Articulation options: kneecaps, joint architecture presets and anatomical movement restraints.
//!
//! * **Kneecap Style**: none, a sculpted floating kneecap (modern collector-figure style: the
//!   patella is carved off the front of the knee, rides on the hinge on a retaining lug and bridges
//!   the gap when bent, 90°–115°), or a double-jointed clevis kneecap (upper femoral + lower tibial
//!   hinge round an armoured patella block, deep kneeling 120°–135°). Switched off under robes / kilts
//!   / long coats unless forced.
//! * **Joint Architecture**: Classic Character Options-style (pinned clevis hinges + glued clamshell
//!   torso) or Hero Hack (HoH) modular pop-and-swap (ball-socket wells with chamfered entry lips,
//!   mushroom swivel pegs, snap-in hinge-pegs), per character or per limb.
//! * **Anatomical Movement Restraints**: strict anatomical ranges or heroic / custom ranges. Blender
//!   builds a physical stop where the joint would otherwise swing past them. Re-exported from
//!   `anatomy`.

use crate::anatomy::{Region, Suggestion};
use crate::settings::{JointKind, Material};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum KneecapStyle {
    #[default]
    None,
    Floating,
    DoubleClevis,
}

impl KneecapStyle {
    pub const ALL: [KneecapStyle; 3] = [KneecapStyle::None, KneecapStyle::Floating, KneecapStyle::DoubleClevis];
    pub fn label(self) -> &'static str {
        match self {
            KneecapStyle::None => "None",
            KneecapStyle::Floating => "Sculpted Floating Kneecap",
            KneecapStyle::DoubleClevis => "Double-Jointed Clevis Kneecap",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            KneecapStyle::None => "none",
            KneecapStyle::Floating => "floating",
            KneecapStyle::DoubleClevis => "double",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Architecture {
    #[default]
    Classic,
    HeroHack,
}

impl Architecture {
    pub const ALL: [Architecture; 2] = [Architecture::Classic, Architecture::HeroHack];
    pub fn label(self) -> &'static str {
        match self {
            Architecture::Classic => "Classic Character Options (Pinned Clevis + Clamshell)",
            Architecture::HeroHack => "Hero Hack (HoH Modular Ball-Socket & Swivel)",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Architecture::Classic => "Classic",
            Architecture::HeroHack => "Hero Hack",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum RestraintMode {
    #[default]
    Strict,
    Heroic,
}

impl RestraintMode {
    pub fn label(self) -> &'static str {
        match self {
            RestraintMode::Strict => "Strict Anatomical Stops",
            RestraintMode::Heroic => "Heroic / Custom Range",
        }
    }
}

/// The joint type each body area gets under an architecture.
pub fn kind_for(region: Region, arch: Architecture) -> JointKind {
    match arch {
        Architecture::Classic => region.joint(),
        Architecture::HeroHack => match region {
            // deep barbell / dumbbell ball-socket wells in the torso and pelvis
            Region::Neck | Region::Shoulder | Region::Diaphragm | Region::Waist => JointKind::Ball,
            Region::Hip => JointKind::TBar,
            // mushroom swivel pegs that pop in and out
            Region::Bicep | Region::Thigh | Region::Boot | Region::Wrist | Region::Ankle | Region::NeckBase => JointKind::Peg,
            // snap-in hinge-pegs: a hinge on a swivel peg that seats in a standard socket
            Region::Elbow | Region::Knee => JointKind::SwivelHinge,
        },
    }
}

/// Chamfered entry lip on pop-in sockets (flex relief): resin 0.20–0.30 mm, filament 0.30–0.45 mm.
pub fn entry_chamfer(m: Material) -> f32 {
    match m {
        Material::Resin => 0.25,
        Material::Filament => 0.375,
    }
}

/// Switch a joint to an architecture (keeps everything placed by hand; re-derives the ranges).
pub fn apply_architecture(s: &mut Suggestion, arch: Architecture, mode: RestraintMode) {
    let a = s.arch.unwrap_or(arch);
    s.snap_fit = a == Architecture::HeroHack;
    let k = kind_for(s.region, a);
    if s.kind != k {
        s.kind = k;
        if s.kind != JointKind::Ball {
            s.depth = s.depth.min(12.0);
        }
    }
    apply_restraints(s, mode);
}

/// (bend range, second range, third range) for a body area, from natural human / 5.5-inch figure
/// biomechanics (strict) or a wider heroic range. Signs follow `Suggestion::default_rom`.
pub fn restraint_ranges(s: &Suggestion, mode: RestraintMode) -> ([f32; 2], [f32; 2], [f32; 2]) {
    let heroic = mode == RestraintMode::Heroic;
    let left = s.side >= 0;
    let w = |strict: [f32; 2], hero: [f32; 2]| if heroic { hero } else { strict };
    match s.region {
        // unidirectional hinges: 0–5° hyperextension, then flexion
        Region::Knee => {
            let flex = match s.kneecap {
                KneecapStyle::DoubleClevis => 125.0,
                KneecapStyle::Floating => 115.0,
                KneecapStyle::None => 110.0,
            };
            (w([-5.0, flex], [-5.0, 150.0]), [0.0, 0.0], [0.0, 0.0])
        }
        Region::Elbow => (w([-130.0, 5.0], [-150.0, 5.0]), [0.0, 0.0], [0.0, 0.0]),
        // pitch down / up, roll, yaw (turning the head)
        Region::Neck => (w([-25.0, 20.0], [-40.0, 35.0]), w([-15.0, 15.0], [-30.0, 30.0]), w([-65.0, 65.0], [-90.0, 90.0])),
        Region::NeckBase => ([0.0, 0.0], w([-65.0, 65.0], [-180.0, 180.0]), [0.0, 0.0]),
        // lateral abduction (out to the side) then forward flexion / extension
        Region::Shoulder => {
            let abd = w([0.0, 95.0], [0.0, 120.0]);
            (if left { abd } else { [-abd[1], -abd[0]] }, w([-45.0, 165.0], [-60.0, 180.0]), [0.0, 0.0])
        }
        Region::Bicep | Region::Thigh | Region::Boot => ([0.0, 0.0], [-180.0, 180.0], [0.0, 0.0]),
        Region::Diaphragm | Region::Waist => ([0.0, 0.0], w([-45.0, 45.0], [-90.0, 90.0]), [0.0, 0.0]),
        // flexion (forward is negative, as in the barbell hips) and the split
        Region::Hip => (w([-95.0, 20.0], [-120.0, 30.0]), w([0.0, 45.0], [-10.0, 80.0]), [0.0, 0.0]),
        // the rocker (side tilt) for two-footed standing, and up / down flex
        Region::Ankle => (w([-15.0, 15.0], [-30.0, 30.0]), [0.0, 0.0], w([-20.0, 35.0], [-35.0, 50.0])),
        Region::Wrist => (w([-60.0, 60.0], [-80.0, 80.0]), w([-90.0, 90.0], [-180.0, 180.0]), [0.0, 0.0]),
    }
}

/// Set a joint's ranges (unless it was locked by hand).
pub fn apply_restraints(s: &mut Suggestion, mode: RestraintMode) {
    let (a, b, c) = restraint_ranges(s, mode);
    s.rom = a;
    // only the ranges a joint type can use
    s.rom2 = if s.rom2_label().is_some() { b } else { [0.0, 0.0] };
    s.rom3 = c;
}

/// Whether a floating kneecap is built: switched off when long robes, kilts or coats cover the knee
/// (an outfit rim found there, or the legs hidden), unless it was forced on.
pub fn kneecap_active(s: &Suggestion) -> KneecapStyle {
    if s.region != Region::Knee {
        return KneecapStyle::None;
    }
    let covered = s.garment_depth > 0.0 || s.source == "canonical";
    if s.kneecap == KneecapStyle::Floating && covered && !s.kneecap_force {
        return KneecapStyle::None;
    }
    s.kneecap
}

/// Label for the third range.
pub fn rom3_label(s: &Suggestion) -> Option<&'static str> {
    match s.region {
        Region::Neck => Some("Yaw (turn)"),
        Region::Ankle => Some("Flex (down / up)"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_hack_swaps_joint_types_and_strict_stops_follow_anatomy() {
        let mut knee = Suggestion::new(Region::Knee, 1, [6.0, 38.0, 0.0], [0.0, -1.0, 0.0], 5.0, "t");
        apply_architecture(&mut knee, Architecture::HeroHack, RestraintMode::Strict);
        assert_eq!(knee.kind, JointKind::SwivelHinge);
        assert_eq!(knee.rom, [-5.0, 110.0]);
        knee.kneecap = KneecapStyle::DoubleClevis;
        apply_restraints(&mut knee, RestraintMode::Strict);
        assert_eq!(knee.rom[1], 125.0);
        let mut sh = Suggestion::new(Region::Shoulder, -1, [-17.0, 100.0, 0.0], [-1.0, 0.0, 0.0], 5.0, "t");
        apply_architecture(&mut sh, Architecture::HeroHack, RestraintMode::Strict);
        assert_eq!(sh.kind, JointKind::Ball);
        let mut neck = Suggestion::new(Region::Neck, 0, [0.0, 115.0, 0.0], [0.0, 1.0, 0.0], 5.0, "t");
        apply_restraints(&mut neck, RestraintMode::Strict);
        assert_eq!((neck.rom, neck.rom2, neck.rom3), ([-25.0, 20.0], [-15.0, 15.0], [-65.0, 65.0]));
        let mut ankle = Suggestion::new(Region::Ankle, 1, [6.0, 7.0, 0.0], [0.0, -1.0, 0.0], 4.0, "t");
        apply_restraints(&mut ankle, RestraintMode::Strict);
        assert_eq!((ankle.rom, ankle.rom3), ([-15.0, 15.0], [-20.0, 35.0]));
        apply_restraints(&mut ankle, RestraintMode::Heroic);
        assert!(ankle.rom[1] > 15.0);
        // a robe over the knee switches a floating kneecap off unless forced
        knee.kneecap = KneecapStyle::Floating;
        knee.garment_depth = 3.0;
        assert_eq!(kneecap_active(&knee), KneecapStyle::None);
        knee.kneecap_force = true;
        assert_eq!(kneecap_active(&knee), KneecapStyle::Floating);
        assert_eq!(entry_chamfer(Material::Filament), 0.375);
    }
}
