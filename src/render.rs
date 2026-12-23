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
        // "right" from the yaw alone: always level and never undefined, so the camera can tumble
        // smoothly right over the top and underneath (full 360° orbit, no stop at the poles)
        let y = self.yaw.to_radians();
        let right = [y.cos(), 0.0, -y.sin()];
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

#[derive(Clone)]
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
    /// Ghost mesh: 0 = solid, 1 = fully see-through (joints, sockets and pin channels show inside).
    pub ghost: f32,
    /// Draw the model on the graphics card in this view slot (None = software renderer).
    pub gpu: Option<u32>,
}

/// A suggested cut plane + joint marker shown before it is applied.
#[derive(Clone)]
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
    #[cfg(feature = "wgpu")]
    let gpu_drawn = opt.gpu.and_then(|id| crate::gpu_view::draw_model(painter, &view, rect, model, opt, id));
    #[cfg(not(feature = "wgpu"))]
    let gpu_drawn: Option<usize> = None;
    let (tris, lines, drawn) = match gpu_drawn {
        Some(n) => (Vec::new(), Vec::new(), n),
        None => prepare_frame(&view, model, opt, FAST.with(|f| f.get())),
    };
    if !tris.is_empty() {
        // Rasterise the projected triangles into one image on every CPU core, then hand the
        // compositor a single texture. This replaces hundreds of thousands of per-triangle mesh
        // vertices (and the per-frame tessellation + vertex upload that came with them) with one
        // GPU texture, so the viewport stays interactive even on multi-million-triangle meshes.
        let image = rasterize(&tris, rect, painter.pixels_per_point());
        let tex = viewport_texture(painter.ctx(), image);
        painter.image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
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

// The one texture the software rasteriser draws into. Recreated only once, then updated in place
// every frame, so no texture is leaked when the window is resized.
thread_local! {
    static VIEWPORT_TEX: std::cell::RefCell<Option<egui::TextureHandle>> = const { std::cell::RefCell::new(None) };
}

fn viewport_texture(ctx: &egui::Context, image: egui::ColorImage) -> egui::TextureId {
    let opts = egui::TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::ClampToEdge,
        mipmap_mode: None,
    };
    VIEWPORT_TEX.with(|slot| {
        let mut slot = slot.borrow_mut();
        match slot.as_mut() {
            Some(t) => {
                t.set(image, opts);
                t.id()
            }
            None => {
                let t = ctx.load_texture("actioncraft-viewport", image, opts);
                let id = t.id();
                *slot = Some(t);
                id
            }
        }
    })
}

