//! Stylus-Friendly Manual Surface Draw Cutting Tool: draw a cut line or lasso straight onto the 3D
//! mesh with a mouse, pen or touch, get a smooth jitter-free spline snapped to the surface, edit its
//! control points, and apply it as a Through-Cut, a Garment-Preserving Recessed Pocket or a Clamshell
//! Seam (optionally mirrored to the other side). Enter applies, Esc clears, Ctrl+Z steps back.

use crate::app::*;
use crate::mesh::{self, *};
use crate::render::View;
use crate::ui::section;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CutMode {
    /// Projects the curve through the limb's cross-section and slices it off.
    Through,
    /// A loop round a collar, cuff, boot top or hem: cut there and keep the rim whole on the parent
    /// shell, with a recessed well for the limb's core.
    Pocket,
    /// A vertical (coronal) seam down the side of a torso or pelvis: front and back halves.
    Clamshell,
}

impl CutMode {
    pub const ALL: [CutMode; 3] = [CutMode::Through, CutMode::Pocket, CutMode::Clamshell];
    pub fn label(self) -> &'static str {
        match self {
            CutMode::Through => "✂ Through-Cut",
            CutMode::Pocket => "◎ Recessed Pocket",
            CutMode::Clamshell => "◈ Clamshell Seam",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            CutMode::Through => "Draw across a limb or the neck. The line is pushed straight through the part (along your view) and slices it off.",
            CutMode::Pocket => "Draw a loop round a collar, cuff, boot top or skirt hem. The part is split there and the outfit rim stays whole on the body side, with a recessed well the limb plugs into.",
            CutMode::Clamshell => "Draw a line down the side of the torso or pelvis. It splits into a front and a back half (with registration pins when Blender is connected).",
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            CutMode::Through => Color32::from_rgb(255, 90, 90),
            CutMode::Pocket => Color32::from_rgb(120, 220, 255),
            CutMode::Clamshell => Color32::from_rgb(250, 220, 70),
        }
    }
}

pub struct DrawCut {
    pub active: bool,
    pub mode: CutMode,
    pub mirror_x: bool,
    /// 0 = raw stroke, 1 = very smooth (Chaikin passes + Catmull-Rom).
    pub smoothness: f32,
    /// Minimum node spacing along the curve (mm).
    pub spacing: f32,
    /// Recessed pocket depth (mm).
    pub pocket_depth: f32,
    /// Surface points under the pen while drawing.
    pub raw: Vec<V3>,
    /// Smoothed, resampled control nodes on the surface.
    pub nodes: Vec<V3>,
    pub part: Option<usize>,
    pub drawing: bool,
    pub drag_node: Option<usize>,
    pub undo: Vec<Vec<V3>>,
    /// Camera position and direction when the stroke was drawn (the through-cut pushes along it).
    pub eye: V3,
    pub view_dir: V3,
    /// Pen pressure of the last stroke (1 for a mouse).
    pub pressure: f32,
}

impl Default for DrawCut {
    fn default() -> Self {
        Self {
            active: false,
            mode: CutMode::Through,
            mirror_x: true,
            smoothness: 0.6,
            spacing: 1.0,
            pocket_depth: 3.0,
            raw: Vec::new(),
            nodes: Vec::new(),
            part: None,
            drawing: false,
            drag_node: None,
            undo: Vec::new(),
            eye: [0.0; 3],
            view_dir: [0.0, 0.0, -1.0],
            pressure: 1.0,
        }
    }
}

// ---------------------------------------------------------------- curve maths (pure, tested)

/// Chaikin corner cutting: each pass replaces every segment by its 1/4 and 3/4 points.
pub fn chaikin(pts: &[V3], passes: usize, closed: bool) -> Vec<V3> {
    let mut cur = pts.to_vec();
    for _ in 0..passes {
        if cur.len() < 3 {
            break;
        }
        let n = cur.len();
        let mut out = Vec::with_capacity(n * 2 + 2);
        if !closed {
            out.push(cur[0]);
        }
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let (a, b) = (cur[i], cur[(i + 1) % n]);
            out.push(lerp(a, b, 0.25));
            out.push(lerp(a, b, 0.75));
        }
        if !closed {
            out.push(cur[n - 1]);
        }
        cur = out;
    }
    cur
}

fn catmull(p0: V3, p1: V3, p2: V3, p3: V3, t: f32) -> V3 {
    let t2 = t * t;
    let t3 = t2 * t;
    let f = |a: f32, b: f32, c: f32, d: f32| 0.5 * ((2.0 * b) + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
    [f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1]), f(p0[2], p1[2], p2[2], p3[2])]
}

