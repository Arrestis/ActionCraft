//! Separate body-part windows (v0.25). A strict three-step pipeline:
//!
//! 1. **Import & Split Figure** - one button cuts the figure into five closed parts (core with a
//!    read-only head, each arm with its hand, each leg with its foot) and opens a window for each.
//! 2. **Body-part windows** - every part lives in its own movable `egui::Window` with its own mesh,
//!    cuts, joints, undo stack, hover tree and GPU view slot, so nothing overlaps or blocks it.
//!    Inside: **A. Separate Limb Segments** (Apply Cut) and **B. Add Joints** (large visual cards,
//!    clearance sliders, smooth 4x4-only dragging, Apply Joint Boolean). Every commit replaces that
//!    window's mesh at once and shows the new triangle count and segment list.
//! 3. **Combine & Export** - a window with the core, where each finished limb is attached (its real,
//!    modified mesh) or detached one at a time, and every part exported as a watertight STL.

use crate::app::*;
use crate::limbs::{self, Asm, Card, Clear, Frame, Ghost, JointJob, JointRec, Spot};
use crate::mesh::*;
use crate::render::{Camera, Shading, View};
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::Instant;

/// Thumbnail size in pixels (drawn at half size so it stays crisp on high-DPI screens).
const THUMB_PX: usize = 280;
const CARD_IMG: f32 = 140.0;
/// GPU view slots: part windows use 10.., the Combine window 20.
const VIEW_BASE: u32 = 10;
const COMBINE_VIEW: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    Free,
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Cut,
    Joints,
}

/// The joint being placed in a window.
pub struct Placement {
    pub card: &'static str,
    /// where it is drawn (eases towards `target`)
    pub pivot: V3,
    /// where the click / drag wants it
    pub target: V3,
    /// parent -> child
    pub axis: V3,
    pub rot: [f32; 3],
    pub scale: f32,
    pub auto_size: bool,
    pub section_r: f32,
    pub wall: Option<f32>,
}

/// A drag anchored at pointer-down: the plane (or axis) it moves on, the grab offset, and the last
/// raw position, so only the pointer's movement is applied (the joint never jumps to the cursor).
pub struct Drag {
    handle: Handle,
    plane_n: V3,
    plane_p: V3,
    offset: V3,
    last_raw: V3,
    pending: V3,
    axis_dir: V3,
    t0: f32,
    start_target: V3,
}

/// A segment cut made in a window (the joint at that spot goes between these two pieces).
#[derive(Clone, Debug)]
pub struct CutRec {
    pub spot: Spot,
    pub pivot: V3,
    pub axis: V3,
    pub parent: String,
    pub child: String,
}

/// A window's undo entry (a seam joint also changed the core window, so its copy is kept too).
pub struct Snap {
    model: Model,
    cuts: usize,
    joints: usize,
    core: Option<Model>,
}

/// What a background cut / joint hands back to its window.
pub struct WinOut {
    model: Model,
    note: String,
    cut: Option<CutRec>,
    joint: Option<JointRec>,
    /// parts that belong to the core window (a shoulder / hip joint also cuts the core's socket)
    core_names: Vec<String>,
}

/// One body part's own window: its mesh and everything done to it.
pub struct PartWin {
    pub asm: Asm,
    pub open: bool,
    pub model: Model,
    pub cam: Camera,
    pub undo: Vec<Snap>,
    pub cuts: Vec<CutRec>,
    pub joints: Vec<JointRec>,
    bvh: Option<(u64, limbs::Bvh)>,
    pub view_id: u32,
    pub mode: Mode,
    pub cut_spot: Option<Spot>,
    /// planned cut: (pivot, axis, section radius)
    pub cut: Option<(V3, V3, f32)>,
    pub cut_offset: f32,
    pub card: Option<&'static str>,
    pub place: Option<Placement>,
    ghost: Option<Ghost>,
    pub clear: Clear,
    drag: Option<Drag>,
    hot: Option<Handle>,
    hover: Option<V3>,
    hits: Vec<(f32, usize)>,
    last_pointer: Option<Pos2>,
    job: Option<(Receiver<Result<WinOut, String>>, Instant, String)>,
    pub queue: Vec<JointJob>,
    pub badge: Option<(bool, String)>,
    pub smoothing: bool,
    pub auto_shrink: bool,
    order: Vec<(f32, u32)>,
    proj: Vec<Option<(Pos2, f32)>>,
    focus_req: bool,
    pub orbit: (f32, f32),
}

impl PartWin {
    fn new(asm: Asm, model: Model, idx: usize) -> Self {
        let mut cam = Camera::default();
        let (lo, hi) = model.bounds();
        cam.frame(lo, hi);
        cam.distance = (length(sub(hi, lo)) * 1.9).clamp(40.0, 400.0);
        PartWin {
            asm,
            open: true,
            model,
            cam,
            undo: Vec::new(),
            cuts: Vec::new(),
            joints: Vec::new(),
            bvh: None,
            view_id: VIEW_BASE + idx as u32,
            mode: Mode::Cut,
            cut_spot: None,
            cut: None,
            cut_offset: 0.0,
            card: None,
            place: None,
            ghost: None,
            clear: Clear::default(),
            drag: None,
            hot: None,
            hover: None,
            hits: Vec::new(),
            last_pointer: None,
            job: None,
            queue: Vec::new(),
            badge: None,
            smoothing: true,
            auto_shrink: true,
            order: Vec::new(),
            proj: Vec::new(),
            focus_req: false,
            orbit: (0.0, 0.0),
        }
    }
    pub fn title(&self) -> String {
        match self.asm {
            Asm::Core => "Core Window — Torso + Head + Hips".into(),
            a => format!("{} Window", a.label()),
        }
    }
    fn tris(&self) -> usize {
        self.model.tri_count()
    }
    fn watertight(&self) -> bool {
        self.model.parts.iter().all(|p| Model { name: String::new(), parts: vec![p.clone()] }.manifold_report().is_watertight())
    }
    fn assign(&self) -> HashMap<String, Asm> {
        self.model.parts.iter().map(|p| (p.name.clone(), self.asm)).collect()
    }
    fn busy(&self) -> bool {
        self.job.is_some() || !self.queue.is_empty()
    }
}

pub struct LimbState {
    pub wins: [Option<PartWin>; 5],
    pub seams: Vec<limbs::Seam>,
    pub split_note: Option<String>,
    pub split_job: Option<(Receiver<Result<limbs::Stage1Out, String>>, Instant)>,
    pub thumbs: HashMap<&'static str, egui::TextureHandle>,
    pub combine_open: bool,
    pub combine_cam: Camera,
    pub combine_model: Option<Model>,
    pub attached: [bool; 4],
    pub badge: Option<(bool, String)>,
    pub tile: u8,
    last_frame: Option<Instant>,
    pub fps: f32,
    combine_orbit: (f32, f32),
}

impl Default for LimbState {
    fn default() -> Self {
        Self {
            wins: [None, None, None, None, None],
            seams: Vec::new(),
            split_note: None,
            split_job: None,
            thumbs: HashMap::new(),
            combine_open: false,
            combine_cam: Camera::default(),
            combine_model: None,
            attached: [false; 4],
            badge: None,
            tile: 0,
            last_frame: None,
            fps: 0.0,
            combine_orbit: (0.0, 0.0),
        }
    }
}

fn asm_index(a: Asm) -> usize {
    Asm::ALL.iter().position(|x| *x == a).unwrap_or(0)
}

fn fmt_tris(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f32 / 1e6)
    } else if n >= 10_000 {
        format!("{:.1}k", n as f32 / 1e3)
    } else {
        n.to_string()
    }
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

fn ray_plane(o: V3, d: V3, p: V3, n: V3) -> Option<V3> {
    let den = dot(d, n);
    if den.abs() < 1e-5 {
        return None;
    }
    let t = dot(sub(p, o), n) / den;
    (t > 0.0).then(|| add(o, scale(d, t)))
}

/// "Upper Arm L" -> "Upper Arm R" (and back).
fn mirror_name(n: &str) -> String {
    if let Some(s) = n.strip_suffix(" L") {
        format!("{s} R")
    } else if let Some(s) = n.strip_suffix(" R") {
        format!("{s} L")
    } else {
        n.replace(" L ", " R ")
    }
}

/// The window's parts followed by `extra` parts, with parent links kept inside each group.
fn concat(name: &str, groups: &[&Model]) -> Model {
    let mut out = Model { name: name.into(), parts: Vec::new() };
    for g in groups {
        let base = out.parts.len();
        for p in &g.parts {
            let mut q = p.clone();
            q.parent = p.parent.filter(|&i| i < g.parts.len()).map(|i| i + base);
            out.parts.push(q);
        }
    }
    out
}

/// Keep only the parts in `keep` (by index), re-pointing parent links (links to dropped parts go).
fn keep_parts(m: &Model, keep: &[usize]) -> Model {
    let map: HashMap<usize, usize> = keep.iter().enumerate().map(|(new, &old)| (old, new)).collect();
    let parts = keep
        .iter()
        .map(|&i| {
            let mut p = m.parts[i].clone();
            p.parent = p.parent.and_then(|q| map.get(&q).copied());
            p
        })
        .collect();
    Model { name: m.name.clone(), parts }
}

impl App {
    // ------------------------------------------------------------------ every frame

