//! Separate body-part windows (v0.25). A strict three-step pipeline:
//!
//! 1. **Import & Split Figure** - one button cuts the figure into five closed parts (core with a
//!    read-only head, each arm with its hand, each leg with its foot) and opens a window for each.
//! 2. **Body-part windows** - every part lives in its own native OS window (an egui deferred
//!    viewport: maximise, full screen, another monitor) with its own mesh,
//!    cuts, joints, undo stack, hover tree and GPU view slot, so nothing overlaps or blocks it.
//!    Inside: **A. Separate Limb Segments** (Apply Cut) and **B. Add Joints** (large visual cards,
//!    clearance sliders, smooth 4x4-only dragging, Apply Joint Boolean). Every commit replaces that
//!    window's mesh at once and shows the new triangle count and segment list.
//! 3. **Combine & Export** - a window with the core, where each finished limb is attached (its real,
//!    modified mesh) or detached one at a time, and every part exported as a watertight STL.

use crate::app::*;
use crate::limbs::{self, Asm, Card, Clear, Frame, Ghost, JointJob, JointRec, Spot};
use crate::mesh::*;
use crate::gizmo3d::{Caps, Delta};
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
pub enum Mode {
    Cut,
    Joints,
    /// move / rotate / scale whole segments and hardware with the gizmo
    Arrange,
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
    /// the user set the size by hand (gizmo, slider, Ctrl + wheel): the wall guard then only warns
    pub user_sized: bool,
    /// the rotate gizmo's turn of the joint (orientation columns; identity = none)
    pub orient: [V3; 3],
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
    wt: bool,
}

/// What a background cut / joint hands back to its window.
pub struct WinOut {
    model: Model,
    note: String,
    cut: Option<CutRec>,
    joint: Option<JointRec>,
    /// parts that belong to the core window (a shoulder / hip joint also cuts the core's socket)
    core_names: Vec<String>,
    /// the window's parts are all watertight (checked on the worker, not every frame)
    wt: bool,
}

/// One body part's own window: its mesh and everything done to it.
pub struct PartWin {
    pub asm: Asm,
    pub model: Model,
    /// all parts watertight (cached: re-checked only when the mesh changes)
    pub wt: bool,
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
    /// the collapsible tool drawer is shown
    pub drawer: bool,
    /// the small turning view on the part's card (step 3)
    pub card_cam: Camera,
    /// the cut plane's tilt (degrees about its two in-plane directions), then the gizmo's turn
    /// and shift of it
    pub cut_tilt: [f32; 2],
    pub cut_orient: [V3; 3],
    pub cut_shift: V3,
    /// keep the cut angle when the cut is moved by a click, another spot is picked, or after a cut
    pub hold_angle: bool,
    /// the move / rotate / scale gizmo, the segment it arranges (mode C), and whether that
    /// arrangement drag has already been put on the undo list
    pub gizmo: crate::gizmo3d::Gizmo,
    pub sel_part: Option<usize>,
    arranging: bool,
    pub orbit: (f32, f32),
}

impl PartWin {
    fn new(asm: Asm, model: Model, idx: usize) -> Self {
        let mut cam = Camera::default();
        let (lo, hi) = model.bounds();
        cam.frame(lo, hi);
        cam.distance = (length(sub(hi, lo)) * 1.9).clamp(40.0, 400.0);
        let wt = all_watertight(&model);
        PartWin {
            asm,
            model,
            wt,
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
            drawer: true,
            card_cam: {
                let mut c = cam;
                c.distance *= 0.82;
                c
            },
            cut_tilt: [0.0; 2],
            cut_orient: crate::gizmo3d::IDENTITY,
            cut_shift: [0.0; 3],
            hold_angle: true,
            gizmo: Default::default(),
            sel_part: None,
            arranging: false,
            orbit: (0.0, 0.0),
        }
    }
    fn tris(&self) -> usize {
        self.model.tri_count()
    }
    /// Heaviest part above the safe size for quick Booleans, if any.
    fn heavy(&self) -> Option<(String, usize)> {
        self.model.parts.iter().filter(|p| p.tris.len() > limbs::SAFE_TRIS).max_by_key(|p| p.tris.len()).map(|p| (p.name.clone(), p.tris.len()))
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
    /// the part being worked on in step 4, and the parts marked Complete
    pub current: Option<usize>,
    pub done: [bool; 5],
    /// step 5: the stance shown (index into the library's stances) and the test results
    pub stance: usize,
    pub rom: Vec<(bool, String)>,
    pub stance_res: Vec<(bool, String)>,
    pub clash: Vec<String>,
    pub test_job: Option<(Receiver<(u8, TestOut)>, Instant)>,
    pub combine_cam: Camera,
    pub combine_model: Option<Model>,
    /// parts clicked into the Assembly (core, left arm, right arm, left leg, right leg)
    pub attached: [bool; 5],
    /// limb / core overlap (mm³) from the background fit check
    pub interfere: Vec<(Asm, f64)>,
    pub asm_job: Option<(Receiver<Vec<(Asm, f64)>>, Instant)>,
    pub export_job: Option<Receiver<(bool, String)>>,
    pub badge: Option<(bool, String)>,
    last_frame: Option<Instant>,
    pub fps: f32,
    combine_orbit: (f32, f32),
    combine_framed: bool,
    /// the gizmo in the Assembly, the part it works on, and whether the drag is on the undo list
    pub combine_gizmo: crate::gizmo3d::Gizmo,
    pub combine_sel: Option<String>,
    combine_arranging: bool,
    /// pin cap recess (counterbore radius, seal depth) from the print profile
    pub cap: (f32, f32),
    /// messages for the main window's status bar
    logs: Vec<(bool, String)>,
    /// a window's mesh changed: the main and Combine views are rebuilt on the next main frame
    dirty: bool,
    pub ctx: Option<egui::Context>,
}

impl Default for LimbState {
    fn default() -> Self {
        Self {
            wins: [None, None, None, None, None],
            seams: Vec::new(),
            split_note: None,
            split_job: None,
            thumbs: HashMap::new(),
            current: None,
            done: [false; 5],
            stance: 0,
            rom: Vec::new(),
            stance_res: Vec::new(),
            clash: Vec::new(),
            test_job: None,
            combine_cam: Camera::default(),
            combine_model: None,
            attached: [false; 5],
            interfere: Vec::new(),
            asm_job: None,
            export_job: None,
            badge: None,
            last_frame: None,
            fps: 0.0,
            combine_orbit: (0.0, 0.0),
            combine_framed: false,
            combine_gizmo: Default::default(),
            combine_sel: None,
            combine_arranging: false,
            cap: (1.1, 0.4),
            logs: Vec::new(),
            dirty: false,
            ctx: None,
        }
    }
}

/// The ghost for a placement, rebuilt only when the card, size or clearances change (a drag only
/// moves its transform).
fn ghost_for(p: &Placement, clear: &Clear, cap: (f32, f32), ghost: &mut Option<Ghost>) {
    let Some(c) = limbs::card(p.card) else { return };
    let f = placed_frame(p, c);
    let r = limbs::joint_r(p.section_r, p.scale);
    let bend = limbs::bend_sign(&f, c.spot);
    let key = limbs::ghost_key(c, r, clear, bend);
    if ghost.as_ref().map(|g| g.key) != Some(key) {
        *ghost = Some(limbs::build_ghost(c, r, clear, bend, cap));
    }
}

/// The cut plane's two in-plane handle directions for a limb axis (fixed, so tilting is stable).
fn cut_basis(a: V3) -> (V3, V3) {
    let u = perpendicular(a);
    (u, cross(a, u))
}

/// A cut axis tilted by (angle about u, angle about v) in degrees.
fn tilted(a: V3, tilt: [f32; 2]) -> V3 {
    let (u, v) = cut_basis(a);
    normalize(rotate_axis(rotate_axis(a, u, tilt[0].to_radians()), v, tilt[1].to_radians()))
}

/// The cut ring's radius: a little outside the limb, never so small its knobs are hard to grab.
fn ring_r(section_r: f32) -> f32 {
    (section_r * 1.35).max(5.0)
}

/// A placement's joint frame, with the gizmo's turn.
fn placed_frame(p: &Placement, c: &Card) -> Frame {
    let mut f = Frame::new(p.pivot, p.axis, c.host_child, c.spot.hinge_hint(), p.rot);
    f.x = normalize(crate::gizmo3d::rot(&p.orient, f.x));
    f.y = normalize(crate::gizmo3d::rot(&p.orient, f.y));
    f.z = normalize(crate::gizmo3d::rot(&p.orient, f.z));
    f
}

fn all_watertight(m: &Model) -> bool {
    m.parts.iter().all(|p| Model { name: String::new(), parts: vec![p.clone()] }.manifold_report().is_watertight())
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

/// A background cut / Boolean that runs longer than this is stopped with a red message.
pub const JOB_TIMEOUT_S: f32 = 15.0;
/// GPU view slots for the part cards on the Choose a Part page.
const CARD_VIEW_BASE: u32 = 30;

/// What the movement / stance tests found.
pub struct TestOut {
    /// per joint: a readable line, and whether it binds
    lines: Vec<(bool, String)>,
    /// parts that clash (Assembly model names)
    clash: Vec<String>,
}

/// Rotate a part about its pivot by Euler angles (degrees), as the poses do.
fn posed(p: &Part, deg: V3) -> Part {
    let x = crate::render::Xf::about(p.pivot, deg);
    let mut q = p.clone();
    for v in q.positions.iter_mut() {
        *v = x.apply(*v);
    }
    q
}

/// Movement test: each jointed segment swings about its own joint, forwards and back in 15° steps,
/// and the overlap with the piece it hangs from is measured with a Boolean intersection; the
/// largest clean angle each way is reported (overlap ≤ 0.5 mm³ counts as clear).
fn movement_test(m: &Model, jointed: &[(String, String)]) -> TestOut {
    let mut lines = Vec::new();
    let mut clash = Vec::new();
    for (i, c) in m.parts.iter().enumerate() {
        let Some(pi) = c.parent.filter(|&p| p < m.parts.len()) else { continue };
        if c.name.starts_with("HW ") || m.parts[pi].name.starts_with("HW ") || limbs::is_head(&c.name) {
            continue;
        }
        let pname = &m.parts[pi].name;
        if !jointed.iter().any(|(a, b)| (a == &c.name && b == pname) || (b == &c.name && a == pname)) {
            lines.push((true, format!("{} on {pname}: cut only — no joint yet, so it doesn't move", c.name)));
            continue;
        }
        let parent = std::slice::from_ref(&m.parts[pi]);
        let mut reach = [0.0f32; 2];
        for (k, sign) in [(0usize, -1.0f32), (1, 1.0)] {
            for step in 1..=10 {
                let a = step as f32 * 15.0;
                let moved = posed(c, [sign * a, 0.0, 0.0]);
                if limbs::interference(std::slice::from_ref(&moved), parent) > 0.5 {
                    break;
                }
                reach[k] = a;
            }
        }
        let stiff = reach[0] < 30.0 && reach[1] < 30.0;
        if stiff {
            clash.push(c.name.clone());
        }
        lines.push((!stiff, format!("{} on {}: forward {:.0}° · back {:.0}°", c.name, m.parts[pi].name, reach[0], reach[1])));
        let _ = i;
    }
    if lines.is_empty() {
        lines.push((true, "No jointed segments yet: cut and joint the limbs in step 4 first.".into()));
    }
    TestOut { lines, clash }
}

/// Stance test: the posed Assembly's pieces are checked against the pieces they hang from and their
/// neighbours with Boolean intersections; anything overlapping more than 0.5 mm³ is listed.
fn stance_test(m: &Model) -> TestOut {
    let xfs = crate::render::part_transforms(m, 0.0);
    let world: Vec<Part> = m
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut q = p.clone();
            for v in q.positions.iter_mut() {
                *v = xfs[i].apply(*v);
            }
            q
        })
        .collect();
    let mut lines = Vec::new();
    let mut clash = Vec::new();
    for i in 0..world.len() {
        for j in (i + 1)..world.len() {
            let (a, b) = (&world[i], &world[j]);
            if a.name.starts_with("HW ") || b.name.starts_with("HW ") {
                continue;
            }
            let v = limbs::interference(std::slice::from_ref(a), std::slice::from_ref(b));
            if v > 0.5 {
                lines.push((false, format!("{} hits {} ({v:.1} mm³)", a.name, b.name)));
                clash.push(a.name.clone());
                clash.push(b.name.clone());
            }
        }
    }
    if lines.is_empty() {
        lines.push((true, "No parts collide in this stance.".into()));
    }
    TestOut { lines, clash }
}