/// Arc-length resampling along a Catmull-Rom spline through `pts`, one node every `spacing` mm.
pub fn resample(pts: &[V3], spacing: f32, closed: bool) -> Vec<V3> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let n = pts.len();
    let at = |i: isize| -> V3 {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    // dense spline
    let segs = if closed { n } else { n - 1 };
    let mut dense = Vec::with_capacity(segs * 8 + 1);
    for i in 0..segs as isize {
        for k in 0..8 {
            dense.push(catmull(at(i - 1), at(i), at(i + 1), at(i + 2), k as f32 / 8.0));
        }
    }
    dense.push(if closed { pts[0] } else { pts[n - 1] });
    let spacing = spacing.max(0.05);
    let mut out = vec![dense[0]];
    // distance still to go along the curve before the next node
    let mut need = spacing;
    for w in dense.windows(2) {
        let seg = length(sub(w[1], w[0]));
        if seg < 1e-9 {
            continue;
        }
        let mut at = 0.0f32;
        while seg - at >= need {
            at += need;
            out.push(lerp(w[0], w[1], at / seg));
            need = spacing;
        }
        need -= seg - at;
    }
    let last = *dense.last().unwrap();
    if !closed && length(sub(*out.last().unwrap(), last)) > spacing * 0.3 {
        out.push(last);
    }
    if closed && out.len() > 2 && length(sub(*out.last().unwrap(), out[0])) < spacing * 0.5 {
        out.pop();
    }
    out
}

pub fn curve_length(pts: &[V3]) -> f32 {
    pts.windows(2).map(|w| length(sub(w[1], w[0]))).sum()
}

/// A stroke whose ends meet is a lasso (loop).
pub fn is_loop(pts: &[V3]) -> bool {
    if pts.len() < 6 {
        return false;
    }
    let len = curve_length(pts);
    length(sub(pts[0], pts[pts.len() - 1])) < (0.15 * len).max(1.5)
}

/// Smooth + resample a raw stroke into control nodes: drop points closer than half the node spacing,
/// Laplacian passes (kill pen jitter), Chaikin corner cutting, then Catmull-Rom arc-length resampling.
pub fn process_stroke(raw: &[V3], smoothness: f32, spacing: f32) -> Vec<V3> {
    if raw.len() < 2 {
        return raw.to_vec();
    }
    let closed = is_loop(raw);
    let sm = smoothness.clamp(0.0, 1.0);
    let mut pts: Vec<V3> = vec![raw[0]];
    for p in &raw[1..] {
        if length(sub(*p, *pts.last().unwrap())) >= spacing * 0.5 * sm {
            pts.push(*p);
        }
    }
    let n = pts.len();
    for _ in 0..(sm * 8.0).round() as usize {
        if n < 3 {
            break;
        }
        let prev = pts.clone();
        for i in 0..n {
            let (a, b) = match (i, closed) {
                (0, false) => continue,
                (i, false) if i == n - 1 => continue,
                (i, _) => (prev[(i + n - 1) % n], prev[(i + 1) % n]),
            };
            pts[i] = add(scale(prev[i], 0.5), scale(add(a, b), 0.25));
        }
    }
    let smooth = chaikin(&pts, (sm * 2.0).round() as usize, closed);
    resample(&smooth, spacing, closed)
}

/// Eigen-decomposition of a symmetric 3x3 matrix (Jacobi): (values, column vectors), ascending.
fn eigen3(mut a: [[f32; 3]; 3]) -> ([f32; 3], [V3; 3]) {
    let mut v = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let (mut p, mut q, mut big) = (0, 1, 0.0f32);
        for i in 0..3 {
            for j in (i + 1)..3 {
                if a[i][j].abs() > big {
                    big = a[i][j].abs();
                    p = i;
                    q = j;
                }
            }
        }
        if big < 1e-9 {
            break;
        }
        let theta = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
        let (c, s) = (theta.cos(), theta.sin());
        for k in 0..3 {
            let (akp, akq) = (a[k][p], a[k][q]);
            a[k][p] = c * akp - s * akq;
            a[k][q] = s * akp + c * akq;
        }
        for k in 0..3 {
            let (apk, aqk) = (a[p][k], a[q][k]);
            a[p][k] = c * apk - s * aqk;
            a[q][k] = s * apk + c * aqk;
        }
        for k in 0..3 {
            let (vkp, vkq) = (v[k][p], v[k][q]);
            v[k][p] = c * vkp - s * vkq;
            v[k][q] = s * vkp + c * vkq;
        }
    }
    let vals = [a[0][0], a[1][1], a[2][2]];
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&x, &y| vals[x].partial_cmp(&vals[y]).unwrap_or(std::cmp::Ordering::Equal));
    let col = |k: usize| normalize([v[0][k], v[1][k], v[2][k]]);
    ([vals[idx[0]], vals[idx[1]], vals[idx[2]]], [col(idx[0]), col(idx[1]), col(idx[2])])
}

