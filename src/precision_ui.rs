//! Direct viewport selection, Move / Rotate / Scale gizmos and the Precision Transform panel for
//! joints and cut planes. Everything here edits the non-destructive preview state (the joint list and
//! the pending cut list); nothing goes to Blender until Apply Cuts / Apply Joints.

use crate::anatomy;
use crate::app::*;
use crate::mesh::*;
use crate::render::View;
use crate::ui::section;
use crate::xform::{self, CutPlane, CutRole, Handle, ItemState, Mode, SelItem, Space};
use eframe::egui::{self, Color32, Pos2, RichText, Shape, Stroke};

const SEL: Color32 = Color32::WHITE;
const MANUAL_COL: Color32 = Color32::from_rgb(255, 110, 70);

/// Snap limit: a fitted joint may move at most `max_mm` from where it was dropped (its size and
/// the rest of the fit are kept).
pub fn limit_pull(dropped: &anatomy::Suggestion, fitted: &mut anatomy::Suggestion, max_mm: f32) {
    let d = crate::mesh::sub(fitted.point, dropped.point);
    let len = crate::mesh::length(d);
    if len > max_mm {
        fitted.point = if max_mm <= 1e-6 { dropped.point } else { crate::mesh::add(dropped.point, crate::mesh::scale(d, max_mm / len)) };
    }
}

impl App {
    // ------------------------------------------------------------ mesh containment

    /// Zero-protrusion check + automatic inset / clamping for the given joints (all if None). Joints
    /// with the override ticked are only checked. Returns one note per joint that was changed.
    pub fn enforce_containment(&mut self, which: Option<Vec<usize>>) -> Vec<String> {
        let (min_wall, clearance) = (self.settings().min_wall, self.settings().swivel);
        // borrow the model (never copy it) and check the joints side by side on all cores
        let Some(model) = self.model.as_ref() else { return vec![] };
        let fs = crate::scan_ui::fig_scale(model);
        let idx: Vec<usize> = which.unwrap_or_else(|| (0..self.suggestions.len()).collect());
        use rayon::prelude::*;
        let results: Vec<(usize, u64, anatomy::Containment, Option<String>)> = self
            .suggestions
            .par_iter_mut()
            .enumerate()
            .filter(|(i, s)| s.enabled && idx.contains(i))
            .map(|(i, s)| {
                let (c, msg) = anatomy::contain_joint(model, s, min_wall, clearance, fs);
                (i, xform::contain_key(s), c, msg)
            })
            .collect();
        let mut notes = Vec::new();
        // in the order asked for, as before
        for i in idx {
            if let Some((_, key, c, msg)) = results.iter().find(|r| r.0 == i) {
                self.contain_cache.insert(i, (*key, *c));
                if let Some(m) = msg {
                    notes.push(m.clone());
                }
            }
        }
        notes
    }

    /// Give joints the character's architecture (Classic / Hero Hack) and restraint ranges (all if None;
    /// `force` also re-does locked, hand-placed ones).
    pub fn apply_articulation(&mut self, which: Option<Vec<usize>>, force: bool) {
        let (a, r) = (self.arch, self.restraint);
        let idx: Vec<usize> = which.unwrap_or_else(|| (0..self.suggestions.len()).collect());
        for i in idx {
            if let Some(s) = self.suggestions.get_mut(i) {
                if force || !s.locked {
                    anatomy::apply_architecture(s, a, r);
                }
            }
        }
    }

