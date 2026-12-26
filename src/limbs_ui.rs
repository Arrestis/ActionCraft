//! The limb-first pages (v0.24):
//!
//! * **4. Cut Whole Limbs** - Stage 1: five closed assemblies (core, two whole arms with hands, two
//!   whole legs with feet), cut only at the shoulder and hip sockets; the head is never touched.
//! * **5. Part pages** - one page per assembly with an isolated 3D view, the Large Visual Joint
//!   Picker (big cards with cached preview pictures), movement-clearance sliders with a live ghost
//!   cutter, smooth mouse placement (only a 4x4 transform moves while dragging; no Boolean, slicing
//!   or BVH rebuild until **Apply Boolean Cut**) and a verified commit.
//! * **6. Combine with Torso** - attach / detach the limbs one at a time, fit readout, Export All STLs.

use crate::app::*;
use crate::limbs::{self, Asm, Card, Clear, Frame, Ghost, JointJob, JointRec, Spot};
use crate::mesh::*;
use crate::render::View;
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::Instant;

/// Thumbnail size in pixels (drawn at half size so it stays crisp on high-DPI screens).
const THUMB_PX: usize = 280;
const CARD_IMG: f32 = 140.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    Free,
    X,
    Y,
    Z,
}

/// The joint being placed.
pub struct Placement {
    pub asm: Asm,
    pub card: &'static str,
    /// where it is drawn (eases towards `target`)
    pub pivot: V3,
    /// where the click / drag wants it
    pub target: V3,
    /// parent -> child
    pub axis: V3,
    /// pitch / yaw / roll (degrees)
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

pub struct LimbState {
    pub assign: HashMap<String, Asm>,
    pub seams: Vec<limbs::Seam>,
    pub stage1_note: Option<String>,
    pub sel_card: [Option<&'static str>; 5],
    pub place: Option<Placement>,
    pub clear: Clear,
    pub drag: Option<Drag>,
    pub smoothing: bool,
    pub ghost: Option<Ghost>,
    pub records: Vec<JointRec>,
    pub attached: [bool; 4],
    pub badge: Option<(bool, String)>,
    pub bvh: Option<(u64, limbs::Bvh)>,
    pub hover: Option<V3>,
    pub hits: Vec<(f32, usize)>,
    pub last_pointer: Option<Pos2>,
    pub thumbs: HashMap<&'static str, egui::TextureHandle>,
    pub job: Option<(Receiver<Result<limbs::ApplyOut, String>>, Instant, String)>,
    pub stage_job: Option<(Receiver<Result<limbs::Stage1Out, String>>, Instant)>,
    pub last_tab: Option<Tab>,
    pub sym_joints: bool,
    pub auto_shrink: bool,
    order: Vec<(f32, u32)>,
    proj: Vec<Option<(Pos2, f32)>>,
    pub hot: Option<Handle>,
    last_frame: Option<Instant>,
    pub queue: Vec<JointJob>,
    was_stroke: bool,
    pub fps: f32,
}

impl Default for LimbState {
    fn default() -> Self {
        Self {
            assign: HashMap::new(),
            seams: Vec::new(),
            stage1_note: None,
            sel_card: [None; 5],
            place: None,
            clear: Clear::default(),
            drag: None,
            smoothing: true,
            ghost: None,
            records: Vec::new(),
            attached: [false; 4],
            badge: None,
            bvh: None,
            hover: None,
            hits: Vec::new(),
            last_pointer: None,
            thumbs: HashMap::new(),
            job: None,
            stage_job: None,
            last_tab: None,
            sym_joints: true,
            auto_shrink: true,
            order: Vec::new(),
            proj: Vec::new(),
            hot: None,
            last_frame: None,
            queue: Vec::new(),
            was_stroke: false,
            fps: 0.0,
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

impl App {
    // ------------------------------------------------------------------ every frame

    /// Polls the background jobs, keeps the page isolation in step with the tab, eases the placed
    /// joint towards its target, and only asks for more frames while something is moving.
    pub fn limbs_frame(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self.limbs.last_frame.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(1e-4, 0.25);
        self.limbs.last_frame = Some(now);
        self.limbs.fps = self.limbs.fps * 0.9 + 0.1 / dt;
        self.poll_stage1();
        self.poll_limb_job();
        if self.limbs.job.is_none() {
            if let Some(next) = (!self.limbs.queue.is_empty()).then(|| self.limbs.queue.remove(0)) {
                self.start_limb_job(next);
            }
        }
        if self.limbs.last_tab != Some(self.tab) {
            let prev = self.limbs.last_tab;
            self.limbs.last_tab = Some(self.tab);
            self.limbs_enter(prev);
        }
        // a finished sculpt stroke changed the surface: the hover tree is rebuilt on the next use
        if self.limbs.was_stroke && !self.stroke {
            self.limbs.bvh = None;
        }
        self.limbs.was_stroke = self.stroke;
        // ease the drawn joint towards where it is wanted (exponential, frame-rate independent)
        let mut moving = self.limbs.drag.is_some() || self.limbs.job.is_some() || self.limbs.stage_job.is_some();
        if let Some(p) = self.limbs.place.as_mut() {
            let d = sub(p.target, p.pivot);
            if length(d) > 0.004 {
                let k = if self.limbs.smoothing { 1.0 - (-dt * 26.0).exp() } else { 1.0 };
                p.pivot = add(p.pivot, scale(d, k));
                moving = true;
            } else {
                p.pivot = p.target;
            }
        }
        if moving {
            ctx.request_repaint();
        }
        self.limb_demo_step();
    }

    /// Check hook `ACTIONCRAFT_LIMB_DEMO=<core|larm|rarm|lleg|rleg>[:card][:apply]`: cut the loaded
    /// figure into the five assemblies, open that part's page, auto-place the card (and optionally
    /// press Apply Boolean Cut), so a scripted screenshot shows the real page.
    fn limb_demo_step(&mut self) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static STAGE: AtomicU8 = AtomicU8::new(0);
        let Ok(spec) = std::env::var("ACTIONCRAFT_LIMB_DEMO") else { return };
        if self.model.is_none() || self.limbs.stage_job.is_some() || self.limbs.job.is_some() || self.startup_check_pending {
            return;
        }
        let mut it = spec.split(':');
        let a = match it.next().unwrap_or("larm") {
            "core" => Asm::Core,
            "rarm" => Asm::RightArm,
            "lleg" => Asm::LeftLeg,
            "rleg" => Asm::RightLeg,
            "limbs" => {
                if STAGE.swap(1, Ordering::SeqCst) == 0 {
                    self.tab = Tab::Limbs;
                    self.run_stage1();
                }
                return;
            }
            "combine" => {
                match STAGE.load(Ordering::SeqCst) {
                    0 => {
                        STAGE.store(1, Ordering::SeqCst);
                        self.run_stage1();
                    }
                    1 if !self.limbs.assign.is_empty() => {
                        STAGE.store(2, Ordering::SeqCst);
                        self.limbs.attached = [true, false, true, false];
                        self.tab = Tab::Combine;
                    }
                    _ => {}
                }
                return;
            }
            _ => Asm::LeftArm,
        };
        let card = it.next().filter(|c| !c.is_empty() && *c != "apply").and_then(limbs::card);
        let apply = spec.ends_with(":apply");
        match STAGE.load(Ordering::SeqCst) {
            0 => {
                STAGE.store(1, Ordering::SeqCst);
                self.run_stage1();
            }
            1 if !self.limbs.assign.is_empty() => {
                STAGE.store(2, Ordering::SeqCst);
                self.tab = Tab::Part(a);
            }
            2 if self.limbs.last_tab == Some(Tab::Part(a)) => {
                STAGE.store(3, Ordering::SeqCst);
                if let Some(c) = card {
                    self.select_card(a, c);
                }
                self.auto_place_card(a);
            }
            3 if apply => {
                STAGE.store(4, Ordering::SeqCst);
                self.apply_placement();
            }
            4 if apply => {
                STAGE.store(5, Ordering::SeqCst);
                if let Some((ok, msg)) = &self.limbs.badge {
                    eprintln!("ActionCraft limb demo: {} {msg}", if *ok { "OK" } else { "FAILED" });
                }
                // show the next joint ready on the same page
                self.auto_place_card(a);
            }
            _ => {}
        }
    }

    /// Show only what the page is about (its isolated view), and frame the camera on it.
    fn limbs_enter(&mut self, prev: Option<Tab>) {
        let was_limb_page = matches!(prev, Some(Tab::Part(_)) | Some(Tab::Combine));
        self.limbs.drag = None;
        self.limbs.hover = None;
        match self.tab {
            Tab::Part(a) => {
                if self.limbs.assign.is_empty() {
                    return;
                }
                if self.limbs.place.as_ref().map(|p| p.asm != a).unwrap_or(false) {
                    self.limbs.place = None;
                }
                if self.limbs.sel_card[asm_index(a)].is_none() {
                    let first = limbs::spots_for(a).iter().find_map(|s| limbs::cards_for(*s).find(|c| c.default)).map(|c| c.id);
                    self.limbs.sel_card[asm_index(a)] = first;
                    if let Some(c) = first.and_then(limbs::card) {
                        self.limbs.clear.radial = c.radial;
                    }
                }
                self.isolate(Some(a));
                self.frame_visible();
            }
            Tab::Combine => {
                self.isolate(None);
                self.frame_visible();
            }
            _ => {
                if was_limb_page {
                    if let Some(m) = self.model.as_mut() {
                        m.parts.iter_mut().for_each(|p| p.visible = true);
                    }
                }
            }
        }
        self.limbs.bvh = None;
    }

    /// Part page: only that assembly's pieces (and its hardware). Combine (None): the core plus the
    /// attached limbs.
    fn isolate(&mut self, page: Option<Asm>) {
        let assign = &self.limbs.assign;
        let attached = self.limbs.attached;
        let Some(m) = self.model.as_mut() else { return };
        for p in m.parts.iter_mut() {
            let a = assign.get(&p.name).copied();
            p.visible = match page {
                Some(pa) => a == Some(pa),
                None => match a {
                    Some(Asm::Core) | None => true,
                    Some(l) => l.limb_index().map(|k| attached[k]).unwrap_or(true),
                },
            };
        }
        // posing and explode would move the parts away from where the joint is placed
        self.explode = 0.0;
        for p in m.parts.iter_mut() {
            p.pose = [0.0; 3];
        }
        self.limbs.bvh = None;
    }

    fn frame_visible(&mut self) {
        let Some(m) = &self.model else { return };
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in m.parts.iter().filter(|p| p.visible) {
            let (a, b) = p.bounds();
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        if lo[0] <= hi[0] {
            self.cam_goal = Some((scale(add(lo, hi), 0.5), (length(sub(hi, lo)) * 1.5).clamp(40.0, 400.0)));
        }
    }

    /// After any committed change: new GPU buffers (fingerprints are re-read), a fresh hover tree,
    /// the watertight report and a repaint right away.
    fn limbs_committed(&mut self) {
        #[cfg(feature = "wgpu")]
        crate::gpu_view::invalidate();
        self.limbs.bvh = None;
        self.manifold = self.model.as_ref().map(|m| m.manifold_report());
        self.egui_ctx.request_repaint();
    }

    // ------------------------------------------------------------------ Stage 1

    pub fn run_stage1(&mut self) {
        let Some(model) = self.model.clone() else {
            self.warn("Load a figure first (Import, or + New → Test Figure).");
            return;
        };
        // the scanner's shoulder points, when it found both
        let sh = |side: i8| self.suggestions.iter().find(|s| s.region == crate::anatomy::Region::Shoulder && s.side == side).map(|s| (s.point, normalize(s.normal)));
        let shoulders = match (sh(1), sh(-1)) {
            (Some(l), Some(r)) if model.parts.len() == 1 => Some([l, r]),
            _ => None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(limbs::stage1(&model, shoulders));
        });
        self.limbs.stage_job = Some((rx, Instant::now()));
        self.info("✂ Cutting the figure into 5 whole assemblies…");
    }

    fn poll_stage1(&mut self) {
        let Some((rx, t)) = &self.limbs.stage_job else { return };
        let Ok(res) = rx.try_recv() else { return };
        let secs = t.elapsed().as_secs_f32();
        self.limbs.stage_job = None;
        match res {
            Ok(out) => {
                self.push_undo();
                let n = out.model.parts.len();
                self.model = Some(out.model);
                self.limbs.assign = out.assign;
                self.limbs.seams = out.seams;
                self.limbs.records.clear();
                self.limbs.place = None;
                self.limbs.attached = [false; 4];
                self.selected = None;
                self.suggestions.clear();
                let msg = format!("✔ 5 whole assemblies in {secs:.1} s ({n} pieces, all watertight): {}", out.note);
                self.limbs.stage1_note = Some(msg.clone());
                self.limbs.badge = Some((true, msg.clone()));
                self.limbs_committed();
                self.good(msg);
            }
            Err(e) => {
                self.limbs.badge = Some((false, e.clone()));
                self.warn(format!("Cut Whole Limbs: {e}"));
            }
        }
    }

    fn asm_stats(&self, a: Asm) -> (usize, usize, bool) {
        let Some(m) = &self.model else { return (0, 0, false) };
        let parts: Vec<&Part> = m.parts.iter().filter(|p| self.limbs.assign.get(&p.name) == Some(&a)).collect();
        let tris = parts.iter().map(|p| p.tris.len()).sum();
        let wt = !parts.is_empty() && parts.iter().all(|p| Model { name: String::new(), parts: vec![(*p).clone()] }.manifold_report().is_watertight());
        (parts.len(), tris, wt)
    }

    pub fn tab_limbs(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "4 · Cut Whole Limbs");
        ui.label(RichText::new("First separate the figure into five closed, whole assemblies. Each one then gets its own page where its joints are placed one by one.").size(12.5).color(Color32::from_gray(190)));
        ui.add_space(4.0);
        for a in Asm::ALL {
            ui.label(RichText::new(format!("• {}  — {}", a.piece(), a.what())).size(12.0));
        }
        ui.label(RichText::new("Cuts are made only at the shoulder and hip sockets. Hands stay on the arms, feet on the legs, and the head is never cut or changed (Head Protection Lock).").size(11.5).color(Color32::from_gray(160)));
        ui.add_space(6.0);
        let busy = self.limbs.stage_job.is_some();
        let can = self.model.is_some() && !busy;
        let label = if busy { "⏳ Cutting…" } else { "✂  Cut Whole Limbs" };
        if ui.add_enabled(can, egui::Button::new(RichText::new(label).size(17.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(196, 70, 60)).min_size(Vec2::new(ui.available_width(), 42.0))).clicked() {
            self.run_stage1();
        }
        if self.limbs.assign.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("Nothing separated yet.").color(Color32::from_gray(150)));
            return;
        }
        ui.add_space(8.0);
        crate::ui::section(ui, "The five assemblies");
        let mut open = None;
        egui::Grid::new("asm_grid").num_columns(3).striped(true).spacing([8.0, 6.0]).show(ui, |ui| {
            for a in Asm::ALL {
                let (n, tris, wt) = self.asm_stats(a);
                ui.label(RichText::new(a.piece()).strong());
                let (c, t) = if wt { (OK, format!("✔ {n} piece(s) · {} tris", fmt_tris(tris))) } else { (WARN, format!("⚠ {n} piece(s) · {} tris", fmt_tris(tris))) };
                ui.label(RichText::new(t).size(11.5).color(c));
                if ui.small_button("Open page ›").clicked() {
                    open = Some(a);
                }
                ui.end_row();
            }
        });
        if let Some(a) = open {
            self.tab = Tab::Part(a);
        }
        if let Some(n) = &self.limbs.stage1_note {
            ui.add_space(4.0);
            ui.label(RichText::new(n).size(11.5).color(Color32::from_gray(170)));
        }
        ui.add_space(6.0);
        if ui.button("Next: Torso / Head / Hips page ›").clicked() {
            self.tab = Tab::Part(Asm::Core);
        }
    }
}

impl App {
    // ------------------------------------------------------------------ part pages