fn centroid(pts: &[V3]) -> V3 {
    let n = pts.len().max(1) as f32;
    scale(pts.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n)
}

/// Best-fit plane through the nodes: (centre, normal, largest distance from the plane).
pub fn fit_plane(pts: &[V3]) -> (V3, V3, f32) {
    let c = centroid(pts);
    let mut m = [[0.0f32; 3]; 3];
    for p in pts {
        let d = sub(*p, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j];
            }
        }
    }
    let (_, vecs) = eigen3(m);
    let n = vecs[0];
    let dev = pts.iter().map(|p| dot(sub(*p, c), n).abs()).fold(0.0, f32::max);
    (c, n, dev)
}

/// The through-cut plane for an open stroke: contains the stroke's main direction and the view
/// direction (the line is pushed straight through the part). A lasso uses its own best-fit plane.
/// Returns (centre, normal, how far the curve bows off that plane).
pub fn through_plane(pts: &[V3], view_dir: V3) -> (V3, V3, f32) {
    if is_loop(pts) {
        return fit_plane(pts);
    }
    let c = centroid(pts);
    let mut m = [[0.0f32; 3]; 3];
    for p in pts {
        let d = sub(*p, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j];
            }
        }
    }
    let (_, vecs) = eigen3(m);
    let t = vecs[2];
    let mut n = cross(t, normalize(view_dir));
    if length(n) < 1e-4 {
        n = vecs[0];
    }
    let n = normalize(n);
    let dev = pts.iter().map(|p| dot(sub(*p, c), n).abs()).fold(0.0, f32::max);
    (c, n, dev)
}

/// Point the plane normal at the smaller side of the part (the piece that comes off).
pub fn toward_smaller(part: &Part, c: V3, n: V3) -> V3 {
    let (mut pos, mut neg) = (0usize, 0usize);
    for p in &part.positions {
        if dot(sub(*p, c), n) > 0.0 {
            pos += 1;
        } else {
            neg += 1;
        }
    }
    if pos <= neg {
        n
    } else {
        scale(n, -1.0)
    }
}

pub fn mirror_x(pts: &[V3]) -> Vec<V3> {
    pts.iter().map(|p| [-p[0], p[1], p[2]]).collect()
}

// ---------------------------------------------------------------- app

impl App {
    /// Ray-cast the (rest-pose) model under a screen point.
    fn surface_hit(&self, view: &View, pos: Pos2) -> Option<(usize, V3)> {
        let model = self.model.as_ref()?;
        let (o, d) = view.ray(pos);
        mesh::raycast(model, o, d)
    }

    /// Snap a point back onto the surface along the stroke's view direction.
    fn snap_to_surface(&self, p: V3, eye: V3) -> V3 {
        let Some(model) = &self.model else { return p };
        let d = normalize(sub(p, eye));
        match mesh::raycast(model, sub(p, scale(d, 30.0)), d) {
            Some((_, h)) if length(sub(h, p)) < 6.0 => h,
            _ => p,
        }
    }

    fn mirrored_nodes(&self) -> Vec<V3> {
        let eye = [-self.draw.eye[0], self.draw.eye[1], self.draw.eye[2]];
        mirror_x(&self.draw.nodes).into_iter().map(|p| self.snap_to_surface(p, eye)).collect()
    }