    /// The architecture / restraint selectors (Steps 3 and 4).
    pub fn articulation_ui(&mut self, ui: &mut egui::Ui) {
        let (a0, r0) = (self.arch, self.restraint);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Joint Architecture").strong());
            egui::ComboBox::from_id_salt("arch_all").selected_text(self.arch.short()).width(150.0).show_ui(ui, |ui| {
                for a in anatomy::Architecture::ALL {
                    ui.selectable_value(&mut self.arch, a, a.label());
                }
            });
        });
        ui.label(RichText::new(match self.arch {
            anatomy::Architecture::Classic => "Pinned clevis hinges (1.5 mm rod or printed pins), disc shoulders and a glued front/back clamshell torso.",
            anatomy::Architecture::HeroHack => "Modular pop-and-swap: ball-socket wells at neck, shoulders, ab crunch and hips with chamfered entry lips (no glue), mushroom swivel pegs at biceps, thighs, wrists and ankles, and snap-in hinge-pegs at elbows and knees.",
        }).size(11.5).color(Color32::from_gray(165)));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Movement").strong());
            ui.selectable_value(&mut self.restraint, anatomy::RestraintMode::Strict, anatomy::RestraintMode::Strict.label())
                .on_hover_text("Natural ranges: knees and elbows stop at 0–5° backwards; neck -25°/+20° pitch, ±15° roll, ±65° turn; shoulders 95° out, -45°/+165° forward; hips -20°/+95°, 45° split; ankles -20°/+35° and ±15° rocker");
            ui.selectable_value(&mut self.restraint, anatomy::RestraintMode::Heroic, anatomy::RestraintMode::Heroic.label())
                .on_hover_text("Wider, action-pose ranges; every joint's limits can still be set by hand");
        });
        if (a0, r0) != (self.arch, self.restraint) && !self.suggestions.is_empty() {
            self.apply_articulation(None, true);
            let fixed = self.enforce_containment(None);
            self.good(format!("{} · {}: joint types and stop angles updated on {} joints{}", self.arch.short(), self.restraint.label(), self.suggestions.len(), if fixed.is_empty() { String::new() } else { format!("; {} refitted inside the figure", fixed.len()) }));
        }
    }

    /// Put back joints fitted inside the figure in the background (only if the joint wasn't moved
    /// again meanwhile; a newer move starts its own fit).
    pub fn poll_fit_jobs(&mut self) {
        if self.fit_jobs.is_empty() {
            return;
        }
        let min_wall = self.settings().min_wall;
        let mut keep = Vec::new();
        for rx in std::mem::take(&mut self.fit_jobs) {
            match rx.try_recv() {
                Ok((i, key, fitted, c, msg)) => {
                    let Some(s) = self.suggestions.get_mut(i) else { continue };
                    if xform::contain_key(s) != key {
                        continue;
                    }
                    let over = s.contain_override;
                    *s = fitted;
                    let k = xform::contain_key(s);
                    self.contain_cache.insert(i, (k, c));
                    match msg {
                        Some(n) if !over => self.warn(format!("Kept inside the figure: {n}")),
                        _ if over && !c.ok(min_wall) => self.warn(format!("Override on: this joint is {:.2} mm from the outer wall (needs {min_wall:.1} mm){}", c.margin, if c.protrudes { " and breaks through" } else { "" })),
                        _ => {}
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => keep.push(rx),
                Err(_) => {}
            }
        }
        self.fit_jobs = keep;
    }

    /// Keep the live containment results current (quick rest-pose check, only for joints that moved).
    pub fn refresh_containment(&mut self) {
        if !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) || self.suggestions.is_empty() {
            return;
        }
        let Some(model) = &self.model else { return };
        let clearance = self.settings().swivel;
        self.contain_cache.retain(|i, _| *i < self.suggestions.len());
        // big figures: check the moved joints on a background thread (all cores) and show the
        // results when they arrive, so dragging or turning a joint never waits for the check
        if model.tri_count() >= crate::scan_ui::BACKGROUND_SCAN_TRIS {
            if let Some(rx) = &self.contain_job {
                match rx.try_recv() {
                    Ok(results) => {
                        self.contain_job = None;
                        for (i, k, c) in results {
                            if i < self.suggestions.len() {
                                self.contain_cache.insert(i, (k, c));
                            }
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return,
                    Err(_) => self.contain_job = None,
                }
            }
            let stale: Vec<(usize, u64, anatomy::Suggestion)> = self
                .suggestions
                .iter()
                .enumerate()
                .map(|(i, s)| (i, xform::contain_key(s), s))
                .filter(|(i, k, _)| self.contain_cache.get(i).map(|c| c.0) != Some(*k))
                .map(|(i, k, s)| (i, k, s.clone()))
                .collect();
            if stale.is_empty() {
                return;
            }
            let Some(shared) = self.shared_model() else { return };
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                use rayon::prelude::*;
                let out: Vec<(usize, u64, anatomy::Containment)> = stale.par_iter().map(|(i, k, s)| (*i, *k, anatomy::check_containment(&shared, s, clearance, false))).collect();
                let _ = tx.send(out);
            });
            self.contain_job = Some(rx);
            return;
        }
        // at most a few joints per frame, so dragging stays smooth on big meshes
        let mut budget = 3;
        for (i, s) in self.suggestions.iter().enumerate() {
            let key = xform::contain_key(s);
            if self.contain_cache.get(&i).map(|c| c.0) == Some(key) {
                continue;
            }
            if budget == 0 {
                break;
            }
            budget -= 1;
            let c = anatomy::check_containment(model, s, clearance, false);
            self.contain_cache.insert(i, (key, c));
        }
    }

    /// The live result for joint `i`, if it's current.
    pub fn containment_of(&self, i: usize) -> Option<anatomy::Containment> {
        let s = self.suggestions.get(i)?;
        self.contain_cache.get(&i).filter(|c| c.0 == xform::contain_key(s)).map(|c| c.1)
    }

    // ------------------------------------------------------------ item access

    pub fn item_state(&self, sel: SelItem) -> Option<ItemState> {
        match sel {
            SelItem::Joint(i) => self.suggestions.get(i).map(xform::joint_state),
            SelItem::Cut(i) => self.suggestions.get(i).map(xform::cut_state),
            SelItem::Manual(i) => self.manual_cuts.get(i).map(xform::manual_state),
        }
    }

    pub fn set_item_state(&mut self, sel: SelItem, st: ItemState) {
        match sel {
            SelItem::Joint(i) => {
                if let Some(s) = self.suggestions.get_mut(i) {
                    // resizing by hand (Scale handle / size field) switches the joint to an exact size
                    if (st.size - s.diameter).abs() > 1e-4 {
                        s.size_exact = true;
                    }
                    xform::set_joint_state(s, st);
                    s.locked = true;
                    s.source = "hand-placed";
                    s.verified = false;
                }
            }
            SelItem::Cut(i) => {
                if let Some(s) = self.suggestions.get_mut(i) {
                    xform::set_cut_state(s, st);
                    s.locked = true;
                    s.source = "hand-placed";
                }
            }
            SelItem::Manual(i) => {
                if let Some(c) = self.manual_cuts.get_mut(i) {
                    xform::set_manual_state(c, st);
                }
            }
        }
    }

    pub fn select_item(&mut self, sel: Option<SelItem>) {
        self.sel_item = sel;
        match sel {
            Some(SelItem::Joint(i)) | Some(SelItem::Cut(i)) => self.sugg_sel = Some(i),
            _ => {}
        }
    }

    /// Drop a selection whose joint / cut no longer exists (after applying, re-scanning, undo…).
    pub fn validate_selection(&mut self) {
        let ok = match self.sel_item {
            Some(SelItem::Joint(i)) | Some(SelItem::Cut(i)) => i < self.suggestions.len(),
            Some(SelItem::Manual(i)) => i < self.manual_cuts.len(),
            None => true,
        };
        if !ok || !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) {
            if !ok {
                self.sel_item = None;
            }
            self.xdrag = None;
        }
    }

    fn sel_label(&self, sel: SelItem) -> String {
        match sel {
            SelItem::Joint(i) => self.suggestions.get(i).map(|s| format!("Joint · {}", s.name())).unwrap_or_default(),
            SelItem::Cut(i) => self.suggestions.get(i).map(|s| format!("Cut plane · {}", s.name())).unwrap_or_default(),
            SelItem::Manual(i) => self.manual_cuts.get(i).map(|c| format!("Cut plane · {}", c.name)).unwrap_or_default(),
        }
    }

    fn gizmo_len(&self, st: &ItemState) -> f32 {
        (st.size * 2.0).clamp(8.0, 30.0)
    }

    // ------------------------------------------------------------ viewport input

    /// Click-select joints and cut planes and drag the gizmo. Returns true if a click was used here
    /// (so it doesn't also select a part). While a handle is dragged `xdrag` is set and orbit is off.
    pub fn xform_viewport(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect, sculpting: bool) -> bool {
        self.validate_selection();
        if sculpting || !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) {
            return false;
        }
        let view = self.cam.view(rect);
        let mut used_click = false;
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                // 1) a handle of the selected item's gizmo
                let grabbed = self.sel_item.and_then(|sel| {
                    let st = self.item_state(sel)?;
                    let hs = xform::handles(&st, self.gizmo_space, self.gizmo_mode, &view, self.gizmo_len(&st));
                    xform::hit(&hs, p)
                });
                if let Some(h) = grabbed {
                    self.snapshot_edit(); // every drag is one Undo step
                    self.xdrag = Some(h);
                } else if let Some(sel) = self.pick(&view, p) {
                    // 2) press on another joint / plane: select it and move it freely
                    self.snapshot_edit();
                    self.select_item(Some(sel));
                    self.xdrag = Some(Handle::Free);
                }
            }
        }
        if let (Some(h), Some(sel)) = (self.xdrag, self.sel_item) {
            if resp.dragged_by(egui::PointerButton::Primary) {
                let d = resp.drag_delta();
                if d != egui::Vec2::ZERO {
                    if let (Some(st), Some(cur)) = (self.item_state(sel), resp.interact_pointer_pos()) {
                        let mut next = xform::drag(&st, h, self.gizmo_space, &view, d, cur);
                        if ui.input(|i| i.modifiers.ctrl) && matches!(h, Handle::Axis(_) | Handle::Free) {
                            // Ctrl: snap the position to the 0.05 mm grid while dragging
                            for k in 0..3 {
                                next.pos[k] = (next.pos[k] / 0.05).round() * 0.05;
                            }
                        }
                        self.set_item_state(sel, next);
                    }
                }
            }
        }
        if !resp.dragged()
            && self.xdrag.take().is_some() {
                match self.sel_item {
                    Some(SelItem::Joint(i)) => {
                        self.after_joint_edit(i);
                        // symmetry lock: the partner on the other side follows
                        self.mirror_partner(i);
                    }
                    Some(SelItem::Cut(i)) => self.mirror_partner(i),
                    _ => {}
                }
            }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some(sel) = self.pick(&view, p) {
                    self.select_item(Some(sel));
                    used_click = true;
                } else if self.tab == Tab::Joints && self.place_mode {
                    // click-to-place: drop a joint on the clicked body part's nearest seam
                    let (o, d) = view.ray(p);
                    if let Some((part, hit)) = self.model.as_ref().and_then(|m| crate::mesh::raycast(m, o, d)) {
                        self.place_joint_at(part, hit);
                        used_click = true;
                    }
                }
            }
        }
        used_click
    }

    /// What's under the pointer: joint markers first, then cut planes (front-most), else nothing.
    pub(crate) fn pick(&self, view: &View, p: Pos2) -> Option<SelItem> {
        let mut best: Option<(SelItem, f32)> = None;
        for (i, s) in self.suggestions.iter().enumerate() {
            if let Some((q, _)) = view.project(s.point) {
                let d = (q - p).length();
                if d < 12.0 && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some((SelItem::Joint(i), d));
                }
            }
        }
        if best.is_some() {
            return best.map(|b| b.0);
        }
        // cut planes: inside the projected disc, nearest to the camera wins
        let mut planes: Vec<(SelItem, ItemState)> = self.suggestions.iter().enumerate().map(|(i, s)| (SelItem::Cut(i), xform::cut_state(s))).collect();
        planes.extend(self.manual_cuts.iter().enumerate().map(|(i, c)| (SelItem::Manual(i), xform::manual_state(c))));
        let mut hit: Option<(SelItem, f32)> = None;
        for (sel, st) in planes {
            let ring = disc(view, &st);
            if ring.len() < 8 {
                continue;
            }
            if point_in_poly(p, &ring) {
                let depth = dot(sub(st.pos, view.eye), view.fwd);
                if hit.map(|h| depth < h.1).unwrap_or(true) {
                    hit = Some((sel, depth));
                }
            }
        }
        hit.map(|h| h.0)
    }

    /// Keyboard: W / E / R gizmo mode, L local/world, arrows + PageUp/PageDown nudge
    /// (0.1 mm; Shift 0.5 mm; Ctrl 0.05 mm), Esc deselects.
    pub fn xform_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) {
            return;
        }
        let (w, e, r, l, esc, nudges) = ctx.input(|i| {
            let step = if i.modifiers.shift { 0.5 } else if i.modifiers.ctrl { 0.05 } else { 0.1 };
            let mut n = Vec::new();
            for (key, k, sgn) in [
                (egui::Key::ArrowRight, 0usize, 1.0f32),
                (egui::Key::ArrowLeft, 0, -1.0),
                (egui::Key::ArrowUp, 1, 1.0),
                (egui::Key::ArrowDown, 1, -1.0),
                (egui::Key::PageUp, 2, 1.0),
                (egui::Key::PageDown, 2, -1.0),
            ] {
                if i.key_pressed(key) {
                    n.push((k, sgn * step));
                }
            }
            (i.key_pressed(egui::Key::W), i.key_pressed(egui::Key::E), i.key_pressed(egui::Key::R), i.key_pressed(egui::Key::L), i.key_pressed(egui::Key::Escape), n)
        });
        if w {
            self.gizmo_mode = Mode::Move;
        }
        if e {
            self.gizmo_mode = Mode::Rotate;
        }
        if r {
            self.gizmo_mode = Mode::Scale;
        }
        if l {
            self.gizmo_space = if self.gizmo_space == Space::World { Space::Local } else { Space::World };
        }
        if esc {
            self.sel_item = None;
        }
        if let Some(sel) = self.sel_item {
            for (k, mm) in nudges {
                self.nudge_selected(sel, k, mm);
            }
        }
    }

    /// After a joint was moved, scaled or mirrored by hand: re-check it through its full swing and,
    /// unless its override is on, pull it back inside the figure if it got too close to the skin.
    pub fn after_joint_edit(&mut self, i: usize) {
        let min_wall = self.settings().min_wall;
        // Snap off: the pin stays exactly where it was dropped (the wall check still reports it)
        let Some(snap_px) = self.config.pin_snap_px else {
            self.contain_cache.remove(&i);
            return;
        };
        // Snap on: the fit may pull the pin at most this far
        let max_mm = (snap_px.max(0.0) * self.pin_mm_per_px).max(0.0);
        // big figures: fit the joint inside the figure on a background thread, so letting go of a
        // pin never stalls the window; the fitted joint is put back when it's ready
        let big = self.model.as_ref().map(|m| m.tri_count() >= crate::scan_ui::BACKGROUND_SCAN_TRIS).unwrap_or(false);
        if big {
            let Some(s) = self.suggestions.get(i).cloned() else { return };
            if !s.enabled {
                return;
            }
            let Some(model) = self.shared_model() else { return };
            let (clearance, key) = (self.settings().swivel, xform::contain_key(&s));
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let fs = crate::scan_ui::fig_scale(&model);
                let mut fitted = s.clone();
                let (c, msg) = anatomy::contain_joint(&model, &mut fitted, min_wall, clearance, fs);
                limit_pull(&s, &mut fitted, max_mm);
                let _ = tx.send((i, key, fitted, c, msg));
            });
            self.fit_jobs.push(rx);
            return;
        }
        let over = self.suggestions.get(i).map(|s| s.contain_override).unwrap_or(true);
        let before = self.suggestions.get(i).cloned();
        let notes = self.enforce_containment(Some(vec![i]));
        if let (Some(b), Some(s)) = (before, self.suggestions.get_mut(i)) {
            limit_pull(&b, s, max_mm);
        }
        let c = self.containment_of(i);
        match (notes.first(), c) {
            (Some(n), _) if !over => self.warn(format!("Kept inside the figure: {n}")),
            (_, Some(c)) if over && !c.ok(min_wall) => self.warn(format!("Override on: this joint is {:.2} mm from the outer wall (needs {min_wall:.1} mm){}", c.margin, if c.protrudes { " and breaks through" } else { "" })),
            _ => {}
        }
    }

    /// Tick exactly the cut spots of a classic 5.5" figure. `classic`: head, arms at the shoulders,
    /// elbows, legs at the leg openings and knees (hands stay on the forearms, the torso keeps the
    /// briefs). Otherwise the simple one: head, arms, legs, and the lower legs at the sock tops.
    pub fn apply_cut_preset(&mut self, classic: bool) {
        if self.suggestions.is_empty() {
            self.warn("Scan the figure first (Cut Checkpoints › Re-Scan Model), then pick a cut style.");
            return;
        }
        self.snapshot_edit();
        let has_boot = self.suggestions.iter().any(|s| s.region == anatomy::Region::Boot);
        for s in self.suggestions.iter_mut() {
            use anatomy::Region as R;
            s.enabled = match s.region {
                R::Neck | R::Shoulder | R::Hip => true,
                R::Elbow => classic,
                R::Knee => classic || !has_boot,
                R::Boot => !classic,
                _ => false,
            };
        }
        let n = self.suggestions.iter().filter(|s| s.enabled).count();
        self.good(if classic {
            format!("Classic cut style: {n} spots ticked — head, shoulders, elbows, leg openings and knees. Hands stay on the forearms; the torso keeps the briefs.")
        } else {
            format!("Simple cut style: {n} spots ticked — head, shoulders, leg openings and the sock tops.")
        });
    }

    /// The two cut-style buttons.
    pub fn cut_style_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Cut style:").strong());
        if ui.button("🧍 Classic 5.5\" (head · arms · elbows · legs · knees)").on_hover_text("Ticks only these cut spots, like a classic action figure").clicked() {
            self.apply_cut_preset(true);
        }
        if ui.button("Simple (head · arms · legs · sock tops)").on_hover_text("Ticks only these cut spots").clicked() {
            self.apply_cut_preset(false);
        }
    }

    /// The Snap option for moving pins: off (the pin stays exactly where you drop it) or on, pulling
    /// it into the limb by at most this many pixels.
    pub fn pin_snap_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.config.pin_snap_px;
        let mut on = before.is_some();
        let mut px = before.unwrap_or(8.0);
        ui.checkbox(&mut on, "🧲 Snap into limb").on_hover_text(
            "Off: a pin stays exactly where you drop it — full control.\nOn: after you let go, the pin is fitted inside the limb, but moves at most the number of pixels set here.",
        );
        if on {
            ui.add(egui::DragValue::new(&mut px).range(0.0..=200.0).speed(0.5).suffix(" px").max_decimals(0)).on_hover_text("How far (in screen pixels) snapping may pull a pin from where you dropped it");
        } else {
            ui.label(RichText::new("off — pins stay where you drop them").size(11.0).color(Color32::from_gray(150)));
        }
        let now = on.then_some(px.clamp(0.0, 200.0));
        if now != before {
            self.config.pin_snap_px = now;
            self.save_config();
        }
    }

    pub fn nudge_selected(&mut self, sel: SelItem, k: usize, mm: f32) {
        if let Some(st) = self.item_state(sel) {
            self.set_item_state(sel, xform::nudge(&st, k, mm));
        }
    }

    /// Mirror Left <-> Right: copy the selected joint (or cut plane) onto its partner on the other side.
    pub fn mirror_selected(&mut self) {
        match self.sel_item {
            Some(SelItem::Joint(i)) | Some(SelItem::Cut(i)) => {
                let s = self.suggestions[i].clone();
                if s.side == 0 {
                    self.warn("This joint is on the centre line, so there's nothing to mirror.");
                    return;
                }
                match self.suggestions.iter().position(|o| o.region == s.region && o.side == -s.side) {
                    Some(j) => {
                        let mut other = self.suggestions[j].clone();
                        xform::mirror_joint(&s, &mut other);
                        self.suggestions[j] = other;
                        self.good(format!("Mirrored {} onto {} (position, angle, size, range and cut)", s.name(), self.suggestions[j].name()));
                        self.after_joint_edit(j);
                    }
                    None => {
                        let mut other = s.clone();
                        other.side = -s.side;
                        xform::mirror_joint(&s, &mut other);
                        self.suggestions.push(other);
                        self.good(format!("Added a mirrored copy of {}", s.name()));
                        let j = self.suggestions.len() - 1;
                        self.after_joint_edit(j);
                    }
                }
            }
            Some(SelItem::Manual(i)) => {
                let c = self.manual_cuts[i].clone();
                let st = xform::mirror_state(&xform::manual_state(&c));
                let mut m = CutPlane { name: format!("{} (mirror)", c.name.trim_end_matches(" (mirror)")), ..c.clone() };
                xform::set_manual_state(&mut m, st);
                // update an existing mirror partner if there is one
                match self.manual_cuts.iter().position(|o| length(sub(o.point, st.pos)) < 1.0 && o.name != c.name) {
                    Some(j) => self.manual_cuts[j] = CutPlane { name: self.manual_cuts[j].name.clone(), ..m },
                    None => self.manual_cuts.push(m),
                }
                self.good(format!("Mirrored cut plane {}", c.name));
            }
            None => {}
        }
    }

    // ------------------------------------------------------------ drawing

    /// Joint markers and cut planes, depth-tested: what's hidden inside a limb is drawn as a dashed
    /// X-ray ghost, what's in front is solid. Then the gizmo of the selected item.
    pub fn draw_xform_overlays(&self, p: &egui::Painter, view: &View) {
        if !matches!(self.tab, Tab::Cut | Tab::Joints | Tab::Check | Tab::Checkpoints) {
            return;
        }
        let model = self.model.as_ref();
        // depth tests ray-cast every triangle; on heavy meshes only the selected item is tested, and
        // on very heavy ones (millions of triangles) none, so a selected pin never stalls the frame
        let tris = model.map(|m| m.tri_count()).unwrap_or(0);
        let heavy = tris > 120_000;
        let huge = tris > 400_000;
        let hidden = |q: V3, force: bool| -> bool {
            match model {
                Some(m) if !huge && (!heavy || force) => xform::occluded(m, view.eye, q),
                _ => false,
            }
        };
        let sel = self.sel_item;
        // cut planes
        for (i, s) in self.suggestions.iter().enumerate() {
            let st = xform::cut_state(s);
            let col = anatomy::joint_color(s.kind);
            let is_sel = sel == Some(SelItem::Cut(i));
            draw_plane(p, view, &st, if s.enabled { col } else { Color32::from_gray(140) }, is_sel || sel == Some(SelItem::Joint(i)), is_sel, &hidden);
            if !s.linked {
                // independent cut: show how far the socket sits from it
                if let (Some((a, _)), Some((b, _))) = (view.project(s.point), view.project(st.pos)) {
                    p.add(Shape::dashed_line(&[a, b], Stroke::new(1.2_f32, col), 4.0, 3.0));
                }
            }
        }
        for (i, c) in self.manual_cuts.iter().enumerate() {
            let is_sel = sel == Some(SelItem::Manual(i));
            draw_plane(p, view, &xform::manual_state(c), if c.enabled { MANUAL_COL } else { Color32::from_gray(140) }, is_sel, is_sel, &hidden);
        }
        // joint markers
        for (i, s) in self.suggestions.iter().enumerate() {
            let Some((c, _)) = view.project(s.point) else { continue };
            // warning red when the joint's hardware is too close to (or through) the outer skin
            let contain = self.containment_of(i);
            let min_wall = self.settings().min_wall;
            let breach = contain.map(|c| !c.ok(min_wall)).unwrap_or(false);
            let col = if !s.enabled { Color32::from_gray(140) } else if breach { Color32::from_rgb(255, 40, 40) } else { anatomy::joint_color(s.kind) };
            let is_sel = sel == Some(SelItem::Joint(i));
            let inside = hidden(s.point, is_sel);
            // colour-coded safety ring: green = wall OK, amber = closer than the minimum wall, red = through
            if let (Some(ct), true) = (contain, s.enabled) {
                let ring = crate::steps_ui::safety_color(ct.margin, ct.protrudes, min_wall);
                p.circle_stroke(c, if breach { 11.0 } else { 9.5 }, Stroke::new(if breach { 2.2_f32 } else { 1.4_f32 }, ring));
                if is_sel || breach {
                    p.text(c + egui::vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, format!("{:.2} mm", ct.margin), egui::FontId::proportional(12.0), ring);
                }
            }
            let r = if is_sel { 7.5 } else { 5.5 };
            if inside {
                // X-ray ghost: hollow marker with a soft halo, so a pivot buried in a limb stays visible
                p.circle_filled(c, r + 3.0, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 45));
                p.circle_stroke(c, r, Stroke::new(2.0_f32, col));
                p.circle_filled(c, 2.0, col);
            } else {
                p.circle(c, r, col, Stroke::new(1.5_f32, Color32::BLACK));
            }
            if is_sel {
                p.circle_stroke(c, r + 3.5, Stroke::new(2.0_f32, SEL));
            }
        }
        // gizmo + label for the selection
        let Some(sel) = sel else { return };
        let Some(st) = self.item_state(sel) else { return };
        let hs = xform::handles(&st, self.gizmo_space, self.gizmo_mode, view, self.gizmo_len(&st));
        let cols = [Color32::from_rgb(235, 80, 80), Color32::from_rgb(110, 210, 90), Color32::from_rgb(90, 140, 240)];
        let active = self.xdrag;
        for (h, pts) in &hs {
            let hot = active == Some(*h);
            match h {
                Handle::Axis(k) => {
                    p.arrow(pts[0], pts[1] - pts[0], Stroke::new(if hot { 4.0 } else { 2.5_f32 }, cols[*k]));
                    p.circle_filled(pts[1], if hot { 6.0 } else { 4.5 }, cols[*k]);
                }
                Handle::ScaleAxis(k) => {
                    p.line_segment([pts[0], pts[1]], Stroke::new(if hot { 4.0 } else { 2.5_f32 }, cols[*k]));
                    p.rect_filled(egui::Rect::from_center_size(pts[1], egui::vec2(9.0, 9.0)), 1.0, cols[*k]);
                }
                Handle::Ring(k) => {
                    p.add(Shape::line(pts.clone(), Stroke::new(if hot { 3.5 } else { 2.0_f32 }, cols[*k])));
                }
                Handle::Free => {
                    p.circle_stroke(pts[0], 9.0, Stroke::new(if hot { 2.5 } else { 1.5_f32 }, SEL));
                }
            }
        }
        if let Some((c, _)) = view.project(st.pos) {
            let mode = match self.gizmo_mode {
                Mode::Move => "Move (W)",
                Mode::Rotate => "Rotate (E)",
                Mode::Scale => "Scale (R)",
            };
            let space = if self.gizmo_space == Space::World { "World" } else { "Local" };
            p.text(
                c + egui::vec2(14.0, -16.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{} · {mode} · {space} (L)\n{:.2}, {:.2}, {:.2} mm", self.sel_label(sel), st.pos[0], st.pos[1], st.pos[2]),
                egui::FontId::proportional(12.0),
                SEL,
            );
        }
    }

    // ------------------------------------------------------------ panel

    /// The Precision Transform panel (shown when a joint or cut plane is selected).
    pub fn precision_panel(&mut self, ui: &mut egui::Ui) {
        self.validate_selection();
        section(ui, "🎯 Precision Transform");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.gizmo_mode, Mode::Move, "Move W");
            ui.selectable_value(&mut self.gizmo_mode, Mode::Rotate, "Rotate E");
            ui.selectable_value(&mut self.gizmo_mode, Mode::Scale, "Scale R");
            ui.separator();
            let local = self.gizmo_space == Space::Local;
            if ui.selectable_label(local, if local { "Local (L)" } else { "World (L)" }).clicked() {
                self.gizmo_space = if local { Space::World } else { Space::Local };
            }
        });
        let Some(sel) = self.sel_item else {
            ui.label(RichText::new("Click a joint dot or a cut plane in the view to select it. Drag the coloured handles to move / rotate / scale it; arrow keys nudge 0.1 mm (Shift 0.5 mm, Ctrl 0.05 mm; PageUp/PageDown for Z).").size(12.0).color(Color32::from_gray(160)));
            return;
        };
        let Some(mut st) = self.item_state(sel) else { return };
        let before = st;
        ui.label(RichText::new(self.sel_label(sel)).strong().color(ACCENT));
        // linked cut-and-joint sync
        if let SelItem::Joint(i) | SelItem::Cut(i) = sel {
            let s = &mut self.suggestions[i];
            let mut linked = s.linked;
            if ui
                .checkbox(&mut linked, "Linked Cut-and-Joint Sync")
                .on_hover_text("On: the cut plane follows the joint pivot. Off: place the cut and the socket independently.")
                .changed()
            {
                if !linked {
                    s.cut_free = Some(s.cut_plane());
                } else {
                    s.cut_free = None;
                }
                s.linked = linked;
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(matches!(sel, SelItem::Joint(_)), "● Joint").clicked() {
                    self.sel_item = Some(SelItem::Joint(i));
                }
                if ui.selectable_label(matches!(sel, SelItem::Cut(_)), "▭ Cut plane").clicked() {
                    self.sel_item = Some(SelItem::Cut(i));
                }
            });
        }
        // position
        ui.label(RichText::new("Position (mm)").strong());
        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(*axis);
                ui.add(egui::DragValue::new(&mut st.pos[k]).speed(0.05).fixed_decimals(2).suffix(" mm"));
                for step in [-0.5f32, -0.1, 0.1, 0.5] {
                    if ui.small_button(format!("{step:+}")).on_hover_text(format!("Nudge {axis} by {step:+} mm")).clicked() {
                        st.pos[k] += step;
                    }
                }
            });
        }
        // rotation
        ui.label(RichText::new("Rotation (°)").strong());
        let mut a = xform::ypr(&st);
        let mut rot_changed = false;
        for (k, label) in ["Pitch", "Yaw", "Roll"].iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(*label);
                rot_changed |= ui.add(egui::DragValue::new(&mut a[k]).speed(0.5).fixed_decimals(1).suffix("°")).changed();
            });
        }
        if rot_changed {
            st = xform::from_ypr(&st, a);
        }
        ui.horizontal(|ui| {
            ui.label("Snap");
            for step in [0.0f32, 15.0, 45.0, 90.0] {
                if ui.small_button(format!("{step:.0}°")).on_hover_text(if step == 0.0 { "Reset the rotation".to_string() } else { format!("Round pitch / yaw / roll to {step:.0}°") }).clicked() {
                    st = xform::snap_rotation(&st, step);
                }
            }
        });
        // size
        let size_label = match sel {
            SelItem::Joint(_) => "Joint size",
            _ => "Cut reach",
        };
        ui.add(egui::Slider::new(&mut st.size, 1.0..=40.0).text(size_label).suffix(" mm"));
        if st != before {
            self.set_item_state(sel, st);
        }
        ui.horizontal(|ui| {
            if ui.button("⇋ Mirror Left ↔ Right").on_hover_text("Copy position, angle and size to the matching joint or cut on the other side").clicked() {
                self.mirror_selected();
            }
            if ui.button("Deselect (Esc)").clicked() {
                self.sel_item = None;
            }
        });
    }

    /// Scripted check (--xform-demo): select the left elbow, nudge 0.05 + 0.1 + 0.5 mm, tilt it 15 deg
    /// with the rotate math, mirror it onto the right elbow and add a pending cut plane.
    pub fn xform_demo(&mut self, rotate_mode: bool) {
        let mut fig = crate::mesh::test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        fig.name = "Test Figure, one piece (140 mm)".into();
        self.load_model(fig, "One-piece Test Figure");
        self.scan_method = crate::scan_ui::ScanMethod::BuiltIn;
        self.start_scan();
        self.tab = Tab::Joints;
        self.joint_panel = crate::body_map::JointPanel::Adjust;
        let Some(l) = self.suggestions.iter().position(|s| s.name() == "Elbow L") else { return };
        let r = self.suggestions.iter().position(|s| s.name() == "Elbow R");
        self.select_item(Some(SelItem::Joint(l)));
        let start = self.suggestions[l].point;
        self.nudge_selected(SelItem::Joint(l), 0, 0.05);
        self.nudge_selected(SelItem::Joint(l), 0, 0.1);
        self.nudge_selected(SelItem::Joint(l), 0, 0.5);
        let moved = self.suggestions[l].point[0] - start[0];
        let st = self.item_state(SelItem::Joint(l)).unwrap();
        self.set_item_state(SelItem::Joint(l), xform::rotate_state(&st, [0.0, 0.0, 1.0], 15.0));
        self.mirror_selected();
        let mirror_ok = r
            .map(|r| {
                let (a, b) = (self.suggestions[l].point, self.suggestions[r].point);
                (a[0] + b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4 && (a[2] - b[2]).abs() < 1e-4
            })
            .unwrap_or(false);
        // a pending cut plane across the left forearm, unlinked from any joint
        self.manual_cuts.push(CutPlane { name: "Forearm cut".into(), point: [23.0, 70.0, 0.0], normal: [0.0, -1.0, 0.0], hinge_deg: 0.0, reach: 6.0, enabled: true, auto: false, role: CutRole::General });
        if rotate_mode {
            self.gizmo_mode = Mode::Rotate;
            self.gizmo_space = Space::Local;
        }
        self.select_item(Some(SelItem::Joint(l)));
        self.cam.target = self.suggestions[l].point;
        self.cam.distance = 75.0;
        self.cam.yaw = 25.0;
        self.cam.pitch = 12.0;
        self.good(format!(
            "Transform check: nudged X by {moved:.2} mm (0.05 + 0.1 + 0.5), tilted 15°, mirrored onto Elbow R: {}",
            if mirror_ok { "matches" } else { "MISMATCH" }
        ));
    }

    /// Pending extra cut planes (Cut tab).
    pub fn pending_cuts_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "Pending cut planes");
        ui.label(RichText::new("Cut planes wait here (shown in the view) until you click Apply Cuts or Apply Joints.").size(12.0).color(Color32::from_gray(150)));
        ui.horizontal(|ui| {
            if ui.button("➕ Add cut plane from the settings above").clicked() {
                let n = self.manual_cuts.len() + 1;
                self.manual_cuts.push(CutPlane {
                    name: format!("Cut {n}"),
                    point: self.cut_point,
                    normal: normalize(self.cut_normal),
                    hinge_deg: 0.0,
                    reach: self.cut_reach,
                    enabled: true,
                    auto: false,
                    role: CutRole::General,
                });
                self.select_item(Some(SelItem::Manual(self.manual_cuts.len() - 1)));
            }
        });
        let mut remove = None;
        for i in 0..self.manual_cuts.len() {
            let sel = self.sel_item == Some(SelItem::Manual(i));
            ui.horizontal(|ui| {
                let c = &mut self.manual_cuts[i];
                ui.checkbox(&mut c.enabled, "");
                if ui.selectable_label(sel, format!("{} · y {:.1} mm", c.name, c.point[1])).clicked() {
                    self.sel_item = if sel { None } else { Some(SelItem::Manual(i)) };
                }
                if ui.small_button("🗑").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.manual_cuts.remove(i);
            self.sel_item = None;
        }
    }
}