    /// Polls the split and each window's background job, eases placed joints, and only asks for
    /// more frames while something is moving.
    pub fn limbs_frame(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self.limbs.last_frame.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(1e-4, 0.25);
        self.limbs.last_frame = Some(now);
        self.limbs.fps = self.limbs.fps * 0.9 + 0.1 / dt;
        self.poll_split();
        let mut moving = self.limbs.split_job.is_some();
        for i in 0..5 {
            let Some(mut w) = self.limbs.wins[i].take() else { continue };
            self.poll_win(&mut w);
            if w.job.is_none() && !w.queue.is_empty() {
                let job = w.queue.remove(0);
                self.start_joint_job(&mut w, job);
            }
            if let Some(p) = w.place.as_mut() {
                let d = sub(p.target, p.pivot);
                if length(d) > 0.004 {
                    let k = if w.smoothing { 1.0 - (-dt * 26.0).exp() } else { 1.0 };
                    p.pivot = add(p.pivot, scale(d, k));
                    moving = true;
                } else {
                    p.pivot = p.target;
                }
            }
            moving |= w.drag.is_some() || w.job.is_some() || w.orbit != (0.0, 0.0);
            self.limbs.wins[i] = Some(w);
        }
        moving |= self.limbs.combine_orbit != (0.0, 0.0);
        if moving {
            ctx.request_repaint();
        }
        self.limb_demo_step();
    }

    fn any_windows(&self) -> bool {
        self.limbs.wins.iter().any(|w| w.is_some())
    }

    // ------------------------------------------------------------------ Step 1: split

