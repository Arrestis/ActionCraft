//! Classic martial-arts test stances: each turns the cut limbs around their joints (pose angles in
//! degrees: X bend, Y twist, Z side swing, about each part's own joint pivot, added up the limb), to
//! check range of motion and clearance. Angles follow the figure facing +Z: a negative bend swings a
//! hanging limb forward, a positive Z swing moves a left (+X) limb out to the side.

use crate::mesh::*;

pub struct Stance {
    pub name: &'static str,
    pub blurb: &'static str,
    /// (part name start, pose). "Shin" also matches "Lower Leg".
    pub poses: &'static [(&'static str, [f32; 3])],
}

pub const STANCES: [Stance; 6] = [
    Stance { name: "Neutral / Ready (Yoi)", blurb: "Rest pose: the baseline to compare clearances against", poses: &[] },
    Stance {
        name: "Front Stance (Zenkutsu-dachi)",
        blurb: "Deep forward lunge, hips square, front arm in guard, back fist chambered",
        poses: &[
            ("Thigh L", [-55.0, 0.0, 0.0]),
            ("Shin L", [50.0, 0.0, 0.0]),
            ("Thigh R", [25.0, 0.0, 0.0]),
            ("Shin R", [5.0, 0.0, 0.0]),
            ("Upper Arm L", [-70.0, 0.0, 10.0]),
            ("Forearm L", [-20.0, 0.0, 0.0]),
            ("Upper Arm R", [30.0, 0.0, 0.0]),
            ("Forearm R", [-110.0, 0.0, 0.0]),
        ],
    },
    Stance {
        name: "Horse Stance (Kiba-dachi)",
        blurb: "Wide, even squat with the knees pushed out and both fists chambered at the hips",
        poses: &[
            ("Thigh L", [-35.0, 0.0, 35.0]),
            ("Shin L", [45.0, 0.0, 0.0]),
            ("Thigh R", [-35.0, 0.0, -35.0]),
            ("Shin R", [45.0, 0.0, 0.0]),
            ("Upper Arm L", [30.0, 0.0, 0.0]),
            ("Forearm L", [-110.0, 0.0, 0.0]),
            ("Upper Arm R", [30.0, 0.0, 0.0]),
            ("Forearm R", [-110.0, 0.0, 0.0]),
        ],
    },
    Stance {
        name: "Side Kick (Yoko Geri)",
        blurb: "Balance on one leg, the other kicking high out to the side, guard up",
        poses: &[
            ("Thigh L", [0.0, 0.0, 80.0]),
            ("Thigh R", [0.0, 0.0, -5.0]),
            ("Upper Arm L", [0.0, 0.0, 40.0]),
            ("Forearm L", [-30.0, 0.0, 0.0]),
            ("Upper Arm R", [-45.0, 0.0, -20.0]),
            ("Forearm R", [-100.0, 0.0, 0.0]),
        ],
    },
    Stance {
        name: "High Block / Punch (Age-uke)",
        blurb: "One arm overhead blocking, the other punching straight out: stresses shoulders and elbows",
        poses: &[
            ("Upper Arm L", [-150.0, 0.0, 15.0]),
            ("Forearm L", [-35.0, 0.0, 0.0]),
            ("Upper Arm R", [-90.0, 0.0, 0.0]),
            ("Forearm R", [0.0, 0.0, 0.0]),
            ("Thigh L", [-20.0, 0.0, 0.0]),
            ("Shin L", [15.0, 0.0, 0.0]),
        ],
    },
    Stance {
        name: "Crane Stance (Tsuru-ashi-dachi)",
        blurb: "One knee raised high, open hands up: the extreme hip, knee and shoulder angles",
        poses: &[
            ("Thigh L", [-95.0, 0.0, 0.0]),
            ("Shin L", [95.0, 0.0, 0.0]),
            ("Upper Arm L", [-40.0, 0.0, 60.0]),
            ("Forearm L", [-60.0, 0.0, 0.0]),
            ("Upper Arm R", [-40.0, 0.0, -60.0]),
            ("Forearm R", [-60.0, 0.0, 0.0]),
        ],
    },
];

fn matches(part: &str, key: &str) -> bool {
    let n = part.to_lowercase();
    let k = key.to_lowercase();
    if n.starts_with(&k) {
        return true;
    }
    // shins are "Lower Leg" pieces in the simple cut style
    k.starts_with("shin ") && n.starts_with(&k.replacen("shin ", "lower leg ", 1))
}

/// Put the figure in stance `idx` (every other part back to rest). Returns how many parts it moved.
pub fn apply(model: &mut Model, idx: usize) -> usize {
    let Some(st) = STANCES.get(idx) else { return 0 };
    let mut moved = 0;
    for p in model.parts.iter_mut() {
        p.pose = st.poses.iter().find(|(k, _)| matches(&p.name, k)).map(|(_, a)| *a).unwrap_or([0.0; 3]);
        if p.pose != [0.0; 3] {
            moved += 1;
        }
    }
    moved
}

/// Poses beyond what each limb's joint type allows: "Thigh L bends 95° (a Ball joint allows 35°)".
pub fn limit_warnings(model: &Model) -> Vec<String> {
    let axes = ["bends", "twists", "swings out"];
    let mut out = Vec::new();
    for p in model.parts.iter().filter(|p| p.pose != [0.0; 3]) {
        let kind = crate::engine::joints::kind_for(&p.name);
        let lim = kind.limits();
        for k in 0..3 {
            if p.pose[k].abs() > lim[k] + 0.5 {
                out.push(format!("{} {} {:.0}° (a {} allows {:.0}°)", p.name, axes[k], p.pose[k].abs(), kind.label(), lim[k]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stances_pose_the_named_limbs_and_reset() {
        let mut fig = test_figure();
        let moved = apply(&mut fig, 1);
        assert!(moved >= 6, "front stance moves the arms and legs ({moved})");
        assert_eq!(fig.parts.iter().find(|p| p.name == "Thigh L").map(|p| p.pose), Some([-55.0, 0.0, 0.0]));
        assert_eq!(apply(&mut fig, 0), 0, "neutral puts every part back to rest");
        assert!(fig.parts.iter().all(|p| p.pose == [0.0; 3]));
        assert!(matches("Lower Leg L", "Shin L") && !matches("Lower Leg R", "Shin L"));
    }
}
