//! Transform maths for joints and cut planes: selection items, Move / Rotate / Scale gizmo handles
//! (world or local space), pitch / yaw / roll, millimetre nudging, Left <-> Right mirroring and the
//! linked cut-and-joint rules. Pure functions (no UI) so they can be tested.

use crate::anatomy::Suggestion;
use crate::mesh::*;
use crate::render::View;
use eframe::egui::{Pos2, Vec2};
use serde::{Deserialize, Serialize};

/// What is selected in the viewport.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelItem {
    /// joint `i` (its pivot / socket)
    Joint(usize),
    /// the cut plane belonging to joint `i`
    Cut(usize),
    /// an extra cut plane from the pending cut list
    Manual(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space {
    World,
    Local,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    /// centre: free move in the screen plane
    Free,
    /// move along axis k of the gizmo frame
    Axis(usize),
    /// rotate about axis k
    Ring(usize),
    /// scale by dragging along axis k (scales the size uniformly)
    ScaleAxis(usize),
}

/// Position, orientation (joint direction + hinge spin) and size of a joint or cut plane.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ItemState {
    pub pos: V3,
    pub normal: V3,
    pub hinge_deg: f32,
    /// joint: diameter (mm); cut plane: reach radius (mm)
    pub size: f32,
}

/// What a pending cut plane is for, so the da Vinci torso / shoulder guard knows which anatomical
/// boundary it must obey.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum CutRole {
    /// A general cut the user placed (limb plan, custom cut…).
    #[default]
    General,
    /// A vertical / angled axillary-to-acromion arm-socket plane (never horizontal across the shoulders).
    ShoulderSocket,
    /// Explicit lower-ribcage / diaphragm Ab Crunch split (63–65%).
    Diaphragm,
    /// Explicit pelvic / beltline split (58–60%).
    Beltline,
}

/// A cut plane in the pending (not yet applied) cut list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CutPlane {
    pub name: String,
    pub point: V3,
    pub normal: V3,
    pub hinge_deg: f32,
    pub reach: f32,
    pub enabled: bool,
    /// Placed by the auto-splitter or a learned style (not drawn by hand): 'Clear All Auto-Placed Lines'.
    #[serde(default)]
    pub auto: bool,
    /// The da Vinci torso / shoulder role of this plane.
    #[serde(default)]
    pub role: CutRole,
}

/// A fingerprint of everything that changes a joint's hardware shape or place (position, direction,
/// hinge spin, size, depth, type): the live containment check re-runs only when it changes.
pub fn contain_key(s: &Suggestion) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in s.point.iter().chain(s.normal.iter()).chain([s.hinge_deg, s.diameter, s.effective_depth()].iter()) {
        v.to_bits().hash(&mut h);
    }
    (s.kind as u8).hash(&mut h);
    h.finish()
}

// ---------------------------------------------------------------- orientation helpers

fn base_x(n: V3) -> V3 {
    let n = normalize(n);
    let base = if dot(n, [1.0, 0.0, 0.0]).abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    normalize(sub(base, scale(n, dot(base, n))))
}

/// The hinge (pin) axis for a direction and spin; same rule as `Suggestion::hinge_axis`.
pub fn hinge_axis(n: V3, hinge_deg: f32) -> V3 {
    rotate_axis(base_x(n), normalize(n), hinge_deg.to_radians())
}

/// The spin (degrees) that turns the base axis of `n` onto `h` (h is projected onto the plane of n).
pub fn hinge_deg_from(n: V3, h: V3) -> f32 {
    let n = normalize(n);
    let h = normalize(sub(h, scale(n, dot(h, n))));
    let x = base_x(n);
    dot(cross(x, h), n).atan2(dot(x, h)).to_degrees()
}

/// Gizmo axes: world X/Y/Z, or local (hinge axis, side axis, joint direction).
pub fn frame(st: &ItemState, space: Space) -> [V3; 3] {
    match space {
        Space::World => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        Space::Local => {
            let n = normalize(st.normal);
            let h = hinge_axis(n, st.hinge_deg);
            [h, cross(n, h), n]
        }
    }
}