// ---------------------------------------------------------------- drawing helpers

fn disc(view: &View, st: &ItemState) -> Vec<Pos2> {
    let n = normalize(st.normal);
    let u = perpendicular(n);
    let v = cross(n, u);
    (0..32)
        .filter_map(|i| {
            let t = i as f32 / 32.0 * std::f32::consts::TAU;
            view.project(add(st.pos, add(scale(u, t.cos() * st.size), scale(v, t.sin() * st.size)))).map(|p| p.0)
        })
        .collect()
}

fn disc_world(st: &ItemState) -> Vec<V3> {
    let n = normalize(st.normal);
    let u = perpendicular(n);
    let v = cross(n, u);
    (0..32)
        .map(|i| {
            let t = i as f32 / 32.0 * std::f32::consts::TAU;
            add(st.pos, add(scale(u, t.cos() * st.size), scale(v, t.sin() * st.size)))
        })
        .collect()
}

/// A cut plane: translucent fill (always visible, X-ray), rim solid where it's in front of the model
/// and dashed where it passes inside / behind it, plus its direction arrow.
fn draw_plane(p: &egui::Painter, view: &View, st: &ItemState, col: Color32, strong: bool, selected: bool, hidden: &dyn Fn(V3, bool) -> bool) {
    let ring = disc(view, st);
    if ring.len() < 32 {
        return;
    }
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), if selected { 70 } else if strong { 45 } else { 28 });
    p.add(Shape::convex_polygon(ring.clone(), fill, Stroke::NONE));
    let world = disc_world(st);
    let width = if selected { 2.5 } else if strong { 1.8 } else { 1.0_f32 };
    let line_col = if selected { SEL } else { col };
    for k in 0..32 {
        let (a, b) = (ring[k], ring[(k + 1) % 32]);
        // depth-test the rim (only for the highlighted plane, so big meshes stay quick)
        let mid = scale(add(world[k], world[(k + 1) % 32]), 0.5);
        if strong && hidden(mid, true) {
            p.add(Shape::dashed_line(&[a, b], Stroke::new(width * 0.7, line_col), 3.0, 3.0));
        } else {
            p.line_segment([a, b], Stroke::new(width, line_col));
        }
    }
    if let (Some((c, _)), Some((t, _))) = (view.project(st.pos), view.project(add(st.pos, scale(normalize(st.normal), st.size * 0.6)))) {
        p.arrow(c, t - c, Stroke::new(1.5_f32, line_col));
    }
}

fn point_in_poly(p: Pos2, poly: &[Pos2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}
