//! GPU 3D viewport: every part's full-resolution mesh lives in video memory and is drawn by the
//! graphics card (the discrete GPU on hybrid laptops) through an egui-wgpu paint callback, with a
//! real depth buffer and MSAA. The processor only works out the camera and the part transforms each
//! frame, so orbiting, posing and exploding stay smooth on multi-million-triangle figures.
//!
//! The same look as the software renderer: two-light shading with a rim term, smooth or flat
//! shading (hard edges kept crisp), X-ray, wireframe, ghost mesh and the cutaway section plane.
//! The software renderer in `render.rs` is still used for the assembly sheet and as the fallback
//! when the window runs on OpenGL.

#![cfg(feature = "wgpu")]

use crate::mesh::*;
use crate::render::{self, DrawOptions, Shading, View};
use eframe::egui::{self, Rect};
use eframe::egui_wgpu::{self, wgpu};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// MSAA samples for the whole window (also passed to eframe in `main.rs`).
pub const MSAA: u32 = 4;
/// Depth buffer bits (passed to eframe in `main.rs`); 24 bits -> `Depth24Plus`.
pub const DEPTH_BITS: u8 = 24;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// Index buffers are split into chunks of at most this many indices.
const CHUNK_INDICES: usize = 30_000_000;
/// Meshes not drawn for this many frames are freed from video memory.
const EVICT_FRAMES: u64 = 600;
const LINE_SALT: u64 = 0x9e37_79b9_7f4a_7c15;

thread_local! {
    static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Meshes sent to the GPU but not confirmed yet (key -> frame sent). A frame egui throws away
    /// (its layout pass) never reaches the GPU, so anything unconfirmed is sent again shortly after.
    static KNOWN: std::cell::RefCell<HashMap<u64, u64>> = std::cell::RefCell::new(HashMap::new());
    static FRAME: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Vertex data ready to send (kept until the GPU confirms it has the mesh).
    static BUILT: std::cell::RefCell<HashMap<u64, Arc<Upload>>> = std::cell::RefCell::new(HashMap::new());
    /// Vertex data being prepared on a background thread.
    static BUILDING: std::cell::RefCell<HashMap<u64, std::sync::mpsc::Receiver<Upload>>> = std::cell::RefCell::new(HashMap::new());
    /// Fingerprint per part, keyed by its buffers' addresses and lengths plus a cheap sample, so a
    /// still model isn't re-hashed every frame.
    static FP: std::cell::RefCell<HashMap<(usize, usize, usize, usize), (u64, u64)>> = std::cell::RefCell::new(HashMap::new());
}

thread_local! {
    /// Parts being sculpted: their GPU mesh key is kept for the whole stroke (part id -> key).
    static PINNED: std::cell::RefCell<HashMap<(usize, usize, usize, usize), u64>> = std::cell::RefCell::new(HashMap::new());
}

/// Vertex patches waiting for the GPU: (mesh key, first vertex, interleaved position + normal).
/// Drained by the GPU side, so a frame egui throws away doesn't lose them.
static PATCHES: std::sync::Mutex<Vec<(u64, u32, Vec<f32>)>> = std::sync::Mutex::new(Vec::new());

fn part_id(p: &Part) -> (usize, usize, usize, usize) {
    (p.positions.as_ptr() as usize, p.positions.len(), p.tris.as_ptr() as usize, p.tris.len())
}