    pub fn run_split(&mut self) {
        let Some(model) = self.model.clone() else {
            self.warn("Load a figure first (Import, or + New → Test Figure).");
            return;
        };
        let sh = |side: i8| self.suggestions.iter().find(|s| s.region == crate::anatomy::Region::Shoulder && s.side == side).map(|s| (s.point, normalize(s.normal)));
        let shoulders = match (sh(1), sh(-1)) {
            (Some(l), Some(r)) if model.parts.len() == 1 => Some([l, r]),
            _ => None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(limbs::stage1(&model, shoulders));
        });
        self.limbs.split_job = Some((rx, Instant::now()));
        self.info("✂ Splitting the figure into 5 body parts…");
    }

    fn poll_split(&mut self) {
        let Some((rx, t)) = &self.limbs.split_job else { return };
        let Ok(res) = rx.try_recv() else { return };
        let secs = t.elapsed().as_secs_f32();
        self.limbs.split_job = None;
        match res {
            Ok(out) => {
                self.push_undo();
                for (i, a) in Asm::ALL.iter().enumerate() {
                    let keep: Vec<usize> = (0..out.model.parts.len()).filter(|&k| out.assign.get(&out.model.parts[k].name) == Some(a)).collect();
                    let mut m = keep_parts(&out.model, &keep);
                    m.name = a.label().to_string();
                    self.limbs.wins[i] = Some(PartWin::new(*a, m, i));
                }
                self.limbs.seams = out.seams;
                self.limbs.attached = [false; 4];
                self.limbs.tile = 2;
                let msg = format!("✔ Split into 5 watertight body parts in {secs:.1} s — each opened in its own window ({})", out.note);
                self.limbs.split_note = Some(msg.clone());
                self.limbs.badge = Some((true, msg.clone()));
                self.sync_from_windows();
                self.tab = Tab::Limbs;
                self.good(msg);
            }
            Err(e) => {
                self.limbs.badge = Some((false, e.clone()));
                self.warn(format!("Split Figure: {e}"));
            }
        }
    }

    /// The main view (and Test & Export) show every window's current mesh; the Combine view is
    /// rebuilt from the core and the attached limbs.
    fn sync_from_windows(&mut self) {
        let models: Vec<&Model> = self.limbs.wins.iter().flatten().map(|w| &w.model).collect();
        if models.is_empty() {
            return;
        }
        let name = self.model.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| "Figure".into());
        let merged = concat(&name, &models);
        self.manifold = Some(merged.manifold_report());
        self.model = Some(merged);
        self.selected = None;
        self.rebuild_combine();
        #[cfg(feature = "wgpu")]
        crate::gpu_view::invalidate();
        self.egui_ctx.request_repaint();
    }

    fn rebuild_combine(&mut self) {
        let mut groups: Vec<&Model> = Vec::new();
        if let Some(c) = &self.limbs.wins[0] {
            groups.push(&c.model);
        }
        for (k, a) in Asm::LIMBS.iter().enumerate() {
            if self.limbs.attached[k] {
                if let Some(w) = &self.limbs.wins[asm_index(*a)] {
                    groups.push(&w.model);
                }
            }
        }
        self.limbs.combine_model = (!groups.is_empty()).then(|| concat("Combined figure", &groups));
    }

    /// The big Step 1 button, shown at the top of the Import page.
    pub fn split_panel(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "1 · Import & Split Figure");
        ui.label(RichText::new("Load the whole figure, then split it. Each body part opens in its own window, where you cut it into segments and add joints.").size(12.0).color(Color32::from_gray(185)));
        let busy = self.limbs.split_job.is_some();
        let label = if busy { "⏳ Splitting…" } else { "✂  Split Figure into Body Parts" };
        if ui.add_enabled(self.model.is_some() && !busy, egui::Button::new(RichText::new(label).size(17.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 70, 60)).min_size(Vec2::new(ui.available_width(), 42.0))).on_hover_text("Cuts and caps the figure into 5 watertight parts: core (torso + head + hips, head read-only), each arm with its hand, each leg with its foot").clicked() {
            self.run_split();
        }
        if self.any_windows() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("✔ Split done.").color(OK).size(12.0));
                if ui.small_button("Show the part windows ›").clicked() {
                    self.tab = Tab::Limbs;
                    for w in self.limbs.wins.iter_mut().flatten() {
                        w.open = true;
                    }
                }
            });
        }
        ui.add_space(8.0);
    }

    // ------------------------------------------------------------------ Step 2 / 3 pages

    pub fn tab_limbs(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "2 · Body-Part Windows");
        if !self.any_windows() {
            ui.label("Split the figure first (step 1, Split Figure into Body Parts). Each part then gets its own window.");
            if ui.button("‹ Go to Import & Split").clicked() {
                self.tab = Tab::Pics;
            }
            return;
        }
        ui.label(RichText::new("Each part works in its own window. In every window: A. cut it into segments, then B. add joints.").size(12.0).color(Color32::from_gray(185)));
        ui.add_space(4.0);
        let mut focus = None;
        for (i, w) in self.limbs.wins.iter_mut().enumerate() {
            let Some(w) = w else { continue };
            egui::Frame::new().fill(Color32::from_rgb(33, 36, 44)).corner_radius(8.0).inner_margin(7.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(w.asm.label()).strong().size(14.0));
                    if w.busy() {
                        ui.spinner();
                    }
                });
                let wt = w.watertight();
                ui.label(RichText::new(format!("{} segment(s) · {} tris · {} cut(s) · {} joint(s) · {}", w.model.parts.iter().filter(|p| !p.name.starts_with("HW ")).count(), fmt_tris(w.tris()), w.cuts.len(), w.joints.len(), if wt { "watertight ✔" } else { "⚠ open edges" })).size(11.0).color(if wt { OK } else { WARN }));
                if ui.button(if w.open { "Bring window to front" } else { "Open window" }).clicked() {
                    focus = Some(i);
                }
            });
            ui.add_space(3.0);
        }
        if let Some(i) = focus {
            if let Some(w) = self.limbs.wins[i].as_mut() {
                w.open = true;
                w.focus_req = true;
            }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open all").clicked() {
                self.limbs.wins.iter_mut().flatten().for_each(|w| w.open = true);
            }
            if ui.button("Tile windows").on_hover_text("Lay the windows out side by side").clicked() {
                self.limbs.wins.iter_mut().flatten().for_each(|w| w.open = true);
                self.limbs.tile = 2;
            }
            if ui.button("Close all").clicked() {
                self.limbs.wins.iter_mut().flatten().for_each(|w| w.open = false);
            }
        });
        ui.add_space(6.0);
        if ui.button("Next: Combine & Export ›").clicked() {
            self.tab = Tab::Combine;
            self.limbs.combine_open = true;
        }
    }

    pub fn tab_combine(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "3 · Combine & Export");
        if !self.any_windows() {
            ui.label("Split the figure first (step 1).");
            return;
        }
        ui.label(RichText::new("The Combine & Export window shows the core. Attach each finished limb one at a time — it brings in that window's real, cut and jointed mesh.").size(12.0).color(Color32::from_gray(185)));
        if ui.add(egui::Button::new(RichText::new("🔗  Open Combine & Export window").size(15.0).strong()).min_size(Vec2::new(ui.available_width(), 36.0))).clicked() {
            self.limbs.combine_open = true;
        }
        ui.add_space(6.0);
        self.combine_controls(ui);
    }

    // ------------------------------------------------------------------ the windows

    /// Draw every open part window and the Combine & Export window.
    pub fn limb_windows(&mut self, ctx: &egui::Context) {
        let tile = self.limbs.tile;
        if self.limbs.tile > 0 {
            self.limbs.tile -= 1;
        }
        let screen = ctx.screen_rect();
        for i in 0..5 {
            let Some(mut w) = self.limbs.wins[i].take() else { continue };
            if w.open {
                let mut open = true;
                let id = egui::Id::new(("actioncraft-part-window", i));
                // cascade by default; Tile lays them out in a 3 x 2 grid (the sixth cell is Combine)
                let cell = Vec2::new((screen.width() - 20.0) / 3.0, (screen.height() - 140.0) / 2.0);
                let tile_pos = egui::pos2(10.0 + (i % 3) as f32 * cell.x, 100.0 + (i / 3) as f32 * cell.y);
                let mut win = egui::Window::new(RichText::new(w.title()).strong())
                    .id(id)
                    .open(&mut open)
                    .default_pos(egui::pos2(370.0 + 36.0 * i as f32, 110.0 + 34.0 * i as f32))
                    .default_size([880.0, 600.0])
                    .resizable(true)
                    .collapsible(true);
                if tile > 0 {
                    win = win.current_pos(tile_pos).fixed_size(cell - Vec2::new(14.0, 40.0));
                }
                if w.focus_req {
                    w.focus_req = false;
                    ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
                }
                win.show(ctx, |ui| self.part_window_ui(ui, &mut w));
                w.open = open;
            }
            self.limbs.wins[i] = Some(w);
        }
        if self.limbs.combine_open && self.any_windows() {
            let mut open = true;
            let cell = Vec2::new((screen.width() - 20.0) / 3.0, (screen.height() - 140.0) / 2.0);
            let mut win = egui::Window::new(RichText::new("Combine & Export").strong())
                .id(egui::Id::new("actioncraft-combine-window"))
                .open(&mut open)
                .default_pos(egui::pos2(420.0, 140.0))
                .default_size([820.0, 600.0])
                .resizable(true);
            if tile > 0 {
                win = win.current_pos(egui::pos2(10.0 + 2.0 * cell.x, 100.0 + cell.y)).fixed_size(cell - Vec2::new(14.0, 40.0));
            }
            win.show(ctx, |ui| self.combine_window_ui(ui));
            self.limbs.combine_open = open;
        }
    }

    fn part_window_ui(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        // header: what this window holds right now
        let wt = w.watertight();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{} · {} segment(s) · {} tris", w.asm.what(), w.model.parts.iter().filter(|p| !p.name.starts_with("HW ")).count(), fmt_tris(w.tris()))).size(12.0));
            ui.label(RichText::new(if wt { "· all watertight ✔" } else { "· ⚠ open edges" }).size(12.0).color(if wt { OK } else { WARN }));
            if w.busy() {
                ui.spinner();
            }
        });
        ui.horizontal(|ui| {
            for (m, label) in [(Mode::Cut, "A. Separate Limb Segments"), (Mode::Joints, "B. Add Joints")] {
                let on = w.mode == m;
                let text = RichText::new(label).strong().color(if on { Color32::BLACK } else { Color32::from_gray(220) });
                if ui.add(egui::Button::new(text).fill(if on { ACCENT } else { Color32::from_rgb(46, 50, 60) }).corner_radius(6.0)).clicked() && !on {
                    w.mode = m;
                    w.drag = None;
                    w.hover = None;
                }
            }
            if ui.add_enabled(!w.undo.is_empty() && !w.busy(), egui::Button::new("↶ Undo")).on_hover_text("Undo the last cut or joint in this window").clicked() {
                self.undo_win(w);
            }
        });
        ui.separator();
        let avail = ui.available_size();
        let side_w = 316.0f32.min(avail.x * 0.48);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(side_w, avail.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt(("win-side", w.view_id)).auto_shrink([false, false]).max_height(avail.y).show(ui, |ui| {
                    ui.set_width(side_w - 14.0);
                    // keep every control inside the side column, so the window never grows past its tile
                    ui.set_max_width(side_w - 14.0);
                    ui.spacing_mut().slider_width = (side_w - 170.0).max(70.0);
                    ui.spacing_mut().interact_size.x = 34.0;
                    match w.mode {
                        Mode::Cut => self.cut_controls(ui, w),
                        Mode::Joints => self.joint_controls(ui, w),
                    }
                    ui.add_space(6.0);
                    if let Some((ok, msg)) = &w.badge {
                        let (c, bg) = if *ok { (OK, Color32::from_rgb(24, 46, 30)) } else { (BAD, Color32::from_rgb(64, 24, 22)) };
                        egui::Frame::new().fill(bg).stroke(Stroke::new(1.0_f32, c)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                            ui.label(RichText::new(if *ok { format!("✔ {msg}") } else { format!("✖ {msg}") }).size(12.0).color(c));
                        });
                    }
                    ui.add_space(6.0);
                    self.segment_list(ui, w);
                });
            });
            let size = ui.available_size().max(Vec2::new(200.0, 200.0));
            self.win_view(ui, w, size);
        });
    }

    /// The window's segments (and separate hardware), each with an eye toggle and triangle count.
    fn segment_list(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        ui.label(RichText::new(format!("Segments in this window ({})", w.model.parts.len())).strong());
        for p in w.model.parts.iter_mut() {
            ui.horizontal(|ui| {
                let eye = RichText::new(if p.visible { "👁" } else { "—" }).size(13.0).color(if p.visible { Color32::from_gray(230) } else { Color32::from_gray(110) });
                if ui.add(egui::Button::new(eye).frame(false).min_size(Vec2::new(18.0, 16.0))).on_hover_text("Show / hide").clicked() {
                    p.visible = !p.visible;
                }
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, Color32::from_rgb(p.color[0], p.color[1], p.color[2]));
                let col = if p.name.starts_with("HW ") { Color32::from_rgb(225, 205, 150) } else if limbs::is_head(&p.name) { Color32::from_rgb(240, 200, 160) } else { Color32::from_gray(225) };
                ui.label(RichText::new(&p.name).color(col).size(12.5));
                if limbs::is_head(&p.name) {
                    ui.label(RichText::new("🔒 read-only").size(10.5).color(Color32::from_gray(150)));
                }
                ui.label(RichText::new(format!("{} tris", fmt_tris(p.tris.len()))).size(10.5).color(Color32::from_gray(130)));
            });
        }
    }

    // ------------------------------------------------------------------ A. cut segments

    fn cut_controls(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        ui.label(RichText::new("A. Separate Limb Segments").strong().size(14.0).color(ACCENT));
        let hint = match w.asm {
            Asm::Core => "Split the waist / pelvis and the neck (below the chin — the head is never cut), and optionally the torso front / back.",
            Asm::LeftArm | Asm::RightArm => "Cut the whole arm into Upper Arm, Forearm and Hand (elbow and wrist; bicep is optional).",
            _ => "Cut the whole leg into Thigh, Shin and Foot (knee and ankle).",
        };
        ui.label(RichText::new(hint).size(11.5).color(Color32::from_gray(175)));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for spot in limbs::cut_spots(w.asm) {
                let done = w.cuts.iter().any(|c| c.spot == *spot);
                let label = format!("{}{}", if done { "✔ " } else { "" }, spot.label());
                if ui.selectable_label(w.cut_spot == Some(*spot), RichText::new(label).size(13.0)).clicked() {
                    w.cut_spot = Some(*spot);
                    w.cut_offset = 0.0;
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &self.limbs.seams, w.asm, *spot);
                    if w.cut.is_none() {
                        w.badge = Some((false, format!("Couldn't find the {} - click the part in the view to put the cut there.", spot.label())));
                    }
                }
            }
        });
        if let Some(spot) = w.cut_spot {
            ui.add_space(4.0);
            if w.cut.is_some() {
                ui.label(RichText::new("Move the cut along the limb (mm)").size(11.5).color(Color32::from_gray(190)));
                ui.add(egui::Slider::new(&mut w.cut_offset, -15.0..=15.0).step_by(0.1).fixed_decimals(1));
                ui.label(RichText::new("Click the part in the view to move the cut there.").size(11.0).color(Color32::from_gray(160)));
            } else {
                ui.label(RichText::new(format!("Click the part where the {} cut goes.", spot.label())).size(11.5).color(WARN));
            }
            let ready = w.cut.is_some() && !w.busy();
            if ui.add_enabled(ready, egui::Button::new(RichText::new("✂  Apply Cut").size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 70, 60)).min_size(Vec2::new(ui.available_width(), 38.0))).clicked() {
                self.apply_cut(w);
            }
        }
        if w.asm == Asm::Core {
            ui.add_space(6.0);
            if ui.add_enabled(!w.busy(), egui::Button::new("🥚 Split Torso_Front / Torso_Back")).on_hover_text("Front / back clamshell of the torso piece (the head stays whole and read-only)").clicked() {
                self.clamshell_win(w);
            }
        }
        ui.add_space(6.0);
        if ui.button("Next: B. Add Joints ›").clicked() {
            w.mode = Mode::Joints;
        }
    }

    fn planned_cut(w: &PartWin) -> Option<(V3, V3)> {
        let (p, a, _) = w.cut?;
        Some((add(p, scale(normalize(a), w.cut_offset)), a))
    }

    fn apply_cut(&mut self, w: &mut PartWin) {
        let (Some(spot), Some((pivot, axis))) = (w.cut_spot, Self::planned_cut(w)) else { return };
        let model = w.model.clone();
        let assign = w.assign();
        let asm = w.asm;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = limbs::plane_cut(&model, &assign, asm, spot, pivot, axis).map(|(m, _, note, pn, cn)| WinOut { model: m, note, cut: Some(CutRec { spot, pivot, axis, parent: pn, child: cn }), joint: None, core_names: Vec::new() });
            let _ = tx.send(out);
        });
        w.job = Some((rx, Instant::now(), format!("{} cut", spot.label())));
    }

    fn clamshell_win(&mut self, w: &mut PartWin) {
        match limbs::clamshell(&w.model, &w.assign()) {
            Ok((m, _, note)) => {
                w.undo.push(Snap { model: w.model.clone(), cuts: w.cuts.len(), joints: w.joints.len(), core: None });
                w.model = m;
                self.after_commit(w, true, note);
            }
            Err(e) => w.badge = Some((false, e)),
        }
    }

    /// A window's mesh was replaced: fresh hover tree, GPU buffers re-read, main and Combine views
    /// brought up to date, and a repaint right away.
    fn after_commit(&mut self, w: &mut PartWin, ok: bool, note: String) {
        w.bvh = None;
        w.ghost = None;
        w.badge = Some((ok, note.clone()));
        // the window is out of the slots while it is drawn: put a copy back for the sync
        let idx = asm_index(w.asm);
        let held = std::mem::replace(w, PartWin::new(w.asm, Model { name: String::new(), parts: Vec::new() }, idx));
        self.limbs.wins[idx] = Some(held);
        self.sync_from_windows();
        *w = self.limbs.wins[idx].take().expect("window just put back");
        if ok {
            self.good(note);
        } else {
            self.warn(note);
        }
    }
}

impl App {
    // ------------------------------------------------------------------ B. joints

    fn cap(&self) -> (f32, f32) {
        let s = self.settings();
        (s.counterbore_mm * 0.5, s.seal_mm)
    }