    fn current_card(&self, a: Asm) -> Option<&'static Card> {
        self.limbs.sel_card[asm_index(a)].and_then(limbs::card)
    }

    fn select_card(&mut self, a: Asm, c: &'static Card) {
        self.limbs.sel_card[asm_index(a)] = Some(c.id);
        self.limbs.clear.radial = c.radial;
        let keep = self.limbs.place.as_ref().map(|p| p.asm == a && limbs::card(p.card).map(|o| o.spot) == Some(c.spot)).unwrap_or(false);
        if keep {
            if let Some(p) = self.limbs.place.as_mut() {
                p.card = c.id;
            }
            self.refresh_placement();
        } else {
            self.limbs.place = None;
            self.limbs.ghost = None;
        }
    }

    /// Put the selected card where it belongs by default on this assembly.
    pub fn auto_place_card(&mut self, a: Asm) {
        let Some(c) = self.current_card(a) else { return };
        let Some(m) = &self.model else { return };
        match limbs::auto_place(m, &self.limbs.assign, &self.limbs.seams, a, c.spot) {
            Some((pivot, axis, r)) => {
                let glide = self.limbs.place.as_ref().filter(|p| p.asm == a).map(|p| p.pivot);
                self.limbs.place = Some(Placement { asm: a, card: c.id, pivot: glide.unwrap_or(pivot), target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None });
                self.refresh_placement();
                self.limbs.badge = None;
            }
            None => self.limbs.badge = Some((false, format!("Couldn't find the {} on {} - click on the model to place it.", c.spot.label(), a.label()))),
        }
    }