impl App {
    // ------------------------------------------------------------------ every frame

    /// Polls the split, every part's job (with its timeout), the fit / movement / stance checks and
    /// the export, brings the main model up to date after a commit and forwards messages. No locks:
    /// the state is owned by the app and lent out for the frame.
    pub fn limbs_frame(&mut self, ctx: &egui::Context) {
        let mut st = std::mem::take(&mut self.limbs);
        st.ctx = Some(ctx.clone());
        st.cap = {
            let s = self.settings();
            (s.counterbore_mm * 0.5, s.seal_mm)
        };
        let now = Instant::now();
        let dt = st.last_frame.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(1e-4, 0.25);
        st.last_frame = Some(now);
        st.fps = st.fps * 0.9 + 0.1 / dt;
        self.poll_split(&mut st);
        for i in 0..5 {
            let Some(mut w) = st.wins[i].take() else { continue };
            st.poll_win(&mut w);
            st.kick_queue(&mut w);
            st.wins[i] = Some(w);
        }
        st.poll_assembly();
        st.poll_tests();
        if let Some(rx) = &st.export_job {
            if let Ok((ok, msg)) = rx.try_recv() {
                st.export_job = None;
                st.log(ok, msg);
            }
        }
        if st.dirty {
            st.dirty = false;
            st.rebuild_combine();
            let name = self.model.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| "Figure".into());
            if let Some(merged) = st.merged(&name) {
                self.manifold = Some(merged.manifold_report());
                self.model = Some(merged);
                self.selected = None;
                #[cfg(feature = "wgpu")]
                crate::gpu_view::invalidate();
            }
        }
        for (ok, msg) in std::mem::take(&mut st.logs) {
            if ok {
                self.good(msg);
            } else {
                self.warn(msg);
            }
        }
        if st.split_job.is_some() || st.asm_job.is_some() || st.test_job.is_some() || st.export_job.is_some() || st.wins.iter().flatten().any(|w| w.busy()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        self.limbs = st;
        self.limb_demo_step();
    }

    // ------------------------------------------------------------------ step 2: split

    pub fn run_split(&mut self) {
        let Some(model) = self.model.clone() else {
            self.warn("Load or generate a figure first (step 1).");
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
        self.info("✂ Splitting the figure into body parts (in the background)…");
    }

    fn poll_split(&mut self, st: &mut LimbState) {
        let Some((rx, t)) = &st.split_job else { return };
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) if t.elapsed().as_secs_f32() <= JOB_TIMEOUT_S * 4.0 => return,
            Err(_) => Err(format!("the split took longer than {:.0} s and was stopped — the mesh may be malformed or very dense; try Sculpt & Fix → Repair / Remesh first", JOB_TIMEOUT_S * 4.0)),
        };
        let secs = t.elapsed().as_secs_f32();
        st.split_job = None;
        match res {
            Ok(out) => {
                self.push_undo();
                for (i, a) in Asm::ALL.iter().enumerate() {
                    let keep: Vec<usize> = (0..out.model.parts.len()).filter(|&k| out.assign.get(&out.model.parts[k].name) == Some(a)).collect();
                    let mut m = keep_parts(&out.model, &keep);
                    m.name = a.label().to_string();
                    st.wins[i] = Some(PartWin::new(*a, m, i));
                }
                st.seams = out.seams;
                st.attached = [false; 5];
                st.done = [false; 5];
                st.current = None;
                st.interfere.clear();
                st.dirty = true;
                let msg = format!("✔ Split into 5 watertight body parts in {secs:.1} s ({})", out.note);
                st.split_note = Some(msg.clone());
                self.good(msg);
            }
            Err(e) => {
                st.badge = Some((false, e.clone()));
                self.warn(format!("Split Figure: {e}"));
            }
        }
    }

    /// A big friendly button, full width.
    fn big_next(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
        ui.add_enabled(enabled, egui::Button::new(RichText::new(label).size(20.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(46, 150, 80)).corner_radius(10.0).min_size(Vec2::new(ui.available_width(), 52.0))).clicked()
    }

    /// Step 1's own Next button (at the top of the Import page).
    pub fn split_panel(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "1 · Import or Generate");
        ui.label(RichText::new("Import a full figure (STL, OBJ, GLB, BLEND, 3MF), make one with + New → Test Figure, or generate one from pictures below. Then go on to split it.").size(12.0).color(Color32::from_gray(185)));
        if Self::big_next(ui, "Next: Split the Body Parts  ›", self.model.is_some()) {
            self.tab = Tab::Split;
        }
        ui.add_space(8.0);
    }

    /// Step 2: split the figure into core (torso + head + hips), two arms and two legs.
    pub fn split_page(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width().min(1100.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(w);
            ui.add_space(18.0);
            ui.label(RichText::new("2 · Split the Body Parts").size(26.0).strong().color(ACCENT));
            ui.label(RichText::new("One click cuts and caps the figure into five closed, printable parts: the core (torso, head and hips — the head is never cut), each arm with its hand, and each leg with its foot.").size(14.0).color(Color32::from_gray(190)));
            ui.add_space(12.0);
            let busy = self.limbs.split_job.is_some();
            let label = if busy { "⏳  Splitting…" } else { "✂  Split Figure into Body Parts" };
            if ui.add_enabled(self.model.is_some() && !busy, egui::Button::new(RichText::new(label).size(20.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 70, 60)).corner_radius(10.0).min_size(Vec2::new(w.min(520.0), 54.0))).clicked() {
                self.run_split();
            }
            if busy && ui.button("Cancel").clicked() {
                self.limbs.split_job = None;
                self.info("Split cancelled — nothing was changed.");
            }
            if self.model.is_none() {
                ui.label(RichText::new("Load or generate a figure in step 1 first.").color(WARN));
            }
            if let Some(n) = &self.limbs.split_note {
                ui.add_space(6.0);
                ui.label(RichText::new(n).size(12.5).color(OK));
            }
        });
        if self.limbs.any_windows() {
            ui.add_space(12.0);
            self.part_cards(ui, false);
            ui.add_space(10.0);
            if Self::big_next(ui, "Next: Choose a Part to Work On  ›", true) {
                self.tab = Tab::Limbs;
            }
        }
    }

    // ------------------------------------------------------------------ step 3: choose a part

    /// Five big cards with a live 3D preview of each part, its status and figures. With `open`,
    /// clicking a card opens it in step 4.
    fn part_cards(&mut self, ui: &mut egui::Ui, open: bool) {
        let n = 5.0;
        let gap = 12.0;
        let card_w = ((ui.available_width() - gap * (n - 1.0)) / n).clamp(170.0, 330.0);
        let view_h = (card_w * 1.15).clamp(170.0, 360.0);
        let mut picked = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in 0..5 {
                let Some(w) = self.limbs.wins[i].as_mut() else { continue };
                let done = self.limbs.done[i];
                let started = !w.cuts.is_empty() || !w.joints.is_empty();
                let (status, col) = if done { ("✔ Complete", OK) } else if started { ("In progress", WARN) } else { ("Not started", Color32::from_gray(160)) };
                let frame = egui::Frame::new().fill(if done { Color32::from_rgb(26, 40, 32) } else { Color32::from_rgb(33, 36, 44) }).stroke(Stroke::new(if done { 2.0_f32 } else { 1.0_f32 }, if done { OK } else { Color32::from_gray(70) })).corner_radius(12.0).inner_margin(8.0);
                let inner = frame.show(ui, |ui| {
                    ui.set_width(card_w - 16.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(if w.asm == Asm::Core { "Core — Torso / Head / Hips" } else { w.asm.label() }).size(16.0).strong());
                        ui.label(RichText::new(status).size(13.0).strong().color(col));
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w - 16.0, view_h), Sense::click_and_drag());
                        // a small live view of the part: drag to turn it
                        if resp.dragged() {
                            let d = resp.drag_delta();
                            w.card_cam.yaw -= d.x * 0.5;
                        }
                        let painter = ui.painter_at(rect);
                        crate::render::draw_scene(&painter, &w.card_cam, rect, Some(&w.model), &opts(CARD_VIEW_BASE + i as u32, None));
                        ui.label(RichText::new(format!("{} segment(s) · {} cut(s) · {} joint(s)", w.model.parts.iter().filter(|p| !p.name.starts_with("HW ")).count(), w.cuts.len(), w.joints.len())).size(12.0));
                        ui.label(RichText::new(format!("{} tris · {}", fmt_tris(w.tris()), if w.wt { "watertight ✔" } else { "⚠ open edges" })).size(11.5).color(if w.wt { OK } else { WARN }));
                        if open {
                            let label = if done { "Work on it again  ›" } else if started { "Carry on  ›" } else { "Work on this part  ›" };
                            if ui.add(egui::Button::new(RichText::new(label).size(15.0).strong().color(Color32::WHITE)).fill(ACCENT).corner_radius(8.0).min_size(Vec2::new(ui.available_width(), 36.0))).clicked() {
                                picked = Some(i);
                            }
                        }
                        resp
                    })
                    .inner
                });
                if open && inner.inner.clicked() {
                    picked = Some(i);
                }
            }
        });
        if let Some(i) = picked {
            self.limbs.current = Some(i);
            self.tab = Tab::Work;
        }
    }

    pub fn choose_page(&mut self, ui: &mut egui::Ui) {
        if !self.limbs.any_windows() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("Split the figure first (step 2).").size(18.0));
                if ui.button(RichText::new("‹ Go to step 2: Split").size(15.0)).clicked() {
                    self.tab = Tab::Split;
                }
            });
            return;
        }
        ui.add_space(12.0);
        ui.label(RichText::new("3 · Choose a Part to Work On").size(26.0).strong().color(ACCENT));
        let n_done = self.limbs.done.iter().filter(|d| **d).count();
        ui.label(RichText::new(format!("Click a part. You cut it into segments, add joints and drag them into place, then press Complete to come back here. {n_done} of 5 complete.")).size(14.0).color(Color32::from_gray(190)));
        ui.add_space(10.0);
        self.part_cards(ui, true);
        ui.add_space(16.0);
        let label = if n_done == 5 { "Next: Combine & Test  ›".to_string() } else { format!("Next: Combine & Test  ›   ({n_done} of 5 parts complete)") };
        if Self::big_next(ui, &label, true) {
            if self.limbs.attached.iter().all(|a| !a) {
                self.limbs.attached = [true; 5];
                self.limbs.rebuild_combine();
                self.limbs.combine_framed = false;
                self.limbs.start_assembly_check();
            }
            self.tab = Tab::Combine;
        }
    }

    // ------------------------------------------------------------------ step 4: work on the part

    pub fn work_page(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.limbs.current.filter(|&i| self.limbs.wins[i].is_some()) else {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("Choose a part to work on first (step 3).").size(18.0));
                if ui.button(RichText::new("‹ Go to step 3: Choose a Part").size(15.0)).clicked() {
                    self.tab = Tab::Limbs;
                }
            });
            return;
        };
        let mut back = false;
        let mut complete = false;
        let mut st = std::mem::take(&mut self.limbs);
        let mut w = st.wins[i].take().expect("checked");
        egui::TopBottomPanel::top("work-head").exact_height(56.0).show_inside(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if ui.add(egui::Button::new(RichText::new("‹ Back to parts").size(15.0)).min_size(Vec2::new(0.0, 36.0))).clicked() {
                    back = true;
                }
                ui.add_space(10.0);
                ui.label(RichText::new(format!("Working on: {}", w.asm.label())).size(20.0).strong().color(ACCENT));
                ui.add_space(14.0);
                let steps = [("1", "Cut into segments", w.mode == Mode::Cut), ("2", "Add joints & drag into place", w.mode == Mode::Joints), ("3", "Move / rotate / scale", w.mode == Mode::Arrange)];
                for (n, t, on) in steps {
                    ui.label(RichText::new(format!(" {n} ")).size(13.0).strong().color(Color32::BLACK).background_color(if on { ACCENT } else { Color32::from_gray(120) }));
                    ui.label(RichText::new(t).size(13.5).color(if on { Color32::WHITE } else { Color32::from_gray(160) }));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = !w.busy();
                    if ui.add_enabled(ok, egui::Button::new(RichText::new("✔  Complete").size(18.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(46, 150, 80)).corner_radius(10.0).min_size(Vec2::new(190.0, 42.0))).on_hover_text("This part is done: back to the parts to choose the next one").clicked() {
                        complete = true;
                    }
                });
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| st.part_body(ui, &mut w));
        if complete {
            st.done[i] = true;
            st.log(true, format!("✔ {} complete: {} cut(s), {} joint(s), {} tris{}", w.asm.label(), w.cuts.len(), w.joints.len(), fmt_tris(w.tris()), if w.wt { ", all watertight" } else { "" }));
        }
        st.wins[i] = Some(w);
        self.limbs = st;
        if back || complete {
            self.tab = Tab::Limbs;
        }
    }

    // ------------------------------------------------------------------ step 5: combine & test

    pub fn combine_page(&mut self, ui: &mut egui::Ui) {
        if !self.limbs.any_windows() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("Split the figure and work on its parts first (steps 2–4).").size(18.0));
            });
            return;
        }
        let mut next = false;
        egui::TopBottomPanel::bottom("combine-next").exact_height(70.0).show_inside(ui, |ui| {
            ui.add_space(8.0);
            next = Self::big_next(ui, "Next: Export Parts & Model  ›", true);
        });
        self.limbs.combine_body(ui);
        if next {
            self.tab = Tab::Export;
        }
    }

    // ------------------------------------------------------------------ step 6: export

    pub fn export_page(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width().min(900.0);
        let mut to_checks = false;
        ui.vertical_centered(|ui| {
            ui.set_max_width(w);
            ui.add_space(18.0);
            ui.label(RichText::new("6 · Export Parts & Model").size(26.0).strong().color(ACCENT));
            if !self.limbs.any_windows() {
                ui.label(RichText::new("Nothing split yet — the classic exports are on Test & Export.").size(14.0));
                return;
            }
            let parts: Vec<(String, usize, bool)> = self.limbs.wins.iter().flatten().flat_map(|w| w.model.parts.iter().map(move |p| (p.name.clone(), p.tris.len(), w.wt))).collect();
            ui.label(RichText::new(format!("{} printable parts (including joint hubs, blocks and pins). Files are written in the background; every part is checked watertight as it is saved.", parts.len())).size(14.0).color(Color32::from_gray(190)));
            ui.add_space(14.0);
            let busy = self.limbs.export_job.is_some();
            let big = |ui: &mut egui::Ui, t: &str, c: Color32| ui.add_enabled(!busy, egui::Button::new(RichText::new(t).size(18.0).strong().color(Color32::WHITE)).fill(c).corner_radius(10.0).min_size(Vec2::new(w.min(560.0), 50.0))).clicked();
            if big(ui, "💾  Export every part — separate STL files", ACCENT) {
                self.limbs.export_all_stls();
            }
            ui.add_space(6.0);
            if big(ui, "🧍  Export the whole model — one STL", Color32::from_rgb(70, 110, 170)) {
                self.limbs.export_model(false);
            }
            ui.add_space(6.0);
            if big(ui, "🧍  Export the whole model — OBJ (keeps the parts)", Color32::from_rgb(70, 110, 170)) {
                self.limbs.export_model(true);
            }
            ui.add_space(6.0);
            if ui.add(egui::Button::new(RichText::new("📋  Print checks & assembly sheet").size(15.0)).min_size(Vec2::new(w.min(560.0), 38.0))).clicked() {
                to_checks = true;
            }
            if busy {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Writing files…");
                });
            }
            ui.add_space(12.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                egui::Grid::new("export-list").striped(true).num_columns(3).show(ui, |ui| {
                    for (n, t, wt) in &parts {
                        ui.label(RichText::new(n).color(if n.starts_with("HW ") { Color32::from_rgb(225, 205, 150) } else { Color32::from_gray(225) }));
                        ui.label(format!("{} tris", fmt_tris(*t)));
                        ui.label(RichText::new(if *wt { "watertight ✔" } else { "⚠ check" }).color(if *wt { OK } else { WARN }));
                        ui.end_row();
                    }
                });
            });
        });
        if to_checks {
            self.tab = Tab::Test;
        }
    }
}