    /// The parts a joint in this window works with: its own, plus the core's for shoulder / hip
    /// sockets (the socket is cut into the core window's piece).
    fn joint_scope(&self, w: &PartWin, spot: Spot) -> (Model, HashMap<String, Asm>, Vec<String>) {
        let mut assign = w.assign();
        if spot.on_seam() && w.asm != Asm::Core {
            if let Some(core) = &self.limbs.wins[0] {
                let names: Vec<String> = core.model.parts.iter().map(|p| p.name.clone()).collect();
                for n in &names {
                    assign.insert(n.clone(), Asm::Core);
                }
                return (concat(&w.model.name, &[&w.model, &core.model]), assign, names);
            }
        }
        (w.model.clone(), assign, Vec::new())
    }

    fn select_card(&mut self, w: &mut PartWin, c: &'static Card) {
        w.card = Some(c.id);
        w.clear.radial = c.radial;
        w.ghost = None;
        // a cut already made at this spot: the joint goes right on it
        if let Some(cut) = w.cuts.iter().rev().find(|x| x.spot == c.spot).cloned() {
            let r = limbs::section(&w.model.parts.iter().collect::<Vec<_>>(), add(cut.pivot, scale(normalize(cut.axis), 0.6)), cut.axis, 25.0).map(|s| s.1).unwrap_or(4.0);
            let glide = w.place.as_ref().map(|p| p.pivot).unwrap_or(cut.pivot);
            w.place = Some(Placement { card: c.id, pivot: glide, target: cut.pivot, axis: cut.axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None });
        } else {
            self.auto_place_win(w);
            return;
        }
        self.refresh_win(w);
    }

    fn auto_place_win(&mut self, w: &mut PartWin) {
        let Some(c) = w.card.and_then(limbs::card) else { return };
        let (m, assign, _) = self.joint_scope(w, c.spot);
        match limbs::auto_place(&m, &assign, &self.limbs.seams, w.asm, c.spot) {
            Some((pivot, axis, r)) => {
                let glide = w.place.as_ref().map(|p| p.pivot).unwrap_or(pivot);
                w.place = Some(Placement { card: c.id, pivot: glide, target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None });
                self.refresh_win(w);
            }
            None => w.badge = Some((false, format!("Couldn't find the {} - click the part to place it.", c.spot.label()))),
        }
    }

    fn frame_of(p: &Placement) -> Option<(Frame, &'static Card)> {
        let c = limbs::card(p.card)?;
        Some((Frame::new(p.pivot, p.axis, c.host_child, c.spot.hinge_hint(), p.rot), c))
    }

    /// Ghost up to date (rebuilt only when the card, size or clearances change; a drag only moves
    /// its transform).
    fn ensure_ghost(&self, w: &mut PartWin) {
        let Some(p) = &w.place else { return };
        let Some((f, c)) = Self::frame_of(p) else { return };
        let r = limbs::joint_r(p.section_r, p.scale);
        let bend = limbs::bend_sign(&f, c.spot);
        let key = limbs::ghost_key(c, r, &w.clear, bend);
        if w.ghost.as_ref().map(|g| g.key) != Some(key) {
            w.ghost = Some(limbs::build_ghost(c, r, &w.clear, bend, self.cap()));
        }
    }

    /// After a click, a drag release or a slider change: re-measure (Auto-Size), rebuild the ghost
    /// if needed and check the walls (shrinking the joint if the guard is on).
    fn refresh_win(&mut self, w: &mut PartWin) {
        let Some(p) = &w.place else { return };
        let Some(c) = limbs::card(p.card) else { return };
        let (target, axis, auto) = (p.target, p.axis, p.auto_size);
        let (scope, _, _) = self.joint_scope(w, c.spot);
        let all: Vec<&Part> = scope.parts.iter().filter(|q| !q.name.starts_with("HW ")).collect();
        let own: Vec<&Part> = w.model.parts.iter().filter(|q| !q.name.starts_with("HW ")).collect();
        if auto {
            if let Some((_, r, _)) = limbs::section(&own, add(target, scale(normalize(axis), 0.6)), axis, 25.0) {
                if let Some(p) = w.place.as_mut() {
                    p.section_r = r;
                }
            }
        }
        for _ in 0..9 {
            self.ensure_ghost(w);
            let (Some(p), Some(g)) = (&w.place, &w.ghost) else { return };
            let Some((mut f, _)) = Self::frame_of(p) else { return };
            f.o = p.target;
            let wall = limbs::wall_left(&all, &f, g);
            let shrink = w.auto_shrink && wall.map(|x| x < limbs::MIN_WALL).unwrap_or(false);
            let p = w.place.as_mut().expect("placed");
            p.wall = wall;
            if shrink && p.scale > 0.45 {
                p.scale *= 0.92;
            } else {
                break;
            }
        }
    }

    /// A picture of the card's joint (hardware solid, cutter outline), made once and cached.
    fn card_thumb(&mut self, ctx: &egui::Context, c: &'static Card, budget: &mut u32) -> Option<egui::TextureId> {
        if let Some(t) = self.limbs.thumbs.get(c.id) {
            return Some(t.id());
        }
        if *budget == 0 {
            ctx.request_repaint();
            return None;
        }
        *budget -= 1;
        let g = limbs::build_ghost(c, 4.6, &Clear { radial: c.radial, ..Clear::default() }, 1.0, (1.1, 0.4));
        let t = ctx.load_texture(format!("joint-card-{}", c.id), render_thumb(&g), egui::TextureOptions::LINEAR);
        let id = t.id();
        self.limbs.thumbs.insert(c.id, t);
        Some(id)
    }