    fn frame_of(&self, p: &Placement) -> Option<(Frame, &'static Card)> {
        let c = limbs::card(p.card)?;
        Some((Frame::new(p.pivot, p.axis, c.host_child, c.spot.hinge_hint(), p.rot), c))
    }

    fn cap(&self) -> (f32, f32) {
        let s = self.settings();
        (s.counterbore_mm * 0.5, s.seal_mm)
    }

    /// Ghost up to date for the placement (rebuilt only when the card, size or clearances change -
    /// a drag only moves its transform).
    fn ensure_ghost(&mut self) -> bool {
        let Some(p) = &self.limbs.place else { return false };
        let Some((f, c)) = self.frame_of(p) else { return false };
        let r = limbs::joint_r(p.section_r, p.scale);
        let bend = limbs::bend_sign(&f, c.spot);
        let key = limbs::ghost_key(c, r, &self.limbs.clear, bend);
        if self.limbs.ghost.as_ref().map(|g| g.key) == Some(key) {
            return false;
        }
        self.limbs.ghost = Some(limbs::build_ghost(c, r, &self.limbs.clear, bend, self.cap()));
        true
    }

    /// After a click, a drag release or a slider change: re-measure the section (Auto-Size), rebuild
    /// the ghost if needed and check the walls (shrinking the joint if the guard is on).
    fn refresh_placement(&mut self) {
        // the model is lent out while the ghost (which needs `&mut self`) is rebuilt
        let Some(model) = self.model.take() else { return };
        self.refresh_with(&model);
        self.model = Some(model);
    }