impl App {
    /// The gizmo on the part selected in the classic 3D view (Scene list or a click): the part's
    /// own points move, turn or resize, one Undo step per drag. Only for a part shown at rest
    /// (no explode, no pose), so what you drag is where the part really is.
    fn classic_gizmo_target(&self) -> Option<(usize, V3)> {
        if self.sel_item.is_some() || self.explode != 0.0 || matches!(self.tab, Tab::Checkpoints) || (self.tab == Tab::Sculpt && self.brush_on) || self.draw.active {
            return None;
        }
        let m = self.model.as_ref()?;
        let i = self.selected.filter(|&i| i < m.parts.len())?;
        let p = &m.parts[i];
        if !p.visible || m.parts.iter().any(|q| q.pose != [0.0; 3]) {
            return None;
        }
        let (lo, hi) = p.bounds();
        Some((i, scale(add(lo, hi), 0.5)))
    }

    pub fn classic_gizmo_input(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect) -> bool {
        let Some((i, c)) = self.classic_gizmo_target() else { return false };
        let view = self.cam.view(rect);
        let was = self.part_gizmo.dragging();
        let (used, d) = self.part_gizmo.input(ui, resp, &view, c, crate::gizmo3d::IDENTITY, Caps::ALL);
        if !matches!(d, Delta::None) {
            if !self.part_gizmo_undo {
                self.part_gizmo_undo = true;
                self.push_undo();
            }
            if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(i)) {
                crate::gizmo3d::apply_to_points(&d, &mut p.positions);
                crate::gizmo3d::apply_to_points(&d, std::slice::from_mut(&mut p.pivot));
            }
        }
        if was && !self.part_gizmo.dragging() {
            self.part_gizmo_undo = false;
            self.contain_cache.clear();
            let name = self.model.as_ref().and_then(|m| m.parts.get(i)).map(|p| p.name.clone()).unwrap_or_default();
            self.good(format!("{name} moved / turned / resized (Ctrl+Z undoes it)"));
        }
        used
    }

    pub fn draw_classic_gizmo(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, rect: egui::Rect) {
        let Some((_, c)) = self.classic_gizmo_target() else { return };
        let view = self.cam.view(rect);
        self.part_gizmo.draw(painter, &view, c, crate::gizmo3d::IDENTITY, Caps::ALL);
        let r = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 46.0), rect.right_bottom());
        self.part_gizmo.toolbar(ui, r, Caps::ALL);
    }
}

impl LimbState {
    fn log(&mut self, ok: bool, msg: impl Into<String>) {
        self.logs.push((ok, msg.into()));
    }

    pub fn any_windows(&self) -> bool {
        self.wins.iter().any(|w| w.is_some())
    }

    fn figure_bounds(&self) -> (V3, V3) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for w in self.wins.iter().flatten() {
            let (a, b) = w.model.bounds();
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        if lo[0] > hi[0] {
            ([0.0; 3], [0.0; 3])
        } else {
            (lo, hi)
        }
    }

    /// Every part's current mesh in one model (the classic pages show this).
    fn merged(&self, name: &str) -> Option<Model> {
        let models: Vec<&Model> = self.wins.iter().flatten().map(|w| &w.model).collect();
        (!models.is_empty()).then(|| concat(name, &models))
    }

    /// The Assembly: every part clicked in, exactly as its page holds it (the stance pose is kept).
    fn rebuild_combine(&mut self) {
        let groups: Vec<&Model> = (0..5).filter(|&k| self.attached[k]).filter_map(|k| self.wins[k].as_ref().map(|w| &w.model)).collect();
        self.combine_model = (!groups.is_empty()).then(|| concat("Assembly", &groups));
        self.apply_stance();
    }

    /// Start the next queued (mirrored) joint when the part is free.
    fn kick_queue(&mut self, w: &mut PartWin) -> bool {
        if w.job.is_none() && !w.queue.is_empty() {
            let job = w.queue.remove(0);
            self.start_joint_job(w, job);
            return true;
        }
        false
    }