#[inline]
fn edge(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Software-rasterise the projected triangles (already sorted back-to-front) into an RGBA image.
/// Far-to-near painter order is preserved inside each horizontal band, so the result matches the old
/// per-triangle painter; the work is spread over every core, and the image is uploaded once per frame.
fn rasterize(tris: &[Tri], rect: Rect, ppp: f32) -> egui::ColorImage {
    use rayon::prelude::*;
    let w_pt = rect.width().max(1.0);
    let h_pt = rect.height().max(1.0);
    let cap = 2048.0f32;
    let mut w = (w_pt * ppp).round().max(1.0) as usize;
    let mut h = (h_pt * ppp).round().max(1.0) as usize;
    if (w.max(h) as f32) > cap {
        let k = cap / (w.max(h) as f32);
        w = (w as f32 * k).max(1.0) as usize;
        h = (h as f32 * k).max(1.0) as usize;
    }
    if tris.is_empty() {
        return egui::ColorImage::new([1, 1], Color32::TRANSPARENT);
    }
    let sx = w as f32 / w_pt;
    let sy = h as f32 / h_pt;
    let (x0, y0) = (rect.min.x, rect.min.y);
    // Precompute pixel-space vertices and straight-alpha RGBA colours once, outside the band loop.
    struct Rt {
        p: [[f32; 2]; 3],
        c: [[f32; 4]; 3],
    }
    let rts: Vec<Rt> = tris
        .iter()
        .map(|t| Rt {
            p: [
                [(t.p[0].x - x0) * sx, (t.p[0].y - y0) * sy],
                [(t.p[1].x - x0) * sx, (t.p[1].y - y0) * sy],
                [(t.p[2].x - x0) * sx, (t.p[2].y - y0) * sy],
            ],
            c: [
                [t.color[0].r() as f32, t.color[0].g() as f32, t.color[0].b() as f32, t.color[0].a() as f32],
                [t.color[1].r() as f32, t.color[1].g() as f32, t.color[1].b() as f32, t.color[1].a() as f32],
                [t.color[2].r() as f32, t.color[2].g() as f32, t.color[2].b() as f32, t.color[2].a() as f32],
            ],
        })
        .collect();
    let mut rgba = vec![0u8; w * h * 4];
    let bands = rayon::current_num_threads().max(1);
    let rows = h.div_ceil(bands);
    rgba.par_chunks_mut(w * 4 * rows.max(1)).enumerate().for_each(|(band, chunk)| {
        let y_start = band * rows;
        let band_h = chunk.len() / (w * 4);
        let y_end = (y_start + band_h).min(h);
        for rt in &rts {
            let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
            let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
            for p in &rt.p {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_y = min_y.min(p[1]);
                max_y = max_y.max(p[1]);
            }
            let x0i = (min_x.floor() as i32).max(0);
            let x1i = (max_x.ceil() as i32).min(w as i32);
            let y0i = (min_y.floor() as i32).max(y_start as i32);
            let y1i = (max_y.ceil() as i32).min(y_end as i32);
            if x1i <= x0i || y1i <= y0i {
                continue;
            }
            let (a, b, c) = (rt.p[0], rt.p[1], rt.p[2]);
            let area = edge(a, b, c);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;
            let opaque = rt.c[0][3] >= 254.0 && rt.c[1][3] >= 254.0 && rt.c[2][3] >= 254.0;
            for py in y0i..y1i {
                let yf = py as f32 + 0.5;
                let row_off = (py - y_start as i32) as usize * w * 4;
                for px in x0i..x1i {
                    let xf = px as f32 + 0.5;
                    let w0 = edge(b, c, [xf, yf]);
                    let w1 = edge(c, a, [xf, yf]);
                    let w2 = edge(a, b, [xf, yf]);
                    let inside = (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0);
                    if !inside {
                        continue;
                    }
                    let b0 = w0 * inv_area;
                    let b1 = w1 * inv_area;
                    let b2 = w2 * inv_area;
                    let r = b0 * rt.c[0][0] + b1 * rt.c[1][0] + b2 * rt.c[2][0];
                    let g = b0 * rt.c[0][1] + b1 * rt.c[1][1] + b2 * rt.c[2][1];
                    let bl = b0 * rt.c[0][2] + b1 * rt.c[1][2] + b2 * rt.c[2][2];
                    let idx = row_off + px as usize * 4;
                    if opaque {
                        chunk[idx] = r.round() as u8;
                        chunk[idx + 1] = g.round() as u8;
                        chunk[idx + 2] = bl.round() as u8;
                        chunk[idx + 3] = 255;
                    } else {
                        let alpha = b0 * rt.c[0][3] + b1 * rt.c[1][3] + b2 * rt.c[2][3];
                        let sa = alpha / 255.0;
                        let (dr, dg, db, da) = (chunk[idx] as f32, chunk[idx + 1] as f32, chunk[idx + 2] as f32, chunk[idx + 3] as f32);
                        chunk[idx] = (r * sa + dr * (1.0 - sa)).round() as u8;
                        chunk[idx + 1] = (g * sa + dg * (1.0 - sa)).round() as u8;
                        chunk[idx + 2] = (bl * sa + db * (1.0 - sa)).round() as u8;
                        chunk[idx + 3] = (alpha + da * (1.0 - sa)).min(255.0).round() as u8;
                    }
                }
            }
        }
    });
    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

// ---------------------------------------------------------------- frame preparation (fast path)
//
// The full-resolution mesh is never changed for display. For drawing, each part's per-vertex normals
// are cached (re-made only when the part changes), parts heavier than PROXY_TRIS are drawn from a
// cached display-only proxy (vertex clustering), and the per-triangle shading runs on every core.
// Picking, cutting, containment and every export use the full mesh.

/// Parts with more triangles than this are drawn from a lighter display copy.
pub const PROXY_TRIS: usize = 250_000;

thread_local! {
    /// Fast path on (cached normals, display proxies, parallel shading); off = the old single-threaded path.
    pub static FAST: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static CACHE: std::cell::RefCell<std::collections::HashMap<u64, std::sync::Arc<PartCache>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub struct PartCache {
    pub positions: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
    pub normals: Vec<V3>,
    pub proxy: bool,
}

/// Fingerprint of a part's geometry (changes whenever any vertex or triangle changes).
pub fn fingerprint(p: &Part) -> u64 {
    use rayon::prelude::*;
    let mix = |h: u64, x: u64| (h ^ x).wrapping_mul(0x100_0000_01b3).rotate_left(5);
    let a = p.positions.par_chunks(4096).map(|c| c.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| mix(mix(mix(h, v[0].to_bits() as u64), v[1].to_bits() as u64), v[2].to_bits() as u64))).reduce(|| 0, &mix);
    let b = p.tris.par_chunks(8192).map(|c| c.iter().fold(7u64, |h, t| mix(mix(mix(h, t[0] as u64), t[1] as u64), t[2] as u64))).reduce(|| 0, &mix);
    mix(mix(a, b), (p.positions.len() as u64) << 32 | p.tris.len() as u64)
}

/// Display-only lighter copy of a heavy part: vertices merged on a grid sized for about `target` triangles.
pub fn make_proxy(p: &Part, target: usize) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (lo, hi) = p.bounds();
    let ext = sub(hi, lo);
    let big = ext[0].max(ext[1]).max(ext[2]).max(1e-6);
    // a closed surface on an n-cell grid has about 4n² triangles at this resolution
    let n = ((target as f32 / 1.5).sqrt()).max(8.0);
    let cell = big / n;
    let mut map: std::collections::HashMap<(i32, i32, i32), u32> = std::collections::HashMap::new();
    let mut sums: Vec<(V3, u32)> = Vec::new();
    let remap: Vec<u32> = p
        .positions
        .iter()
        .map(|v| {
            let k = (((v[0] - lo[0]) / cell) as i32, ((v[1] - lo[1]) / cell) as i32, ((v[2] - lo[2]) / cell) as i32);
            let id = *map.entry(k).or_insert_with(|| {
                sums.push(([0.0; 3], 0));
                (sums.len() - 1) as u32
            });
            let e = &mut sums[id as usize];
            e.0 = add(e.0, *v);
            e.1 += 1;
            id
        })
        .collect();
    let pos: Vec<V3> = sums.iter().map(|(s, c)| scale(*s, 1.0 / *c as f32)).collect();
    let mut seen = std::collections::HashSet::new();
    let tris = p
        .tris
        .iter()
        .map(|t| [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]])
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .filter(|t| {
            let mut k = *t;
            k.sort_unstable();
            seen.insert(k)
        })
        .collect();
    (pos, tris)
}