fn sample_of(p: &Part) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let step = (p.positions.len() / 64).max(1);
    for v in p.positions.iter().step_by(step) {
        for c in v {
            h = (h ^ c.to_bits() as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

/// Start a sculpt stroke on `p`: keep its mesh in video memory and patch it in place (true), or
/// false when it isn't on the GPU yet (then the old full re-upload is used).
pub fn sculpt_begin(p: &Part) -> bool {
    let key = part_key(p);
    if !gpu_has(key) {
        return false;
    }
    PINNED.with(|m| m.borrow_mut().insert(part_id(p), key));
    true
}

/// Send the new positions and normals of vertices `verts` (sorted) of a pinned part.
pub fn sculpt_patch(p: &Part, verts: &[u32], normals: &[V3]) {
    let Some(key) = PINNED.with(|m| m.borrow().get(&part_id(p)).copied()) else { return };
    let mut out = Vec::new();
    let mut k = 0;
    while k < verts.len() {
        let start = verts[k];
        let mut data = Vec::new();
        let mut j = k;
        while j < verts.len() && verts[j] == start + (j - k) as u32 {
            let (q, n) = (p.positions[verts[j] as usize], normals[j]);
            data.extend_from_slice(&[q[0], q[1], q[2], n[0], n[1], n[2]]);
            j += 1;
        }
        out.push((key, start, data));
        k = j;
    }
    if let Ok(mut q) = PATCHES.lock() {
        q.extend(out);
    }
}

/// Mesh renames waiting for the GPU (old key, new key).
static RENAMES: std::sync::Mutex<Vec<(u64, u64)>> = std::sync::Mutex::new(Vec::new());

/// End the stroke: the patched GPU mesh now stands for the part's new shape (no re-upload). It is
/// renamed to the new shape's fingerprint, so Undo (the old shape) isn't drawn with the new one.
pub fn sculpt_end(p: &Part) {
    if let Some(key) = PINNED.with(|m| m.borrow_mut().remove(&part_id(p))) {
        let new = render::fingerprint(p);
        if new != key {
            if let Ok(mut r) = RENAMES.lock() {
                r.push((key, new));
            }
            if let Ok(mut s) = GPU_HAS.lock() {
                if let Some(s) = s.as_mut() {
                    s.remove(&key);
                    s.insert(new);
                }
            }
        }
        FP.with(|m| m.borrow_mut().insert(part_id(p), (sample_of(p), new)));
    }
}

/// The meshes really in video memory (written by the GPU side when it uploads or frees one).
static GPU_HAS: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);

fn gpu_has(k: u64) -> bool {
    GPU_HAS.lock().map(|s| s.as_ref().map(|s| s.contains(&k)).unwrap_or(false)).unwrap_or(false)
}

/// Forget the cached part fingerprints (call after editing vertices in place, e.g. a sculpt dab),
/// so the next frame re-checks every part and uploads the edited ones.
pub fn invalidate() {
    FP.with(|m| m.borrow_mut().clear());
}

/// True once the GPU viewport is set up (wgpu renderer with our pipelines).
pub fn ready() -> bool {
    READY.with(|r| r.get())
}

/// Create the pipelines once, from the window's wgpu render state.
pub fn init(rs: &egui_wgpu::RenderState) {
    if std::env::var_os("ACTIONCRAFT_SOFTWARE_VIEW").is_some() {
        eprintln!("[ActionCraft GPU] ACTIONCRAFT_SOFTWARE_VIEW is set: the 3D view is drawn by the processor");
        return;
    }
    let device = &rs.device;
    // report GPU validation problems on the console instead of failing silently
    device.on_uncaptured_error(Box::new(|e| eprintln!("[ActionCraft GPU] error: {e}")));
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("actioncraft-view"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("actioncraft-view-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("actioncraft-view-layout"), bind_group_layouts: &[&bgl], push_constant_ranges: &[] });
    let vbuf = [wgpu::VertexBufferLayout {
        array_stride: 24,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        ],
    }];
    let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    let make = |label: &str, fs: &str, topology: wgpu::PrimitiveTopology, depth_write: bool, compare: wgpu::CompareFunction| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &vbuf },
            primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: depth_write, depth_compare: compare, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: MSAA, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: rs.target_format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        })
    };
    // resets depth to "far" inside one view's rectangle (colour untouched), so a part window's
    // figure is never hidden behind the main view's figure painted underneath it
    let depth_clear = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("actioncraft-depth-clear"),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_clear"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Always, stencil: Default::default(), bias: Default::default() }),
        multisample: wgpu::MultisampleState { count: MSAA, mask: !0, alpha_to_coverage_enabled: false },
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_clear"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: rs.target_format, blend: None, write_mask: wgpu::ColorWrites::empty() })] }),
        multiview: None,
        cache: None,
    });
    let res = Res {
        depth_clear,
        opaque: make("actioncraft-opaque", "fs_tri", wgpu::PrimitiveTopology::TriangleList, true, wgpu::CompareFunction::Less),
        see_through: make("actioncraft-see-through", "fs_tri", wgpu::PrimitiveTopology::TriangleList, false, wgpu::CompareFunction::Always),
        lines: make("actioncraft-lines", "fs_line", wgpu::PrimitiveTopology::LineList, false, wgpu::CompareFunction::Always),
        bgl,
        meshes: HashMap::new(),
        views: HashMap::new(),
    };
    rs.renderer.write().callback_resources.insert(res);
    READY.with(|r| r.set(true));
    eprintln!("[ActionCraft GPU] 3D viewport draws on the graphics card ({MSAA}x MSAA, full-resolution meshes in video memory)");
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibufs: Vec<(wgpu::Buffer, u32)>,
    last_used: u64,
}