    fn part_body(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        let wt = w.wt;
        egui::TopBottomPanel::top(egui::Id::new(("part-top", w.view_id))).show_inside(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(w.drawer, RichText::new("☰ Tools").strong()).on_hover_text("Show / hide the tool drawer (the 3D view takes the rest)").clicked() {
                    w.drawer = !w.drawer;
                }
                ui.separator();
                for (m, label) in [(Mode::Cut, "A. Separate Limb Segments"), (Mode::Joints, "B. Add Joints"), (Mode::Arrange, "C. Move / Rotate / Scale Parts")] {
                    let on = w.mode == m;
                    let text = RichText::new(label).strong().color(if on { Color32::BLACK } else { Color32::from_gray(220) });
                    if ui.add(egui::Button::new(text).fill(if on { ACCENT } else { Color32::from_rgb(46, 50, 60) }).corner_radius(6.0)).clicked() && !on {
                        w.mode = m;
                        w.hover = None;
                        w.drawer = true;
                    }
                }
                if ui.add_enabled(!w.undo.is_empty() && !w.busy(), egui::Button::new("↶ Undo")).on_hover_text("Undo the last cut or joint in this window").clicked() {
                    self.undo_win(w);
                }
                ui.separator();
                ui.label(RichText::new(format!("{} segment(s) · {} tris", w.model.parts.iter().filter(|p| !p.name.starts_with("HW ")).count(), fmt_tris(w.tris()))).size(12.5)).on_hover_text(format!("This window holds {}", w.asm.what()));
                ui.label(RichText::new(if wt { "all watertight ✔" } else { "⚠ open edges" }).size(12.5).color(if wt { OK } else { WARN }));
                if w.busy() {
                    ui.spinner();
                    let label = w.job.as_ref().map(|j| format!("{} {:.0} s", j.2, j.1.elapsed().as_secs_f32())).unwrap_or_default();
                    ui.label(RichText::new(label).size(12.0).color(Color32::from_gray(190)));
                    if ui.button("✖ Cancel").on_hover_text("Stop waiting for this cut / joint; nothing is changed").clicked() {
                        w.job = None;
                        w.queue.clear();
                        w.badge = Some((false, "Cancelled — nothing was changed.".into()));
                    }
                }
                if let Some((name, n)) = w.heavy() {
                    ui.label(RichText::new(format!("⚠ {name}: {} tris — Booleans may be slow (Remesh in Sculpt & Fix)", fmt_tris(n))).size(12.0).color(WARN));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (maxed, full) = ui.ctx().input(|inp| (inp.viewport().maximized.unwrap_or(false), inp.viewport().fullscreen.unwrap_or(false)));
                    if ui.button(if full { "Exit full screen" } else { "⛶ Full screen" }).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                    }
                    if ui.button(if maxed { "Restore" } else { "🗖 Maximise" }).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
                    }
                });
            });
        });
        if w.drawer {
            egui::SidePanel::left(egui::Id::new(("part-drawer", w.view_id))).resizable(true).default_width(340.0).min_width(240.0).max_width(440.0).show_inside(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(("drawer", w.view_id)).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(80.0);
                    match w.mode {
                        Mode::Cut => self.cut_controls(ui, w),
                        Mode::Arrange => self.arrange_controls(ui, w),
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
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| {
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
                    w.cut_shift = [0.0; 3];
                    if !w.hold_angle {
                        w.cut_tilt = [0.0; 2];
                        w.cut_orient = crate::gizmo3d::IDENTITY;
                    }
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &self.seams, w.asm, *spot);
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
                ui.add(egui::Slider::new(&mut w.cut_offset, -30.0..=30.0).step_by(0.1).fixed_decimals(1));
                ui.label(RichText::new("Tilt the cut — A / B (°), or turn it freely with the gizmo's rotate rings (E)").size(11.5).color(Color32::from_gray(190)));
                ui.add(egui::Slider::new(&mut w.cut_tilt[0], -75.0..=75.0).step_by(0.5).fixed_decimals(1).suffix("°"));
                ui.add(egui::Slider::new(&mut w.cut_tilt[1], -75.0..=75.0).step_by(0.5).fixed_decimals(1).suffix("°"));
                if ui.small_button("Reset tilt / turn / shift").clicked() {
                    w.cut_tilt = [0.0; 2];
                    w.cut_orient = crate::gizmo3d::IDENTITY;
                    w.cut_shift = [0.0; 3];
                }
                ui.label(RichText::new("Use the gizmo on the cut: W move it, E rotate the plane with its rings (Shift = fine, Ctrl = 15° snap), or click the part to put the cut there.").size(11.0).color(Color32::from_gray(160)));
            } else {
                ui.label(RichText::new(format!("Click the part where the {} cut goes.", spot.label())).size(11.5).color(WARN));
            }
            ui.checkbox(&mut w.hold_angle, "Hold the cut angle (kept when you click to move the cut, pick another spot, or cut again)");
            if let (Some((_, base, _)), Some((_, now))) = (w.cut, Self::planned_cut(w)) {
                let deg = dot(normalize(base), now).clamp(-1.0, 1.0).acos().to_degrees();
                let col = if deg > 0.5 { Color32::from_rgb(255, 170, 60) } else { Color32::from_gray(170) };
                ui.label(RichText::new(if deg > 0.5 { format!("Cut angle: {deg:.1}° from square — this is the angle Apply Cut uses") } else { "Cut angle: square to the limb".to_string() }).size(12.0).color(col));
            }
            let ready = w.cut.is_some() && !w.busy();
            let enter = ready && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().wants_keyboard_input();
            if ui.add_enabled(ready, egui::Button::new(RichText::new("✂  Apply Cut  (Enter)").size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 70, 60)).min_size(Vec2::new(ui.available_width(), 38.0))).on_hover_text("Cuts exactly where the red ring and plane are, at the angle shown").clicked() || enter {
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
        let a = normalize(a);
        Some((add(add(p, scale(a, w.cut_offset)), w.cut_shift), normalize(crate::gizmo3d::rot(&w.cut_orient, tilted(a, w.cut_tilt)))))
    }

    fn apply_cut(&mut self, w: &mut PartWin) {
        let (Some(spot), Some((pivot, axis))) = (w.cut_spot, Self::planned_cut(w)) else { return };
        let model = w.model.clone();
        let assign = w.assign();
        let asm = w.asm;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = limbs::plane_cut(&model, &assign, asm, spot, pivot, axis).map(|(m, _, note, pn, cn)| {
                let wt = all_watertight(&m);
                WinOut { model: m, note, cut: Some(CutRec { spot, pivot, axis, parent: pn, child: cn }), joint: None, core_names: Vec::new(), wt }
            });
            let _ = tx.send(out);
        });
        let tilt = dot(normalize(w.cut.map(|c| c.1).unwrap_or(axis)), axis).clamp(-1.0, 1.0).acos().to_degrees();
        w.badge = None;
        w.job = Some((rx, Instant::now(), if tilt > 0.5 { format!("{} cut at {tilt:.1}°", spot.label()) } else { format!("{} cut", spot.label()) }));
    }

    /// The torso front / back split, on the worker like every other cut.
    fn clamshell_win(&mut self, w: &mut PartWin) {
        let model = w.model.clone();
        let assign = w.assign();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = limbs::clamshell(&model, &assign).map(|(m, _, note)| {
                let wt = all_watertight(&m);
                WinOut { model: m, note, cut: None, joint: None, core_names: Vec::new(), wt }
            });
            let _ = tx.send(out);
        });
        w.job = Some((rx, Instant::now(), "Torso front / back split".into()));
    }

    /// A window's mesh was replaced: fresh hover tree and GPU buffers (new fingerprints), the main
    /// and Combine views brought up to date on the next main frame, and repaints right away.
    fn after_commit(&mut self, w: &mut PartWin, ok: bool, note: String) {
        w.bvh = None;
        w.ghost = None;
        w.badge = Some((ok, note.clone()));
        self.dirty = true;
        #[cfg(feature = "wgpu")]
        crate::gpu_view::invalidate();
        self.log(ok, note);
        // the one secondary window is an immediate viewport: repainting the main one redraws it
        if let Some(c) = &self.ctx {
            c.request_repaint();
        }
    }
}

impl LimbState {
    // ------------------------------------------------------------------ B. joints


    /// The parts a joint in this window works with: its own, plus the core's for shoulder / hip
    /// sockets (the socket is cut into the core window's piece).
    fn joint_scope(&self, w: &PartWin, spot: Spot) -> (Model, HashMap<String, Asm>, Vec<String>) {
        let mut assign = w.assign();
        if spot.on_seam() && w.asm != Asm::Core {
            if let Some(core) = &self.wins[0] {
                let names: Vec<String> = core.model.parts.iter().map(|p| p.name.clone()).collect();
                for n in &names {
                    assign.insert(n.clone(), Asm::Core);
                }
                return (concat(&w.model.name, &[&w.model, &core.model]), assign, names);
            }
        }
        (w.model.clone(), assign, Vec::new())
    }

    /// What the gizmo works on in this mode: the placed joint (move / rotate / uniform size), the
    /// planned cut plane (move / rotate) or the picked segment (move / rotate / scale per axis).
    fn gizmo_target(&self, w: &PartWin) -> Option<(V3, [V3; 3], Caps)> {
        match w.mode {
            Mode::Joints => {
                let p = w.place.as_ref()?;
                let (f, _) = Self::frame_of(p)?;
                Some((p.pivot, [f.x, f.y, f.z], Caps::JOINT))
            }
            Mode::Cut => {
                let (c, a) = Self::planned_cut(w)?;
                let u = perpendicular(a);
                Some((c, [u, cross(a, u), a], Caps::PLANE))
            }
            Mode::Arrange => {
                let part = w.model.parts.get(w.sel_part?)?;
                let (lo, hi) = part.bounds();
                Some((scale(add(lo, hi), 0.5), crate::gizmo3d::IDENTITY, Caps::ALL))
            }
        }
    }

    /// One frame of a gizmo drag: only transforms change (the joint's matrix and size, the cut
    /// plane, or the segment's points) — no Boolean runs while dragging.
    fn apply_gizmo(&mut self, w: &mut PartWin, d: Delta) {
        match w.mode {
            Mode::Joints => {
                let Some(p) = w.place.as_mut() else { return };
                match d {
                    Delta::Move(t) => {
                        p.target = add(p.target, t);
                        p.pivot = add(p.pivot, t);
                    }
                    Delta::Rotate { axis, angle, .. } => crate::gizmo3d::rotate_basis(&mut p.orient, axis, angle),
                    Delta::Scale { f, .. } => {
                        p.scale = (p.scale * (f[0] + f[1] + f[2]) / 3.0).clamp(0.3, 2.0);
                        p.user_sized = true;
                    }
                    Delta::None => {}
                }
            }
            Mode::Cut => match d {
                Delta::Move(t) => w.cut_shift = add(w.cut_shift, t),
                Delta::Rotate { axis, angle, .. } => crate::gizmo3d::rotate_basis(&mut w.cut_orient, axis, angle),
                _ => {}
            },
            Mode::Arrange => {
                let Some(i) = w.sel_part.filter(|&i| i < w.model.parts.len()) else { return };
                if !w.arranging {
                    w.arranging = true;
                    w.undo.push(Snap { model: w.model.clone(), cuts: w.cuts.len(), joints: w.joints.len(), core: None, wt: w.wt });
                }
                let part = &mut w.model.parts[i];
                crate::gizmo3d::apply_to_points(&d, &mut part.positions);
                crate::gizmo3d::apply_to_points(&d, std::slice::from_mut(&mut part.pivot));
            }
        }
    }

    /// A gizmo drag ended: re-measure a joint (walls), or commit a moved segment (fresh hover tree,
    /// the main and Assembly views brought up to date).
    fn gizmo_released(&mut self, w: &mut PartWin) {
        match w.mode {
            Mode::Joints => self.refresh_win(w),
            Mode::Arrange if w.arranging => {
                w.arranging = false;
                w.bvh = None;
                self.dirty = true;
                let name = w.sel_part.and_then(|i| w.model.parts.get(i)).map(|p| p.name.clone()).unwrap_or_default();
                self.log(true, format!("{name} moved / turned / resized (Undo puts it back)"));
            }
            _ => {}
        }
    }