    /// One big card: 140 x 140 picture, badge, title, one-line summary, Ready to Place mark.
    fn card_ui(&mut self, ui: &mut egui::Ui, c: &'static Card, selected: bool, budget: &mut u32) -> bool {
        let tex = self.card_thumb(ui.ctx(), c, budget);
        let stroke = if selected { Stroke::new(3.0_f32, ACCENT) } else { Stroke::new(1.0_f32, Color32::from_gray(66)) };
        let fill = if selected { Color32::from_rgb(28, 40, 64) } else { Color32::from_rgb(33, 36, 44) };
        let inner = egui::Frame::new().fill(fill).stroke(stroke).corner_radius(9.0).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(CARD_IMG);
            ui.vertical(|ui| {
                match tex {
                    Some(t) => {
                        ui.add(egui::Image::new((t, Vec2::splat(CARD_IMG))).corner_radius(6.0));
                    }
                    None => {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(CARD_IMG), Sense::hover());
                        ui.painter().rect_filled(r, 6.0, Color32::from_rgb(24, 26, 32));
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "drawing…", egui::FontId::proportional(12.0), Color32::from_gray(120));
                    }
                }
                let badge_col = match c.badge {
                    "Default" => Color32::from_rgb(70, 150, 90),
                    "Silurian" => Color32::from_rgb(150, 110, 200),
                    "Ball-Slot" => Color32::from_rgb(200, 140, 60),
                    _ => Color32::from_rgb(90, 120, 170),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!(" {} ", c.badge)).size(10.5).strong().color(Color32::WHITE).background_color(badge_col));
                    if c.default && c.badge != "Default" {
                        ui.label(RichText::new(" Default ").size(10.5).strong().color(Color32::WHITE).background_color(Color32::from_rgb(70, 150, 90)));
                    }
                });
                ui.label(RichText::new(c.title).strong().size(13.0));
                ui.label(RichText::new(c.summary).size(11.0).color(Color32::from_gray(175)));
                if selected {
                    ui.label(RichText::new("✔ Ready to Place").size(11.5).strong().color(ACCENT));
                }
            });
        });
        let r = ui.interact(inner.response.rect, ui.id().with(("card", c.id)), Sense::click());
        r.on_hover_text(format!("{} — {}", c.title, c.summary)).clicked()
    }

    fn joint_controls(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        ui.label(RichText::new("B. Add Joints").strong().size(14.0).color(ACCENT));
        ui.label(RichText::new("Pick a card, then click the part (or Auto-place). Drag the ghost or an X/Y/Z arrow to move it; Shift = fine.").size(11.5).color(Color32::from_gray(175)));
        let mut budget = 1u32;
        let mut picked = None;
        let cols = (((ui.available_width() + 8.0) / (CARD_IMG + 22.0)).floor() as usize).max(1);
        for spot in limbs::joint_spots(w.asm) {
            ui.add_space(5.0);
            let cut_done = w.cuts.iter().any(|c| c.spot == *spot);
            ui.label(RichText::new(format!("{}{}", spot.label(), if cut_done { "  (on your cut)" } else { "" })).strong().size(13.5).color(ACCENT));
            let cards: Vec<&'static Card> = limbs::cards_for(*spot).collect();
            for row in cards.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for c in row {
                        if self.card_ui(ui, c, w.card == Some(c.id), &mut budget) {
                            picked = Some(*c);
                        }
                    }
                });
            }
        }
        if let Some(c) = picked {
            self.select_card(w, c);
        }
        let Some(card) = w.card.and_then(limbs::card) else { return };
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Place: {}", card.title)).strong());
        if ui.button("📍 Auto-place").clicked() {
            self.auto_place_win(w);
        }
        self.placement_controls(ui, w);
        self.clearance_controls(ui, w, card);
        ui.add_space(4.0);
        let ready = w.place.is_some() && !w.busy();
        let label = if w.job.is_some() { "⏳ Cutting…" } else { "✂  Apply Joint Boolean" };
        if ui.add_enabled(ready, egui::Button::new(RichText::new(label).size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(46, 150, 80)).min_size(Vec2::new(ui.available_width(), 38.0))).clicked() {
            self.apply_joint_win(w);
        }
        if ui.add_enabled(w.place.is_some(), egui::Button::new("✖ Cancel placement")).clicked() {
            w.place = None;
            w.ghost = None;
        }
        // mirror the other side's joints (right windows)
        if let Some(src) = w.asm.mirror().filter(|_| w.asm.side() < 0.0) {
            let n = self.limbs.wins[asm_index(src)].as_ref().map(|s| s.joints.len()).unwrap_or(0);
            ui.add_space(4.0);
            if ui.add_enabled(n > 0 && !w.busy(), egui::Button::new(format!("⇆ Mirror Joints from {} ({n})", src.label()))).on_hover_text("Body Symmetry (head excluded): copies the other side's joints onto this side, mirrored").clicked() {
                self.mirror_into(w, src);
            }
        }
        if !w.joints.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Joints in this window ({})", w.joints.len())).strong());
            for r in &w.joints {
                let title = limbs::card(r.job.card).map(|c| c.title).unwrap_or("?");
                let hw = if r.hardware.is_empty() { String::new() } else { format!(" · + {}", r.hardware.join(", ")) };
                ui.label(RichText::new(format!("✔ {} · {title} · {} {}→{} / {} {}→{} tris{hw}", r.name, r.host, r.tris[0].0, r.tris[0].1, r.recv, r.tris[1].0, r.tris[1].1)).size(11.0).color(Color32::from_gray(185)));
            }
        }
    }

    fn placement_controls(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        let Some(p) = w.place.as_mut() else {
            ui.label(RichText::new("Not placed yet — click the part in the view.").size(11.5).color(Color32::from_gray(150)));
            return;
        };
        let before = (p.target, p.rot, p.scale, p.auto_size);
        egui::Grid::new(("place-grid", w.view_id)).num_columns(2).spacing([6.0, 3.0]).show(ui, |ui| {
            ui.label("Move X/Y/Z");
            ui.horizontal_wrapped(|ui| {
                for k in 0..3 {
                    ui.add(egui::DragValue::new(&mut p.target[k]).speed(0.05).max_decimals(2));
                }
            });
            ui.end_row();
            ui.label("Pitch/Yaw/Roll");
            ui.horizontal_wrapped(|ui| {
                for k in 0..3 {
                    ui.add(egui::DragValue::new(&mut p.rot[k]).speed(0.5).range(-90.0..=90.0).suffix("°"));
                }
            });
            ui.end_row();
            ui.label("Size ×");
            ui.add(egui::DragValue::new(&mut p.scale).speed(0.01).range(0.4..=1.6).fixed_decimals(2));
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.auto_size, "Auto-Size from Mesh");
            ui.checkbox(&mut w.smoothing, "Smooth motion");
        });
        let changed = before != (p.target, p.rot, p.scale, p.auto_size);
        if changed && !w.smoothing {
            p.pivot = p.target;
        }
        match p.wall {
            Some(x) if x < limbs::MIN_WALL => {
                ui.label(RichText::new(format!("⚠ Thinnest wall {x:.2} mm — below the {:.1} mm guard", limbs::MIN_WALL)).size(12.0).color(BAD));
            }
            Some(x) => {
                ui.label(RichText::new(format!("✔ Thinnest wall {x:.2} mm (guard {:.1} mm)", limbs::MIN_WALL)).size(12.0).color(OK));
            }
            None => {}
        }
        if changed {
            self.refresh_win(w);
        }
    }

    fn clearance_controls(&mut self, ui: &mut egui::Ui, w: &mut PartWin, card: &'static Card) {
        let before = w.clear;
        egui::CollapsingHeader::new(RichText::new("Movement clearance").strong()).id_salt(("clear", w.view_id)).default_open(true).show(ui, |ui| {
            let c = &mut w.clear;
            // label above each slider, so the side column stays narrow
            ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(70.0);
            let small = |t: &str| RichText::new(t).size(11.5).color(Color32::from_gray(190));
            ui.label(small("Radial / socket clearance (mm)"));
            ui.add(egui::Slider::new(&mut c.radial, 0.05..=0.40).step_by(0.01).fixed_decimals(2)).on_hover_text("Defaults: +0.10 mm discs and swivel pegs, +0.15 mm balls and collars");
            ui.label(small("Axial cheek clearance, per wall (mm)"));
            ui.add(egui::Slider::new(&mut c.axial, 0.05..=0.35).step_by(0.01).fixed_decimals(2));
            ui.label(small("Centre pin clearance (mm)"));
            ui.add(egui::Slider::new(&mut c.pin, 0.04..=0.25).step_by(0.01).fixed_decimals(2));
            ui.horizontal(|ui| {
                ui.label("Pin ⌀");
                for d in [1.5f32, 1.2, 1.0] {
                    if ui.selectable_label((c.pin_d - d).abs() < 0.01, format!("{d:.2}")).clicked() {
                        c.pin_d = d;
                    }
                }
            });
            ui.label(small("Swing relief bevel (°)"));
            ui.add(egui::Slider::new(&mut c.relief_deg, 30.0..=65.0).step_by(1.0).fixed_decimals(0));
            if card.fam == limbs::Fam::Knee3 {
                ui.checkbox(&mut c.caps, "Pin caps (seal recesses)");
            }
            ui.checkbox(&mut w.auto_shrink, format!("Shrink if a wall drops below {:.1} mm", limbs::MIN_WALL));
            if ui.small_button(format!("Reset (radial {:.2})", card.radial)).clicked() {
                *c = Clear { radial: card.radial, ..Clear::default() };
            }
        });
        if w.clear != before {
            self.refresh_win(w);
        }
    }

    fn joint_job_for(&self, w: &PartWin) -> Option<JointJob> {
        let p = w.place.as_ref()?;
        let c = limbs::card(p.card)?;
        // between the two segments cut at this spot, when they are both still there
        let pair = w.cuts.iter().rev().find(|x| x.spot == c.spot && length(sub(x.pivot, p.target)) < 0.6 && w.model.parts.iter().any(|q| q.name == x.parent) && w.model.parts.iter().any(|q| q.name == x.child)).map(|x| (x.parent.clone(), x.child.clone()));
        let chin = self.limbs.wins[0].as_ref().map(|c| limbs::chin_y(&c.model)).unwrap_or(f32::MAX);
        Some(JointJob { asm: w.asm, card: p.card, pivot: p.target, axis: p.axis, rot: p.rot, r: limbs::joint_r(p.section_r, p.scale), clear: w.clear, cap: self.cap(), chin_y: chin, pair })
    }

    fn apply_joint_win(&mut self, w: &mut PartWin) {
        if w.place.as_ref().and_then(|p| p.wall).map(|x| x < 0.0).unwrap_or(false) {
            w.badge = Some((false, "The cutter breaks through the skin here (negative wall). Move the joint inwards or make it smaller — nothing was changed.".into()));
            return;
        }
        if let Some(job) = self.joint_job_for(w) {
            self.start_joint_job(w, job);
        }
    }

    fn start_joint_job(&mut self, w: &mut PartWin, job: JointJob) {
        let Some(c) = limbs::card(job.card) else { return };
        let (model, assign, core_names) = self.joint_scope(w, c.spot);
        let name = format!("{}{}", c.spot.label(), job.asm.suffix());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = Instant::now();
            let out = limbs::apply_joint(&model, &assign, &job).map(|o| WinOut { model: o.model, note: o.note, cut: None, joint: Some(o.rec), core_names });
            crate::app::time_log("window joint Boolean (background)", t);
            let _ = tx.send(out);
        });
        w.job = Some((rx, Instant::now(), name));
    }

    /// A finished cut / joint replaces the window's mesh (and the core's, for a socket) at once.
    fn poll_win(&mut self, w: &mut PartWin) {
        let Some((rx, t, what)) = &w.job else { return };
        let Ok(res) = rx.try_recv() else { return };
        let (secs, what) = (t.elapsed().as_secs_f32(), what.clone());
        w.job = None;
        match res {
            Ok(out) => {
                let touches_core = !out.core_names.is_empty();
                let core_before = if touches_core { self.limbs.wins[0].as_ref().map(|c| c.model.clone()) } else { None };
                w.undo.push(Snap { model: w.model.clone(), cuts: w.cuts.len(), joints: w.joints.len(), core: core_before });
                let mine: Vec<usize> = (0..out.model.parts.len()).filter(|&i| !out.core_names.contains(&out.model.parts[i].name)).collect();
                let mut m = keep_parts(&out.model, &mine);
                m.name = w.model.name.clone();
                w.model = m;
                if touches_core {
                    let theirs: Vec<usize> = (0..out.model.parts.len()).filter(|&i| out.core_names.contains(&out.model.parts[i].name)).collect();
                    if let Some(core) = self.limbs.wins[0].as_mut() {
                        let mut cm = keep_parts(&out.model, &theirs);
                        cm.name = core.model.name.clone();
                        core.model = cm;
                        core.bvh = None;
                    }
                }
                if let Some(c) = out.cut {
                    w.cuts.push(c);
                    w.cut = None;
                    w.cut_spot = None;
                }
                if let Some(j) = out.joint {
                    w.joints.push(j);
                    w.place = None;
                }
                let note = format!("{} ({secs:.1} s)", out.note);
                self.after_commit(w, true, note);
            }
            Err(e) => {
                w.queue.clear();
                w.badge = Some((false, format!("{what} NOT applied: {e}")));
                self.warn(format!("{what} NOT applied: {e}"));
            }
        }
    }

    fn undo_win(&mut self, w: &mut PartWin) {
        let Some(s) = w.undo.pop() else { return };
        w.model = s.model;
        w.cuts.truncate(s.cuts);
        w.joints.truncate(s.joints);
        if let (Some(cm), Some(core)) = (s.core, self.limbs.wins[0].as_mut()) {
            core.model = cm;
            core.bvh = None;
        }
        w.place = None;
        self.after_commit(w, true, "Undone.".into());
    }

    fn mirror_into(&mut self, w: &mut PartWin, src: Asm) {
        let Some(s) = self.limbs.wins[asm_index(src)].as_ref() else { return };
        let (lo, hi) = self.model.as_ref().map(|m| m.bounds()).unwrap_or(([0.0; 3], [0.0; 3]));
        let mid = (lo[0] + hi[0]) * 0.5;
        let jobs: Vec<JointJob> = s
            .joints
            .iter()
            .filter_map(|r| {
                let mut j = limbs::mirror_about(&r.job, mid)?;
                j.pair = r.job.pair.as_ref().map(|(a, b)| (mirror_name(a), mirror_name(b))).filter(|(a, b)| w.model.parts.iter().any(|p| &p.name == a) && w.model.parts.iter().any(|p| &p.name == b));
                Some(j)
            })
            .collect();
        let n = jobs.len();
        w.queue.extend(jobs);
        w.badge = Some((true, format!("Mirroring {n} joint(s) from {}…", src.label())));
    }
}