struct ViewBufs {
    globals: wgpu::Buffer,
    parts: wgpu::Buffer,
    parts_cap: usize,
    bind: wgpu::BindGroup,
}

struct Res {
    depth_clear: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    see_through: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    meshes: HashMap<u64, GpuMesh>,
    views: HashMap<u32, ViewBufs>,
}

/// Mesh data on its way to the GPU: interleaved position + normal, and indices.
struct Upload {
    key: u64,
    verts: Vec<f32>,
    indices: Vec<u32>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PartU {
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    t: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Globals {
    vp: [[f32; 4]; 4],
    eye: [f32; 4],
    sec_p: [f32; 4],
    sec_n: [f32; 4],
    /// x: section on, y: smooth, z: unused, w: unused
    params: [f32; 4],
    line_color: [f32; 4],
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // plain-old-data structs of f32 (repr C), so their bytes are well defined
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

struct Draw {
    tri_key: Option<u64>,
    line_key: Option<u64>,
    instance: u32,
}

struct ViewCallback {
    view_id: u32,
    globals: Globals,
    parts: Vec<PartU>,
    draws: Vec<Draw>,
    see_through: bool,
    uploads: Vec<Arc<Upload>>,
    frame: u64,
}

impl egui_wgpu::CallbackTrait for ViewCallback {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _sd: &egui_wgpu::ScreenDescriptor, _enc: &mut wgpu::CommandEncoder, resources: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        let Some(res) = resources.get_mut::<Res>() else { return Vec::new() };
        for u in &self.uploads {
            let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("actioncraft-mesh-v"), contents: bytes(&u.verts), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST });
            let ibufs = u
                .indices
                .chunks(CHUNK_INDICES)
                .map(|c| (device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("actioncraft-mesh-i"), contents: bytes(c), usage: wgpu::BufferUsages::INDEX }), c.len() as u32))
                .collect();
            res.meshes.insert(u.key, GpuMesh { vbuf, ibufs, last_used: self.frame });
        }
        // sculpt strokes: write just the edited vertices into the mesh already in video memory
        let patches = PATCHES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        let renames = RENAMES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        let write = |m: &GpuMesh, start: u32, data: &[f32]| {
            let off = start as u64 * 24;
            if off + (data.len() * 4) as u64 <= m.vbuf.size() {
                queue.write_buffer(&m.vbuf, off, bytes(data));
            }
        };
        // patches for the old names first, then the renames, then patches for the new names
        let mut later = Vec::new();
        for (key, start, data) in patches {
            match res.meshes.get(&key) {
                Some(m) => write(m, start, &data),
                None => later.push((key, start, data)),
            }
        }
        for (old, new) in renames {
            if let Some(m) = res.meshes.remove(&old) {
                res.meshes.insert(new, m);
            }
        }
        for (key, start, data) in later {
            if let Some(m) = res.meshes.get(&key) {
                write(m, start, &data);
            }
        }
        for d in &self.draws {
            for k in [d.tri_key, d.line_key].into_iter().flatten() {
                if let Some(m) = res.meshes.get_mut(&k) {
                    m.last_used = self.frame;
                }
            }
        }
        // free meshes that haven't been drawn for a while (an edited part leaves its old copy behind)
        let frame = self.frame;
        res.meshes.retain(|_, m| frame.saturating_sub(m.last_used) <= EVICT_FRAMES);
        if let Ok(mut s) = GPU_HAS.lock() {
            *s = Some(res.meshes.keys().copied().collect());
        }
        let need = self.parts.len().max(1);
        let rebuild = res.views.get(&self.view_id).map(|v| v.parts_cap < need).unwrap_or(true);
        if rebuild {
            let cap = need.next_power_of_two().max(64);
            let globals = device.create_buffer(&wgpu::BufferDescriptor { label: Some("actioncraft-globals"), size: std::mem::size_of::<Globals>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let parts = device.create_buffer(&wgpu::BufferDescriptor { label: Some("actioncraft-parts"), size: (cap * std::mem::size_of::<PartU>()) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("actioncraft-view-bind"),
                layout: &res.bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: parts.as_entire_binding() }],
            });
            res.views.insert(self.view_id, ViewBufs { globals, parts, parts_cap: cap, bind });
        }
        let v = &res.views[&self.view_id];
        queue.write_buffer(&v.globals, 0, bytes(std::slice::from_ref(&self.globals)));
        if !self.parts.is_empty() {
            queue.write_buffer(&v.parts, 0, bytes(&self.parts));
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &egui_wgpu::CallbackResources) {
        let Some(res) = resources.get::<Res>() else { return };
        let Some(v) = res.views.get(&self.view_id) else { return };
        if std::env::var_os("ACTIONCRAFT_GPU_DEBUG").is_some() {
            let found = self.draws.iter().filter(|d| d.tri_key.map(|k| res.meshes.contains_key(&k)).unwrap_or(false)).count();
            eprintln!("[ActionCraft GPU] paint view {}: {} draws, {} meshes found, vp {:?}, viewport {}x{}", self.view_id, self.draws.len(), found, self.globals.vp, _info.viewport_in_pixels().width_px, _info.viewport_in_pixels().height_px);
        }
        pass.set_bind_group(0, &v.bind, &[]);
        pass.set_pipeline(&res.depth_clear);
        pass.draw(0..3, 0..1);
        let draw = |pass: &mut wgpu::RenderPass<'static>, key: u64, inst: u32| {
            if let Some(m) = res.meshes.get(&key) {
                pass.set_vertex_buffer(0, m.vbuf.slice(..));
                for (ib, n) in &m.ibufs {
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*n, 0, inst..inst + 1);
                }
            }
        };
        pass.set_pipeline(if self.see_through { &res.see_through } else { &res.opaque });
        for d in &self.draws {
            if let Some(k) = d.tri_key {
                draw(pass, k, d.instance);
            }
        }
        if self.draws.iter().any(|d| d.line_key.is_some()) {
            pass.set_pipeline(&res.lines);
            for d in &self.draws {
                if let Some(k) = d.line_key {
                    draw(pass, k, d.instance);
                }
            }
        }
    }
}

