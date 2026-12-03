//! Software 3D viewport drawn with egui's painter: orbit camera, flat-shaded
//! solid, wireframe and X-ray modes, explode view, pose transforms, grid.

use crate::mesh::*;
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shading {
    Solid,
    Wireframe,
    XRay,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: V3,
    pub fov_deg: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { yaw: 35.0, pitch: 14.0, distance: 290.0, target: [0.0, 70.0, 0.0], fov_deg: 38.0 }
    }
}

pub struct View {
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    pub focal: f32,
    pub rect: Rect,
}

impl Camera {
    pub fn eye(&self) -> V3 {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        add(self.target, [self.distance * p.cos() * y.sin(), self.distance * p.sin(), self.distance * p.cos() * y.cos()])
    }

    pub fn view(&self, rect: Rect) -> View {
        let eye = self.eye();
        let fwd = normalize(sub(self.target, eye));
        let right = normalize(cross(fwd, [0.0, 1.0, 0.0]));
        let up = cross(right, fwd);
        let focal = rect.height() * 0.5 / (self.fov_deg.to_radians() * 0.5).tan();
        View { eye, right, up, fwd, focal, rect }
    }

    pub fn pan(&mut self, dx: f32, dy: f32, rect: Rect) {
        let v = self.view(rect);
        let k = self.distance / v.focal;
        self.target = add(self.target, add(scale(v.right, -dx * k), scale(v.up, dy * k)));
    }

    pub fn frame(&mut self, lo: V3, hi: V3) {
        let size = length(sub(hi, lo)).max(10.0);
        self.target = scale(add(lo, hi), 0.5);
        self.distance = size * 1.7;
    }
}

impl View {
    /// Returns screen position and view depth.
    pub fn project(&self, p: V3) -> Option<(Pos2, f32)> {
        let d = sub(p, self.eye);
        let z = dot(d, self.fwd);
        if z < 1.0 {
            return None;
        }
        let x = dot(d, self.right) / z * self.focal;
        let y = dot(d, self.up) / z * self.focal;
        let c = self.rect.center();
        Some((Pos2::new(c.x + x, c.y - y), z))
    }

    pub fn ray(&self, screen: Pos2) -> (V3, V3) {
        let c = self.rect.center();
        let x = (screen.x - c.x) / self.focal;
        let y = -(screen.y - c.y) / self.focal;
        (self.eye, normalize(add(self.fwd, add(scale(self.right, x), scale(self.up, y)))))
    }
}

/// Rigid transform (rotation matrix as three column vectors + translation).
#[derive(Clone, Copy)]
pub struct Xf {
    pub cols: [V3; 3],
    pub t: V3,
}

impl Xf {
    pub const ID: Xf = Xf { cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };
    pub fn rot(&self, v: V3) -> V3 {
        add(add(scale(self.cols[0], v[0]), scale(self.cols[1], v[1])), scale(self.cols[2], v[2]))
    }
    pub fn apply(&self, p: V3) -> V3 { add(self.rot(p), self.t) }
    pub fn then(&self, outer: &Xf) -> Xf {
        Xf { cols: [outer.rot(self.cols[0]), outer.rot(self.cols[1]), outer.rot(self.cols[2])], t: outer.apply(self.t) }
    }
    /// Rotation about `pivot` by Euler angles in degrees (X bend, Y twist, Z side bend).
    pub fn about(pivot: V3, deg: V3) -> Xf {
        let mut cols = Xf::ID.cols;
        for (axis, a) in [([0.0, 1.0, 0.0], deg[1]), ([1.0, 0.0, 0.0], deg[0]), ([0.0, 0.0, 1.0], deg[2])] {
            if a != 0.0 {
                for c in cols.iter_mut() {
                    *c = rotate_axis(*c, axis, a.to_radians());
                }
            }
        }
        let r = Xf { cols, t: [0.0; 3] };
        Xf { cols, t: sub(pivot, r.rot(pivot)) }
    }
}