/// Pitch (tilt up/down), yaw (turn around the vertical) and roll (hinge spin), in degrees.
pub fn ypr(st: &ItemState) -> [f32; 3] {
    let n = normalize(st.normal);
    [n[1].clamp(-1.0, 1.0).asin().to_degrees(), n[0].atan2(n[2]).to_degrees(), st.hinge_deg]
}

pub fn from_ypr(st: &ItemState, pyr: [f32; 3]) -> ItemState {
    let (p, y) = (pyr[0].to_radians(), pyr[1].to_radians());
    ItemState { normal: [p.cos() * y.sin(), p.sin(), p.cos() * y.cos()], hinge_deg: wrap_deg(pyr[2]), ..*st }
}

pub fn wrap_deg(a: f32) -> f32 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// Rotate the whole item (direction and hinge axis) about `axis` through its position.
pub fn rotate_state(st: &ItemState, axis: V3, deg: f32) -> ItemState {
    let a = normalize(axis);
    let r = deg.to_radians();
    let n = normalize(rotate_axis(st.normal, a, r));
    let h = rotate_axis(hinge_axis(st.normal, st.hinge_deg), a, r);
    ItemState { normal: n, hinge_deg: hinge_deg_from(n, h), ..*st }
}

/// Round pitch / yaw / roll to the nearest multiple of `step` degrees (0 = reset to 0).
pub fn snap_rotation(st: &ItemState, step: f32) -> ItemState {
    let a = ypr(st);
    let s = |v: f32| if step <= 0.0 { 0.0 } else { (v / step).round() * step };
    from_ypr(st, [s(a[0]), s(a[1]), s(a[2])])
}

/// Move along world axis `k` by `mm` (nudging).
pub fn nudge(st: &ItemState, k: usize, mm: f32) -> ItemState {
    let mut p = st.pos;
    p[k] += mm;
    ItemState { pos: p, ..*st }
}

/// Mirror across the body's centre plane (X = 0): position, direction, hinge axis and size.
pub fn mirror_state(st: &ItemState) -> ItemState {
    let m = |v: V3| [-v[0], v[1], v[2]];
    let n = m(st.normal);
    let h = m(hinge_axis(st.normal, st.hinge_deg));
    ItemState { pos: m(st.pos), normal: n, hinge_deg: hinge_deg_from(n, h), size: st.size }
}

// ---------------------------------------------------------------- joints and their cut planes

pub fn joint_state(s: &Suggestion) -> ItemState {
    ItemState { pos: s.point, normal: s.normal, hinge_deg: s.hinge_deg, size: s.diameter }
}

pub fn set_joint_state(s: &mut Suggestion, st: ItemState) {
    // with Linked Cut-and-Joint Sync off, moving the joint leaves its cut plane where it is
    if !s.linked && s.cut_free.is_none() {
        s.cut_free = Some(s.cut_plane());
    }
    let turned = dot(normalize(s.normal), normalize(st.normal)) < 0.9998;
    s.point = st.pos;
    s.normal = normalize(st.normal);
    s.hinge_deg = wrap_deg(st.hinge_deg);
    s.diameter = st.size.clamp(1.0, 30.0);
    // a linked joint turned by hand turns its cut plane: remember that plane as set by hand, so the
    // red CUT button cuts along it (`cut_plane` still follows the joint while linked)
    if s.linked && turned {
        s.cut_free = Some(s.cut_plane());
    }
}

pub fn cut_state(s: &Suggestion) -> ItemState {
    let (p, n) = s.cut_plane();
    let reach = if s.cut_reach > 0.0 { s.cut_reach } else { (s.diameter * 1.7).max(5.0) };
    ItemState { pos: p, normal: n, hinge_deg: s.hinge_deg, size: reach }
}