    /// Pointer handling while the draw tool is on. Returns true when it used the primary drag (so the
    /// camera doesn't orbit). Alt+drag still orbits; right / middle drag still pans.
    pub fn draw_cut_viewport(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect) -> bool {
        if !self.draw.active || self.model.is_none() {
            return false;
        }
        let alt = ui.input(|i| i.modifiers.alt);
        if alt {
            return false;
        }
        let view = self.cam.view(rect);
        // pen / touch pressure (a mouse reports none)
        let force = ui.input(|i| {
            i.raw.events.iter().rev().find_map(|e| match e {
                egui::Event::Touch { force, .. } => *force,
                _ => None,
            })
        });
        let pos = resp.interact_pointer_pos().or(resp.hover_pos());
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = pos {
                // grab a control node if the pen lands on one, otherwise start a new stroke
                let near = self.draw.nodes.iter().enumerate().filter_map(|(i, n)| view.project(*n).map(|(s, _)| (i, s.distance(p)))).filter(|(_, d)| *d < 9.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
                if let Some((i, _)) = near {
                    self.draw.undo.push(self.draw.nodes.clone());
                    self.draw.drag_node = Some(i);
                } else {
                    let hit = self.surface_hit(&view, p);
                    if !self.draw.nodes.is_empty() {
                        self.draw.undo.push(self.draw.nodes.clone());
                    }
                    self.draw.raw.clear();
                    self.draw.nodes.clear();
                    self.draw.drawing = true;
                    self.draw.eye = view.eye;
                    self.draw.view_dir = view.fwd;
                    self.draw.part = hit.map(|h| h.0);
                    if let Some((_, h)) = hit {
                        self.draw.raw.push(h);
                    }
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let Some(p) = pos {
                if let Some(i) = self.draw.drag_node {
                    if let Some((_, h)) = self.surface_hit(&view, p) {
                        if let Some(n) = self.draw.nodes.get_mut(i) {
                            *n = h;
                        }
                    }
                } else if self.draw.drawing {
                    if let Some((pi, h)) = self.surface_hit(&view, p) {
                        let gap = self.draw.raw.last().map(|q| length(sub(*q, h))).unwrap_or(f32::MAX);
                        if gap >= (self.draw.spacing * 0.35).max(0.15) {
                            self.draw.raw.push(h);
                            if self.draw.part.is_none() {
                                self.draw.part = Some(pi);
                            }
                        }
                    }
                    if let Some(f) = force {
                        self.draw.pressure = f;
                    }
                }
            }
            return true;
        }
        if self.draw.drawing && !resp.dragged() {
            self.draw.drawing = false;
            let nodes = process_stroke(&self.draw.raw, self.draw.smoothness, self.draw.spacing);
            self.draw.nodes = nodes.into_iter().map(|p| self.snap_to_surface(p, self.draw.eye)).collect();
            if self.draw.nodes.len() < 2 {
                self.draw.nodes.clear();
                self.warn("Draw across the model: the line has to start or pass over the mesh.");
            } else {
                let len = curve_length(&self.draw.nodes);
                self.info(format!(
                    "{} drawn: {} nodes over {len:.1} mm{}. Drag a node to refine it · Enter applies · Esc clears · Ctrl+Z undoes",
                    if is_loop(&self.draw.nodes) { "Loop" } else { "Cut line" },
                    self.draw.nodes.len(),
                    if self.draw.mirror_x { ", mirrored to the other side" } else { "" }
                ));
            }
        }
        if self.draw.drag_node.is_some() && !resp.dragged() {
            self.draw.drag_node = None;
        }
        resp.drag_started_by(egui::PointerButton::Primary)
    }

    /// Enter / Esc / Ctrl+Z for the draw tool. Returns true if Ctrl+Z was used here.
    pub fn draw_cut_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.draw.active || ctx.wants_keyboard_input() {
            return false;
        }
        let (enter, esc, undo) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift));
        if enter {
            self.apply_draw_cut();
        }
        if esc {
            if self.draw.nodes.is_empty() && self.draw.raw.is_empty() {
                self.draw.active = false;
                self.info("Draw tool off");
            } else {
                self.draw.undo.push(self.draw.nodes.clone());
                self.draw.nodes.clear();
                self.draw.raw.clear();
                self.info("Cut line cleared (Ctrl+Z brings it back)");
            }
        }
        if undo && (!self.draw.undo.is_empty() || !self.draw.nodes.is_empty()) {
            self.draw.nodes = self.draw.undo.pop().unwrap_or_default();
            self.draw.raw.clear();
            self.info("Draw tool: stepped back");
            return true;
        }
        false
    }

    /// The live stroke, nodes, mirror ghost and the plane each mode will cut on.
    pub fn draw_cut_overlay(&self, p: &egui::Painter, view: &View) {
        if !self.draw.active {
            return;
        }
        let col = self.draw.mode.color();
        let line = |pts: &[V3], c: Color32, w: f32, closed: bool| {
            let s: Vec<Pos2> = pts.iter().filter_map(|q| view.project(*q).map(|x| x.0)).collect();
            if s.len() >= 2 {
                let mut s2 = s.clone();
                if closed {
                    s2.push(s[0]);
                }
                p.add(egui::Shape::line(s2, Stroke::new(w, c)));
            }
        };
        if self.draw.drawing {
            let live = process_stroke(&self.draw.raw, self.draw.smoothness, self.draw.spacing);
            line(&self.draw.raw, Color32::from_white_alpha(70), 1.0, false);
            line(&live, col, 1.5 + 2.0 * self.draw.pressure.clamp(0.0, 1.0), false);
            return;
        }
        if self.draw.nodes.len() < 2 {
            return;
        }
        let closed = is_loop(&self.draw.nodes);
        line(&self.draw.nodes, Color32::from_black_alpha(160), 5.0, closed);
        line(&self.draw.nodes, col, 2.5, closed);
        if self.draw.mirror_x && self.draw.mode != CutMode::Clamshell {
            line(&self.mirrored_nodes(), col.gamma_multiply(0.45), 2.0, closed);
        }
        for (i, n) in self.draw.nodes.iter().enumerate() {
            if let Some((s, _)) = view.project(*n) {
                let big = self.draw.drag_node == Some(i);
                p.circle_filled(s, if big { 5.5 } else { 3.0 }, if big { Color32::WHITE } else { col });
            }
        }
        // the plane each mode will cut on
        if let Some((c, n, r)) = self.draw_plane() {
            let u = perpendicular(n);
            let v = cross(n, u);
            let ring: Vec<V3> = (0..40).map(|k| {
                let a = k as f32 / 40.0 * std::f32::consts::TAU;
                add(c, add(scale(u, r * a.cos()), scale(v, r * a.sin())))
            }).collect();
            line(&ring, col.gamma_multiply(0.6), 1.2, true);
            if let (Some(a), Some(b)) = (view.project(c), view.project(add(c, scale(n, (r * 0.6).max(4.0))))) {
                p.arrow(a.0, b.0 - a.0, Stroke::new(1.5_f32, col));
            }
        }
        if let Some((s, _)) = self.draw.nodes.last().and_then(|n| view.project(*n)) {
            p.text(s + egui::vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, "Enter: apply · Esc: clear", egui::FontId::proportional(12.0), Color32::from_gray(220));
        }
    }

    /// (centre, normal pointing at the piece that comes off, display radius) for the drawn line.
    pub fn draw_plane(&self) -> Option<(V3, V3, f32)> {
        let nodes = &self.draw.nodes;
        if nodes.len() < 2 {
            return None;
        }
        let model = self.model.as_ref()?;
        let (c, n) = match self.draw.mode {
            CutMode::Through => {
                let (c, n, _) = through_plane(nodes, self.draw.view_dir);
                (c, n)
            }
            CutMode::Pocket => {
                let (c, n, _) = fit_plane(nodes);
                (c, n)
            }
            // coronal seam: the plane faces the figure's front (+Z)
            CutMode::Clamshell => (centroid(nodes), [0.0, 0.0, 1.0]),
        };
        let r = nodes.iter().map(|p| length(sub(*p, c))).fold(0.0, f32::max).max(3.0);
        let n = match (self.draw.mode, self.target_part(c)) {
            (CutMode::Clamshell, _) => n,
            (_, Some(ti)) => toward_smaller(&model.parts[ti], c, n),
            _ => n,
        };
        Some((c, n, r))
    }

    fn target_part(&self, c: V3) -> Option<usize> {
        let m = self.model.as_ref()?;
        self.draw.part.filter(|&i| i < m.parts.len()).or_else(|| crate::scan_ui::find_target(m, c, 8.0))
    }

    /// Apply the drawn line (and its mirror): local watertight plane cuts when the line is (nearly)
    /// flat, Blender ribbon cuts / recessed pockets / pinned clamshells when Blender is connected.
    pub fn apply_draw_cut(&mut self) {
        if self.draw.nodes.len() < 2 {
            self.warn("Draw a cut line on the model first (drag across it with the mouse or a pen).");
            return;
        }
        let Some((c, n, r)) = self.draw_plane() else { return };
        let mut sets = vec![(self.draw.nodes.clone(), c, n, r, self.target_part(c))];
        if self.draw.mirror_x && self.draw.mode != CutMode::Clamshell && c[0].abs() > 1.0 {
            let m = self.mirrored_nodes();
            let mc = [-c[0], c[1], c[2]];
            let mn = [-n[0], n[1], n[2]];
            let ti = self.model.as_ref().and_then(|model| crate::scan_ui::find_target(model, mc, 8.0));
            sets.push((m, mc, mn, r, ti));
        }
        let blender = self.blender_ready();
        let mode = self.draw.mode;
        let mut jobs: Vec<serde_json::Value> = Vec::new();
        let mut clam_parts: Vec<serde_json::Value> = Vec::new();
        let mut local: Vec<(V3, V3, f32, usize, String)> = Vec::new();
        let mut notes = Vec::new();
        for (k, (pts, c, n, r, ti)) in sets.into_iter().enumerate() {
            let Some(ti) = ti else {
                notes.push("a line missed the model".to_string());
                continue;
            };
            let part_name = self.model.as_ref().map(|m| m.parts[ti].name.clone()).unwrap_or_default();
            let side = if k == 0 { "" } else { " (mirror)" };
            match mode {
                CutMode::Through => {
                    let (_, _, bow) = through_plane(&pts, self.draw.view_dir);
                    let curved = bow > (0.06 * curve_length(&pts)).max(1.0);
                    if curved && blender {
                        let vd = if k == 0 { self.draw.view_dir } else { [-self.draw.view_dir[0], self.draw.view_dir[1], self.draw.view_dir[2]] };
                        jobs.push(json!({
                            "part": part_name.replace(' ', "_"), "mode": "through", "name": "Cut",
                            "points": pts.iter().map(|p| crate::blender::to_blender(*p)).collect::<Vec<_>>(),
                            "view": crate::blender::to_blender(vd), "side": crate::blender::to_blender(n),
                        }));
                        notes.push(format!("curved cut through {part_name}{side} sent to Blender"));
                    } else {
                        if curved {
                            notes.push(format!("{part_name}{side}: the line bows {bow:.1} mm, so it was cut on its best flat plane (connect Blender for curved cuts)"));
                        }
                        local.push((c, n, r + 2.0, ti, format!("{part_name} Cut")));
                    }
                }
                CutMode::Pocket => {
                    let mean_r = pts.iter().map(|p| length(sub(*p, c))).sum::<f32>() / pts.len() as f32;
                    if blender {
                        jobs.push(json!({
                            "part": part_name.replace(' ', "_"), "mode": "pocket", "name": "Pocket",
                            "point": crate::blender::to_blender(c), "normal": crate::blender::to_blender(n),
                            "depth_mm": self.draw.pocket_depth, "core_d_mm": (1.2 * mean_r).max(3.0), "clearance_mm": self.settings().swivel,
                        }));
                        notes.push(format!("recessed pocket on {part_name}{side} sent to Blender"));
                    } else {
                        local.push((c, n, r + 2.0, ti, format!("{part_name} Pocket")));
                        self.pending_garments.push((format!("{part_name} Pocket"), self.draw.pocket_depth, false));
                        notes.push(format!("{part_name}{side} split on the loop; the recessed well is added when Blender builds the joints"));
                    }
                }
                CutMode::Clamshell => {
                    if blender {
                        let (rad, axl) = crate::shells_ui::reg_pin_clearance(self.material);
                        clam_parts.push(json!({
                            "part": part_name.replace(' ', "_"), "normal": crate::blender::to_blender([0.0, 0.0, 1.0]),
                            "point": crate::blender::to_blender(c), "offset_mm": 0.0, "pins": self.clam.pins, "pin_d": self.clam.pin_d,
                            "pin_h": self.clam.pin_h, "radial": rad, "axial": axl, "glue_groove": self.clam.glue,
                        }));
                        notes.push(format!("{part_name} clamshell seam sent to Blender (with registration pins)"));
                    } else {
                        local.push((c, [0.0, 0.0, 1.0], 1e4, ti, format!("{part_name} Front")));
                        notes.push(format!("{part_name} split front/back on the seam (registration pins need Blender)"));
                    }
                }
            }
        }
        if !local.is_empty() {
            let Some(mut m) = self.model.clone() else { return };
            let mut made = Vec::new();
            for (c, n, reach, ti, name) in local {
                // part indices shift as pieces are added: find the part again by position
                let ti = if ti < m.parts.len() { ti } else { crate::scan_ui::find_target(&m, c, 8.0).unwrap_or(0) };
                if let Some(ci) = cut_into(&mut m, ti, c, normalize(n), reach) {
                    m.parts[ci].name = name.clone();
                    made.push(name);
                }
            }
            if made.is_empty() {
                notes.push("the cut didn't pass through the part".into());
            } else {
                self.push_undo();
                self.manifold = Some(m.manifold_report());
                self.model = Some(m);
                notes.insert(0, format!("made {}", made.join(", ")));
            }
        }
        if !jobs.is_empty() {
            self.send_model_job("draw_cut", json!({ "cuts": jobs }), "draw_cut");
        }
        if !clam_parts.is_empty() {
            self.send_model_job("clamshell", json!({ "parts": clam_parts }), "clamshell");
        }
        self.draw.undo.push(self.draw.nodes.clone());
        self.draw.nodes.clear();
        self.draw.raw.clear();
        self.selected = None;
        self.good(format!("{}: {}", mode.label(), notes.join("; ")));
    }

    /// The draw tool's panel (Step 3).
    pub fn draw_cut_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "✏ Manual Surface Draw Tool");
        ui.label(RichText::new("Draw a cut line or a loop straight onto the model with the mouse, a pen or touch. The camera stays still while you draw; Alt+drag orbits.").size(12.0));
        ui.horizontal(|ui| {
            let on = self.draw.active;
            if ui.add(egui::Button::new(RichText::new(if on { "✏ Drawing on (click to stop)" } else { "✏ Draw Cut Line / Lasso" }).strong()).fill(if on { ACCENT.gamma_multiply(0.55) } else { Color32::from_rgb(52, 56, 68) })).clicked() {
                self.draw.active = !on;
                self.brush_on = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for m in CutMode::ALL {
                if ui.selectable_label(self.draw.mode == m, RichText::new(m.label()).strong().color(if self.draw.mode == m { Color32::BLACK } else { m.color() })).on_hover_text(m.help()).clicked() {
                    self.draw.mode = m;
                }
            }
        });
        ui.label(RichText::new(self.draw.mode.help()).size(11.5).color(Color32::from_gray(170)));
        ui.add(egui::Slider::new(&mut self.draw.smoothness, 0.0..=1.0).text("Stroke Smoothness"));
        ui.add(egui::Slider::new(&mut self.draw.spacing, 0.5..=2.0).step_by(0.1).suffix(" mm").text("Node spacing"));
        if self.draw.mode == CutMode::Pocket {
            ui.add(egui::Slider::new(&mut self.draw.pocket_depth, 1.0..=10.0).step_by(0.25).suffix(" mm").text("Pocket depth"));
        }
        if self.draw.mode != CutMode::Clamshell {
            ui.checkbox(&mut self.draw.mirror_x, "Mirror X (cut the other arm / leg too)");
        }
        ui.horizontal(|ui| {
            let has = self.draw.nodes.len() >= 2;
            if ui.add_enabled(has, egui::Button::new(RichText::new("✔ Apply (Enter)").strong())).clicked() {
                self.apply_draw_cut();
            }
            if ui.add_enabled(!self.draw.undo.is_empty() || has, egui::Button::new("⟲ Undo (Ctrl+Z)")).clicked() {
                self.draw.nodes = self.draw.undo.pop().unwrap_or_default();
            }
            if ui.add_enabled(has, egui::Button::new("✖ Clear (Esc)")).clicked() {
                self.draw.undo.push(self.draw.nodes.clone());
                self.draw.nodes.clear();
            }
        });
        if self.draw.nodes.len() >= 2 {
            let (_, _, bow) = through_plane(&self.draw.nodes, self.draw.view_dir);
            ui.label(RichText::new(format!("{} nodes · {:.1} mm long · {} · bows {bow:.1} mm off flat", self.draw.nodes.len(), curve_length(&self.draw.nodes), if is_loop(&self.draw.nodes) { "loop" } else { "open line" })).size(11.5).color(Color32::from_gray(160)));
        }
        if !self.blender_ready() {
            ui.label(RichText::new("Without Blender: flat lines and seams are cut here (closed and printable); curved ribbons, recessed wells and clamshell pins need Blender.").size(11.0).color(WARN));
        }
    }

    /// Scripted check (--draw-demo): draws a wavy line across the left forearm of the one-piece Test
    /// Figure from the front, smooths it, mirrors it and applies it.
    pub fn draw_demo(&mut self, apply: bool, curved: bool) {
        let mut fig = mesh::test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        fig.name = "Test Figure, one piece (140 mm)".into();
        self.load_model(fig, "One-piece Test Figure");
        self.tab = Tab::Cut;
        self.draw.active = true;
        self.draw.mode = CutMode::Through;
        self.cam.yaw = 0.0;
        self.cam.pitch = 0.0;
        self.cam.target = [0.0, 80.0, 0.0];
        self.cam.distance = 200.0;
        let eye = self.cam.eye();
        self.draw.eye = eye;
        self.draw.view_dir = normalize(sub(self.cam.target, eye));
        // a jittery freehand stroke across the forearm at y ~ 74 mm
        let mut raw = Vec::new();
        for k in 0..=40 {
            let x = 17.0 + k as f32 * 0.25;
            // --curved: a V-shaped line (bows ~3 mm), which Blender cuts as a curved ribbon
            let y = if curved { 74.0 + (k as f32 - 20.0).abs() * 0.15 } else { 74.0 + (k as f32 * 1.7).sin() * 0.35 };
            if let Some(model) = &self.model {
                if let Some((_, h)) = mesh::raycast(model, [x, y, 100.0], [0.0, 0.0, -1.0]) {
                    raw.push(h);
                }
            }
        }
        self.draw.raw = raw;
        self.draw.part = Some(0);
        let nodes = process_stroke(&self.draw.raw, self.draw.smoothness, self.draw.spacing);
        self.draw.nodes = nodes.into_iter().map(|p| self.snap_to_surface(p, eye)).collect();
        self.info(format!("Draw demo: {} raw points → {} smooth nodes", self.draw.raw.len(), self.draw.nodes.len()));
        if apply {
            if curved && !self.blender_ready() {
                // Blender connects in the background: apply once it's ready (see poll in ui.rs)
                self.draw_demo_pending = true;
            } else {
                self.apply_draw_cut();
                self.explode = 0.35;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_removes_jitter_and_respects_node_spacing() {
        let raw: Vec<V3> = (0..60).map(|k| [k as f32 * 0.3, if k % 2 == 0 { 0.4 } else { -0.4 }, 0.0]).collect();
        for spacing in [0.5f32, 1.0, 2.0] {
            let nodes = process_stroke(&raw, 1.0, spacing);
            let gaps: Vec<f32> = nodes.windows(2).map(|w| length(sub(w[1], w[0]))).collect();
            let inner = &gaps[..gaps.len() - 1];
            assert!(inner.iter().all(|g| (g - spacing).abs() < 0.2 * spacing + 0.05), "spacing {spacing}: {inner:?}");
            // the ends stay where the pen landed and lifted; everything between is smoothed
            let jitter = nodes[2..nodes.len() - 2].iter().map(|p| p[1].abs()).fold(0.0, f32::max);
            assert!(jitter < 0.2, "jitter left {jitter}");
        }
        // no smoothing keeps the zig-zag
        let rough = process_stroke(&raw, 0.0, 0.3);
        assert!(rough.iter().map(|p| p[1].abs()).fold(0.0, f32::max) > 0.3);
    }

    #[test]
    fn loops_planes_and_mirroring() {
        let ring: Vec<V3> = (0..=48).map(|k| {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            [10.0 + 4.0 * a.cos(), 90.0, 4.0 * a.sin()]
        }).collect();
        assert!(is_loop(&ring));
        let (c, n, dev) = fit_plane(&ring);
        assert!((c[0] - 10.0).abs() < 0.2 && (c[1] - 90.0).abs() < 0.01 && n[1].abs() > 0.99 && dev < 1e-3, "{c:?} {n:?}");
        let line: Vec<V3> = (0..20).map(|k| [k as f32, 50.0, 0.0]).collect();
        assert!(!is_loop(&line));
        let (_, n, _) = through_plane(&line, [0.0, 0.0, -1.0]);
        assert!(n[1].abs() > 0.99, "a level stroke seen from the front cuts a level plane: {n:?}");
        let m = mirror_x(&line);
        assert_eq!(m[3], [-3.0, 50.0, 0.0]);
    }

    #[test]
    fn a_drawn_line_slices_the_forearm_into_closed_parts() {
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let mut raw = Vec::new();
        for k in 0..=40 {
            let x = 17.0 + k as f32 * 0.25;
            if let Some((_, h)) = raycast(&fig, [x, 74.0 + (k as f32 * 1.7).sin() * 0.3, 100.0], [0.0, 0.0, -1.0]) {
                raw.push(h);
            }
        }
        let nodes = process_stroke(&raw, 0.6, 1.0);
        let (c, n, _) = through_plane(&nodes, [0.0, 0.0, -1.0]);
        let n = toward_smaller(&fig.parts[0], c, n);
        assert!(n[1] < -0.9, "the hand side comes off: {n:?}");
        let r = nodes.iter().map(|p| length(sub(*p, c))).fold(0.0, f32::max) + 2.0;
        let ci = crate::app::cut_into(&mut fig, 0, c, n, r).expect("cut");
        assert!(fig.parts[ci].bounds().1[1] < 75.0 && fig.parts[ci].bounds().0[0] > 10.0, "only the left forearm end comes off");
        assert!(fig.manifold_report().is_watertight(), "{}", fig.manifold_report().summary());
    }
}