/// World transforms of every part, from the pose hierarchy plus explode offset.
pub fn part_transforms(model: &Model, explode: f32) -> Vec<Xf> {
    let n = model.parts.len();
    let mut out: Vec<Option<Xf>> = vec![None; n];
    fn solve(i: usize, model: &Model, out: &mut Vec<Option<Xf>>, depth: usize) -> Xf {
        if let Some(x) = out[i] {
            return x;
        }
        let part = &model.parts[i];
        let local = Xf::about(part.pivot, part.pose);
        let x = match part.parent {
            Some(p) if p < model.parts.len() && p != i && depth < 64 => local.then(&solve(p, model, out, depth + 1)),
            _ => local,
        };
        out[i] = Some(x);
        x
    }
    let (lo, hi) = model.bounds();
    let mc = scale(add(lo, hi), 0.5);
    let size = length(sub(hi, lo)).max(1.0);
    let mut xs: Vec<Xf> = (0..n).map(|i| solve(i, model, &mut out, 0)).collect();
    if explode > 0.0 {
        let offs = explode_offsets(model, &xs, explode * size * 0.14, mc, explode * size * 0.35);
        for (x, o) in xs.iter_mut().zip(offs) {
            x.t = add(x.t, o);
        }
    }
    xs
}

/// Explode along the anatomy: every limb piece slides out along its own joint axis (added up the
/// chain, so a hand moves with its forearm), and separate hardware (disc inserts, knuckles, pins)
/// sits halfway between the two parts it joins, so pegs and sockets stay lined up.
/// Parts with no joint information fall back to moving straight out from the centre.
fn explode_offsets(model: &Model, xs: &[Xf], step: f32, centre: V3, radial: f32) -> Vec<V3> {
    let n = model.parts.len();
    let has_tree = model.parts.iter().any(|p| p.parent.is_some());
    let mut off: Vec<Option<V3>> = vec![None; n];
    fn walk(i: usize, model: &Model, xs: &[Xf], step: f32, off: &mut Vec<Option<V3>>, depth: usize) -> V3 {
        if let Some(o) = off[i] {
            return o;
        }
        let p = &model.parts[i];
        let o = match p.parent {
            Some(q) if q < model.parts.len() && q != i && depth < 64 => {
                let axis = xs[i].rot(normalize(sub(p.centroid(), p.pivot)));
                add(walk(q, model, xs, step, off, depth + 1), scale(axis, step))
            }
            _ => [0.0; 3],
        };
        off[i] = Some(o);
        o
    }
    for i in 0..n {
        if model.parts[i].parent.is_some() {
            walk(i, model, xs, step, &mut off, 0);
        }
    }
    let mut result = vec![[0.0f32; 3]; n];
    for i in 0..n {
        let p = &model.parts[i];
        if p.parent.is_some() {
            result[i] = off[i].unwrap_or([0.0; 3]);
            continue;
        }
        // hardware made for a joint is named after the limb piece it belongs to
        let owner = (0..n)
            .filter(|&j| j != i && p.name.len() > model.parts[j].name.len() && p.name.starts_with(&format!("{} ", model.parts[j].name)))
            .max_by_key(|&j| model.parts[j].name.len());
        result[i] = match owner {
            Some(j) => {
                let child = off[j].unwrap_or([0.0; 3]);
                let parent = model.parts[j].parent.and_then(|q| off.get(q).copied().flatten()).unwrap_or([0.0; 3]);
                scale(add(child, parent), 0.5)
            }
            None if has_tree => [0.0; 3],
            None => scale(normalize(sub(p.centroid(), centre)), radial),
        };
    }
    result
}

pub struct DrawOptions {
    pub shading: Shading,
    pub explode: f32,
    pub selected: Option<usize>,
    pub highlight: Vec<usize>,
    pub cut_plane: Option<(V3, V3)>,
    pub joint_marker: Option<V3>,
    pub brush: Option<(V3, f32)>,
    pub ghosts: Vec<Ghost>,
    /// Cutaway section plane (point, normal): everything on the normal side is hidden.
    pub section: Option<(V3, V3)>,
    /// Smooth (per-vertex) shading instead of flat facets.
    pub smooth: bool,
    /// Assembly-sheet drawing: no background gradient or floor grid (the sheet paints its own).
    pub sheet: bool,
}

/// A suggested cut plane + joint marker shown before it is applied.
pub struct Ghost {
    pub point: V3,
    pub normal: V3,
    pub radius: f32,
    pub color: Color32,
    pub selected: bool,
    pub enabled: bool,
}

