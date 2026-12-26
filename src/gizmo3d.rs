//! One 3D transform gizmo for everything in ActionCraft: **Move** (three axis arrows and a free
//! centre handle that slides on the screen plane), **Rotate** (three rings) and **Scale** (a centre
//! box for uniform size, axis boxes for one direction). World or local axes, `W` / `E` / `R` to pick
//! the tool and `L` for local / world when the pointer is over the view, Shift for fine (0.1x)
//! moves, Ctrl to snap rotation to 15°.
//!
//! The gizmo never edits anything itself: each frame it hands back the small change the drag made
//! (a move, a rotation about an axis through the centre, or scale factors), and the caller applies
//! it to a joint, a cut plane or a part. Drags are anchored at pointer-down and measured from frame
//! to frame on a fixed line, plane or ring, so nothing ever jumps to the cursor.

use crate::mesh::*;
use crate::render::View;
use eframe::egui::{self, Color32, Pos2, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GMode {
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GHandle {
    Free,
    Axis(usize),
    Ring(usize),
    Uniform,
    ScaleAxis(usize),
}

/// What a target allows.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub rotate: bool,
    pub scale: bool,
    /// scale along one axis (parts) rather than only uniformly (joints)
    pub scale_axes: bool,
}

impl Caps {
    pub const ALL: Caps = Caps { rotate: true, scale: true, scale_axes: true };
    pub const JOINT: Caps = Caps { rotate: true, scale: true, scale_axes: false };
    pub const PLANE: Caps = Caps { rotate: true, scale: false, scale_axes: false };
}

/// One frame's change from a drag.
#[derive(Clone, Copy, Debug)]
pub enum Delta {
    None,
    Move(V3),
    Rotate { axis: V3, angle: f32, center: V3 },
    Scale { f: [f32; 3], axes: [V3; 3], center: V3 },
}

struct Drag {
    h: GHandle,
    center: V3,
    axes: [V3; 3],
    last_s: f32,
    last_p: V3,
    last_v: V3,
    acc: f32,
    applied: f32,
    last_r: f32,
}

pub struct Gizmo {
    pub mode: GMode,
    pub local: bool,
    pub hot: Option<GHandle>,
    drag: Option<Drag>,
}

impl Default for Gizmo {
    fn default() -> Self {
        Gizmo { mode: GMode::Move, local: false, hot: None, drag: None }
    }
}

const WORLD: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn axis_color(k: usize) -> Color32 {
    [Color32::from_rgb(235, 80, 80), Color32::from_rgb(90, 210, 110), Color32::from_rgb(90, 140, 245)][k]
}

fn ray_plane(o: V3, d: V3, p: V3, n: V3) -> Option<V3> {
    let den = dot(d, n);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = dot(sub(p, o), n) / den;
    (t > 0.0).then(|| add(o, scale(d, t)))
}

/// Closest point on the line `p + u s` to the ray `o + d t`: the line parameter s.
fn line_param(p: V3, u: V3, o: V3, d: V3) -> Option<f32> {
    let w0 = sub(p, o);
    let b = dot(u, d);
    let denom = 1.0 - b * b;
    if denom < 1e-5 {
        return None;
    }
    Some((b * dot(d, w0) - dot(u, w0)) / denom)
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

impl Gizmo {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Size of the gizmo in mm at `c` (constant on screen).
    pub fn size_mm(view: &View, c: V3) -> f32 {
        72.0 * dot(sub(c, view.eye), view.fwd).max(1.0) / view.focal
    }

    fn axes(&self, local: [V3; 3]) -> [V3; 3] {
        if self.local {
            local
        } else {
            WORLD
        }
    }

    fn ring_points(view: &View, c: V3, n: V3, r: f32) -> Vec<Pos2> {
        let u = perpendicular(n);
        let v = cross(n, u);
        (0..=48)
            .filter_map(|k| {
                let t = k as f32 / 48.0 * std::f32::consts::TAU;
                view.project(add(c, add(scale(u, t.cos() * r), scale(v, t.sin() * r)))).map(|q| q.0)
            })
            .collect()
    }

    fn pick(&self, view: &View, pos: Pos2, c: V3, axes: [V3; 3], caps: Caps) -> Option<GHandle> {
        let (cs, _) = view.project(c)?;
        let len = Self::size_mm(view, c);
        match self.mode {
            GMode::Move => {
                if (pos - cs).length() < 10.0 {
                    return Some(GHandle::Free);
                }
                let mut best: Option<(f32, GHandle)> = None;
                for (k, a) in axes.iter().enumerate() {
                    if let Some((e, _)) = view.project(add(c, scale(*a, len))) {
                        let d = seg_dist(pos, cs + (e - cs) * 0.18, e + (e - cs) * 0.08);
                        if d < 8.0 && best.map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, GHandle::Axis(k)));
                        }
                    }
                }
                best.map(|b| b.1)
            }
            GMode::Rotate if caps.rotate => {
                let mut best: Option<(f32, GHandle)> = None;
                for (k, a) in axes.iter().enumerate() {
                    let pts = Self::ring_points(view, c, *a, len * 0.85);
                    let d = pts.windows(2).map(|w| seg_dist(pos, w[0], w[1])).fold(f32::MAX, f32::min);
                    if d < 7.0 && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, GHandle::Ring(k)));
                    }
                }
                best.map(|b| b.1)
            }
            GMode::Scale if caps.scale => {
                if (pos - cs).length() < 11.0 {
                    return Some(GHandle::Uniform);
                }
                for (k, a) in axes.iter().enumerate() {
                    if let Some((e, _)) = view.project(add(c, scale(*a, len))) {
                        if (pos - e).length() < 10.0 || seg_dist(pos, cs + (e - cs) * 0.25, e) < 6.0 {
                            return Some(if caps.scale_axes { GHandle::ScaleAxis(k) } else { GHandle::Uniform });
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Keys over the view: W move, E rotate, R scale, L local / world.
    pub fn keys(&mut self, ui: &egui::Ui, hovered: bool, caps: Caps) {
        if !hovered || ui.ctx().wants_keyboard_input() {
            return;
        }
        let (w, e, r, l) = ui.input(|i| (i.key_pressed(egui::Key::W), i.key_pressed(egui::Key::E), i.key_pressed(egui::Key::R), i.key_pressed(egui::Key::L)));
        if w {
            self.mode = GMode::Move;
        }
        if e && caps.rotate {
            self.mode = GMode::Rotate;
        }
        if r && caps.scale {
            self.mode = GMode::Scale;
        }
        if l {
            self.local = !self.local;
        }
        if (self.mode == GMode::Rotate && !caps.rotate) || (self.mode == GMode::Scale && !caps.scale) {
            self.mode = GMode::Move;
        }
    }

    /// The pointer over a view with a target at `c`: returns (pointer belongs to the gizmo, change).
    pub fn input(&mut self, ui: &egui::Ui, resp: &egui::Response, view: &View, c: V3, local: [V3; 3], caps: Caps) -> (bool, Delta) {
        self.keys(ui, resp.hovered(), caps);
        let axes = self.axes(local);
        let (shift, ctrl, down, origin) = ui.input(|i| (i.modifiers.shift, i.modifiers.command, i.pointer.primary_down(), i.pointer.press_origin()));
        let pointer = resp.hover_pos().or(resp.interact_pointer_pos());
        if self.drag.is_none() {
            self.hot = pointer.and_then(|p| self.pick(view, p, c, axes, caps));
        }
        if self.drag.is_none() && resp.drag_started_by(egui::PointerButton::Primary) {
            if let (Some(o), Some(h)) = (origin, origin.and_then(|o| self.pick(view, o, c, axes, caps))) {
                let (ro, rd) = view.ray(o);
                let mut d = Drag { h, center: c, axes, last_s: 0.0, last_p: c, last_v: [1.0, 0.0, 0.0], acc: 0.0, applied: 0.0, last_r: 1.0 };
                match h {
                    GHandle::Free => d.last_p = ray_plane(ro, rd, c, scale(view.fwd, -1.0)).unwrap_or(c),
                    GHandle::Axis(k) => d.last_s = line_param(c, axes[k], ro, rd).unwrap_or(0.0),
                    GHandle::Ring(k) => d.last_v = ray_plane(ro, rd, c, axes[k]).map(|h| normalize(sub(h, c))).unwrap_or(perpendicular(axes[k])),
                    GHandle::Uniform | GHandle::ScaleAxis(_) => d.last_r = view.project(c).map(|(cs, _)| (o - cs).length()).unwrap_or(1.0).max(4.0),
                }
                self.drag = Some(d);
                self.hot = Some(h);
            }
        }
        let mut delta = Delta::None;
        if let Some(d) = self.drag.as_mut() {
            if !down {
                self.drag = None;
            } else if let Some(pos) = pointer {
                let (ro, rd) = view.ray(pos);
                let fine = if shift { 0.1 } else { 1.0 };
                match d.h {
                    GHandle::Free => {
                        if let Some(p) = ray_plane(ro, rd, d.center, scale(view.fwd, -1.0)) {
                            delta = Delta::Move(scale(sub(p, d.last_p), fine));
                            d.last_p = p;
                        }
                    }
                    GHandle::Axis(k) => {
                        if let Some(s) = line_param(d.center, d.axes[k], ro, rd) {
                            delta = Delta::Move(scale(d.axes[k], (s - d.last_s) * fine));
                            d.last_s = s;
                        }
                    }
                    GHandle::Ring(k) => {
                        let n = d.axes[k];
                        if let Some(h) = ray_plane(ro, rd, d.center, n) {
                            let v = normalize(sub(h, d.center));
                            let a = dot(cross(d.last_v, v), n).atan2(dot(d.last_v, v)) * fine;
                            d.last_v = v;
                            d.acc += a;
                            let target = if ctrl { (d.acc / 15f32.to_radians()).round() * 15f32.to_radians() } else { d.acc };
                            let step = target - d.applied;
                            d.applied = target;
                            if step.abs() > 1e-6 {
                                delta = Delta::Rotate { axis: n, angle: step, center: c };
                            }
                        }
                    }
                    GHandle::Uniform | GHandle::ScaleAxis(_) => {
                        if let Some((cs, _)) = view.project(c) {
                            let r = (pos - cs).length().max(2.0);
                            let raw = (r / d.last_r).clamp(0.5, 2.0);
                            d.last_r = r;
                            let f = 1.0 + (raw - 1.0) * fine;
                            let fs = match d.h {
                                GHandle::ScaleAxis(k) => {
                                    let mut v = [1.0; 3];
                                    v[k] = f;
                                    v
                                }
                                _ => [f; 3],
                            };
                            if (f - 1.0).abs() > 1e-5 {
                                delta = Delta::Scale { f: fs, axes: d.axes, center: c };
                            }
                        }
                    }
                }
            }
        }
        (self.drag.is_some() || self.hot.is_some(), delta)
    }

    /// Draw the handles for the current tool.
    pub fn draw(&self, painter: &egui::Painter, view: &View, c: V3, local: [V3; 3], caps: Caps) {
        let axes = self.drag.as_ref().map(|d| d.axes).unwrap_or_else(|| self.axes(local));
        let Some((cs, _)) = view.project(c) else { return };
        let len = Self::size_mm(view, c);
        let active = self.drag.as_ref().map(|d| d.h).or(self.hot);
        let hl = |h: GHandle, col: Color32| if active == Some(h) { (Color32::WHITE, 3.4f32) } else { (col, 2.2f32) };
        match self.mode {
            GMode::Move => {
                for (k, a) in axes.iter().enumerate() {
                    if let Some((e, _)) = view.project(add(c, scale(*a, len))) {
                        let (col, w) = hl(GHandle::Axis(k), axis_color(k));
                        painter.line_segment([cs, e], Stroke::new(w, col));
                        let dir = (e - cs).normalized();
                        let side = egui::vec2(-dir.y, dir.x) * 5.0;
                        painter.add(egui::Shape::convex_polygon(vec![e + dir * 10.0, e + side, e - side], col, Stroke::NONE));
                    }
                }
                let (col, w) = hl(GHandle::Free, Color32::from_gray(235));
                painter.circle_stroke(cs, 8.0, Stroke::new(w, col));
            }
            GMode::Rotate if caps.rotate => {
                painter.circle_stroke(cs, 3.0, Stroke::new(1.5_f32, Color32::from_gray(220)));
                for (k, a) in axes.iter().enumerate() {
                    let (col, w) = hl(GHandle::Ring(k), axis_color(k));
                    painter.add(egui::Shape::line(Self::ring_points(view, c, *a, len * 0.85), Stroke::new(w, col)));
                }
            }
            GMode::Scale if caps.scale => {
                for (k, a) in axes.iter().enumerate() {
                    if let Some((e, _)) = view.project(add(c, scale(*a, len))) {
                        let h = if caps.scale_axes { GHandle::ScaleAxis(k) } else { GHandle::Uniform };
                        let (col, w) = hl(h, axis_color(k));
                        painter.line_segment([cs, e], Stroke::new(w, col));
                        painter.rect_filled(egui::Rect::from_center_size(e, egui::vec2(10.0, 10.0)), 1.0, col);
                    }
                }
                let (col, _) = hl(GHandle::Uniform, Color32::from_gray(235));
                painter.rect_stroke(egui::Rect::from_center_size(cs, egui::vec2(14.0, 14.0)), 2.0, Stroke::new(2.0_f32, col), egui::StrokeKind::Middle);
            }
            _ => {}
        }
    }

    /// A small tool picker in the view's top-right corner.
    pub fn toolbar(&mut self, ui: &mut egui::Ui, rect: egui::Rect, caps: Caps) {
        let r = egui::Rect::from_min_size(egui::pos2(rect.right() - 372.0, rect.top() + 6.0), egui::vec2(366.0, 28.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.horizontal(|ui| {
                let tools = [(GMode::Move, "✥ Move (W)", true), (GMode::Rotate, "⟳ Rotate (E)", caps.rotate), (GMode::Scale, "⤢ Scale (R)", caps.scale)];
                for (m, label, ok) in tools {
                    if ui.add_enabled(ok, egui::SelectableLabel::new(self.mode == m, label)).clicked() {
                        self.mode = m;
                    }
                }
                if ui.selectable_label(self.local, if self.local { "Local (L)" } else { "World (L)" }).on_hover_text("Gizmo axes: the object's own (local) or the world's. Shift = fine, Ctrl = snap rotation to 15°").clicked() {
                    self.local = !self.local;
                }
            });
        });
        if (self.mode == GMode::Rotate && !caps.rotate) || (self.mode == GMode::Scale && !caps.scale) {
            self.mode = GMode::Move;
        }
    }
}

/// Apply a change to a set of points (and a pivot) — for parts.
pub fn apply_to_points(d: &Delta, pts: &mut [V3]) {
    match *d {
        Delta::None => {}
        Delta::Move(t) => pts.iter_mut().for_each(|p| *p = add(*p, t)),
        Delta::Rotate { axis, angle, center } => pts.iter_mut().for_each(|p| *p = add(center, rotate_axis(sub(*p, center), axis, angle))),
        Delta::Scale { f, axes, center } => pts.iter_mut().for_each(|p| {
            let v = sub(*p, center);
            let mut out = center;
            for k in 0..3 {
                out = add(out, scale(axes[k], dot(v, axes[k]) * f[k]));
            }
            *p = out;
        }),
    }
}

/// Rotate a 3x3 orientation (columns) by a world rotation.
pub fn rotate_basis(b: &mut [V3; 3], axis: V3, angle: f32) {
    for c in b.iter_mut() {
        *c = normalize(rotate_axis(*c, axis, angle));
    }
}

/// Orientation `b` applied to a direction.
pub fn rot(b: &[V3; 3], v: V3) -> V3 {
    add(add(scale(b[0], v[0]), scale(b[1], v[1])), scale(b[2], v[2]))
}

pub const IDENTITY: [V3; 3] = WORLD;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_move_turn_and_resize_points_about_the_centre() {
        let mut pts = vec![[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        apply_to_points(&Delta::Move([0.0, 0.0, 3.0]), &mut pts);
        assert_eq!(pts[0], [1.0, 0.0, 3.0]);
        let mut q = vec![[1.0, 0.0, 0.0]];
        apply_to_points(&Delta::Rotate { axis: [0.0, 0.0, 1.0], angle: std::f32::consts::FRAC_PI_2, center: [0.0; 3] }, &mut q);
        assert!((q[0][0]).abs() < 1e-5 && (q[0][1] - 1.0).abs() < 1e-5, "{:?}", q[0]);
        let mut r = vec![[2.0, 2.0, 2.0]];
        apply_to_points(&Delta::Scale { f: [2.0, 1.0, 0.5], axes: IDENTITY, center: [1.0, 1.0, 1.0] }, &mut r);
        assert_eq!(r[0], [3.0, 2.0, 1.5]);
        let mut b = IDENTITY;
        rotate_basis(&mut b, [0.0, 1.0, 0.0], std::f32::consts::PI);
        let v = rot(&b, [1.0, 0.0, 0.0]);
        assert!((v[0] + 1.0).abs() < 1e-5, "{v:?}");
    }
}
