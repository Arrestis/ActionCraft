//! Skeletal knowledge base: where the bones under the flesh put each joint, measured on *this* figure.
//!
//! Joint positions change from model to model (long-armed heroes, chunky toys, stylized creatures), so
//! the wrist is not a fixed share of the height. Like an écorché / skeleton reference figure, the
//! engine reads the figure's own arm and works out where the radiocarpal (wrist) joint is from three
//! independent clues, then takes their consensus:
//!
//!  1. **Forearm bone ratio**: the radius is ~0.78 of the humerus (brachial index 0.74–0.80), measured
//!     from this figure's own shoulder → elbow length.
//!  2. **Hand length**: the hand (wrist crease to fingertip) is ~24.5% of the shoulder → fingertip reach
//!     (0.108 / 0.44 of stature), taken from this figure's own fingertip.
//!  3. **Shape**: the wrist is where the round forearm narrows (styloid processes) just before the
//!     cross-section flattens and widens into the palm, measured on the mesh.
//!
//! Segment lengths (fractions of standing height, after Drillis & Contini, adult): upper arm 0.186,
//! forearm 0.146, hand 0.108, thigh 0.245, shank 0.246, ankle height 0.039, foot length 0.152.
//! Re-exported from `anatomy`.

use crate::autoseg::{local_patch, section_at};
use crate::mesh::*;

/// One entry of the skeletal table.
pub struct Bone {
    pub name: &'static str,
    /// Length as a share of standing height.
    pub of_height: f32,
    pub note: &'static str,
}

pub const BONES: [Bone; 7] = [
    Bone { name: "Upper arm (humerus)", of_height: 0.186, note: "shoulder (acromion) to elbow" },
    Bone { name: "Forearm (radius / ulna)", of_height: 0.146, note: "elbow to wrist (radiocarpal joint)" },
    Bone { name: "Hand", of_height: 0.108, note: "wrist crease to fingertip" },
    Bone { name: "Thigh (femur)", of_height: 0.245, note: "hip to knee" },
    Bone { name: "Shank (tibia)", of_height: 0.246, note: "knee to ankle" },
    Bone { name: "Ankle height", of_height: 0.039, note: "malleoli above the sole" },
    Bone { name: "Foot length", of_height: 0.152, note: "heel to toe" },
];

/// Forearm / upper arm (brachial index): 0.78, normal range 0.74–0.80.
pub const BRACHIAL_INDEX: f32 = 0.78;
/// Hand as a share of the shoulder → fingertip reach.
pub const HAND_OF_REACH: f32 = 0.245;
/// Elbow along the shoulder → wrist span: humerus / (humerus + forearm) = 1 / (1 + 0.78) ≈ 0.56.
pub const ELBOW_OF_ARM: f32 = 1.0 / (1.0 + BRACHIAL_INDEX);