fn normals_of(positions: &[V3], tris: &[[u32; 3]]) -> Vec<V3> {
    let mut n = vec![[0.0f32; 3]; positions.len()];
    for t in tris {
        let (a, b, c) = (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
        let f = cross(sub(b, a), sub(c, a));
        for &i in t {
            n[i as usize] = add(n[i as usize], f);
        }
    }
    n.into_iter().map(normalize).collect()
}

/// Cached display data for a part (normals, and a proxy if it's heavy).
pub fn part_cache(p: &Part) -> std::sync::Arc<PartCache> {
    let key = fingerprint(p);
    if let Some(c) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return c;
    }
    let c = if p.tris.len() > PROXY_TRIS {
        let (pos, tris) = make_proxy(p, PROXY_TRIS);
        let normals = normals_of(&pos, &tris);
        PartCache { positions: pos, tris, normals, proxy: true }
    } else {
        PartCache { positions: p.positions.clone(), tris: p.tris.clone(), normals: p.vertex_normals(), proxy: false }
    };
    let c = std::sync::Arc::new(c);
    CACHE.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 256 {
            m.clear();
        }
        m.insert(key, c.clone());
    });
    c
}

pub struct Tri {
    pub depth: f32,
    pub p: [Pos2; 3],
    pub color: [Color32; 3],
}