    fn refresh_with(&mut self, m: &Model) {
        let Some(p) = &self.limbs.place else { return };
        let (asm, target, axis, auto) = (p.asm, p.target, p.axis, p.auto_size);
        let c = limbs::card(p.card);
        let parts: Vec<&Part> = m.parts.iter().filter(|q| {
            let a = self.limbs.assign.get(&q.name).copied();
            !q.name.starts_with("HW ") && (a == Some(asm) || (c.map(|c| c.spot.on_seam() || c.spot == Spot::Neck).unwrap_or(false) && a == Some(Asm::Core)))
        }).collect();
        let own: Vec<&Part> = parts.iter().copied().filter(|q| self.limbs.assign.get(&q.name) == Some(&asm)).collect();
        if auto {
            let probe = add(target, scale(normalize(axis), 0.6));
            if let Some((_, r, _)) = limbs::section(&own, probe, axis, 25.0) {
                if let Some(p) = self.limbs.place.as_mut() {
                    p.section_r = r;
                }
            }
        }
        for _ in 0..9 {
            self.ensure_ghost();
            let (Some(p), Some(g)) = (&self.limbs.place, &self.limbs.ghost) else { return };
            let Some((mut f, _)) = self.frame_of(p) else { return };
            f.o = p.target;
            let w = limbs::wall_left(&parts, &f, g);
            if let Some(p) = self.limbs.place.as_mut() {
                p.wall = w;
            }
            let shrink = self.limbs.auto_shrink && w.map(|w| w < limbs::MIN_WALL).unwrap_or(false);
            match self.limbs.place.as_mut() {
                Some(p) if shrink && p.scale > 0.45 => p.scale *= 0.92,
                _ => break,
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
        let img = render_thumb(&g);
        let t = ctx.load_texture(format!("joint-card-{}", c.id), img, egui::TextureOptions::LINEAR);
        let id = t.id();
        self.limbs.thumbs.insert(c.id, t);
        Some(id)
    }

    /// One big card: picture, title, badge, one-line summary, and the Ready to Place mark.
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

    pub fn tab_part(&mut self, ui: &mut egui::Ui, a: Asm) {
        crate::ui::section(ui, &format!("5 · {}", a.label()));
        if self.limbs.assign.is_empty() {
            ui.label("Separate the figure first: step 4, Cut Whole Limbs.");
            if ui.button("✂ Go to Cut Whole Limbs").clicked() {
                self.tab = Tab::Limbs;
            }
            return;
        }
        let (n, tris, wt) = self.asm_stats(a);
        ui.label(RichText::new(format!("Isolated view: {n} piece(s) · {} tris · {}", fmt_tris(tris), if wt { "all watertight ✔" } else { "⚠ not all watertight" })).size(12.0).color(if wt { OK } else { WARN }));
        ui.label(RichText::new(format!("Fixed resin tolerances: {}", self.profile_summary())).size(11.0).color(Color32::from_gray(150)));
        ui.add_space(4.0);
        if a == Asm::Core {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Sockets for the limbs:").size(11.5));
                for (l, label) in [(Asm::LeftArm, "L shoulder"), (Asm::RightArm, "R shoulder"), (Asm::LeftLeg, "L hip"), (Asm::RightLeg, "R hip")] {
                    if ui.small_button(format!("{label} ›")).on_hover_text("Shoulder and hip sockets join a limb to this core: they are placed from the limb's page (the socket is cut into this core)").clicked() {
                        self.tab = Tab::Part(l);
                        if let Some(c) = limbs::cards_for(if l.is_arm() { Spot::Shoulder } else { Spot::Hip }).find(|c| c.default) {
                            self.limbs.sel_card[asm_index(l)] = Some(c.id);
                        }
                    }
                }
            });
        }
        // ---- the Large Visual Joint Picker
        let selected = self.limbs.sel_card[asm_index(a)];
        let mut budget = 1u32;
        let mut picked = None;
        let cols = (((ui.available_width() + 8.0) / (CARD_IMG + 22.0)).floor() as usize).max(1);
        for spot in limbs::spots_for(a) {
            ui.add_space(6.0);
            ui.label(RichText::new(spot.label()).strong().size(14.0).color(ACCENT));
            let cards: Vec<&'static Card> = limbs::cards_for(*spot).collect();
            for row in cards.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for c in row {
                        if self.card_ui(ui, c, selected == Some(c.id), &mut budget) {
                            picked = Some(*c);
                        }
                    }
                });
            }
        }
        if let Some(c) = picked {
            self.select_card(a, c);
        }
        ui.add_space(8.0);
        let Some(card) = self.current_card(a) else { return };
        crate::ui::section(ui, &format!("Place: {}", card.title));
        ui.horizontal_wrapped(|ui| {
            if ui.button("📍 Auto-place").on_hover_text("Put it where this joint normally goes on this part").clicked() {
                self.auto_place_card(a);
            }
            ui.label(RichText::new("or click the part in the 3D view").size(11.5).color(Color32::from_gray(170)));
        });
        self.placement_controls(ui, a);
        self.clearance_controls(ui, card);
        ui.add_space(6.0);
        let ready = self.limbs.place.as_ref().map(|p| p.asm == a).unwrap_or(false) && self.limbs.job.is_none();
        let label = if self.limbs.job.is_some() { "⏳ Cutting…".to_string() } else { "✂  Apply Boolean Cut".to_string() };
        if ui.add_enabled(ready, egui::Button::new(RichText::new(label).size(17.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(46, 150, 80)).min_size(Vec2::new(ui.available_width(), 42.0))).clicked() {
            self.apply_placement();
        }
        ui.horizontal_wrapped(|ui| {
            let mine = self.limbs.records.iter().any(|r| r.job.asm == a);
            if ui.add_enabled(mine && self.limbs.job.is_none(), egui::Button::new("↶ Undo Last Cut")).clicked() {
                self.undo_last_cut();
            }
            if ui.add_enabled(self.limbs.place.is_some(), egui::Button::new("✖ Cancel placement")).clicked() {
                self.limbs.place = None;
                self.limbs.ghost = None;
            }
        });
        if let Some((ok, msg)) = &self.limbs.badge {
            let (c, bg) = if *ok { (OK, Color32::from_rgb(24, 46, 30)) } else { (BAD, Color32::from_rgb(60, 26, 24)) };
            egui::Frame::new().fill(bg).stroke(Stroke::new(1.0_f32, c)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                ui.label(RichText::new(if *ok { format!("✔ {msg}") } else { format!("⚠ {msg}") }).size(12.0).color(c));
            });
        }
        // ---- mirror
        if let Some(src) = a.mirror().filter(|_| a.side() < 0.0) {
            ui.add_space(6.0);
            let sym = self.body_sym || self.limbs.sym_joints;
            ui.checkbox(&mut self.limbs.sym_joints, "Body Symmetry (Exclude Head) for joints");
            let n = self.limbs.records.iter().filter(|r| r.job.asm == src).count();
            if ui.add_enabled(sym && n > 0 && self.limbs.job.is_none(), egui::Button::new(format!("⇆ Mirror Joints from {} ({n})", src.label()))).on_hover_text("Copies every joint built on the other side onto this side, mirrored, and cuts them one after another").clicked() {
                self.mirror_joints(src);
            }
        }
        // ---- joints on this part
        let mine: Vec<&JointRec> = self.limbs.records.iter().filter(|r| r.job.asm == a).collect();
        if !mine.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Joints cut on this part ({})", mine.len())).strong());
            for r in mine {
                let title = limbs::card(r.job.card).map(|c| c.title).unwrap_or("?");
                let hw = if r.hardware.is_empty() { String::new() } else { format!(" · + {}", r.hardware.join(", ")) };
                ui.label(RichText::new(format!("✔ {} · {title} · {} {}→{} / {} {}→{} tris{hw}", r.name, r.host, r.tris[0].0, r.tris[0].1, r.recv, r.tris[1].0, r.tris[1].1)).size(11.0).color(Color32::from_gray(185)));
            }
        }
        // ---- core extras
        if a == Asm::Core {
            ui.add_space(6.0);
            if ui.button("🥚 Split torso clamshell (Torso_Front / Torso_Back)").on_hover_text("Splits the torso front to back into two closed halves. Needs the head to be its own piece (Head Protection Lock).").clicked() {
                self.split_clamshell();
            }
            egui::CollapsingHeader::new(RichText::new("🔎 Model Scanner (head lock, neck in collar, hair relief)").strong()).id_salt("limb_neck_scan").default_open(false).show(ui, |ui| self.neck_scan_ui(ui));
        }
        // ---- direct sculpting on this isolated part
        egui::CollapsingHeader::new(RichText::new("🖌 Direct Sculpting (this part only)").strong()).id_salt("limb_sculpt").default_open(false).show(ui, |ui| {
            ui.checkbox(&mut self.brush_on, "Brush on (drag on the part to sculpt; joints can't be placed while it is on)");
            egui::ComboBox::from_id_salt("limb_brush").selected_text(self.brush.label()).show_ui(ui, |ui| {
                for b in [Brush::Smooth, Brush::PushPull, Brush::Flatten, Brush::Crease, Brush::Grab] {
                    ui.selectable_value(&mut self.brush, b, b.label());
                }
            });
            ui.add(egui::Slider::new(&mut self.radius, 0.5..=20.0).text("radius (mm)"));
            ui.add(egui::Slider::new(&mut self.strength, 0.01..=1.0).text("strength"));
            ui.checkbox(&mut self.invert, "Invert");
        });
    }

    fn placement_controls(&mut self, ui: &mut egui::Ui, a: Asm) {
        let Some(p) = self.limbs.place.as_mut().filter(|p| p.asm == a) else {
            ui.label(RichText::new("Not placed yet.").size(11.5).color(Color32::from_gray(150)));
            return;
        };
        let before = (p.target, p.rot, p.scale, p.auto_size);
        egui::Grid::new("limb_place_grid").num_columns(2).spacing([6.0, 3.0]).show(ui, |ui| {
            ui.label("Move X / Y / Z");
            ui.horizontal(|ui| {
                for k in 0..3 {
                    ui.add(egui::DragValue::new(&mut p.target[k]).speed(0.05).max_decimals(2).suffix(" mm"));
                }
            });
            ui.end_row();
            ui.label("Pitch / Yaw / Roll");
            ui.horizontal(|ui| {
                for k in 0..3 {
                    ui.add(egui::DragValue::new(&mut p.rot[k]).speed(0.5).range(-90.0..=90.0).suffix("°"));
                }
            });
            ui.end_row();
            ui.label("Size");
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut p.scale, 0.4..=1.6).fixed_decimals(2).text("×"));
            });
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.auto_size, "Auto-Size from Mesh");
            ui.label(RichText::new(format!("section ⌀ {:.1} mm", p.section_r * 2.0)).size(11.0).color(Color32::from_gray(160)));
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.limbs.smoothing, "Smooth motion");
            ui.label(RichText::new("Drag the ghost or an X/Y/Z arrow · hold Shift for fine 0.1× moves").size(11.0).color(Color32::from_gray(160)));
        });
        let wall = p.wall;
        let changed = before != (p.target, p.rot, p.scale, p.auto_size);
        if changed {
            if before.0 != p.target && !self.limbs.smoothing {
                p.pivot = p.target;
            }
        }
        match wall {
            Some(w) if w < limbs::MIN_WALL => {
                ui.label(RichText::new(format!("⚠ Thinnest wall {w:.2} mm — below the {:.1} mm guard. Make it smaller or move it inwards.", limbs::MIN_WALL)).size(12.0).color(BAD));
            }
            Some(w) => {
                ui.label(RichText::new(format!("✔ Thinnest wall {w:.2} mm (guard {:.1} mm)", limbs::MIN_WALL)).size(12.0).color(OK));
            }
            None => {}
        }
        if changed {
            self.refresh_placement();
        }
    }

    fn clearance_controls(&mut self, ui: &mut egui::Ui, card: &'static Card) {
        let before = self.limbs.clear;
        egui::CollapsingHeader::new(RichText::new("Movement clearance").strong()).id_salt("limb_clear").default_open(true).show(ui, |ui| {
            let c = &mut self.limbs.clear;
            ui.add(egui::Slider::new(&mut c.radial, 0.05..=0.40).step_by(0.01).fixed_decimals(2).text("radial / socket (mm)")).on_hover_text("Gap round pegs, discs, balls and collars. Defaults: 0.10 hinge discs & swivel pegs, 0.15 balls & collars.");
            ui.add(egui::Slider::new(&mut c.axial, 0.05..=0.35).step_by(0.01).fixed_decimals(2).text("axial cheek, per wall (mm)")).on_hover_text("Gap each side of a clevis tongue (0.10 per cheek = 0.20 slot)");
            ui.add(egui::Slider::new(&mut c.pin, 0.04..=0.25).step_by(0.01).fixed_decimals(2).text("centre pin clearance (mm)"));
            ui.horizontal(|ui| {
                ui.label("Pin ⌀");
                for d in [1.5f32, 1.2, 1.0] {
                    if ui.selectable_label((c.pin_d - d).abs() < 0.01, format!("{d:.2} mm")).clicked() {
                        c.pin_d = d;
                    }
                }
            });
            ui.add(egui::Slider::new(&mut c.relief_deg, 30.0..=65.0).step_by(1.0).fixed_decimals(0).text("swing relief bevel (°)"));
            ui.add(egui::Slider::new(&mut c.setback, 0.05..=0.15).step_by(0.01).fixed_decimals(2).text("disc contour setback (mm)"));
            if card.fam == limbs::Fam::Knee3 {
                ui.checkbox(&mut c.caps, "Pin caps (seal recesses on the cheeks)");
            }
            ui.checkbox(&mut self.limbs.auto_shrink, format!("Wall guard: shrink the joint if a wall drops below {:.1} mm", limbs::MIN_WALL));
            if ui.small_button(format!("Reset to defaults (radial {:.2})", card.radial)).clicked() {
                *c = Clear { radial: card.radial, ..Clear::default() };
            }
        });
        if self.limbs.clear != before {
            self.refresh_placement();
        }
    }

    fn job_from(&self, p: &Placement) -> Option<JointJob> {
        let m = self.model.as_ref()?;
        Some(JointJob { asm: p.asm, card: p.card, pivot: p.target, axis: p.axis, rot: p.rot, r: limbs::joint_r(p.section_r, p.scale), clear: self.limbs.clear, cap: self.cap(), chin_y: limbs::chin_y(m) })
    }

    pub fn apply_placement(&mut self) {
        let Some(job) = self.limbs.place.as_ref().and_then(|p| self.job_from(p)) else { return };
        if self.limbs.place.as_ref().and_then(|p| p.wall).map(|w| w < 0.0).unwrap_or(false) {
            self.limbs.badge = Some((false, "The cutter breaks through the skin here (negative wall). Move the joint inwards or make it smaller.".into()));
            return;
        }
        self.start_limb_job(job);
    }

    fn start_limb_job(&mut self, job: JointJob) {
        let Some(model) = self.model.clone() else { return };
        let assign = self.limbs.assign.clone();
        let name = format!("{}{}", limbs::card(job.card).map(|c| c.spot.label()).unwrap_or("joint"), job.asm.suffix());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = Instant::now();
            let out = limbs::apply_joint(&model, &assign, &job);
            crate::app::time_log("limb joint Boolean (background)", t);
            let _ = tx.send(out);
        });
        self.info(format!("✂ Cutting {name} (watertight Boolean)…"));
        self.limbs.job = Some((rx, Instant::now(), name));
    }

    fn poll_limb_job(&mut self) {
        let Some((rx, t, _)) = &self.limbs.job else { return };
        let Ok(res) = rx.try_recv() else { return };
        let secs = t.elapsed().as_secs_f32();
        self.limbs.job = None;
        match res {
            Ok(out) => {
                self.push_undo();
                self.model = Some(out.model);
                for (n, a) in out.assign {
                    self.limbs.assign.insert(n, a);
                }
                let page = out.rec.job.asm;
                self.limbs.records.push(out.rec);
                self.limbs.place = None;
                self.limbs.ghost = None;
                let msg = format!("{} ({secs:.1} s)", out.note);
                self.limbs.badge = Some((true, msg.clone()));
                if self.tab == Tab::Part(page) {
                    self.isolate(Some(page));
                } else if self.tab == Tab::Combine {
                    self.isolate(None);
                }
                self.limbs_committed();
                self.good(format!("Joint created: {msg}"));
            }
            Err(e) => {
                self.limbs.queue.clear();
                self.limbs.badge = Some((false, e.clone()));
                self.warn(format!("Joint NOT created: {e}"));
            }
        }
    }

    fn undo_last_cut(&mut self) {
        if self.limbs.records.pop().is_some() {
            self.do_undo();
            self.limbs.place = None;
            self.limbs.ghost = None;
            if let Tab::Part(a) = self.tab {
                self.isolate(Some(a));
            }
            self.limbs_committed();
            self.limbs.badge = Some((true, "Last cut undone (Ctrl+Y redoes it).".into()));
        }
    }

    fn mirror_joints(&mut self, src: Asm) {
        let Some(m) = &self.model else { return };
        let (lo, hi) = m.bounds();
        let mid = (lo[0] + hi[0]) * 0.5;
        let jobs: Vec<JointJob> = self.limbs.records.iter().filter(|r| r.job.asm == src).filter_map(|r| limbs::mirror_about(&r.job, mid)).collect();
        let n = jobs.len();
        self.limbs.queue.extend(jobs);
        self.limbs.badge = Some((true, format!("Mirroring {n} joint(s) from {}…", src.label())));
    }

    fn split_clamshell(&mut self) {
        let Some(m) = &self.model else { return };
        match limbs::clamshell(m, &self.limbs.assign) {
            Ok((new, assign, note)) => {
                self.push_undo();
                self.model = Some(new);
                for (n, a) in assign {
                    self.limbs.assign.insert(n, a);
                }
                self.isolate(Some(Asm::Core));
                self.limbs_committed();
                self.limbs.badge = Some((true, note.clone()));
                self.good(note);
            }
            Err(e) => {
                self.limbs.badge = Some((false, e.clone()));
                self.warn(e);
            }
        }
    }
}