    /// C. Move / Rotate / Scale Parts: pick a segment (or a joint's hardware) and use the gizmo.
    fn arrange_controls(&mut self, ui: &mut egui::Ui, w: &mut PartWin) {
        ui.label(RichText::new("C. Move / Rotate / Scale Parts").strong().size(14.0).color(ACCENT));
        ui.label(RichText::new("Click a segment in the view (or pick it below), then use the gizmo: W move (arrows, or the centre to slide it on the screen), E rotate (rings), R scale (the centre box for all of it, an axis box for one direction). Shift = fine, Ctrl = snap rotation to 15°, L = local / world axes.").size(11.5).color(Color32::from_gray(175)));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (m, label) in [(crate::gizmo3d::GMode::Move, "✥ Move"), (crate::gizmo3d::GMode::Rotate, "⟳ Rotate"), (crate::gizmo3d::GMode::Scale, "⤢ Scale")] {
                if ui.selectable_label(w.gizmo.mode == m, RichText::new(label).size(14.0)).clicked() {
                    w.gizmo.mode = m;
                }
            }
        });
        ui.add_space(4.0);
        let mut pick = None;
        for (i, p) in w.model.parts.iter().enumerate() {
            if ui.selectable_label(w.sel_part == Some(i), RichText::new(&p.name).size(12.5)).clicked() {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            w.sel_part = Some(i);
        }
        if let Some(p) = w.sel_part.and_then(|i| w.model.parts.get(i)) {
            let (lo, hi) = p.bounds();
            ui.label(RichText::new(format!("{}: {:.1} × {:.1} × {:.1} mm", p.name, hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2])).size(11.5).color(Color32::from_gray(185)));
        }
    }

    /// The preferred card for the first spot of this part that has no joint yet (on a leg: the
    /// Silurian hip).
    fn select_default_card(&mut self, w: &mut PartWin) {
        let next = limbs::joint_spots(w.asm).iter().copied().find(|s| !w.joints.iter().any(|r| limbs::card(r.job.card).map(|c| c.spot) == Some(*s)));
        if let Some(spot) = next {
            let mut cards: Vec<&'static Card> = limbs::cards_for(spot).collect();
            cards.sort_by_key(|c| (!c.default, c.lib.is_none()));
            if let Some(c) = cards.first() {
                self.select_card(w, c);
            }
        }
    }

    /// Queue the preferred (Silurian) joint for every spot of this part that has none yet; they are
    /// built one after another on the worker, each with its Boolean and clearances.
    fn create_silurian_joints(&mut self, w: &mut PartWin) -> usize {
        let mut n = 0;
        for spot in limbs::joint_spots(w.asm) {
            if w.joints.iter().any(|r| limbs::card(r.job.card).map(|c| c.spot) == Some(*spot)) {
                continue;
            }
            let mut cards: Vec<&'static Card> = limbs::cards_for(*spot).collect();
            cards.sort_by_key(|c| (!c.default, c.lib.is_none()));
            let Some(c) = cards.first().copied() else { continue };
            let cut = w.cuts.iter().rev().find(|x| x.spot == *spot).cloned();
            let (pivot, axis, r, pair) = match cut {
                Some(x) if w.model.parts.iter().any(|q| q.name == x.parent) && w.model.parts.iter().any(|q| q.name == x.child) => {
                    let r = limbs::section(&w.model.parts.iter().collect::<Vec<_>>(), add(x.pivot, scale(normalize(x.axis), 0.6)), x.axis, 25.0).map(|s| s.1).unwrap_or(4.0);
                    (x.pivot, x.axis, r, Some((x.parent.clone(), x.child.clone())))
                }
                _ => {
                    let (m, assign, _) = self.joint_scope(w, *spot);
                    let Some((p, a, r)) = limbs::auto_place(&m, &assign, &self.seams, w.asm, *spot) else { continue };
                    (p, a, r, None)
                }
            };
            let chin = self.wins[0].as_ref().map(|c| limbs::chin_y(&c.model)).unwrap_or(f32::MAX);
            w.queue.push(JointJob { asm: w.asm, card: c.id, pivot, axis, rot: [0.0; 3], r: limbs::joint_r(r, 1.0), clear: Clear { radial: c.radial, ..Clear::default() }, cap: self.cap, chin_y: chin, pair, scale: 1.0, orient: crate::gizmo3d::IDENTITY });
            n += 1;
        }
        n
    }

    fn select_card(&mut self, w: &mut PartWin, c: &'static Card) {
        w.card = Some(c.id);
        w.clear.radial = c.radial;
        w.ghost = None;
        // a cut already made at this spot: the joint goes right on it
        if let Some(cut) = w.cuts.iter().rev().find(|x| x.spot == c.spot).cloned() {
            let r = limbs::section(&w.model.parts.iter().collect::<Vec<_>>(), add(cut.pivot, scale(normalize(cut.axis), 0.6)), cut.axis, 25.0).map(|s| s.1).unwrap_or(4.0);
            let glide = w.place.as_ref().map(|p| p.pivot).unwrap_or(cut.pivot);
            w.place = Some(Placement { card: c.id, pivot: glide, target: cut.pivot, axis: cut.axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None, user_sized: false, orient: crate::gizmo3d::IDENTITY });
        } else {
            self.auto_place_win(w);
            return;
        }
        self.refresh_win(w);
    }

    fn auto_place_win(&mut self, w: &mut PartWin) {
        let Some(c) = w.card.and_then(limbs::card) else { return };
        let (m, assign, _) = self.joint_scope(w, c.spot);
        match limbs::auto_place(&m, &assign, &self.seams, w.asm, c.spot) {
            Some((pivot, axis, r)) => {
                let glide = w.place.as_ref().map(|p| p.pivot).unwrap_or(pivot);
                w.place = Some(Placement { card: c.id, pivot: glide, target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None, user_sized: false, orient: crate::gizmo3d::IDENTITY });
                self.refresh_win(w);
            }
            None => w.badge = Some((false, format!("Couldn't find the {} - click the part to place it.", c.spot.label()))),
        }
    }

    fn frame_of(p: &Placement) -> Option<(Frame, &'static Card)> {
        let c = limbs::card(p.card)?;
        Some((placed_frame(p, c), c))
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
            w.ghost = Some(limbs::build_ghost(c, r, &w.clear, bend, self.cap));
        }
    }

    /// After a click, a drag release or a slider change: re-measure (Auto-Size), rebuild the ghost
    /// if needed and check the walls (shrinking the joint if the guard is on).
    fn refresh_win(&mut self, w: &mut PartWin) {
        let Some(p) = &w.place else { return };
        let Some(c) = limbs::card(p.card) else { return };
        let (target, axis, auto) = (p.target, p.axis, p.auto_size);
        let (scope, _, _) = self.joint_scope(w, c.spot);
        let own: Vec<&Part> = w.model.parts.iter().filter(|q| !q.name.starts_with("HW ")).collect();
        // a socket joint: the core's pieces are the other side of the joint
        let other: Vec<&Part> = scope.parts.iter().filter(|q| !q.name.starts_with("HW ") && !w.model.parts.iter().any(|o| o.name == q.name)).collect();
        let (recv, host) = if other.is_empty() { (own.clone(), own.clone()) } else if c.host_child { (other.clone(), own.clone()) } else { (own.clone(), other.clone()) };
        if auto {
            if let Some((_, r, _)) = limbs::section(&own, add(target, scale(normalize(axis), 0.6)), axis, 25.0) {
                if let Some(p) = w.place.as_mut() {
                    p.section_r = r;
                }
            }
        }
        // (only the window's fields are touched here, so the part lists above stay borrowed)
        for _ in 0..9 {
            let Some(p) = w.place.as_mut() else { return };
            ghost_for(p, &w.clear, self.cap, &mut w.ghost);
            let Some(g) = w.ghost.as_ref() else { return };
            let Some((mut f, _)) = Self::frame_of(p) else { return };
            f.o = p.target;
            let wall = limbs::wall_left(&recv, &host, &f, g);
            let shrink = w.auto_shrink && !p.user_sized && wall.map(|x| x < limbs::MIN_WALL).unwrap_or(false);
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
        if let Some(t) = self.thumbs.get(c.id) {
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
        self.thumbs.insert(c.id, t);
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
        if w.card.is_none() && !w.busy() {
            self.select_default_card(w);
        }
        let todo = limbs::joint_spots(w.asm).iter().filter(|s| !w.joints.iter().any(|r| limbs::card(r.job.card).map(|c| c.spot) == Some(**s))).count();
        if ui.add_enabled(todo > 0 && !w.busy(), egui::Button::new(RichText::new(format!("⚡ Create all Silurian joints ({todo})")).strong().color(Color32::WHITE)).fill(Color32::from_rgb(130, 90, 190)).min_size(Vec2::new(ui.available_width().min(320.0), 32.0))).on_hover_text("Builds the preferred Silurian joint at every spot of this part that has none yet (on a leg: Silurian hip, knee block, ankle peg), each with its Boolean and clearances, on your cuts where you made them").clicked() {
            let n = self.create_silurian_joints(w);
            w.badge = Some((true, format!("Building {n} Silurian joint(s), one after another…")));
        }
        ui.label(RichText::new("Pick a card, then click the part (or Auto-place). Then use the gizmo: W move, E rotate, R resize (Shift = fine, Ctrl = 15° snap, L = local / world).").size(11.5).color(Color32::from_gray(175)));
        let mut budget = 1u32;
        let mut picked = None;
        let cols = (((ui.available_width() + 8.0) / (CARD_IMG + 22.0)).floor() as usize).max(1);
        for spot in limbs::joint_spots(w.asm) {
            ui.add_space(5.0);
            let cut_done = w.cuts.iter().any(|c| c.spot == *spot);
            ui.label(RichText::new(format!("{}{}", spot.label(), if cut_done { "  (on your cut)" } else { "" })).strong().size(13.5).color(ACCENT));
            // the preferred (Silurian) default first, then the library's other designs
            let mut cards: Vec<&'static Card> = limbs::cards_for(*spot).collect();
            cards.sort_by_key(|c| (!c.default, c.lib.is_none()));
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
            let n = self.wins[asm_index(src)].as_ref().map(|s| s.joints.len()).unwrap_or(0);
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
        let scale_before = p.scale;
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
            ui.label("Joint size");
            ui.horizontal(|ui| {
                if ui.small_button("−").on_hover_text("Smaller (or Ctrl + mouse wheel over the view)").clicked() {
                    p.scale = (p.scale - 0.05).max(0.3);
                }
                ui.add(egui::Slider::new(&mut p.scale, 0.3..=2.0).fixed_decimals(2).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                if ui.small_button("+").on_hover_text("Bigger (or Ctrl + mouse wheel over the view)").clicked() {
                    p.scale = (p.scale + 0.05).min(2.0);
                }
            });
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.auto_size, "Auto-Size from Mesh");
            ui.checkbox(&mut w.smoothing, "Smooth motion");
        });
        let changed = before != (p.target, p.rot, p.scale, p.auto_size);
        if p.scale != scale_before {
            p.user_sized = true;
        }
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
            ui.label(small("Insert pin Ø (mm) — a smaller pin only shrinks the pin and its hole; the joint stays the same size"));
            ui.add(egui::Slider::new(&mut c.pin_d, 0.6..=1.5).step_by(0.05).fixed_decimals(2).suffix(" mm"));
            ui.horizontal_wrapped(|ui| {
                for d in [1.5f32, 1.2, 1.0, 0.8] {
                    if ui.selectable_label((c.pin_d - d).abs() < 0.01, format!("{d:.1}")).on_hover_text(if d >= 1.5 { "the standard 1.5 mm pin (the library may step it down to keep a 0.7 mm ring)" } else { "a smaller insert pin, same joint" }).clicked() {
                        c.pin_d = d;
                    }
                }
                ui.label(RichText::new(format!("hole Ø{:.2} mm", c.pin_d + c.pin)).size(11.0).color(Color32::from_gray(160)));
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
        let chin = self.wins[0].as_ref().map(|c| limbs::chin_y(&c.model)).unwrap_or(f32::MAX);
        Some(JointJob { asm: w.asm, card: p.card, pivot: p.target, axis: p.axis, rot: p.rot, r: limbs::joint_r(p.section_r, p.scale), clear: w.clear, cap: self.cap, chin_y: chin, pair, scale: p.scale, orient: p.orient })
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
        w.badge = None;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = Instant::now();
            let out = limbs::apply_joint(&model, &assign, &job).map(|o| {
                let wt = all_watertight(&o.model);
                WinOut { model: o.model, note: o.note, cut: None, joint: Some(o.rec), core_names, wt }
            });
            crate::app::time_log("window joint Boolean (background)", t);
            let _ = tx.send(out);
        });
        w.job = Some((rx, Instant::now(), name));
    }

    /// A finished cut / joint replaces the window's mesh (and the core's, for a socket) at once.
    /// True when a finished job replaced (or refused) something, so the window repaints.
    fn poll_win(&mut self, w: &mut PartWin) -> bool {
        let Some((rx, t, what)) = &w.job else { return false };
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) if t.elapsed().as_secs_f32() <= JOB_TIMEOUT_S => return false,
            // timeout guard: a malformed or very dense mesh gets a clear message instead of a hang
            // (the worker's late result is simply dropped)
            Err(std::sync::mpsc::TryRecvError::Empty) => Err(format!(
                "took longer than {JOB_TIMEOUT_S:.0} s and was stopped — the mesh may be malformed or very dense ({} tris). Try Sculpt & Fix → Repair / Remesh, then again",
                w.tris()
            )),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the background job stopped unexpectedly".into()),
        };
        let (secs, what) = (t.elapsed().as_secs_f32(), what.clone());
        w.job = None;
        match res {
            Ok(out) => {
                let touches_core = !out.core_names.is_empty();
                let core_before = if touches_core { self.wins[0].as_ref().map(|c| c.model.clone()) } else { None };
                w.undo.push(Snap { model: w.model.clone(), cuts: w.cuts.len(), joints: w.joints.len(), core: core_before, wt: w.wt });
                w.wt = out.wt;
                let mine: Vec<usize> = (0..out.model.parts.len()).filter(|&i| !out.core_names.contains(&out.model.parts[i].name)).collect();
                let mut m = keep_parts(&out.model, &mine);
                m.name = w.model.name.clone();
                w.model = m;
                if touches_core {
                    let theirs: Vec<usize> = (0..out.model.parts.len()).filter(|&i| out.core_names.contains(&out.model.parts[i].name)).collect();
                    if let Some(core) = self.wins[0].as_mut() {
                        let mut cm = keep_parts(&out.model, &theirs);
                        cm.name = core.model.name.clone();
                        core.model = cm;
                        core.bvh = None;
                        core.wt = out.wt;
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
                self.log(false, format!("{what} NOT applied: {e}"));
            }
        }
        true
    }

    fn undo_win(&mut self, w: &mut PartWin) {
        let Some(s) = w.undo.pop() else { return };
        w.model = s.model;
        w.wt = s.wt;
        w.cuts.truncate(s.cuts);
        w.joints.truncate(s.joints);
        if let (Some(cm), Some(core)) = (s.core, self.wins[0].as_mut()) {
            core.model = cm;
            core.bvh = None;
        }
        w.place = None;
        self.after_commit(w, true, "Undone.".into());
    }

    fn mirror_into(&mut self, w: &mut PartWin, src: Asm) {
        let Some(s) = self.wins[asm_index(src)].as_ref() else { return };
        let (lo, hi) = self.figure_bounds();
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
    if resp.hovered() && !(consumed && ui.input(|i| i.modifiers.command)) {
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

impl LimbState {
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

    fn win_view(&mut self, ui: &mut egui::Ui, w: &mut PartWin, size: Vec2) {
        // ease the drawn joint towards where it is wanted (frame-rate independent), in this
        // window's own frames; keep repainting only while it moves
        let dt = ui.input(|i| i.stable_dt).clamp(1e-4, 0.1);
        let mut moving = w.gizmo.dragging();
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
        if moving || w.orbit != (0.0, 0.0) {
            ui.ctx().request_repaint();
        }
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let consumed = self.win_input(ui, w, &resp, rect);
        let ctrl = ui.input(|i| i.modifiers.command);
        let mut zoom_ok = true;
        if ctrl && resp.hovered() && w.mode == Mode::Joints && w.place.is_some() {
            zoom_ok = false;
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.0, i.zoom_delta()));
            let f = if (pinch - 1.0).abs() > 1e-4 { pinch } else { 1.0 + scroll * 0.0015 };
            if (f - 1.0).abs() > 1e-4 {
                if let Some(p) = w.place.as_mut() {
                    p.scale = (p.scale * f).clamp(0.3, 2.0);
                    p.user_sized = true;
                }
                self.refresh_win(w);
            }
        }
        let mut spin = w.orbit;
        nav(ui, &resp, &mut w.cam, &mut spin, rect, consumed || !zoom_ok);
        w.orbit = spin;
        let view = w.cam.view(rect);
        let painter = ui.painter_at(rect);
        let plane = if w.mode == Mode::Cut { Self::planned_cut(w) } else { None };
        let mut o = opts(w.view_id, plane);
        if w.mode == Mode::Arrange {
            o.selected = w.sel_part;
        }
        let drawn = crate::render::draw_scene(&painter, &w.cam, rect, Some(&w.model), &o);
        let target = self.gizmo_target(w);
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
                    view.project(add(p, add(scale(u, t.cos() * ring_r(r)), scale(v, t.sin() * ring_r(r))))).map(|q| q.0)
                })
                .collect();
            painter.add(egui::Shape::line(ring, Stroke::new(2.0_f32, Color32::from_rgb(255, 90, 70))));
            if w.cut_tilt != [0.0; 2] {
                if let Some((sp, _)) = view.project(p) {
                    painter.text(sp + egui::vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, format!("tilt {:.0}° / {:.0}°", w.cut_tilt[0], w.cut_tilt[1]), egui::FontId::proportional(11.5), Color32::from_gray(225));
                }
            }
        }
        if let (Some(h), true) = (w.hover, !w.gizmo.dragging()) {
            if let Some((s, _)) = view.project(h) {
                painter.circle_stroke(s, 6.0, Stroke::new(1.5_f32, ACCENT));
            }
        }
        if let Some((c, local, caps)) = target {
            w.gizmo.draw(&painter, &view, c, local, caps);
            w.gizmo.toolbar(ui, rect, caps);
        }
        painter.text(rect.left_top() + egui::vec2(8.0, 6.0), egui::Align2::LEFT_TOP, format!("{} · {} tris drawn", w.asm.label(), fmt_tris(drawn)), egui::FontId::proportional(11.5), Color32::from_gray(170));
        let hint = match w.mode {
            Mode::Cut => "click the part: place the cut · gizmo W move / E rotate the plane (Shift fine, Ctrl snap) · drag empty: orbit",
            Mode::Joints => "click the part: place · gizmo W move / E rotate / R scale (Shift fine, Ctrl snap) · drag empty: orbit",
            Mode::Arrange => "click a segment to pick it · gizmo W move / E rotate / R scale (Shift fine, Ctrl snap) · drag empty: orbit",
        };
        painter.text(rect.left_bottom() + egui::vec2(8.0, -6.0), egui::Align2::LEFT_BOTTOM, hint, egui::FontId::proportional(10.5), Color32::from_gray(140));
        if w.gizmo.dragging() {
            painter.text(rect.right_top() + egui::vec2(-8.0, 6.0), egui::Align2::RIGHT_TOP, format!("{:.0} fps{}", self.fps, if ui.input(|i| i.modifiers.shift) { " · fine 0.1×" } else { "" }), egui::FontId::proportional(11.0), Color32::from_gray(190));
        }
    }

    /// Mouse in a window's view. True while the pointer belongs to the joint (hovering a handle,
    /// dragging it, or a placing click), so the camera never fights it.
    fn win_input(&mut self, ui: &egui::Ui, w: &mut PartWin, resp: &egui::Response, rect: egui::Rect) -> bool {
        let view = w.cam.view(rect);
        let (shift, primary_down, press_origin) = ui.input(|i| (i.modifiers.shift, i.pointer.primary_down(), i.pointer.press_origin()));
        let pointer = resp.hover_pos().or(resp.interact_pointer_pos());
        let joints = w.mode == Mode::Joints;
        let arrange = w.mode == Mode::Arrange;
        let _ = (shift, primary_down, press_origin);
        // the gizmo (move / rotate / scale) on whatever this mode works on: the joint, the cut
        // plane or the selected segment
        let mut consumed = false;
        if let Some((c, local, caps)) = self.gizmo_target(w) {
            let was = w.gizmo.dragging();
            let (used, d) = w.gizmo.input(ui, resp, &view, c, local, caps);
            if !matches!(d, Delta::None) {
                self.apply_gizmo(w, d);
            }
            if was && !w.gizmo.dragging() {
                self.gizmo_released(w);
            }
            if used {
                return true;
            }
            consumed = used;
        }
        // hover (only when the pointer moved) and click-to-place, through the window's BVH
        let moved = pointer != w.last_pointer;
        w.last_pointer = pointer;
        let wants_click = if arrange { true } else if joints { w.card.is_some() } else { w.cut_spot.is_some() };
        if !wants_click {
            w.hover = None;
            return consumed;
        }
        if w.gizmo.dragging() {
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
        if resp.clicked() && !hits.is_empty() && arrange {
            // arranging: a click picks the segment the gizmo works on
            w.sel_part = hits.first().map(|h| h.1);
            w.hits = hits;
            return true;
        }
        if resp.clicked() && !hits.is_empty() {
            consumed = true;
            let assign = w.assign();
            if let Some((pivot, axis, r)) = limbs::snap_click(&w.model, &assign, &self.seams, w.asm, &hits, o, d) {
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
                            None => w.place = Some(Placement { card: c.id, pivot, target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None, user_sized: false, orient: crate::gizmo3d::IDENTITY }),
                        }
                        self.refresh_win(w);
                    }
                } else {
                    // the click moves the cut; the angle you set is held
                    w.cut = Some((pivot, axis, r));
                    w.cut_offset = 0.0;
                    w.cut_shift = [0.0; 3];
                    if !w.hold_angle {
                        w.cut_tilt = [0.0; 2];
                        w.cut_orient = crate::gizmo3d::IDENTITY;
                    }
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
        let wall = p.wall.map(|x| format!(" · wall {x:.2} mm{}", if x < limbs::MIN_WALL { " ⚠" } else { "" })).unwrap_or_default();
        painter.text(c + egui::vec2(14.0, 14.0), egui::Align2::LEFT_TOP, format!("{} · {} · size {:.0}%{wall}", card.spot.label(), card.title, p.scale * 100.0), egui::FontId::proportional(11.5), if bad { BAD } else { Color32::from_gray(230) });
    }
}