/// Orbit / pan / zoom for a small view (the joint takes the pointer first when `consumed`).
fn nav(ui: &egui::Ui, resp: &egui::Response, cam: &mut Camera, spin: &mut (f32, f32), rect: egui::Rect, consumed: bool) {
    let shift = ui.input(|i| i.modifiers.shift);
    let wrap = |a: f32| (a + 180.0).rem_euclid(360.0) - 180.0;
    let orbit = (resp.dragged_by(egui::PointerButton::Primary) && !consumed) || (resp.dragged_by(egui::PointerButton::Secondary) && !shift);
    let pan = resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Secondary) && shift);
    if orbit {
        let d = resp.drag_delta();
        let dyaw = if cam.pitch.to_radians().cos() < 0.0 { d.x * 0.4 } else { -d.x * 0.4 };
        cam.yaw = wrap(cam.yaw + dyaw);
        cam.pitch = wrap(cam.pitch + d.y * 0.4);
        *spin = (dyaw, d.y * 0.4);
    } else if !resp.dragged() && (spin.0.abs() > 0.02 || spin.1.abs() > 0.02) {
        cam.yaw = wrap(cam.yaw + spin.0);
        cam.pitch = wrap(cam.pitch + spin.1);
        *spin = (spin.0 * 0.9, spin.1 * 0.9);
    } else if !resp.dragged() {
        *spin = (0.0, 0.0);
    }
    if pan {
        *spin = (0.0, 0.0);
        let d = resp.drag_delta();
        cam.pan(d.x, d.y, rect);
    }
    if resp.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        if (pinch - 1.0).abs() > 1e-4 {
            cam.distance = (cam.distance / pinch).clamp(5.0, 2000.0);
        } else if scroll != 0.0 {
            cam.distance = (cam.distance * (1.0 - scroll * 0.0015)).clamp(5.0, 2000.0);
        }
    }
}

fn opts(view_id: u32, cut_plane: Option<(V3, V3)>) -> crate::render::DrawOptions {
    crate::render::DrawOptions {
        shading: Shading::Solid,
        explode: 0.0,
        selected: None,
        highlight: Vec::new(),
        cut_plane,
        joint_marker: None,
        brush: None,
        ghosts: Vec::new(),
        section: None,
        smooth: true,
        sheet: false,
        ghost: 0.0,
        gpu: Some(view_id),
    }
}

impl App {
    // ------------------------------------------------------------------ a window's 3D view

    fn win_bvh(w: &mut PartWin) {
        let mut key = 0xcbf2_9ce4_8422_2325u64;
        for (i, p) in w.model.parts.iter().enumerate() {
            if p.visible {
                for v in [i, p.positions.as_ptr() as usize, p.positions.len(), p.tris.as_ptr() as usize, p.tris.len()] {
                    key = (key ^ v as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
        }
        if w.bvh.as_ref().map(|b| b.0) == Some(key) {
            return;
        }
        let xfs = vec![crate::render::Xf::ID; w.model.parts.len()];
        let m = &w.model;
        let b = limbs::Bvh::build(m, &xfs, |i| m.parts[i].visible);
        w.bvh = Some((key, b));
    }

    fn gizmo_mm(view: &View, p: V3) -> f32 {
        58.0 * dot(sub(p, view.eye), view.fwd).max(1.0) / view.focal
    }

    fn handle_at(w: &PartWin, view: &View, pos: Pos2) -> Option<Handle> {
        let p = w.place.as_ref()?;
        let (c, _) = view.project(p.pivot)?;
        let len = Self::gizmo_mm(view, p.pivot);
        let mut best: Option<(f32, Handle)> = None;
        for (h, dir) in [(Handle::X, [1.0, 0.0, 0.0]), (Handle::Y, [0.0, 1.0, 0.0]), (Handle::Z, [0.0, 0.0, 1.0])] {
            if let Some((e, _)) = view.project(add(p.pivot, scale(dir, len))) {
                let ab = e - c;
                let t = ((pos - c).dot(ab) / ab.length_sq().max(1.0)).clamp(0.15, 1.08);
                let d = (c + ab * t - pos).length();
                if d < 8.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, h));
                }
            }
        }
        if best.is_none() {
            let r_px = (limbs::joint_r(p.section_r, p.scale) * view.focal / dot(sub(p.pivot, view.eye), view.fwd).max(1.0)).clamp(10.0, 60.0);
            if (pos - c).length() <= r_px {
                return Some(Handle::Free);
            }
        }
        best.map(|b| b.1)
    }