/// Fingerprint of a part, cached while its buffers stay put (a cheap sample also has to match, so
/// in-place edits such as sculpting are noticed).
fn part_key(p: &Part) -> u64 {
    let id = part_id(p);
    if let Some(k) = PINNED.with(|m| m.borrow().get(&id).copied()) {
        return k;
    }
    let sample = sample_of(p);
    if let Some((s, k)) = FP.with(|m| m.borrow().get(&id).copied()) {
        if s == sample {
            return k;
        }
    }
    let k = render::fingerprint(p);
    FP.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(id, (sample, k));
    });
    k
}

/// Smooth vertex normals, on all cores.
fn normals(p: &Part) -> Vec<V3> {
    use rayon::prelude::*;
    let face: Vec<V3> = p
        .tris
        .par_iter()
        .map(|t| {
            let (a, b, c) = (p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]);
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    let mut n = vec![[0.0f32; 3]; p.positions.len()];
    for (t, f) in p.tris.iter().zip(&face) {
        for &i in t {
            let v = &mut n[i as usize];
            v[0] += f[0];
            v[1] += f[1];
            v[2] += f[2];
        }
    }
    n.into_par_iter().map(normalize).collect()
}

fn tri_upload(key: u64, p: &Part) -> Upload {
    use rayon::prelude::*;
    let nrm = normals(p);
    let verts: Vec<f32> = p.positions.par_iter().zip(nrm.par_iter()).flat_map_iter(|(a, b)| [a[0], a[1], a[2], b[0], b[1], b[2]]).collect();
    let indices: Vec<u32> = p.tris.par_iter().flat_map_iter(|t| *t).collect();
    Upload { key, verts, indices }
}

/// Edges for wireframe / X-ray: each shared edge once (a closed surface lists every edge in both
/// directions, so keeping a < b halves it), plus the edges only one triangle uses.
fn line_upload(key: u64, p: &Part) -> Upload {
    use rayon::prelude::*;
    let nrm = normals(p);
    let verts: Vec<f32> = p.positions.par_iter().zip(nrm.par_iter()).flat_map_iter(|(a, b)| [a[0], a[1], a[2], b[0], b[1], b[2]]).collect();
    let indices: Vec<u32> = p.tris.par_iter().flat_map_iter(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].into_iter().filter(|(a, b)| a < b).flat_map(|(a, b)| [a, b])).collect();
    Upload { key, verts, indices }
}