pub fn draw_scene(painter: &egui::Painter, cam: &Camera, rect: Rect, model: Option<&Model>, opt: &DrawOptions) -> usize {
    let view = cam.view(rect);
    // background gradient
    let top = Color32::from_rgb(44, 50, 62);
    let bottom = Color32::from_rgb(18, 20, 26);
    let mut bg = egui::Mesh::default();
    bg.colored_vertex(rect.left_top(), top);
    bg.colored_vertex(rect.right_top(), top);
    bg.colored_vertex(rect.right_bottom(), bottom);
    bg.colored_vertex(rect.left_bottom(), bottom);
    bg.add_triangle(0, 1, 2);
    bg.add_triangle(0, 2, 3);
    if !opt.sheet {
        painter.add(Shape::mesh(bg));
        draw_grid(painter, &view);
    }

    let Some(model) = model else { return 0 };
    let xfs = part_transforms(model, opt.explode);
    let light_key = normalize([0.45, 0.8, 0.55]);
    let light_fill = normalize([-0.6, 0.3, -0.4]);

    struct Tri {
        depth: f32,
        p: [Pos2; 3],
        color: [Color32; 3],
    }
    let mut tris: Vec<Tri> = Vec::new();
    let mut lines: Vec<[Pos2; 2]> = Vec::new();
    let mut drawn = 0usize;
    for (pi, part) in model.parts.iter().enumerate() {
        if !part.visible {
            continue;
        }
        let xf = xfs[pi];
        let world: Vec<V3> = part.positions.iter().map(|p| xf.apply(*p)).collect();
        let proj: Vec<Option<(Pos2, f32)>> = world.iter().map(|p| view.project(*p)).collect();
        // smooth shading: per-vertex normals (rotated with the part) so curved and sculpted surfaces look round
        let vnormals: Vec<V3> = if opt.smooth && opt.shading == Shading::Solid && opt.section.is_none() {
            part.vertex_normals().into_iter().map(|n| xf.rot(n)).collect()
        } else {
            Vec::new()
        };
        let base = if Some(pi) == opt.selected {
            [255, 196, 90]
        } else if opt.highlight.contains(&pi) {
            [235, 80, 70]
        } else {
            part.color
        };
        for t in &part.tris {
            // cutaway section: drop what is in front of the plane, clip what crosses it,
            // and show the inside surfaces in a darker "interior" shade
            if let Some((sp, sn)) = opt.section {
                let w = [world[t[0] as usize], world[t[1] as usize], world[t[2] as usize]];
                let d = w.map(|p| dot(sub(p, sp), sn));
                if d.iter().all(|&x| x > 0.0) {
                    continue;
                }
                let n = normalize(cross(sub(w[1], w[0]), sub(w[2], w[0])));
                let facing = dot(n, sub(view.eye, w[0]));
                let inside = facing < 0.0;
                let k = if inside { 0.42 } else { 0.26 + dot(n, light_key).max(0.0) * 0.72 + dot(n, light_fill).max(0.0) * 0.22 };
                let rgb = if inside { [200u8, 70, 60] } else { base };
                let color = Color32::from_rgb(((rgb[0] as f32) * k).min(255.0) as u8, ((rgb[1] as f32) * k).min(255.0) as u8, ((rgb[2] as f32) * k).min(255.0) as u8);
                // Sutherland-Hodgman clip against the plane (keep d <= 0)
                let mut poly: Vec<V3> = Vec::with_capacity(4);
                for i in 0..3 {
                    let (p, q, dp, dq) = (w[i], w[(i + 1) % 3], d[i], d[(i + 1) % 3]);
                    if dp <= 0.0 {
                        poly.push(p);
                    }
                    if (dp <= 0.0) != (dq <= 0.0) {
                        poly.push(lerp(p, q, dp / (dp - dq)));
                    }
                }
                let pr: Vec<Option<(Pos2, f32)>> = poly.iter().map(|p| view.project(*p)).collect();
                if pr.iter().any(|p| p.is_none()) || poly.len() < 3 {
                    continue;
                }
                drawn += 1;
                for i in 1..poly.len() - 1 {
                    let (a, b, c) = (pr[0].unwrap(), pr[i].unwrap(), pr[i + 1].unwrap());
                    if opt.shading == Shading::Wireframe {
                        lines.push([a.0, b.0]);
                        lines.push([b.0, c.0]);
                        lines.push([c.0, a.0]);
                    } else {
                        tris.push(Tri { depth: (a.1 + b.1 + c.1) / 3.0, p: [a.0, b.0, c.0], color: [color; 3] });
                    }
                }
                continue;
            }
            let (Some(a), Some(b), Some(c)) = (proj[t[0] as usize], proj[t[1] as usize], proj[t[2] as usize]) else { continue };
            drawn += 1;
            if opt.shading == Shading::Wireframe {
                lines.push([a.0, b.0]);
                lines.push([b.0, c.0]);
                lines.push([c.0, a.0]);
                continue;
            }
            let wa = world[t[0] as usize];
            let n = normalize(cross(sub(world[t[1] as usize], wa), sub(world[t[2] as usize], wa)));
            let facing = dot(n, sub(view.eye, wa));
            if opt.shading == Shading::Solid && facing < 0.0 {
                continue; // back-face cull
            }
            let ndl = dot(n, light_key).max(0.0) * 0.72 + dot(n, light_fill).max(0.0) * 0.22;
            let rim = (1.0 - (facing / length(sub(view.eye, wa)).max(1e-3)).abs()).powi(3) * 0.18;
            let k = 0.26 + ndl + rim;
            let col = |c: u8, k: f32| ((c as f32 * k).min(255.0)) as u8;
            let color = if opt.shading == Shading::XRay {
                [Color32::from_rgba_unmultiplied(col(base[0], k), col(base[1], k), col(base[2], k), 70); 3]
            } else if !vnormals.is_empty() {
                let shade = |vi: u32| {
                    // keep hard edges (box corners, cut caps) crisp: smooth only where the surface is curved
                    let vn = if dot(vnormals[vi as usize], n) > 0.8 { vnormals[vi as usize] } else { n };
                    let wv = world[vi as usize];
                    let f = dot(vn, normalize(sub(view.eye, wv)));
                    let k = 0.26 + dot(vn, light_key).max(0.0) * 0.72 + dot(vn, light_fill).max(0.0) * 0.22 + (1.0 - f.abs()).powi(3) * 0.18;
                    Color32::from_rgb(col(base[0], k), col(base[1], k), col(base[2], k))
                };
                [shade(t[0]), shade(t[1]), shade(t[2])]
            } else {
                [Color32::from_rgb(col(base[0], k), col(base[1], k), col(base[2], k)); 3]
            };
            tris.push(Tri { depth: (a.1 + b.1 + c.1) / 3.0, p: [a.0, b.0, c.0], color });
            if opt.shading == Shading::XRay {
                lines.push([a.0, b.0]);
            }
        }
    }
    tris.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    let mut mesh = egui::Mesh::default();
    for t in &tris {
        if mesh.vertices.len() > 60_000 {
            painter.add(Shape::mesh(std::mem::take(&mut mesh)));
        }
        let i = mesh.vertices.len() as u32;
        for k in 0..3 {
            mesh.colored_vertex(t.p[k], t.color[k]);
        }
        mesh.add_triangle(i, i + 1, i + 2);
    }
    painter.add(Shape::mesh(mesh));
    if !lines.is_empty() {
        let col = if opt.shading == Shading::XRay { Color32::from_rgba_unmultiplied(160, 210, 255, 40) } else { Color32::from_rgb(120, 190, 255) };
        let stroke = Stroke::new(if opt.shading == Shading::XRay { 0.6 } else { 0.8_f32 }, col);
        let shapes: Vec<Shape> = lines.into_iter().map(|l| Shape::line_segment(l, stroke)).collect();
        painter.extend(shapes);
    }

    // cut plane overlay
    if let Some((p, n)) = opt.cut_plane {
        let n = normalize(n);
        let u = perpendicular(n);
        let v = cross(n, u);
        let (lo, hi) = model.bounds();
        let s = (length(sub(hi, lo)) * 0.22).max(15.0);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| view.project(add(p, add(scale(u, a * s), scale(v, b * s)))));
        if corners.iter().all(|c| c.is_some()) {
            let pts: Vec<Pos2> = corners.iter().map(|c| c.unwrap().0).collect();
            painter.add(Shape::convex_polygon(
                pts.clone(),
                Color32::from_rgba_unmultiplied(255, 90, 60, 50),
                Stroke::new(1.5_f32, Color32::from_rgb(255, 120, 80)),
            ));
        }
        if let (Some(a), Some(b)) = (view.project(p), view.project(add(p, scale(n, s * 0.5)))) {
            painter.arrow(a.0, b.0 - a.0, Stroke::new(2.0_f32, Color32::from_rgb(255, 150, 100)));
        }
    }
    if let Some(j) = opt.joint_marker {
        if let Some((pt, _)) = view.project(j) {
            painter.circle(pt, 7.0, Color32::from_rgba_unmultiplied(80, 230, 140, 120), Stroke::new(2.0_f32, Color32::WHITE));
        }
    }
    if let Some((c, r)) = opt.brush {
        let u = perpendicular(sub(view.eye, c));
        if let (Some(a), Some(b)) = (view.project(c), view.project(add(c, scale(u, r)))) {
            painter.circle_stroke(a.0, (b.0 - a.0).length(), Stroke::new(1.5_f32, Color32::from_rgb(255, 230, 120)));
        }
    }
    for g in &opt.ghosts {
        let n = normalize(g.normal);
        let u = perpendicular(n);
        let v = cross(n, u);
        let (fill_a, line_a) = if g.enabled { (if g.selected { 110 } else { 60 }, 230) } else { (18, 70) };
        let col = if g.enabled { g.color } else { Color32::from_gray(150) };
        let pts: Vec<Pos2> = (0..20)
            .filter_map(|i| {
                let t = i as f32 / 20.0 * std::f32::consts::TAU;
                view.project(add(g.point, add(scale(u, t.cos() * g.radius), scale(v, t.sin() * g.radius)))).map(|p| p.0)
            })
            .collect();
        if pts.len() == 20 {
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), fill_a),
                Stroke::new(if g.selected { 2.5_f32 } else { 1.2_f32 }, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), line_a)),
            ));
        }
        if let Some((c, _)) = view.project(g.point) {
            painter.circle(c, if g.selected { 7.0 } else { 5.0 }, col, Stroke::new(1.5_f32, if g.selected { Color32::WHITE } else { Color32::BLACK }));
            if let Some((tip, _)) = view.project(add(g.point, scale(n, g.radius * 0.9))) {
                painter.line_segment([c, tip], Stroke::new(1.5_f32, col));
            }
        }
    }
    if !opt.sheet {
        draw_axis_gizmo(painter, &view, cam);
    }
    drawn
}