impl LimbState {
    // ------------------------------------------------------------------ step 5: combine & test

    fn seam_rec(&self, a: Asm) -> Option<&JointRec> {
        self.wins[asm_index(a)].as_ref()?.joints.iter().rev().find(|r| limbs::card(r.job.card).map(|c| c.spot.on_seam()).unwrap_or(false))
    }

    /// The Part Menu: click a part to add it to the Assembly (click again to take it out).
    pub fn part_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Parts — click to add / remove").strong());
        let mut toggled = None;
        for (k, a) in Asm::ALL.iter().enumerate() {
            let Some(w) = self.wins[k].as_ref() else { continue };
            let on = self.attached[k];
            let label = format!("{}  {}{}", if on { "☑" } else { "☐" }, if *a == Asm::Core { "Core (Torso / Head / Hips)" } else { a.label() }, if self.done[k] { "  ✔" } else { "" });
            let text = RichText::new(label).size(13.5).color(if on { OK } else { Color32::from_gray(225) });
            let r = ui.add(egui::Button::new(text).fill(if on { Color32::from_rgb(26, 44, 34) } else { Color32::from_rgb(40, 43, 52) }).min_size(Vec2::new(ui.available_width(), 28.0)));
            if r.on_hover_text(format!("{} cut(s) · {} joint(s) · {} tris", w.cuts.len(), w.joints.len(), fmt_tris(w.tris()))).clicked() {
                toggled = Some(k);
            }
            if on && *a != Asm::Core {
                let socket = if a.is_arm() { "shoulder" } else { "hip" };
                let line = match self.seam_rec(*a) {
                    Some(r) => {
                        let title = limbs::card(r.job.card).map(|c| c.title).unwrap_or("?");
                        match self.interfere.iter().find(|x| x.0 == *a).map(|x| x.1) {
                            Some(v) if v > 0.5 => format!("⚠ {socket}: {title} — {v:.1} mm³ overlap"),
                            Some(_) => format!("✔ {socket}: {title}, seated in its socket, clear (radial {:.2} mm)", r.job.clear.radial),
                            None => format!("{socket}: {title} — checking the fit…"),
                        }
                    }
                    None => format!("{socket}: no socket joint yet (add it on the {} part)", a.label()),
                };
                let bad = line.starts_with('⚠');
                ui.label(RichText::new(line).size(11.0).color(if bad { BAD } else { Color32::from_gray(170) }));
            }
        }
        if let Some(k) = toggled {
            self.attached[k] = !self.attached[k];
            self.after_assembly_change();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add all").clicked() {
                self.attached = [true; 5];
                self.after_assembly_change();
            }
            if ui.button("Reset / Clear").clicked() {
                self.attached = [false; 5];
                self.after_assembly_change();
            }
        });
    }

    fn after_assembly_change(&mut self) {
        self.rebuild_combine();
        self.combine_framed = false;
        self.start_assembly_check();
        self.rom.clear();
        self.stance_res.clear();
        self.clash.clear();
        if self.stance > 0 {
            self.start_test(2);
        }
    }

    /// Interference between each added limb and the core, in the background.
    fn start_assembly_check(&mut self) {
        self.interfere.clear();
        let Some(core) = self.wins[0].as_ref().filter(|_| self.attached[0]).map(|w| w.model.parts.iter().filter(|p| !limbs::is_head(&p.name)).cloned().collect::<Vec<_>>()) else {
            self.asm_job = None;
            return;
        };
        let limbs_in: Vec<(Asm, Vec<Part>)> = Asm::LIMBS.iter().filter(|a| self.attached[asm_index(**a)] && self.seam_rec(**a).is_some()).filter_map(|a| self.wins[asm_index(*a)].as_ref().map(|w| (*a, w.model.parts.clone()))).collect();
        if limbs_in.is_empty() {
            self.asm_job = None;
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out: Vec<(Asm, f64)> = limbs_in.iter().map(|(a, parts)| (*a, limbs::interference(parts, &core))).collect();
            let _ = tx.send(out);
        });
        self.asm_job = Some((rx, Instant::now()));
    }

    fn poll_assembly(&mut self) {
        let Some((rx, t)) = &self.asm_job else { return };
        match rx.try_recv() {
            Ok(v) => {
                self.asm_job = None;
                for (a, vol) in &v {
                    if *vol > 0.5 {
                        self.log(false, format!("{} overlaps the core by {vol:.1} mm³ — check its socket clearance", a.label()));
                    }
                }
                self.interfere = v;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) if t.elapsed().as_secs_f32() <= JOB_TIMEOUT_S * 2.0 => {}
            Err(_) => {
                self.asm_job = None;
                self.log(false, "The fit check took too long and was stopped (the parts are still shown).");
            }
        }
    }

    /// Pose the Assembly in the chosen stance (the library's test stances, by segment name).
    fn apply_stance(&mut self) {
        let Some(m) = self.combine_model.as_mut() else { return };
        let stance = &crate::engine::stances::STANCES[self.stance.min(crate::engine::stances::STANCES.len() - 1)];
        for p in m.parts.iter_mut() {
            p.pose = [0.0; 3];
            if p.name.starts_with("HW ") {
                continue;
            }
            for (prefix, deg) in stance.poses {
                let alt = prefix.replace("Shin", "Lower Leg");
                if p.name.starts_with(prefix) || p.name.starts_with(alt.as_str()) {
                    p.pose = *deg;
                }
            }
        }
    }

    /// 1 = movement test, 2 = stance collision test, on the worker.
    fn start_test(&mut self, kind: u8) {
        let Some(m) = self.combine_model.clone() else { return };
        let jointed: Vec<(String, String)> = self.wins.iter().flatten().flat_map(|w| w.joints.iter().map(|r| (r.host.clone(), r.recv.clone()))).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = if kind == 1 { movement_test(&m, &jointed) } else { stance_test(&m) };
            let _ = tx.send((kind, out));
        });
        self.test_job = Some((rx, Instant::now()));
    }

    fn poll_tests(&mut self) {
        let Some((rx, t)) = &self.test_job else { return };
        match rx.try_recv() {
            Ok((kind, out)) => {
                self.test_job = None;
                let bad = out.lines.iter().filter(|l| !l.0).count();
                if kind == 1 {
                    self.rom = out.lines;
                    self.log(bad == 0, format!("Movement test: {} joint(s) checked, {bad} bind", self.rom.len()));
                } else {
                    self.stance_res = out.lines;
                    self.log(bad == 0, format!("Stance test: {}", if bad == 0 { "no collisions".to_string() } else { format!("{bad} collision(s)") }));
                }
                self.clash = out.clash;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) if t.elapsed().as_secs_f32() <= JOB_TIMEOUT_S * 4.0 => {}
            Err(_) => {
                self.test_job = None;
                self.log(false, "The test took too long and was stopped.");
            }
        }
    }

    /// Step 5: the Assembly with its tests in a drawer, and the 3D view.
    pub fn combine_body(&mut self, ui: &mut egui::Ui) {
        egui::SidePanel::left("combine-drawer").resizable(true).default_width(380.0).min_width(280.0).max_width(560.0).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("combine-side").auto_shrink([false, false]).show(ui, |ui| {
                ui.label(RichText::new("5 · Combine & Test").strong().size(20.0).color(ACCENT));
                ui.label(RichText::new("Each part comes in exactly as you left it, cuts and joints included.").size(12.0).color(Color32::from_gray(180)));
                ui.add_space(6.0);
                self.part_menu(ui);
                ui.separator();
                // joint clearances: every joint, its Boolean and its clearances
                egui::CollapsingHeader::new(RichText::new("Joint clearances").strong()).default_open(true).show(ui, |ui| {
                    let mut any = false;
                    for w in self.wins.iter().flatten() {
                        for r in &w.joints {
                            any = true;
                            let c = r.job.clear;
                            let title = limbs::card(r.job.card).map(|c| c.title).unwrap_or("?");
                            ui.label(RichText::new(format!("✔ {} · {title}", r.name)).size(12.0));
                            ui.label(RichText::new(format!("   Boolean cut into {} · radial {:.2} · cheek {:.2} · pin +{:.2} mm", r.recv, c.radial, c.axial, c.pin)).size(11.0).color(Color32::from_gray(165)));
                        }
                    }
                    if !any {
                        ui.label(RichText::new("No joints yet — add them on each part (step 4).").size(12.0).color(WARN));
                    }
                });
                // movement test
                egui::CollapsingHeader::new(RichText::new("Movement test").strong()).default_open(true).show(ui, |ui| {
                    ui.label(RichText::new("Swings every jointed segment forwards and back about its joint, checking for overlap with a Boolean intersection at each 15° step.").size(11.5).color(Color32::from_gray(175)));
                    let busy = self.test_job.is_some();
                    if ui.add_enabled(!busy && self.combine_model.is_some(), egui::Button::new(RichText::new(if busy { "⏳ Testing…" } else { "▶ Run movement test" }).strong())).clicked() {
                        self.start_test(1);
                    }
                    for (ok, l) in &self.rom {
                        ui.label(RichText::new(format!("{} {l}", if *ok { "✔" } else { "⚠" })).size(11.5).color(if *ok { Color32::from_gray(200) } else { BAD }));
                    }
                });
                // stances
                egui::CollapsingHeader::new(RichText::new("Stances").strong()).default_open(true).show(ui, |ui| {
                    let mut pick = None;
                    for (k, s) in crate::engine::stances::STANCES.iter().enumerate() {
                        if ui.selectable_label(self.stance == k, RichText::new(s.name).size(12.5)).on_hover_text(s.blurb).clicked() {
                            pick = Some(k);
                        }
                    }
                    if let Some(k) = pick {
                        self.stance = k;
                        self.apply_stance();
                        self.stance_res.clear();
                        self.clash.clear();
                        if k > 0 {
                            self.start_test(2);
                        }
                    }
                    for (ok, l) in &self.stance_res {
                        ui.label(RichText::new(format!("{} {l}", if *ok { "✔" } else { "⚠" })).size(11.5).color(if *ok { OK } else { BAD }));
                    }
                });
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| {
            let size = ui.available_size().max(Vec2::new(200.0, 200.0));
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            if resp.double_clicked() || !self.combine_framed {
                let (lo, hi) = self.figure_bounds();
                self.combine_cam.frame(lo, hi);
                self.combine_framed = true;
            }
            // the gizmo on the picked part (rest pose only: in a stance the parts are turned)
            let view = self.combine_cam.view(rect);
            let mut used = false;
            if self.stance == 0 {
                if let Some(c) = self.combine_target() {
                    let was = self.combine_gizmo.dragging();
                    let (u, d) = self.combine_gizmo.input(ui, &resp, &view, c, crate::gizmo3d::IDENTITY, Caps::ALL);
                    used = u;
                    if !matches!(d, Delta::None) {
                        self.apply_combine_gizmo(d);
                    }
                    if was && !self.combine_gizmo.dragging() && self.combine_arranging {
                        self.combine_arranging = false;
                        self.dirty = true;
                        self.start_assembly_check();
                        self.log(true, format!("{} moved / turned / resized in the Assembly (its part page has the same change)", self.combine_sel.clone().unwrap_or_default()));
                    }
                }
                if !used && resp.clicked() {
                    if let (Some(m), Some(pos)) = (&self.combine_model, resp.interact_pointer_pos()) {
                        let (o, d) = view.ray(pos);
                        self.combine_sel = crate::mesh::raycast(m, o, d).map(|(i, _)| m.parts[i].name.clone());
                    }
                }
            }
            let mut spin = self.combine_orbit;
            nav(ui, &resp, &mut self.combine_cam, &mut spin, rect, used);
            self.combine_orbit = spin;
            if spin != (0.0, 0.0) {
                ui.ctx().request_repaint();
            }
            // parts that clash (fit check, movement or stance) are drawn red
            let mut o = opts(COMBINE_VIEW, None);
            if let Some(m) = &self.combine_model {
                let mut bad: Vec<String> = self.interfere.iter().filter(|x| x.1 > 0.5).filter_map(|x| self.wins[asm_index(x.0)].as_ref()).flat_map(|w| w.model.parts.iter().map(|p| p.name.clone())).collect();
                bad.extend(self.clash.iter().cloned());
                o.highlight = m.parts.iter().enumerate().filter(|(_, p)| bad.contains(&p.name)).map(|(i, _)| i).collect();
            }
            if let (Some(m), Some(n)) = (&self.combine_model, &self.combine_sel) {
                o.selected = m.parts.iter().position(|p| &p.name == n);
            }
            let painter = ui.painter_at(rect);
            let drawn = crate::render::draw_scene(&painter, &self.combine_cam, rect, self.combine_model.as_ref(), &o);
            if self.stance == 0 {
                if let Some(c) = self.combine_target() {
                    self.combine_gizmo.draw(&painter, &view, c, crate::gizmo3d::IDENTITY, Caps::ALL);
                    self.combine_gizmo.toolbar(ui, rect, Caps::ALL);
                }
            } else if self.combine_sel.is_some() {
                painter.text(rect.left_bottom() + egui::vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, "Switch to Neutral to move / rotate / scale parts", egui::FontId::proportional(12.0), Color32::from_gray(170));
            }
            let n = self.attached.iter().filter(|a| **a).count();
            let stance = crate::engine::stances::STANCES[self.stance.min(crate::engine::stances::STANCES.len() - 1)].name;
            let text = if n == 0 { "Empty — click a part on the left to add it".to_string() } else { format!("{n} part(s) · {} tris · {stance} · double-click to frame", fmt_tris(drawn)) };
            painter.text(rect.left_top() + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP, text, egui::FontId::proportional(13.0), Color32::from_gray(190));
            if self.asm_job.is_some() || self.test_job.is_some() {
                painter.text(rect.right_top() + egui::vec2(-10.0, 8.0), egui::Align2::RIGHT_TOP, "testing…", egui::FontId::proportional(12.0), Color32::from_gray(170));
            }
        });
    }

    /// The picked Assembly part's centre, if it is still there.
    fn combine_target(&self) -> Option<V3> {
        let m = self.combine_model.as_ref()?;
        let n = self.combine_sel.as_ref()?;
        let p = m.parts.iter().find(|p| &p.name == n)?;
        let (lo, hi) = p.bounds();
        Some(scale(add(lo, hi), 0.5))
    }

    /// Move / turn / resize the picked part in the Assembly and on its own part page at once.
    fn apply_combine_gizmo(&mut self, d: Delta) {
        let Some(n) = self.combine_sel.clone() else { return };
        if !self.combine_arranging {
            self.combine_arranging = true;
            for w in self.wins.iter_mut().flatten() {
                if w.model.parts.iter().any(|p| p.name == n) {
                    w.undo.push(Snap { model: w.model.clone(), cuts: w.cuts.len(), joints: w.joints.len(), core: None, wt: w.wt });
                }
            }
        }
        if let Some(p) = self.combine_model.as_mut().and_then(|m| m.parts.iter_mut().find(|p| p.name == n)) {
            crate::gizmo3d::apply_to_points(&d, &mut p.positions);
            crate::gizmo3d::apply_to_points(&d, std::slice::from_mut(&mut p.pivot));
        }
        for w in self.wins.iter_mut().flatten() {
            if let Some(p) = w.model.parts.iter_mut().find(|p| p.name == n) {
                crate::gizmo3d::apply_to_points(&d, &mut p.positions);
                crate::gizmo3d::apply_to_points(&d, std::slice::from_mut(&mut p.pivot));
                w.bvh = None;
            }
        }
    }

    // ------------------------------------------------------------------ step 6: export

    /// Every part as its own STL, on a background thread (folder dialog and watertight checks too).
    pub fn export_all_stls(&mut self) {
        let parts: Vec<Part> = self.wins.iter().flatten().flat_map(|w| w.model.parts.iter().cloned()).collect();
        if parts.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Some(dir) = rfd::FileDialog::new().set_title("Folder for all part STLs").pick_folder() else {
                let _ = tx.send((true, "Export cancelled.".to_string()));
                return;
            };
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
            let msg = if open.is_empty() { (true, format!("Saved {ok} part STLs to {} — every part watertight", dir.display())) } else { (false, format!("Saved {ok} STLs to {} — not watertight: {}", dir.display(), open.join(", "))) };
            let _ = tx.send(msg);
        });
        self.export_job = Some(rx);
    }

    /// The whole assembled model in one file (STL, or OBJ with the parts kept as objects).
    pub fn export_model(&mut self, obj: bool) {
        let Some(model) = self.merged("ActionCraft figure") else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (ext, name) = if obj { ("obj", "actioncraft_figure.obj") } else { ("stl", "actioncraft_figure.stl") };
            let Some(file) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() else {
                let _ = tx.send((true, "Export cancelled.".to_string()));
                return;
            };
            let res = if obj {
                save_obj(&model, &file, false)
            } else {
                let parts: Vec<&Part> = model.parts.iter().collect();
                save_stl(&parts, &file)
            };
            let _ = tx.send(match res {
                Ok(()) => (true, format!("Saved the whole model ({} parts, {} tris) to {}", model.parts.len(), model.tri_count(), file.display())),
                Err(e) => (false, format!("Couldn't save the model: {e}")),
            });
        });
        self.export_job = Some(rx);
    }

    fn with_win(&mut self, a: Asm, f: impl FnOnce(&mut LimbState, &mut PartWin)) {
        let i = asm_index(a);
        if let Some(mut w) = self.wins[i].take() {
            f(self, &mut w);
            self.wins[i] = Some(w);
        }
    }
}