/// How the wrist of one arm was found.
#[derive(Clone, Debug)]
pub struct WristEstimate {
    /// Distance from the shoulder along the arm axis to the wrist joint (mm).
    pub at: f32,
    /// (clue, distance from the shoulder) for each clue that could be measured.
    pub clues: Vec<(&'static str, f32)>,
    pub axis: V3,
    pub shoulder: V3,
}

/// Find this figure's wrist on one arm: `shoulder`, `elbow` and `tip` (fingertip) in model space.
pub fn find_wrist(model: &Model, shoulder: V3, elbow: Option<V3>, tip: V3) -> Option<WristEstimate> {
    let axis = normalize(sub(tip, shoulder));
    let reach = length(sub(tip, shoulder));
    if reach < 1e-3 {
        return None;
    }
    let mut clues: Vec<(&'static str, f32, f32)> = Vec::new(); // (clue, distance, weight)
    // 1. bone ratio from this figure's own upper arm
    if let Some(e) = elbow {
        let upper = dot(sub(e, shoulder), axis);
        if upper > 0.15 * reach && upper < 0.75 * reach {
            clues.push(("forearm bone ratio", upper * (1.0 + BRACHIAL_INDEX), 1.0));
        }
    }
    // 2. hand length from this figure's own fingertip
    clues.push(("hand length", reach * (1.0 - HAND_OF_REACH), 1.0));
    // 3. shape: the forearm's narrowest round section, just before it flattens into the palm
    let lo_t = clues.iter().map(|c| c.1).fold(f32::MAX, f32::min) - 0.10 * reach;
    let hi_t = clues.iter().map(|c| c.1).fold(f32::MIN, f32::max) + 0.06 * reach;
    let mid = add(shoulder, scale(axis, 0.5 * (lo_t + hi_t)));
    if let Some(ti) = crate::scan_ui::find_target(model, mid, 0.05 * reach) {
        let patch = local_patch(&model.parts[ti], mid, 0.4 * reach);
        let mut prof: Vec<(f32, f32, f32)> = Vec::new(); // (distance, area, flatness)
        let steps = 24;
        for k in 0..=steps {
            let t = lo_t + (hi_t - lo_t) * k as f32 / steps as f32;
            let p = add(shoulder, scale(axis, t));
            if let Some((area, c, l)) = section_at(&patch, p, axis) {
                // flatness: widest over narrowest span of the outline (a palm is flat, a forearm round)
                let u = perpendicular(axis);
                let v = cross(axis, u);
                let mut best = (f32::MAX, 0.0f32);
                for a in 0..12 {
                    let ang = std::f32::consts::PI * a as f32 / 12.0;
                    let d = add(scale(u, ang.cos()), scale(v, ang.sin()));
                    let (mn, mx) = l.iter().map(|q| dot(sub(*q, c), d)).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
                    let wdt = mx - mn;
                    best = (best.0.min(wdt), best.1.max(wdt));
                }
                prof.push((t, area, best.1 / best.0.max(1e-3)));
            }
        }
        if prof.len() >= 5 {
            // where the palm starts: the first place (going out) that stays flat
            let palm = prof.windows(2).find(|w| w[0].2 > 1.45 && w[1].2 > 1.45).map(|w| w[0].0);
            let limit = palm.unwrap_or(hi_t);
            // the narrowest round section before it
            if let Some(&(t, _, _)) = prof.iter().filter(|x| x.0 <= limit && x.2 < 1.6).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)) {
                // the figure's own geometry counts most when the palm clearly shows where the hand starts
                clues.push(("forearm-to-palm shape", t, if palm.is_some() { 3.0 } else { 1.5 }));
            }
        }
    }
    // consensus: weighted mean, dropping a clue that disagrees badly with the others
    let mean = |c: &[(&'static str, f32, f32)]| c.iter().map(|x| x.1 * x.2).sum::<f32>() / c.iter().map(|x| x.2).sum::<f32>().max(1e-6);
    let mut used = clues.clone();
    if used.len() >= 3 {
        let m = mean(&used);
        if let Some((i, _)) = used.iter().enumerate().max_by(|a, b| (a.1 .1 - m).abs().partial_cmp(&(b.1 .1 - m).abs()).unwrap()) {
            if (used[i].1 - m).abs() > 0.08 * reach {
                used.remove(i);
            }
        }
    }
    let at = mean(&used).clamp(0.5 * reach, 0.92 * reach);
    Some(WristEstimate { at, clues: clues.iter().map(|c| (c.0, c.1)).collect(), axis, shoulder })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight arm: upper arm, forearm, then a flat palm and fingers.
    fn arm(upper: f32, fore: f32, hand: f32) -> (Model, V3, V3, V3) {
        let mut p = make_cylinder([0.0, 100.0, 0.0], [0.0, 100.0 - upper, 0.0], 4.5, 3.8, 32);
        p.append(&make_cylinder([0.0, 100.0 - upper, 0.0], [0.0, 100.0 - upper - fore, 0.0], 3.8, 2.6, 32));
        // the palm: a flat box, wide one way and thin the other
        p.append(&make_box([0.0, 100.0 - upper - fore - hand * 0.5, 0.0], [7.0, hand, 2.6]));
        let tip = [0.0, 100.0 - upper - fore - hand, 0.0];
        (Model { name: "arm".into(), parts: vec![p] }, [0.0, 100.0, 0.0], [0.0, 100.0 - upper, 0.0], tip)
    }

    #[test]
    fn the_wrist_follows_each_figures_own_bones() {
        // a normal arm and a long-forearm, short-hand stylized arm put the wrist in different places
        for (upper, fore, hand) in [(26.0f32, 20.0, 15.0), (22.0, 28.0, 10.0)] {
            let (m, sh, el, tip) = arm(upper, fore, hand);
            let w = find_wrist(&m, sh, Some(el), tip).expect("wrist");
            let truth = upper + fore;
            println!("{upper}/{fore}/{hand}: wrist at {:.1} mm (true {truth}) from {:?}", w.at, w.clues);
            assert!((w.at - truth).abs() < 0.12 * (upper + fore + hand), "{upper}/{fore}/{hand}: {:.1} vs {truth} ({:?})", w.at, w.clues);
            assert!(w.clues.iter().any(|c| c.0 == "forearm-to-palm shape"), "{:?}", w.clues);
        }
        assert!((ELBOW_OF_ARM - 0.562).abs() < 0.01);
        assert_eq!(BONES.len(), 7);
    }
}