fn draw_grid(painter: &egui::Painter, view: &View) {
    let step: f32 = 10.0;
    let half: f32 = 150.0;
    let mut shapes = Vec::new();
    let mut i = -half;
    while i <= half + 0.1 {
        let major = (i / 50.0).fract().abs() < 1e-3;
        let col = if i.abs() < 0.1 {
            Color32::from_rgba_unmultiplied(120, 130, 150, 140)
        } else if major {
            Color32::from_rgba_unmultiplied(90, 98, 115, 110)
        } else {
            Color32::from_rgba_unmultiplied(70, 76, 90, 70)
        };
        for (a, b) in [([i, 0.0, -half], [i, 0.0, half]), ([-half, 0.0, i], [half, 0.0, i])] {
            if let (Some(pa), Some(pb)) = (view.project(a), view.project(b)) {
                shapes.push(Shape::line_segment([pa.0, pb.0], Stroke::new(1.0_f32, col)));
            }
        }
        i += step;
    }
    painter.extend(shapes);
}

fn draw_axis_gizmo(painter: &egui::Painter, view: &View, _cam: &Camera) {
    let origin = view.rect.left_bottom() + egui::vec2(48.0, -48.0);
    for (axis, col, label) in [
        ([1.0, 0.0, 0.0], Color32::from_rgb(235, 80, 80), "X"),
        ([0.0, 1.0, 0.0], Color32::from_rgb(110, 210, 90), "Y"),
        ([0.0, 0.0, 1.0], Color32::from_rgb(90, 140, 240), "Z"),
    ] {
        let d = egui::vec2(dot(axis, view.right), -dot(axis, view.up)) * 30.0;
        painter.line_segment([origin, origin + d], Stroke::new(2.5_f32, col));
        painter.text(origin + d * 1.25, egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.0), col);
    }
}