impl App {
    /// Check hook `ACTIONCRAFT_LIMB_DEMO=choose|arm|combine|export`: split the loaded figure and show
    /// the Choose a Part page (`choose`); open the Left Arm, cut the elbow and the wrist, add the
    /// integrated shoulder and the library Silurian elbow, and stay on its page with the next
    /// joint ready (`arm`); press Complete and go on to Combine & Test with every part added and a
    /// stance (`combine`); or on to Export (`export`).
    fn limb_demo_step(&mut self) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static STAGE: AtomicU8 = AtomicU8::new(0);
        let Ok(spec) = std::env::var("ACTIONCRAFT_LIMB_DEMO") else { return };
        if self.model.is_none() || self.limbs.split_job.is_some() || self.startup_check_pending || self.limbs.wins.iter().flatten().any(|w| w.busy()) || self.limbs.test_job.is_some() {
            return;
        }
        let stage = STAGE.load(Ordering::SeqCst);
        let next = |n: u8| STAGE.store(n, Ordering::SeqCst);
        match stage {
            0 => {
                next(1);
                if spec.ends_with("1p") {
                    // a one-piece figure, so the split really cuts the hips
                    self.load_one_piece_test_figure();
                }
                self.tab = Tab::Split;
                self.run_split();
            }
            1 if self.limbs.any_windows() && spec == "leg1p" => {
                next(70);
                self.limbs.current = Some(asm_index(Asm::LeftLeg));
                self.tab = Tab::Work;
            }
            70 => {
                next(99);
                self.limbs.with_win(Asm::LeftLeg, |st, w| {
                    w.mode = Mode::Joints;
                    st.select_default_card(w);
                    w.gizmo.mode = crate::gizmo3d::GMode::Move;
                });
            }
            1 if self.limbs.any_windows() && spec == "split1p" => {
                next(99);
                self.tab = Tab::Split;
            }
            1 if self.limbs.any_windows() && spec == "angle" => {
                next(60);
                self.limbs.current = Some(asm_index(Asm::LeftArm));
                self.tab = Tab::Work;
            }
            // a held cut angle: turned 30°, cut, then the next spot keeps the same angle
            60 => {
                next(61);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(Spot::Elbow);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Elbow);
                    crate::gizmo3d::rotate_basis(&mut w.cut_orient, [0.0, 0.0, 1.0], 30f32.to_radians());
                    st.apply_cut(w);
                });
            }
            61 => {
                next(99);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    if let Some((ok, msg)) = &w.badge {
                        eprintln!("ActionCraft page demo: {} {msg}", if *ok { "OK" } else { "FAILED" });
                    }
                    if let Some(c) = w.cuts.last() {
                        let (_, base, _) = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Wrist).unwrap_or(([0.0; 3], [0.0, -1.0, 0.0], 1.0));
                        let _ = base;
                        eprintln!("ActionCraft page demo: elbow cut axis {:?}", c.axis);
                    }
                    // pick the wrist: the 30° turn is held
                    w.cut_spot = Some(Spot::Wrist);
                    w.cut_offset = 0.0;
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Wrist);
                    if !w.hold_angle {
                        w.cut_orient = crate::gizmo3d::IDENTITY;
                    }
                    w.gizmo.mode = crate::gizmo3d::GMode::Rotate;
                });
            }
            1 if self.limbs.any_windows() && (spec == "gizmo" || spec == "arrange") => {
                next(50);
                self.limbs.current = Some(asm_index(Asm::LeftArm));
                self.tab = Tab::Work;
            }
            50 => {
                next(51);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(Spot::Elbow);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Elbow);
                    st.apply_cut(w);
                });
            }
            51 => {
                next(99);
                let arrange = spec == "arrange";
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    if arrange {
                        // the forearm picked and turned 20° about the elbow line, gizmo on Scale
                        w.mode = Mode::Arrange;
                        w.sel_part = w.model.parts.iter().position(|p| p.name.starts_with("Forearm"));
                        w.gizmo.mode = crate::gizmo3d::GMode::Rotate;
                        if let Some(c) = st.gizmo_target(w).map(|t| t.0) {
                            st.apply_gizmo(w, Delta::Rotate { axis: [1.0, 0.0, 0.0], angle: -20f32.to_radians(), center: c });
                            st.gizmo_released(w);
                        }
                        w.gizmo.mode = crate::gizmo3d::GMode::Scale;
                    } else {
                        // the Silurian elbow placed on the cut, turned 20° and sized 115 %, gizmo on Rotate
                        w.mode = Mode::Joints;
                        if let Some(c) = limbs::card("lib_elbow_block") {
                            st.select_card(w, c);
                        }
                        if let Some(p) = w.place.as_mut() {
                            crate::gizmo3d::rotate_basis(&mut p.orient, [0.0, 0.0, 1.0], 20f32.to_radians());
                            p.scale = 1.15;
                            p.user_sized = true;
                        }
                        st.refresh_win(w);
                        w.gizmo.mode = crate::gizmo3d::GMode::Rotate;
                    }
                });
            }
            1 if self.limbs.any_windows() && spec == "leg" => {
                next(40);
                self.limbs.current = Some(asm_index(Asm::LeftLeg));
                self.tab = Tab::Work;
            }
            // the leg: a tilted knee cut, then every Silurian joint in one click, then a tilted
            // ankle cut ring shown with its knobs
            40 => {
                next(41);
                self.limbs.with_win(Asm::LeftLeg, |st, w| {
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(Spot::Knee);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Knee);
                    w.cut_tilt = [0.0, 12.0];
                    st.apply_cut(w);
                });
            }
            41 => {
                next(42);
                self.limbs.with_win(Asm::LeftLeg, |st, w| {
                    w.mode = Mode::Joints;
                    let n = st.create_silurian_joints(w);
                    eprintln!("ActionCraft page demo: {n} Silurian joint(s) queued on the left leg");
                });
            }
            42 => {
                next(99);
                self.limbs.with_win(Asm::LeftLeg, |st, w| {
                    for r in &w.joints {
                        eprintln!("ActionCraft page demo: joint {} ({}) host {} recv {} tris {:?} hw {:?}", r.name, r.job.card, r.host, r.recv, r.tris, r.hardware);
                    }
                    if let Some((ok, msg)) = &w.badge {
                        eprintln!("ActionCraft page demo: {} {}", if *ok { "OK" } else { "FAILED" }, msg.chars().take(300).collect::<String>());
                    }
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(Spot::Ankle);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, Spot::Ankle);
                    w.cut_tilt = [14.0, -10.0];
                });
            }
            1 if self.limbs.any_windows() => {
                if spec == "choose" {
                    next(99);
                    self.tab = Tab::Limbs;
                } else {
                    next(2);
                    self.limbs.current = Some(asm_index(Asm::LeftArm));
                    self.tab = Tab::Work;
                }
            }
            2 | 3 => {
                let spot = if stage == 2 { Spot::Elbow } else { Spot::Wrist };
                next(stage + 1);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    w.mode = Mode::Cut;
                    w.cut_spot = Some(spot);
                    w.cut = limbs::auto_place(&w.model, &w.assign(), &st.seams, w.asm, spot);
                    st.apply_cut(w);
                });
            }
            4 | 5 => {
                let id = if stage == 4 { "sh_slotted_ball" } else { "lib_elbow_block" };
                next(stage + 1);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    w.mode = Mode::Joints;
                    if let Some(c) = limbs::card(id) {
                        st.select_card(w, c);
                    }
                    st.apply_joint_win(w);
                    if let Some((false, msg)) = &w.badge {
                        eprintln!("ActionCraft page demo: FAILED to start {id}: {msg}");
                    }
                });
            }
            6 => {
                next(7);
                self.limbs.with_win(Asm::LeftArm, |st, w| {
                    for r in &w.joints {
                        eprintln!("ActionCraft page demo: joint {} host {} recv {} tris {:?} hw {:?}", r.name, r.host, r.recv, r.tris, r.hardware);
                    }
                    if let Some((ok, msg)) = &w.badge {
                        eprintln!("ActionCraft page demo: {} {msg}", if *ok { "OK" } else { "FAILED" });
                    }
                    if let Some(c) = limbs::card("lib_wrist_peg") {
                        st.select_card(w, c);
                    }
                });
                if spec == "arm" {
                    next(99);
                }
            }
            7 => {
                next(8);
                // Complete: back to the parts, then on to Combine & Test with everything added
                self.limbs.done[asm_index(Asm::LeftArm)] = true;
                self.limbs.attached = [true; 5];
                self.limbs.stance = 1;
                self.limbs.rebuild_combine();
                self.limbs.combine_framed = false;
                self.limbs.start_assembly_check();
                self.tab = if spec == "export" { Tab::Export } else { Tab::Combine };
            }
            8 => {
                next(99);
                if spec == "combine" {
                    self.limbs.start_test(1);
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