/// Draw the model on the GPU (adds one paint callback). Returns the number of triangles drawn, or
/// None if the GPU viewport isn't available (the caller then uses the software renderer).
pub fn draw_model(painter: &egui::Painter, view: &View, rect: Rect, model: &Model, opt: &DrawOptions, view_id: u32) -> Option<usize> {
    if !ready() {
        return None;
    }
    let frame = FRAME.with(|f| {
        let v = f.get() + 1;
        f.set(v);
        v
    });
    let xfs = render::part_transforms(model, opt.explode);
    let see_through = opt.shading == Shading::XRay || (opt.ghost > 0.0 && opt.shading == Shading::Solid);
    let want_tris = opt.shading != Shading::Wireframe;
    let want_lines = opt.shading != Shading::Solid;
    let mut uploads = Vec::new();
    let mut parts = Vec::new();
    let mut draws = Vec::new();
    let mut drawn = 0usize;
    for (pi, part) in model.parts.iter().enumerate() {
        if !part.visible || part.tris.is_empty() {
            continue;
        }
        let key = part_key(part);
        let mut need = |k: u64, lines: bool| {
            // upload unless the GPU has it, or it was sent in the last few frames and is on its way
            let send = !gpu_has(k) && KNOWN.with(|m| m.borrow().get(&k).map(|&f| frame.saturating_sub(f) > 3).unwrap_or(true));
            if gpu_has(k) {
                BUILT.with(|b| b.borrow_mut().remove(&k));
                return k;
            }
            // a big part's vertex data is prepared on background threads (the part pops in when it's
            // ready); small ones right away
            let built = BUILT.with(|b| b.borrow().get(&k).cloned()).or_else(|| {
                let done = BUILDING.with(|b| b.borrow().get(&k).and_then(|rx| rx.try_recv().ok()));
                if let Some(u) = done {
                    BUILDING.with(|b| b.borrow_mut().remove(&k));
                    let u = Arc::new(u);
                    BUILT.with(|b| b.borrow_mut().insert(k, u.clone()));
                    return Some(u);
                }
                if BUILDING.with(|b| b.borrow().contains_key(&k)) {
                    return None;
                }
                if part.tris.len() < 200_000 {
                    let u = Arc::new(if lines { line_upload(k, part) } else { tri_upload(k, part) });
                    BUILT.with(|b| b.borrow_mut().insert(k, u.clone()));
                    return Some(u);
                }
                let copy = part.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(if lines { line_upload(k, &copy) } else { tri_upload(k, &copy) });
                });
                BUILDING.with(|b| b.borrow_mut().insert(k, rx));
                None
            });
            if let Some(u) = built {
                if send {
                    KNOWN.with(|m| m.borrow_mut().insert(k, frame));
                    uploads.push(u);
                }
            }
            k
        };
        let tri_key = want_tris.then(|| need(key, false));
        let line_key = want_lines.then(|| need(key ^ LINE_SALT, true));
        let base = if Some(pi) == opt.selected {
            [150, 190, 250]
        } else if opt.highlight.contains(&pi) {
            [235, 80, 70]
        } else {
            part.color
        };
        let alpha = if opt.shading == Shading::XRay {
            70.0 / 255.0
        } else if opt.ghost > 0.0 {
            1.0 - opt.ghost.clamp(0.0, 1.0) * 0.92
        } else {
            1.0
        };
        let x = xfs[pi];
        let c = |v: V3| [v[0], v[1], v[2], 0.0];
        parts.push(PartU { c0: c(x.cols[0]), c1: c(x.cols[1]), c2: c(x.cols[2]), t: c(x.t), color: [base[0] as f32 / 255.0, base[1] as f32 / 255.0, base[2] as f32 / 255.0, alpha] });
        draws.push(Draw { tri_key, line_key, instance: (parts.len() - 1) as u32 });
        drawn += part.tris.len();
    }
    KNOWN.with(|m| m.borrow_mut().retain(|_, f| frame.saturating_sub(*f) <= 3));
    // camera: the same projection as the software renderer, so overlays line up exactly
    let (w, h) = (rect.width().max(1.0), rect.height().max(1.0));
    let (sx, sy) = (view.focal / (w * 0.5), view.focal / (h * 0.5));
    let (lo, hi) = model.bounds();
    let size = length(sub(hi, lo)).max(10.0);
    let dist = length(sub(scale(add(lo, hi), 0.5), view.eye));
    let near = 1.0f32;
    let far = (dist + size * 4.0).max(near + 100.0) * 2.0;
    let a = far / (far - near);
    let b = -far * near / (far - near);
    let e = view.eye;
    let row = |v: V3, k: f32, extra: f32| [v[0] * k, v[1] * k, v[2] * k, -dot(v, e) * k + extra];
    let rows = [row(view.right, sx, 0.0), row(view.up, sy, 0.0), row(view.fwd, a, b), row(view.fwd, 1.0, 0.0)];
    // WGSL matrices are column-major
    let mut vp = [[0.0f32; 4]; 4];
    for (r, rv) in rows.iter().enumerate() {
        for (cidx, col) in vp.iter_mut().enumerate() {
            col[r] = rv[cidx];
        }
    }
    let (sec_on, sp, sn) = match opt.section {
        Some((p, n)) => (1.0, p, normalize(n)),
        None => (0.0, [0.0; 3], [0.0, 1.0, 0.0]),
    };
    let line_color = if opt.shading == Shading::XRay { [160.0 / 255.0, 210.0 / 255.0, 1.0, 40.0 / 255.0] } else { [120.0 / 255.0, 190.0 / 255.0, 1.0, 1.0] };
    let smooth = opt.smooth && opt.section.is_none();
    let globals = Globals {
        vp,
        eye: [e[0], e[1], e[2], 1.0],
        sec_p: [sp[0], sp[1], sp[2], 0.0],
        sec_n: [sn[0], sn[1], sn[2], 0.0],
        params: [sec_on, if smooth { 1.0 } else { 0.0 }, 0.0, 0.0],
        line_color,
    };
    let cb = ViewCallback { view_id, globals, parts, draws, see_through, uploads, frame };
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, cb));
    Some(drawn)
}