/// Project, cull and shade every visible triangle. `fast`: cached normals, display proxies for heavy
/// parts and all CPU cores; otherwise the original single-threaded full-mesh path (kept for timing).
pub fn prepare_frame(view: &View, model: &Model, opt: &DrawOptions, fast: bool) -> (Vec<Tri>, Vec<[Pos2; 2]>, usize) {
    use rayon::prelude::*;
    let xfs = part_transforms(model, opt.explode);
    let light_key = normalize([0.45, 0.8, 0.55]);
    let light_fill = normalize([-0.6, 0.3, -0.4]);
    let mut all_tris: Vec<Tri> = Vec::new();
    let mut all_lines: Vec<[Pos2; 2]> = Vec::new();
    let mut drawn = 0usize;
    for (pi, part) in model.parts.iter().enumerate() {
        if !part.visible {
            continue;
        }
        let xf = xfs[pi];
        let smooth = opt.smooth && opt.shading == Shading::Solid && opt.section.is_none();
        // geometry to draw: the cached (maybe proxy) copy on the fast path, the part itself otherwise
        let cache = if fast { Some(part_cache(part)) } else { None };
        let (positions, ptris): (&[V3], &[[u32; 3]]) = match &cache {
            Some(c) if opt.section.is_none() => (&c.positions, &c.tris),
            _ => (&part.positions, &part.tris),
        };
        let use_cache_normals = cache.as_ref().map(|c| opt.section.is_none() || !c.proxy).unwrap_or(false);
        let (world, proj): (Vec<V3>, Vec<Option<(Pos2, f32)>>) = if fast {
            let w: Vec<V3> = positions.par_iter().map(|p| xf.apply(*p)).collect();
            let pr = w.par_iter().map(|p| view.project(*p)).collect();
            (w, pr)
        } else {
            let w: Vec<V3> = positions.iter().map(|p| xf.apply(*p)).collect();
            let pr = w.iter().map(|p| view.project(*p)).collect();
            (w, pr)
        };
        let vnormals: Vec<V3> = if smooth {
            match (&cache, use_cache_normals) {
                (Some(c), true) => c.normals.par_iter().map(|n| xf.rot(*n)).collect(),
                _ => part.vertex_normals().into_iter().map(|n| xf.rot(n)).collect(),
            }
        } else {
            Vec::new()
        };
        let base = if Some(pi) == opt.selected {
            [150, 190, 250] // blue selection highlight
        } else if opt.highlight.contains(&pi) {
            [235, 80, 70]
        } else {
            part.color
        };
        let work = |chunk: &[[u32; 3]]| -> (Vec<Tri>, Vec<[Pos2; 2]>, usize) {
            let mut tris = Vec::with_capacity(chunk.len());
            let mut lines = Vec::new();
            let mut drawn = 0usize;
            for t in chunk {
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
                if opt.shading == Shading::Solid && opt.ghost <= 0.0 && facing < 0.0 {
                    continue; // back-face cull (a ghost mesh shows its inside too)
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
                // Ghost Mesh slider: fade the solid shading so joints inside show through
                let color = if opt.ghost > 0.0 && opt.shading != Shading::XRay {
                    let alpha = (255.0 * (1.0 - opt.ghost.clamp(0.0, 1.0) * 0.92)) as u8;
                    color.map(|c| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha))
                } else {
                    color
                };
                tris.push(Tri { depth: (a.1 + b.1 + c.1) / 3.0, p: [a.0, b.0, c.0], color });
                if opt.shading == Shading::XRay {
                    lines.push([a.0, b.0]);
                }
            }
            (tris, lines, drawn)
        };
        if fast {
            let parts: Vec<(Vec<Tri>, Vec<[Pos2; 2]>, usize)> = ptris.par_chunks(8192).map(work).collect();
            for (t, l, d) in parts {
                all_tris.extend(t);
                all_lines.extend(l);
                drawn += d;
            }
        } else {
            let (t, l, d) = work(ptris);
            all_tris.extend(t);
            all_lines.extend(l);
            drawn += d;
        }
    }
    if fast {
        all_tris.par_sort_unstable_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    } else {
        all_tris.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    }
    (all_tris, all_lines, drawn)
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