/// Editing a joint's cut plane: when linked, the joint pivot moves and turns with it (sync);
/// otherwise only the cut plane moves and the socket stays where it is.
pub fn set_cut_state(s: &mut Suggestion, st: ItemState) {
    let old = cut_state(s);
    if s.linked {
        s.point = add(s.point, sub(st.pos, old.pos));
        s.normal = normalize(st.normal);
        s.hinge_deg = wrap_deg(st.hinge_deg);
        // mark the plane as set by hand (cut_plane() keeps following the joint while linked)
        s.cut_free = Some(s.cut_plane());
    } else {
        s.cut_free = Some((st.pos, normalize(st.normal)));
    }
    if (st.size - old.size).abs() > 1e-4 {
        s.cut_reach = st.size.clamp(1.0, 80.0);
    }
}

pub fn manual_state(c: &CutPlane) -> ItemState {
    ItemState { pos: c.point, normal: c.normal, hinge_deg: c.hinge_deg, size: c.reach }
}

pub fn set_manual_state(c: &mut CutPlane, st: ItemState) {
    c.point = st.pos;
    c.normal = normalize(st.normal);
    c.hinge_deg = wrap_deg(st.hinge_deg);
    c.reach = st.size.clamp(1.0, 80.0);
}

/// Copy a joint (position, angle, size, range, cut placement) onto its mirror-image partner.
pub fn mirror_joint(from: &Suggestion, to: &mut Suggestion) {
    set_joint_state(to, mirror_state(&joint_state(from)));
    to.kind = from.kind;
    to.template = from.template.clone();
    to.template_exact = from.template_exact;
    // a reflection turns a +angle bend about the mirrored axis into a -angle one
    to.rom = [-from.rom[1], -from.rom[0]];
    // twist / side swing turn the other way on the mirror side; hip spread is already measured outward
    to.rom2 = if from.kind == crate::settings::JointKind::TBar { from.rom2 } else { [-from.rom2[1], -from.rom2[0]] };
    to.cut_offset = from.cut_offset;
    to.cut_reach = from.cut_reach;
    to.pin_source = from.pin_source;
    to.garment_depth = from.garment_depth;
    to.garment_core = from.garment_core;
    to.garment_on_child = from.garment_on_child;
    to.linked = from.linked;
    to.cut_free = from.cut_free.map(|(p, n)| ([-p[0], p[1], p[2]], [-n[0], n[1], n[2]]));
    to.locked = true;
    to.source = "hand-placed";
}

// ---------------------------------------------------------------- gizmo handles (screen space)

/// Every handle of the gizmo as screen polylines: arrows / scale lines are [centre, tip],
/// rings are closed loops, the free handle is the centre point.
pub fn handles(st: &ItemState, space: Space, mode: Mode, view: &View, len: f32) -> Vec<(Handle, Vec<Pos2>)> {
    let mut out = Vec::new();
    let Some((c, _)) = view.project(st.pos) else { return out };
    out.push((Handle::Free, vec![c]));
    let axes = frame(st, space);
    for (k, a) in axes.iter().enumerate() {
        match mode {
            Mode::Move | Mode::Scale => {
                if let Some((tip, _)) = view.project(add(st.pos, scale(*a, len))) {
                    out.push((if mode == Mode::Move { Handle::Axis(k) } else { Handle::ScaleAxis(k) }, vec![c, tip]));
                }
            }
            Mode::Rotate => {
                let u = axes[(k + 1) % 3];
                let v = axes[(k + 2) % 3];
                let ring: Vec<Pos2> = (0..=48)
                    .filter_map(|i| {
                        let t = i as f32 / 48.0 * std::f32::consts::TAU;
                        view.project(add(st.pos, add(scale(u, t.cos() * len * 0.8), scale(v, t.sin() * len * 0.8)))).map(|p| p.0)
                    })
                    .collect();
                if ring.len() > 40 {
                    out.push((Handle::Ring(k), ring));
                }
            }
        }
    }
    out
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() < 1e-6 { 0.0 } else { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) };
    (a + ab * t - p).length()
}