const SHADER: &str = r#"
struct Globals {
    vp: mat4x4<f32>,
    eye: vec4<f32>,
    sec_p: vec4<f32>,
    sec_n: vec4<f32>,
    params: vec4<f32>,
    line_color: vec4<f32>,
};
struct PartU {
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    t: vec4<f32>,
    color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> parts: array<PartU>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
};

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @builtin(instance_index) i: u32) -> VOut {
    let u = parts[i];
    let w = u.c0.xyz * p.x + u.c1.xyz * p.y + u.c2.xyz * p.z + u.t.xyz;
    var o: VOut;
    o.pos = g.vp * vec4<f32>(w, 1.0);
    o.world = w;
    o.normal = u.c0.xyz * n.x + u.c1.xyz * n.y + u.c2.xyz * n.z;
    o.inst = i;
    return o;
}

@fragment
fn fs_tri(v: VOut) -> @location(0) vec4<f32> {
    // derivatives first (before any discard), for the flat face normal
    let fn_raw = cross(dpdx(v.world), dpdy(v.world));
    let view_dir = normalize(g.eye.xyz - v.world);
    if (g.params.x > 0.5 && dot(v.world - g.sec_p.xyz, g.sec_n.xyz) > 0.0) {
        discard;
    }
    var nf = normalize(fn_raw);
    if (dot(nf, view_dir) < 0.0) {
        nf = -nf;
    }
    var n = nf;
    let vl = length(v.normal);
    var vn = nf;
    if (vl > 1e-12) {
        vn = v.normal / vl;
    }
    // smooth only where the surface is curved, so box edges and cut caps stay crisp
    if (g.params.y > 0.5 && dot(vn, nf) > 0.8) {
        n = vn;
    }
    let key = normalize(vec3<f32>(0.45, 0.8, 0.55));
    let fill = normalize(vec3<f32>(-0.6, 0.3, -0.4));
    let f = 1.0 - abs(dot(n, view_dir));
    let k = 0.26 + max(dot(n, key), 0.0) * 0.72 + max(dot(n, fill), 0.0) * 0.22 + f * f * f * 0.18;
    let base = parts[v.inst].color;
    var rgb = min(base.rgb * k, vec3<f32>(1.0));
    // cutaway: the inside surfaces in a darker interior shade
    if (g.params.x > 0.5 && dot(vn, view_dir) < 0.0) {
        rgb = rgb * 0.6;
    }
    let a = base.a;
    return vec4<f32>(rgb * a, a);
}

@vertex
fn vs_clear(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 1.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}

@fragment
fn fs_line(v: VOut) -> @location(0) vec4<f32> {
    if (g.params.x > 0.5 && dot(v.world - g.sec_p.xyz, g.sec_n.xyz) > 0.0) {
        discard;
    }
    let c = g.line_color;
    return vec4<f32>(c.rgb * c.a, c.a);
}
"#;