impl App {
    // ------------------------------------------------------------------ viewport: smooth placement

    fn ensure_bvh(&mut self, a: Asm) {
        let Some(m) = &self.model else { return };
        // cheap key: which parts are shown and where their buffers live (a commit makes new buffers)
        let mut key = 0xcbf2_9ce4_8422_2325u64 ^ asm_index(a) as u64;
        for (i, p) in m.parts.iter().enumerate() {
            if p.visible {
                for v in [i, p.positions.as_ptr() as usize, p.positions.len(), p.tris.as_ptr() as usize, p.tris.len()] {
                    key = (key ^ v as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
        }
        if self.limbs.bvh.as_ref().map(|b| b.0) == Some(key) {
            return;
        }
        let xfs = crate::render::part_transforms(m, self.explode);
        let t = Instant::now();
        let b = limbs::Bvh::build(m, &xfs, |i| m.parts[i].visible);
        crate::app::time_log(&format!("limb page hover tree ({} tris)", b.len()), t);
        self.limbs.bvh = Some((key, b));
    }

    /// Screen length of the gizmo arrows in mm at the pivot's depth.
    fn limb_gizmo_len(view: &View, p: V3) -> f32 {
        let depth = dot(sub(p, view.eye), view.fwd).max(1.0);
        58.0 * depth / view.focal
    }

    fn handle_at(&self, view: &View, pos: Pos2) -> Option<Handle> {
        let p = self.limbs.place.as_ref()?;
        let (c, _) = view.project(p.pivot)?;
        let len = Self::limb_gizmo_len(view, p.pivot);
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
            // the ghost itself (a disc round the pivot) moves freely on the camera plane
            let r_px = (limbs::joint_r(p.section_r, p.scale) * view.focal / dot(sub(p.pivot, view.eye), view.fwd).max(1.0)).clamp(10.0, 60.0);
            if (pos - c).length() <= r_px {
                return Some(Handle::Free);
            }
        }
        best.map(|b| b.1)
    }

    /// Mouse on a part page. Returns true while the pointer belongs to the joint (hovering a handle,
    /// dragging, or a placing click) so the camera never fights the placement.
    pub fn limb_viewport_input(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect) -> bool {
        let Tab::Part(a) = self.tab else { return false };
        if self.brush_on || self.model.is_none() || self.limbs.assign.is_empty() {
            return false;
        }
        let view = self.cam.view(rect);
        let (shift, primary_down, press_origin) = ui.input(|i| (i.modifiers.shift, i.pointer.primary_down(), i.pointer.press_origin()));
        let pointer = resp.hover_pos().or(resp.interact_pointer_pos());
        if self.limbs.drag.is_none() {
            self.limbs.hot = pointer.and_then(|p| self.handle_at(&view, p));
        }
        let mut consumed = false;
        // ---- start a drag on a handle (anchored where the button went down)
        if self.limbs.drag.is_none() && resp.drag_started_by(egui::PointerButton::Primary) {
            if let (Some(h), Some(origin), Some(p)) = (press_origin.and_then(|o| self.handle_at(&view, o)), press_origin, self.limbs.place.as_ref()) {
                let (o, d) = view.ray(origin);
                let plane_n = scale(view.fwd, -1.0);
                let anchor = p.target;
                let (axis_dir, t0, offset) = match h {
                    Handle::Free => {
                        let hit = ray_plane(o, d, anchor, plane_n).unwrap_or(anchor);
                        ([0.0; 3], 0.0, sub(anchor, hit))
                    }
                    Handle::X | Handle::Y | Handle::Z => {
                        let u = match h {
                            Handle::X => [1.0, 0.0, 0.0],
                            Handle::Y => [0.0, 1.0, 0.0],
                            _ => [0.0, 0.0, 1.0],
                        };
                        (u, line_param(anchor, u, o, d).unwrap_or(0.0), [0.0; 3])
                    }
                };
                self.limbs.drag = Some(Drag { handle: h, plane_n, plane_p: anchor, offset, last_raw: anchor, pending: [0.0; 3], axis_dir, t0, start_target: anchor });
                self.limbs.hot = Some(h);
            }
        }
        // ---- continue / finish the drag: only the joint's transform moves
        if let Some(dr) = self.limbs.drag.as_mut() {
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
                            if let Some(p) = self.limbs.place.as_mut() {
                                p.target = add(p.target, dr.pending);
                            }
                            dr.pending = [0.0; 3];
                        }
                    }
                }
            } else {
                self.limbs.drag = None;
                self.refresh_placement();
            }
        }
        if self.limbs.hot.is_some() {
            consumed = true;
        }
        // ---- hover (once per frame, only when the pointer moved) and click-to-place
        let card = self.current_card(a);
        let moved = pointer != self.limbs.last_pointer;
        self.limbs.last_pointer = pointer;
        if card.is_some() && self.limbs.drag.is_none() && self.limbs.hot.is_none() {
            if let Some(pos) = pointer {
                if moved || resp.clicked() {
                    self.ensure_bvh(a);
                    let (o, d) = view.ray(pos);
                    let mut hits = std::mem::take(&mut self.limbs.hits);
                    if let Some((_, b)) = &self.limbs.bvh {
                        b.hits(o, d, &mut hits);
                    }
                    self.limbs.hover = hits.first().map(|h| add(o, scale(d, h.0)));
                    if resp.clicked() && !hits.is_empty() {
                        if let (Some(m), Some(c)) = (&self.model, card) {
                            if let Some((pivot, axis, r)) = limbs::snap_click(m, &self.limbs.assign, &self.limbs.seams, a, &hits, o, d) {
                                let (pivot, axis, r) = if c.spot.on_seam() {
                                    limbs::auto_place(m, &self.limbs.assign, &self.limbs.seams, a, c.spot).unwrap_or((pivot, axis, r))
                                } else {
                                    (pivot, axis, r)
                                };
                                match self.limbs.place.as_mut().filter(|p| p.asm == a) {
                                    Some(p) => {
                                        p.target = pivot;
                                        p.axis = axis;
                                        p.section_r = r;
                                        p.card = c.id;
                                    }
                                    None => {
                                        self.limbs.place = Some(Placement { asm: a, card: c.id, pivot, target: pivot, axis, rot: [0.0; 3], scale: 1.0, auto_size: true, section_r: r, wall: None });
                                    }
                                }
                                self.refresh_placement();
                                self.limbs.badge = None;
                                consumed = true;
                            }
                        }
                    }
                    self.limbs.hits = hits;
                }
            } else {
                self.limbs.hover = None;
            }
        }
        consumed
    }

    /// The ghost joint (solid accent hardware, translucent red / amber cutter outline), the hover
    /// marker and the X / Y / Z handles. Only the cached ghost is transformed and projected here.
    pub fn draw_limb_overlay(&mut self, painter: &egui::Painter, view: &View) {
        let Tab::Part(a) = self.tab else { return };
        if self.limbs.place.as_ref().map(|p| p.asm == a).unwrap_or(false) {
            self.ensure_ghost();
        }
        if let (Some(h), None) = (self.limbs.hover, self.limbs.place.as_ref().filter(|p| p.asm == a)) {
            if let (Some((s, _)), Some(c)) = (view.project(h), self.current_card(a)) {
                painter.circle_stroke(s, 7.0, Stroke::new(1.5_f32, ACCENT));
                painter.circle_filled(s, 2.0, ACCENT);
                painter.text(s + egui::vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, format!("click to place: {}", c.title), egui::FontId::proportional(11.5), Color32::from_gray(220));
            }
        }
        let Some(p) = self.limbs.place.as_ref().filter(|p| p.asm == a) else { return };
        let Some((f, card)) = self.frame_of(p) else { return };
        let Some(g) = self.limbs.ghost.as_ref() else { return };
        // ---- hardware: solid accent, painter-sorted, flat-lit
        let light = normalize(add(scale(view.fwd, -0.8), add(scale(view.up, 0.5), scale(view.right, -0.3))));
        self.limbs.proj.clear();
        self.limbs.order.clear();
        for (i, t) in g.male.iter().enumerate() {
            let w = [f.apply(t[0]), f.apply(t[1]), f.apply(t[2])];
            let pr = [view.project(w[0]), view.project(w[1]), view.project(w[2])];
            let depth = pr.iter().map(|q| q.map(|q| q.1).unwrap_or(0.0)).sum::<f32>();
            self.limbs.proj.extend(pr);
            self.limbs.order.push((depth, i as u32));
        }
        self.limbs.order.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut mesh = egui::Mesh::default();
        mesh.reserve_triangles(g.male.len());
        mesh.reserve_vertices(g.male.len() * 3);
        for &(_, i) in &self.limbs.order {
            let i = i as usize;
            let t = &g.male[i];
            let n = normalize(f.rot(cross(sub(t[1], t[0]), sub(t[2], t[0]))));
            if dot(n, view.fwd) > 0.15 {
                continue;
            }
            let (Some(a0), Some(a1), Some(a2)) = (self.limbs.proj[3 * i], self.limbs.proj[3 * i + 1], self.limbs.proj[3 * i + 2]) else { continue };
            let k = 0.35 + 0.65 * dot(n, light).max(0.0);
            let col = Color32::from_rgba_unmultiplied((ACCENT.r() as f32 * k) as u8, (ACCENT.g() as f32 * k) as u8, ((ACCENT.b() as f32 * k).min(255.0)) as u8, 240);
            let base = mesh.vertices.len() as u32;
            for q in [a0.0, a1.0, a2.0] {
                mesh.colored_vertex(q, col);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
        // ---- the Boolean cutter: translucent red / amber outline
        let wall_bad = p.wall.map(|w| w < limbs::MIN_WALL).unwrap_or(false);
        let cut_col = if wall_bad { Color32::from_rgba_unmultiplied(255, 70, 60, 190) } else { Color32::from_rgba_unmultiplied(255, 160, 60, 150) };
        for (e0, e1) in &g.cut_edges {
            if let (Some((s0, _)), Some((s1, _))) = (view.project(f.apply(*e0)), view.project(f.apply(*e1))) {
                painter.line_segment([s0, s1], Stroke::new(1.0_f32, cut_col));
            }
        }
        // ---- handles
        let Some((c, _)) = view.project(p.pivot) else { return };
        let len = Self::limb_gizmo_len(view, p.pivot);
        let hot = self.limbs.hot;
        for (h, dir, col) in [(Handle::X, [1.0, 0.0, 0.0], Color32::from_rgb(235, 80, 80)), (Handle::Y, [0.0, 1.0, 0.0], Color32::from_rgb(90, 210, 110)), (Handle::Z, [0.0, 0.0, 1.0], Color32::from_rgb(90, 140, 245))] {
            if let Some((e, _)) = view.project(add(p.pivot, scale(dir, len))) {
                let (w, colr) = if hot == Some(h) { (3.5_f32, Color32::WHITE) } else { (2.2_f32, col) };
                painter.line_segment([c, e], Stroke::new(w, colr));
                painter.circle_filled(e, if hot == Some(h) { 6.0 } else { 4.5 }, colr);
            }
        }
        let free_hot = hot == Some(Handle::Free);
        painter.circle_stroke(c, if free_hot { 9.0 } else { 7.0 }, Stroke::new(if free_hot { 2.5_f32 } else { 1.5_f32 }, Color32::WHITE));
        let wall = p.wall.map(|w| format!(" · wall {w:.2} mm{}", if w < limbs::MIN_WALL { " ⚠" } else { "" })).unwrap_or_default();
        painter.text(c + egui::vec2(14.0, 14.0), egui::Align2::LEFT_TOP, format!("{}{} · {}{wall}", card.spot.label(), a.suffix(), card.title), egui::FontId::proportional(11.5), if wall_bad { BAD } else { Color32::from_gray(230) });
        if self.limbs.drag.is_some() {
            painter.text(c + egui::vec2(14.0, 30.0), egui::Align2::LEFT_TOP, format!("{:.0} fps{}", self.limbs.fps, if painter.ctx().input(|i| i.modifiers.shift) { " · fine 0.1×" } else { "" }), egui::FontId::proportional(10.5), Color32::from_gray(170));
        }
    }

    // ------------------------------------------------------------------ Combine

    fn seam_rec(&self, a: Asm) -> Option<&JointRec> {
        self.limbs.records.iter().rev().find(|r| r.job.asm == a && limbs::card(r.job.card).map(|c| c.spot.on_seam()).unwrap_or(false))
    }

    pub fn tab_combine(&mut self, ui: &mut egui::Ui) {
        crate::ui::section(ui, "6 · Combine with Torso");
        if self.limbs.assign.is_empty() {
            ui.label("Separate the figure first: step 4, Cut Whole Limbs.");
            return;
        }
        ui.label(RichText::new("Attach the finished limbs to the torso one at a time. Detach any limb to keep working on it on its own page; nothing else is lost.").size(12.0).color(Color32::from_gray(185)));
        ui.add_space(6.0);
        let mut action: Option<(usize, u8)> = None;
        for (k, a) in Asm::LIMBS.iter().enumerate() {
            let attached = self.limbs.attached[k];
            let joints = self.limbs.records.iter().filter(|r| r.job.asm == *a).count();
            egui::Frame::new().fill(if attached { Color32::from_rgb(26, 44, 34) } else { Color32::from_rgb(33, 36, 44) }).corner_radius(8.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(a.label()).strong().size(14.0));
                    ui.label(RichText::new(if attached { "attached" } else { "detached" }).size(11.5).color(if attached { OK } else { Color32::from_gray(150) }));
                });
                let socket = if a.is_arm() { "Shoulder" } else { "Hip" };
                match self.seam_rec(*a) {
                    Some(r) => {
                        let c = r.job.clear;
                        let title = limbs::card(r.job.card).map(|c| c.title).unwrap_or("?");
                        ui.label(RichText::new(format!("{socket}: {title} · radial {:.2} mm · cheek {:.2} mm · pin +{:.2} mm · watertight ✔", c.radial, c.axial, c.pin)).size(11.0).color(OK));
                    }
                    None => {
                        ui.label(RichText::new(format!("{socket}: no socket joint yet — add it on the {} page", a.label())).size(11.0).color(WARN));
                    }
                }
                ui.label(RichText::new(format!("{joints} joint(s) cut on this limb")).size(11.0).color(Color32::from_gray(160)));
                ui.horizontal(|ui| {
                    if !attached {
                        if ui.button(format!("[ + ] Attach {}", a.label())).clicked() {
                            action = Some((k, 1));
                        }
                    } else if ui.button(format!("Detach {}", a.label())).clicked() {
                        action = Some((k, 0));
                    }
                    if ui.small_button("Edit on its page ›").clicked() {
                        action = Some((k, 2));
                    }
                });
            });
            ui.add_space(4.0);
        }
        if let Some((k, what)) = action {
            let a = Asm::LIMBS[k];
            match what {
                1 => {
                    self.limbs.attached[k] = true;
                    self.isolate(None);
                    let fit = self.seam_rec(a).map(|r| format!("fit: radial {:.2} mm, cheek {:.2} mm", r.job.clear.radial, r.job.clear.axial)).unwrap_or_else(|| "no socket joint yet".into());
                    self.good(format!("{} attached to the torso ({fit})", a.label()));
                }
                0 => {
                    self.limbs.attached[k] = false;
                    self.isolate(None);
                    self.info(format!("{} detached - its work is kept", a.label()));
                }
                _ => self.tab = Tab::Part(a),
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Attach all").clicked() {
                self.limbs.attached = [true; 4];
                self.isolate(None);
            }
            if ui.button("Detach all").clicked() {
                self.limbs.attached = [false; 4];
                self.isolate(None);
            }
        });
        ui.add_space(8.0);
        if ui.add(egui::Button::new(RichText::new("💾  Export All STLs").size(16.0).strong().color(Color32::WHITE)).fill(ACCENT).min_size(Vec2::new(ui.available_width(), 38.0))).on_hover_text("Every part as its own watertight STL (limbs, torso pieces, standalone hubs, knee blocks and pins), attached or not").clicked() {
            self.export_all_stls();
        }
    }

    pub fn export_all_stls(&mut self) {
        let Some(model) = self.model.clone() else { return };
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for all part STLs").pick_folder() else { return };
        let names: Vec<String> = model.parts.iter().map(|p| p.name.clone()).collect();
        let numbered = crate::steps_ui::numbered_names(&names);
        let (mut ok, mut open) = (0, Vec::new());
        for (i, p) in model.parts.iter().enumerate() {
            let file = dir.join(numbered.iter().find(|x| x.0 == i).map(|x| x.1.clone()).unwrap_or_else(|| format!("{i:02}_part.stl")));
            if !(Model { name: String::new(), parts: vec![p.clone()] }).manifold_report().is_watertight() {
                open.push(p.name.clone());
            }
            if save_stl(&[p], &file).is_ok() {
                ok += 1;
            }
        }
        if open.is_empty() {
            self.good(format!("Saved {ok} STLs to {} - every part watertight", dir.display()));
        } else {
            self.warn(format!("Saved {ok} STLs to {} - not watertight: {}", dir.display(), open.join(", ")));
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