    fn win_view(&mut self, ui: &mut egui::Ui, w: &mut PartWin, size: Vec2) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let consumed = self.win_input(ui, w, &resp, rect);
        let mut spin = w.orbit;
        nav(ui, &resp, &mut w.cam, &mut spin, rect, consumed);
        w.orbit = spin;
        let view = w.cam.view(rect);
        let painter = ui.painter_at(rect);
        let plane = if w.mode == Mode::Cut { Self::planned_cut(w) } else { None };
        let drawn = crate::render::draw_scene(&painter, &w.cam, rect, Some(&w.model), &opts(w.view_id, plane));
        if w.mode == Mode::Joints {
            self.draw_ghost(&painter, &view, w);
        }
        if let (Some((p, a)), Some((_, _, r))) = (plane, w.cut) {
            // the cut ring, right where the limb will be cut
            let u = perpendicular(normalize(a));
            let v = cross(normalize(a), u);
            let ring: Vec<Pos2> = (0..=40)
                .filter_map(|k| {
                    let t = k as f32 / 40.0 * std::f32::consts::TAU;
                    view.project(add(p, add(scale(u, t.cos() * r * 1.35), scale(v, t.sin() * r * 1.35)))).map(|q| q.0)
                })
                .collect();
            painter.add(egui::Shape::line(ring, Stroke::new(2.0_f32, Color32::from_rgb(255, 90, 70))));
        }
        if let (Some(h), true) = (w.hover, w.drag.is_none()) {
            if let Some((s, _)) = view.project(h) {
                painter.circle_stroke(s, 6.0, Stroke::new(1.5_f32, ACCENT));
            }
        }
        painter.text(rect.left_top() + egui::vec2(8.0, 6.0), egui::Align2::LEFT_TOP, format!("{} · {} tris drawn", w.asm.label(), fmt_tris(drawn)), egui::FontId::proportional(11.5), Color32::from_gray(170));
        let hint = match w.mode {
            Mode::Cut => "click the part: place the cut · drag: orbit · middle: pan · scroll: zoom",
            Mode::Joints => "click the part: place · drag ghost / arrows: move (Shift fine) · drag empty: orbit",
        };
        painter.text(rect.left_bottom() + egui::vec2(8.0, -6.0), egui::Align2::LEFT_BOTTOM, hint, egui::FontId::proportional(10.5), Color32::from_gray(140));
        if w.drag.is_some() {
            painter.text(rect.right_top() + egui::vec2(-8.0, 6.0), egui::Align2::RIGHT_TOP, format!("{:.0} fps{}", self.limbs.fps, if ui.input(|i| i.modifiers.shift) { " · fine 0.1×" } else { "" }), egui::FontId::proportional(11.0), Color32::from_gray(190));
        }
    }

    /// Mouse in a window's view. True while the pointer belongs to the joint (hovering a handle,
    /// dragging it, or a placing click), so the camera never fights it.
    fn win_input(&mut self, ui: &egui::Ui, w: &mut PartWin, resp: &egui::Response, rect: egui::Rect) -> bool {
        let view = w.cam.view(rect);
        let (shift, primary_down, press_origin) = ui.input(|i| (i.modifiers.shift, i.pointer.primary_down(), i.pointer.press_origin()));
        let pointer = resp.hover_pos().or(resp.interact_pointer_pos());
        let joints = w.mode == Mode::Joints;
        if joints && w.drag.is_none() {
            w.hot = pointer.and_then(|p| Self::handle_at(w, &view, p));
        } else if !joints {
            w.hot = None;
        }
        let mut consumed = false;
        if joints && w.drag.is_none() && resp.drag_started_by(egui::PointerButton::Primary) {
            if let (Some(h), Some(origin), Some(p)) = (press_origin.and_then(|o| Self::handle_at(w, &view, o)), press_origin, w.place.as_ref()) {
                let (o, d) = view.ray(origin);
                let plane_n = scale(view.fwd, -1.0);
                let anchor = p.target;
                let (axis_dir, t0, offset) = match h {
                    Handle::Free => ([0.0; 3], 0.0, sub(anchor, ray_plane(o, d, anchor, plane_n).unwrap_or(anchor))),
                    _ => {
                        let u = match h {
                            Handle::X => [1.0, 0.0, 0.0],
                            Handle::Y => [0.0, 1.0, 0.0],
                            _ => [0.0, 0.0, 1.0],
                        };
                        (u, line_param(anchor, u, o, d).unwrap_or(0.0), [0.0; 3])
                    }
                };
                w.drag = Some(Drag { handle: h, plane_n, plane_p: anchor, offset, last_raw: anchor, pending: [0.0; 3], axis_dir, t0, start_target: anchor });
                w.hot = Some(h);
            }
        }
        if let Some(dr) = w.drag.as_mut() {
            consumed = true;
            if primary_down {
                if let Some(pos) = pointer {
                    let (o, d) = view.ray(pos);
                    let raw = match dr.handle {
                        Handle::Free => ray_plane(o, d, dr.plane_p, dr.plane_n).map(|h| add(h, dr.offset)),
                        _ => line_param(dr.plane_p, dr.axis_dir, o, d).map(|s| add(dr.start_target, scale(dr.axis_dir, s - dr.t0))),
                    };
                    if let Some(raw) = raw {
                        let mut delta = sub(raw, dr.last_raw);
                        dr.last_raw = raw;
                        if shift {
                            delta = scale(delta, 0.1);
                        }
                        // dead zone: hand tremor under 0.05 mm is collected, not applied
                        dr.pending = add(dr.pending, delta);
                        if length(dr.pending) >= 0.05 {
                            if let Some(p) = w.place.as_mut() {
                                p.target = add(p.target, dr.pending);
                            }
                            dr.pending = [0.0; 3];
                        }
                    }
                }
            } else {
                w.drag = None;
                self.refresh_win(w);
            }
        }
        if w.hot.is_some() {
            consumed = true;
        }
        // hover (only when the pointer moved) and click-to-place, through the window's BVH
        let moved = pointer != w.last_pointer;
        w.last_pointer = pointer;
        let wants_click = if joints { w.card.is_some() } else { w.cut_spot.is_some() };
        if !wants_click {
            w.hover = None;
            return consumed;
        }
        if w.drag.is_some() || w.hot.is_some() {
            return consumed;
        }
        let Some(pos) = pointer else {
            w.hover = None;
            return consumed;
        };
        if !(moved || resp.clicked()) {
            return consumed;
        }
        Self::win_bvh(w);
        let (o, d) = view.ray(pos);
        let mut hits = std::mem::take(&mut w.hits);
        if let Some((_, b)) = &w.bvh {
            b.hits(o, d, &mut hits);
        }
        w.hover = hits.first().map(|h| add(o, scale(d, h.0)));
        if resp.clicked() && !hits.is_empty() {
            consumed = true;
            let assign = w.assign();
            if let Some((pivot, axis, r)) = limbs::snap_click(&w.model, &assign, &self.limbs.seams, w.asm, &hits, o, d) {
                if joints {
                    let c = w.card.and_then(limbs::card).expect("card");
                    if c.spot.on_seam() {
                        self.auto_place_win(w);
                    } else {
                        match w.place.as_mut() {
                            Some(p) => {
                                p.target = pivot;
                                p.axis = axis;
                                p.section_r = r;
                            }
                            None => w.place = Some(Placement { card: c.id, pivot, target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None }),
                        }
                        self.refresh_win(w);
                    }
                } else {
                    w.cut = Some((pivot, axis, r));
                    w.cut_offset = 0.0;
                }
                w.badge = None;
            }
        }
        w.hits = hits;
        consumed
    }

    /// The ghost joint (solid accent hardware, translucent red / amber cutter outline) and the
    /// X / Y / Z handles. Only the cached ghost is transformed and projected each frame.
    fn draw_ghost(&self, painter: &egui::Painter, view: &View, w: &mut PartWin) {
        if w.place.is_some() {
            self.ensure_ghost(w);
        }
        let (Some(p), Some(g)) = (w.place.as_ref(), w.ghost.as_ref()) else { return };
        let Some((f, card)) = Self::frame_of(p) else { return };
        let light = normalize(add(scale(view.fwd, -0.8), add(scale(view.up, 0.5), scale(view.right, -0.3))));
        w.proj.clear();
        w.order.clear();
        for (i, t) in g.male.iter().enumerate() {
            let pr = [view.project(f.apply(t[0])), view.project(f.apply(t[1])), view.project(f.apply(t[2]))];
            let depth = pr.iter().map(|q| q.map(|q| q.1).unwrap_or(0.0)).sum::<f32>();
            w.proj.extend(pr);
            w.order.push((depth, i as u32));
        }
        w.order.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut mesh = egui::Mesh::default();
        mesh.reserve_triangles(g.male.len());
        mesh.reserve_vertices(g.male.len() * 3);
        for &(_, i) in &w.order {
            let i = i as usize;
            let t = &g.male[i];
            let n = normalize(f.rot(cross(sub(t[1], t[0]), sub(t[2], t[0]))));
            if dot(n, view.fwd) > 0.15 {
                continue;
            }
            let (Some(a0), Some(a1), Some(a2)) = (w.proj[3 * i], w.proj[3 * i + 1], w.proj[3 * i + 2]) else { continue };
            let k = 0.35 + 0.65 * dot(n, light).max(0.0);
            let col = Color32::from_rgba_unmultiplied((ACCENT.r() as f32 * k) as u8, (ACCENT.g() as f32 * k) as u8, (ACCENT.b() as f32 * k).min(255.0) as u8, 240);
            let base = mesh.vertices.len() as u32;
            for q in [a0.0, a1.0, a2.0] {
                mesh.colored_vertex(q, col);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
        let bad = p.wall.map(|x| x < limbs::MIN_WALL).unwrap_or(false);
        let cut_col = if bad { Color32::from_rgba_unmultiplied(255, 70, 60, 190) } else { Color32::from_rgba_unmultiplied(255, 160, 60, 150) };
        for (e0, e1) in &g.cut_edges {
            if let (Some((s0, _)), Some((s1, _))) = (view.project(f.apply(*e0)), view.project(f.apply(*e1))) {
                painter.line_segment([s0, s1], Stroke::new(1.0_f32, cut_col));
            }
        }
        let Some((c, _)) = view.project(p.pivot) else { return };
        let len = Self::gizmo_mm(view, p.pivot);
        for (h, dir, col) in [(Handle::X, [1.0, 0.0, 0.0], Color32::from_rgb(235, 80, 80)), (Handle::Y, [0.0, 1.0, 0.0], Color32::from_rgb(90, 210, 110)), (Handle::Z, [0.0, 0.0, 1.0], Color32::from_rgb(90, 140, 245))] {
            if let Some((e, _)) = view.project(add(p.pivot, scale(dir, len))) {
                let (wd, colr) = if w.hot == Some(h) { (3.5_f32, Color32::WHITE) } else { (2.2_f32, col) };
                painter.line_segment([c, e], Stroke::new(wd, colr));
                painter.circle_filled(e, if w.hot == Some(h) { 6.0 } else { 4.5 }, colr);
            }
        }
        let free_hot = w.hot == Some(Handle::Free);
        painter.circle_stroke(c, if free_hot { 9.0 } else { 7.0 }, Stroke::new(if free_hot { 2.5_f32 } else { 1.5_f32 }, Color32::WHITE));
        let wall = p.wall.map(|x| format!(" · wall {x:.2} mm{}", if x < limbs::MIN_WALL { " ⚠" } else { "" })).unwrap_or_default();
        painter.text(c + egui::vec2(14.0, 14.0), egui::Align2::LEFT_TOP, format!("{} · {}{wall}", card.spot.label(), card.title), egui::FontId::proportional(11.5), if bad { BAD } else { Color32::from_gray(230) });
    }
}

impl App {
    // ------------------------------------------------------------------ Combine & Export

    fn seam_rec(&self, a: Asm) -> Option<&JointRec> {
        self.limbs.wins[asm_index(a)].as_ref()?.joints.iter().rev().find(|r| limbs::card(r.job.card).map(|c| c.spot.on_seam()).unwrap_or(false))
    }

    fn combine_controls(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<(usize, bool)> = None;
        for (k, a) in Asm::LIMBS.iter().enumerate() {
            let attached = self.limbs.attached[k];
            let (joints, cuts, tris) = self.limbs.wins[asm_index(*a)].as_ref().map(|w| (w.joints.len(), w.cuts.len(), w.tris())).unwrap_or((0, 0, 0));
            let socket = if a.is_arm() { "Shoulder" } else { "Hip" };
            let seam = self.seam_rec(*a).map(|r| (limbs::card(r.job.card).map(|c| c.title).unwrap_or("?"), r.job.clear));
            egui::Frame::new().fill(if attached { Color32::from_rgb(26, 44, 34) } else { Color32::from_rgb(33, 36, 44) }).corner_radius(8.0).inner_margin(7.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(a.label()).strong().size(13.5));
                    ui.label(RichText::new(if attached { "attached" } else { "not attached" }).size(11.0).color(if attached { OK } else { Color32::from_gray(150) }));
                });
                ui.label(RichText::new(format!("{cuts} cut(s) · {joints} joint(s) · {} tris", fmt_tris(tris))).size(11.0).color(Color32::from_gray(165)));
                match seam {
                    Some((title, c)) => ui.label(RichText::new(format!("{socket} socket: {title} · radial {:.2} · cheek {:.2} · pin +{:.2} mm", c.radial, c.axial, c.pin)).size(11.0).color(OK)),
                    None => ui.label(RichText::new(format!("{socket} socket: none yet (add it in the {} window)", a.label())).size(11.0).color(WARN)),
                };
                if !attached {
                    if ui.button(format!("[ + ] Attach {}", a.label())).clicked() {
                        action = Some((k, true));
                    }
                } else if ui.button(format!("Detach {} (back to its window)", a.label())).clicked() {
                    action = Some((k, false));
                }
            });
            ui.add_space(3.0);
        }
        if let Some((k, attach)) = action {
            let a = Asm::LIMBS[k];
            self.limbs.attached[k] = attach;
            self.rebuild_combine();
            if attach {
                let fit = self.seam_rec(a).map(|r| format!("fit radial {:.2} mm, cheek {:.2} mm", r.job.clear.radial, r.job.clear.axial)).unwrap_or_else(|| "no socket joint yet".into());
                self.good(format!("{} attached to the core with its own cut and jointed mesh ({fit})", a.label()));
            } else {
                if let Some(w) = self.limbs.wins[asm_index(a)].as_mut() {
                    w.open = true;
                    w.focus_req = true;
                }
                self.info(format!("{} detached — its window is in front to keep working", a.label()));
            }
        }
        ui.add_space(4.0);
        if ui.add(egui::Button::new(RichText::new("💾  Export All STLs").size(15.0).strong().color(Color32::WHITE)).fill(ACCENT).min_size(Vec2::new(ui.available_width(), 34.0))).on_hover_text("Every part from every window, and every separate hub, knee block and pin, as its own watertight STL").clicked() {
            self.export_all_stls();
        }
    }

    fn combine_window_ui(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let side_w = 300.0f32.min(avail.x * 0.45);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(side_w, avail.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("combine-side").auto_shrink([false, false]).max_height(avail.y).show(ui, |ui| {
                    ui.set_width(side_w - 14.0);
                    ui.set_max_width(side_w - 14.0);
                    ui.label(RichText::new("The core, with each attached limb pulled from its own window.").size(11.5).color(Color32::from_gray(180)));
                    ui.add_space(4.0);
                    self.combine_controls(ui);
                });
            });
            let size = ui.available_size().max(Vec2::new(200.0, 200.0));
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            if self.limbs.combine_model.is_none() {
                self.rebuild_combine();
            }
            if resp.double_clicked() || self.limbs.combine_cam.distance == Camera::default().distance {
                if let Some(m) = &self.limbs.combine_model {
                    let (lo, hi) = m.bounds();
                    self.limbs.combine_cam.frame(lo, hi);
                }
            }
            let mut spin = self.limbs.combine_orbit;
            nav(ui, &resp, &mut self.limbs.combine_cam, &mut spin, rect, false);
            self.limbs.combine_orbit = spin;
            let painter = ui.painter_at(rect);
            let drawn = crate::render::draw_scene(&painter, &self.limbs.combine_cam, rect, self.limbs.combine_model.as_ref(), &opts(COMBINE_VIEW, None));
            let n = self.limbs.attached.iter().filter(|a| **a).count();
            painter.text(rect.left_top() + egui::vec2(8.0, 6.0), egui::Align2::LEFT_TOP, format!("Core + {n} attached limb(s) · {} tris", fmt_tris(drawn)), egui::FontId::proportional(11.5), Color32::from_gray(175));
        });
    }

    pub fn export_all_stls(&mut self) {
        let parts: Vec<Part> = self.limbs.wins.iter().flatten().flat_map(|w| w.model.parts.iter().cloned()).collect();
        if parts.is_empty() {
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for all part STLs").pick_folder() else { return };
        let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
        let numbered = crate::steps_ui::numbered_names(&names);
        let (mut ok, mut open) = (0, Vec::new());
        for (i, p) in parts.iter().enumerate() {
            let file = dir.join(numbered.iter().find(|x| x.0 == i).map(|x| x.1.clone()).unwrap_or_else(|| format!("{i:02}_part.stl")));
            if !(Model { name: String::new(), parts: vec![p.clone()] }).manifold_report().is_watertight() {
                open.push(p.name.clone());
            }
            if save_stl(&[p], &file).is_ok() {
                ok += 1;
            }
        }
        if open.is_empty() {
            self.good(format!("Saved {ok} STLs to {} — every part watertight", dir.display()));
        } else {
            self.warn(format!("Saved {ok} STLs to {} — not watertight: {}", dir.display(), open.join(", ")));
        }
    }

    fn with_win(&mut self, a: Asm, f: impl FnOnce(&mut App, &mut PartWin)) {
        let i = asm_index(a);
        if let Some(mut w) = self.limbs.wins[i].take() {
            f(self, &mut w);
            self.limbs.wins[i] = Some(w);
        }
    }

    /// Check hook `ACTIONCRAFT_LIMB_DEMO=windows|arm|combine`: split the loaded figure (the windows
    /// open), then in the Left Arm window cut the elbow and the wrist and apply an elbow joint on the
    /// cut (`arm`), then attach both arms in Combine & Export (`combine`).
    fn limb_demo_step(&mut self) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static STAGE: AtomicU8 = AtomicU8::new(0);
        let Ok(spec) = std::env::var("ACTIONCRAFT_LIMB_DEMO") else { return };
        if self.model.is_none() || self.limbs.split_job.is_some() || self.startup_check_pending || self.limbs.wins.iter().flatten().any(|w| w.busy()) {
            return;
        }
        let st = STAGE.load(Ordering::SeqCst);
        let next = |n: u8| STAGE.store(n, Ordering::SeqCst);
        match st {
            0 => {
                next(1);
                self.run_split();
            }
            1 if self.any_windows() => next(if spec == "windows" { 99 } else { 2 }),
            2 | 3 => {
                let spot = if st == 2 { Spot::Elbow } else { Spot::Wrist };
                next(st + 1);
                self.with_win(Asm::LeftArm, |app, w| {
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(spot);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &app.limbs.seams, w.asm, spot);
                    app.apply_cut(w);
                });
            }
            4 => {
                next(5);
                self.with_win(Asm::LeftArm, |app, w| {
                    w.mode = Mode::Joints;
                    if let Some(c) = limbs::card("elbow_silurian") {
                        app.select_card(w, c);
                    }
                    app.apply_joint_win(w);
                });
            }
            5 => {
                next(6);
                self.with_win(Asm::LeftArm, |app, w| {
                    if let Some((ok, msg)) = &w.badge {
                        eprintln!("ActionCraft window demo: {} {msg}", if *ok { "OK" } else { "FAILED" });
                    }
                    eprintln!("ActionCraft window demo: Left Arm segments {:?}", w.model.parts.iter().map(|p| format!("{} ({} tris)", p.name, p.tris.len())).collect::<Vec<_>>());
                    // the next joint shown as a ghost, ready to place
                    if let Some(c) = limbs::card("wrist_swivel") {
                        app.select_card(w, c);
                    }
                    w.focus_req = true;
                });
                if spec == "combine" {
                    self.limbs.attached = [true, true, false, false];
                    self.rebuild_combine();
                    self.limbs.combine_open = true;
                    self.tab = Tab::Combine;
                }
            }
            _ => {}
        }
    }
}