/// Which handle is under the pointer (tips and rings first, the centre last).
pub fn hit(handles: &[(Handle, Vec<Pos2>)], p: Pos2) -> Option<Handle> {
    let mut best: Option<(Handle, f32)> = None;
    for (h, pts) in handles {
        let d = match h {
            // the centre dot wins close to the middle (an axis pointing at the camera collapses onto it)
            Handle::Free => ((pts[0] - p).length() - 5.0).max(0.0),
            Handle::Axis(_) | Handle::ScaleAxis(_) => {
                if (pts[1] - pts[0]).length() < 12.0 || (p - pts[0]).length() < 8.0 {
                    f32::MAX
                } else {
                    let tip = (pts[1] - p).length() - 4.0;
                    tip.min(seg_dist(p, pts[0], pts[1]) + 2.0).max(0.1)
                }
            }
            Handle::Ring(_) => pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min),
        };
        if d < 9.0 && best.map(|b| d < b.1).unwrap_or(true) {
            best = Some((*h, d));
        }
    }
    best.map(|b| b.0)
}

/// Signed screen angle (degrees) swept around `centre` going from `prev` to `cur`.
pub fn ring_angle_delta(centre: Pos2, prev: Pos2, cur: Pos2) -> f32 {
    let a1 = (prev.y - centre.y).atan2(prev.x - centre.x);
    let a2 = (cur.y - centre.y).atan2(cur.x - centre.x);
    wrap_deg((a2 - a1).to_degrees())
}

/// Move a point along a world axis so it follows a screen drag `d` (pixels).
pub fn drag_along_axis(view: &View, p: V3, axis: V3, d: Vec2) -> V3 {
    let (Some((a, _)), Some((b, _))) = (view.project(p), view.project(add(p, axis))) else { return p };
    let s = b - a;
    let l2 = s.length_sq();
    if l2 < 1e-4 {
        return p;
    }
    add(p, scale(axis, d.dot(s) / l2))
}

/// Apply one frame of dragging `handle` by `d` pixels (pointer now at `cur`).
pub fn drag(st: &ItemState, handle: Handle, space: Space, view: &View, d: Vec2, cur: Pos2) -> ItemState {
    let axes = frame(st, space);
    match handle {
        Handle::Free => {
            let depth = dot(sub(st.pos, view.eye), view.fwd).max(1.0);
            let k = depth / view.focal;
            ItemState { pos: add(st.pos, add(scale(view.right, d.x * k), scale(view.up, -d.y * k))), ..*st }
        }
        Handle::Axis(k) => ItemState { pos: drag_along_axis(view, st.pos, axes[k], d), ..*st },
        Handle::Ring(k) => {
            let Some((c, _)) = view.project(st.pos) else { return *st };
            let da = ring_angle_delta(c, cur - d, cur);
            // screen angles turn clockwise; a right-handed turn looks anticlockwise when the axis faces us
            let toward = dot(axes[k], sub(view.eye, st.pos)) > 0.0;
            rotate_state(st, axes[k], if toward { -da } else { da })
        }
        Handle::ScaleAxis(k) => {
            let (Some((a, _)), Some((b, _))) = (view.project(st.pos), view.project(add(st.pos, axes[k]))) else { return *st };
            let dir = b - a;
            let along = if dir.length() > 1e-3 { d.dot(dir.normalized()) } else { d.x };
            ItemState { size: (st.size * (1.0 + along / 120.0)).max(0.5), ..*st }
        }
    }
}

// ---------------------------------------------------------------- occlusion (depth test)