/// A small software picture of a joint for its card: the hardware lit and depth-sorted, the cutter as
/// an amber outline over it. Made once per card.
pub fn render_thumb(g: &Ghost) -> egui::ColorImage {
    let n = THUMB_PX;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        let t = y as f32 / n as f32;
        let c = [30.0 + 14.0 * (1.0 - t), 34.0 + 16.0 * (1.0 - t), 44.0 + 22.0 * (1.0 - t)];
        for x in 0..n {
            let i = (y * n + x) * 4;
            rgba[i] = c[0] as u8;
            rgba[i + 1] = c[1] as u8;
            rgba[i + 2] = c[2] as u8;
            rgba[i + 3] = 255;
        }
    }
    let (yaw, pitch) = (35f32.to_radians(), 28f32.to_radians());
    // view: the joint axis (local z) up the picture, seen from the front and a little above
    let view = |p: V3| -> V3 {
        let q = [p[0], p[2], -p[1]];
        let (s, c) = yaw.sin_cos();
        let q = [q[0] * c + q[2] * s, q[1], -q[0] * s + q[2] * c];
        let (s, c) = pitch.sin_cos();
        [q[0], q[1] * c - q[2] * s, q[1] * s + q[2] * c]
    };
    // framed on the hardware (the cutter outline may run off the edge: pins exit the part)
    let pts: Vec<V3> = g.male.iter().flat_map(|t| t.iter().map(|p| view(*p))).collect();
    if pts.is_empty() {
        return egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba);
    }
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(0.1);
    let s = n as f32 * 0.62 / span;
    let cx = (lo[0] + hi[0]) * 0.5;
    let cy = (lo[1] + hi[1]) * 0.5;
    let to_px = |p: V3| -> (f32, f32, f32) { (n as f32 * 0.5 + (p[0] - cx) * s, n as f32 * 0.5 - (p[1] - cy) * s, p[2]) };
    let mut zbuf = vec![f32::MIN; n * n];
    let light = normalize([-0.35, 0.6, 0.75]);
    for t in &g.male {
        let v = [view(t[0]), view(t[1]), view(t[2])];
        let nn = normalize(cross(sub(v[1], v[0]), sub(v[2], v[0])));
        if nn[2] <= 0.0 {
            continue;
        }
        let k = 0.32 + 0.68 * dot(nn, light).max(0.0);
        let col = [(110.0 * k + 20.0) as u8, (160.0 * k + 20.0) as u8, ((245.0 * k + 10.0).min(255.0)) as u8];
        let p = [to_px(v[0]), to_px(v[1]), to_px(v[2])];
        let x0 = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = (p.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as usize).min(n - 1);
        let y0 = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = (p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as usize).min(n - 1);
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-6 {
            continue;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((p[1].0 - px) * (p[2].1 - py) - (p[2].0 - px) * (p[1].1 - py)) / area;
                let w1 = ((p[2].0 - px) * (p[0].1 - py) - (p[0].0 - px) * (p[2].1 - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                let i = y * n + x;
                if z > zbuf[i] {
                    zbuf[i] = z;
                    rgba[i * 4] = col[0];
                    rgba[i * 4 + 1] = col[1];
                    rgba[i * 4 + 2] = col[2];
                }
            }
        }
    }
    // cutter outline, blended on top
    for (a, b) in &g.cut_edges {
        let (p0, p1) = (to_px(view(*a)), to_px(view(*b)));
        let steps = ((p1.0 - p0.0).abs().max((p1.1 - p0.1).abs()) as usize).max(1);
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let (x, y) = (p0.0 + (p1.0 - p0.0) * t, p0.1 + (p1.1 - p0.1) * t);
            if x < 0.0 || y < 0.0 || x >= n as f32 || y >= n as f32 {
                continue;
            }
            let i = (y as usize * n + x as usize) * 4;
            for (c, v) in [(0usize, 255.0f32), (1, 150.0), (2, 60.0)] {
                rgba[i + c] = (rgba[i + c] as f32 * 0.35 + v * 0.65) as u8;
            }
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba)
}