/// Is `p` hidden behind the model when seen from the eye? (used to draw hidden parts as X-ray ghosts)
pub fn occluded(model: &Model, eye: V3, p: V3) -> bool {
    let to = sub(p, eye);
    let dist = length(to);
    if dist < 1e-3 {
        return false;
    }
    match raycast(model, eye, scale(to, 1.0 / dist)) {
        Some((_, hit)) => length(sub(hit, eye)) < dist - 0.05,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anatomy::Region;

    fn st() -> ItemState {
        ItemState { pos: [22.0, 84.0, 0.0], normal: normalize([0.2, -1.0, 0.1]), hinge_deg: 20.0, size: 5.0 }
    }

    fn close(a: V3, b: V3, tol: f32) -> bool {
        length(sub(a, b)) < tol
    }

    #[test]
    fn pitch_yaw_roll_round_trip() {
        let s = st();
        let back = from_ypr(&s, ypr(&s));
        assert!(close(back.normal, s.normal, 1e-4) && (back.hinge_deg - s.hinge_deg).abs() < 1e-3);
        let snapped = snap_rotation(&s, 15.0);
        for a in ypr(&snapped) {
            assert!((a / 15.0 - (a / 15.0).round()).abs() < 1e-3, "{a}");
        }
        let zero = snap_rotation(&s, 0.0);
        assert!(close(zero.normal, [0.0, 0.0, 1.0], 1e-5) && zero.hinge_deg.abs() < 1e-5);
    }

    #[test]
    fn rotating_turns_direction_and_hinge_together() {
        let s = ItemState { pos: [0.0; 3], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, size: 5.0 };
        let h0 = hinge_axis(s.normal, s.hinge_deg);
        let r = rotate_state(&s, [0.0, 0.0, 1.0], 90.0);
        assert!(close(r.normal, [1.0, 0.0, 0.0], 1e-5), "{:?}", r.normal);
        let h1 = hinge_axis(r.normal, r.hinge_deg);
        assert!(close(h1, rotate_axis(h0, [0.0, 0.0, 1.0], 90f32.to_radians()), 1e-4), "{h1:?}");
        // a full turn comes back
        let full = rotate_state(&rotate_state(&r, [0.0, 0.0, 1.0], 180.0), [0.0, 0.0, 1.0], 90.0);
        assert!(close(full.normal, s.normal, 1e-4));
    }

    #[test]
    fn nudges_are_exact() {
        let s = st();
        let n1 = nudge(&s, 0, 0.05);
        let n2 = nudge(&nudge(&n1, 1, 0.1), 2, -0.5);
        assert!((n1.pos[0] - 22.05).abs() < 1e-5);
        assert!((n2.pos[1] - 84.1).abs() < 1e-5 && (n2.pos[2] + 0.5).abs() < 1e-5);
    }

    #[test]
    fn mirror_left_right() {
        let s = st();
        let m = mirror_state(&s);
        assert!(close(m.pos, [-22.0, 84.0, 0.0], 1e-5));
        assert!(close(m.normal, [-s.normal[0], s.normal[1], s.normal[2]], 1e-5));
        let h = hinge_axis(s.normal, s.hinge_deg);
        assert!(close(hinge_axis(m.normal, m.hinge_deg), [-h[0], h[1], h[2]], 1e-4));
        let mm = mirror_state(&m);
        assert!(close(mm.pos, s.pos, 1e-5) && close(mm.normal, s.normal, 1e-5) && (mm.hinge_deg - s.hinge_deg).abs() < 1e-3);
        // whole joints, including size and range of motion
        let mut left = Suggestion::new(Region::Elbow, 1, s.pos, s.normal, 5.5, "test");
        left.rom = [-140.0, 5.0];
        left.cut_offset = 1.5;
        let mut right = Suggestion::new(Region::Elbow, -1, [-20.0, 80.0, 1.0], [0.0, -1.0, 0.0], 4.0, "test");
        mirror_joint(&left, &mut right);
        assert!(close(right.point, [-22.0, 84.0, 0.0], 1e-5) && (right.diameter - 5.5).abs() < 1e-5);
        assert_eq!(right.rom, [-5.0, 140.0]);
        assert!((right.cut_offset - 1.5).abs() < 1e-6 && right.locked);
    }

    #[test]
    fn linked_cut_moves_the_pivot_unlinked_does_not() {
        let mut s = Suggestion::new(Region::Knee, 1, [6.5, 38.0, 0.0], [0.0, -1.0, 0.0], 5.0, "test");
        let mut c = cut_state(&s);
        c.pos[1] -= 0.5;
        set_cut_state(&mut s, c);
        assert!(close(s.point, [6.5, 37.5, 0.0], 1e-5), "linked: pivot follows the cut");
        s.linked = false;
        let mut c = cut_state(&s);
        c.pos[1] -= 1.0;
        set_cut_state(&mut s, c);
        assert!(close(s.point, [6.5, 37.5, 0.0], 1e-5), "unlinked: pivot stays");
        assert!(close(s.cut_plane().0, [6.5, 36.5, 0.0], 1e-5));
        // moving the joint now leaves the independent cut where it is
        let mut j = joint_state(&s);
        j.pos[1] += 2.0;
        set_joint_state(&mut s, j);
        assert!(close(s.cut_plane().0, [6.5, 36.5, 0.0], 1e-5) && close(s.point, [6.5, 39.5, 0.0], 1e-5));
    }

    #[test]
    fn gizmo_handles_hit_and_drag() {
        let cam = crate::render::Camera { yaw: 0.0, pitch: 0.0, distance: 120.0, target: [0.0, 84.0, 0.0], fov_deg: 38.0 };
        let view = cam.view(eframe::egui::Rect::from_min_size(eframe::egui::pos2(0.0, 0.0), eframe::egui::vec2(800.0, 600.0)));
        let s = ItemState { pos: [0.0, 84.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, size: 5.0 };
        let hs = handles(&s, Space::World, Mode::Move, &view, 12.0);
        let x_tip = hs.iter().find(|h| h.0 == Handle::Axis(0)).unwrap().1[1];
        assert_eq!(hit(&hs, x_tip), Some(Handle::Axis(0)));
        let centre = hs[0].1[0];
        assert_eq!(hit(&hs, centre + eframe::egui::vec2(1.0, 1.0)), Some(Handle::Free));
        // dragging the X arrow 40 px right moves only along X
        let moved = drag(&s, Handle::Axis(0), Space::World, &view, eframe::egui::vec2(40.0, 0.0), x_tip + eframe::egui::vec2(40.0, 0.0));
        assert!(moved.pos[0] > 0.5 && (moved.pos[1] - 84.0).abs() < 1e-4 && moved.pos[2].abs() < 1e-4);
        // rotate mode: rings exist and a quarter-turn drag around the Z ring (facing the camera) turns the joint ~90 deg
        let rs = handles(&s, Space::World, Mode::Rotate, &view, 12.0);
        let ring_z = &rs.iter().find(|h| h.0 == Handle::Ring(2)).unwrap().1;
        // (ring points at 0/90/180/270 degrees are where rings cross, so grab it at 45 degrees)
        assert_eq!(hit(&rs, ring_z[6]), Some(Handle::Ring(2)));
        let mut cur = s;
        let mut prev = ring_z[6];
        for p in ring_z.iter().take(19).skip(7) {
            cur = drag(&cur, Handle::Ring(2), Space::World, &view, *p - prev, *p);
            prev = *p;
        }
        let turned = dot(cur.normal, s.normal).clamp(-1.0, 1.0).acos().to_degrees();
        assert!((turned - 90.0).abs() < 3.0, "turned {turned}");
        // scale mode grows the size when dragged outward
        let ss = handles(&s, Space::World, Mode::Scale, &view, 12.0);
        let tip = ss.iter().find(|h| h.0 == Handle::ScaleAxis(0)).unwrap().1[1];
        let big = drag(&s, Handle::ScaleAxis(0), Space::World, &view, eframe::egui::vec2(30.0, 0.0), tip);
        assert!(big.size > s.size);
        // local space follows the joint's own axes
        let tilted = ItemState { normal: normalize([1.0, -1.0, 0.0]), ..s };
        let f = frame(&tilted, Space::Local);
        assert!(close(f[2], tilted.normal, 1e-5) && dot(f[0], f[2]).abs() < 1e-5);
    }

    #[test]
    fn occlusion_sees_inside_limbs() {
        let limb = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 4.0, 4.0, 32);
        let model = Model { name: "t".into(), parts: vec![limb] };
        let eye = [0.0, 20.0, 100.0];
        assert!(occluded(&model, eye, [0.0, 20.0, 0.0]), "a joint inside the limb is hidden");
        assert!(!occluded(&model, eye, [0.0, 20.0, 10.0]), "in front of the limb it's visible");
    }
}
