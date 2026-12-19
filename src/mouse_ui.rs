//! Delete-key removal and mouse-only controls.
//!
//! * **Delete** (and **Backspace** on macOS) removes what was selected last: a scene part, a joint, a
//!   cut plane, a learned-library item, a My Templates entry or a reference picture. In-scene items go
//!   at once and come back with Undo; anything that deletes files from disk asks first. Nothing fires
//!   while a text box (rename, search, a number being typed) has the keyboard.
//! * **Right-click menus** on parts and joints (in the 3D view and in the lists), library items,
//!   templates and reference pictures: Open / Select, Rename, Duplicate, Reset Transform, Mirror,
//!   Hide / Isolate, Delete.
//! * **Viewport toolbar** buttons for Orbit / Pan (what a left-drag does), Frame Selected, Undo, Redo
//!   and Delete, so nothing needs a keyboard shortcut.

use crate::anatomy::Suggestion;
use crate::app::*;
use crate::mesh::*;
use crate::xform::{CutPlane, SelItem};
use eframe::egui::{self, Color32, RichText};
use std::time::Instant;

/// Which list the Delete key acts on: the one clicked last.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum DeleteFocus {
    /// the 3D view, the parts list or the joint list (scene parts, joints, cut planes)
    #[default]
    Scene,
    Learned(String),
    Template(String),
    Reference(usize),
}

/// A permanent deletion of files on disk, waiting for the user to confirm it.
#[derive(Clone)]
pub enum PendingDelete {
    Learned(crate::learn::LearnedItem),
    Template(crate::templates::TemplateManifest),
    Reference(std::path::PathBuf, String),
}

impl PendingDelete {
    fn what(&self) -> String {
        match self {
            PendingDelete::Learned(it) => format!("the learned item \"{}\" (its folder in the learned library)", it.name),
            PendingDelete::Template(m) => format!("the joint template \"{}\" (its folder in My Templates)", m.name),
            PendingDelete::Reference(_, name) => format!("the reference picture \"{name}\" (ActionCraft's copy of it)"),
        }
    }
}

/// What a left-drag on empty space does in the 3D view.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NavMode {
    #[default]
    Orbit,
    Pan,
}

/// What was under the pointer when the 3D view was right-clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CtxTarget {
    Part(usize),
    Item(SelItem),
    Empty,
}

/// Joints and cut planes as they were before an edit, for Undo.
#[derive(Clone)]
pub struct EditSnap {
    suggestions: Vec<Suggestion>,
    manual_cuts: Vec<CutPlane>,
}

#[derive(Default)]
pub struct MouseState {
    pub focus: DeleteFocus,
    pub pending: Option<PendingDelete>,
    pub edit_undo: Vec<(Instant, EditSnap)>,
    pub edit_redo: Vec<(Instant, EditSnap)>,
    /// When each model undo step was recorded (newest last), to interleave with joint edits.
    pub model_undo_times: Vec<Instant>,
    pub model_redo_times: Vec<Instant>,
    /// Part being renamed: (index, text).
    pub rename: Option<(usize, String)>,
    pub nav: NavMode,
    pub ctx_target: Option<CtxTarget>,
}

/// Actions on a scene part (from a right-click menu).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartAction {
    Select,
    Rename,
    Duplicate,
    Mirror,
    ResetTransform,
    Hide,
    Isolate,
    Frame,
    Delete,
}

/// Actions on a joint (from a right-click menu).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JointAction {
    Select,
    Snap,
    Mirror,
    ResetCut,
    Duplicate,
    Toggle,
    Delete,
}

const EDIT_UNDO_MAX: usize = 60;

/// Right-click menu entries for a part; returns the chosen action.
pub fn part_menu(ui: &mut egui::Ui, name: &str) -> Option<PartAction> {
    ui.label(RichText::new(name).strong());
    ui.separator();
    let mut out = None;
    for (a, label) in [
        (PartAction::Select, "Select"),
        (PartAction::Frame, "Frame in view"),
        (PartAction::Rename, "Rename…"),
        (PartAction::Duplicate, "Duplicate"),
        (PartAction::Mirror, "Mirror (copy to the other side)"),
        (PartAction::ResetTransform, "Reset Transform (pose)"),
        (PartAction::Hide, "Hide"),
        (PartAction::Isolate, "Isolate (hide the others)"),
    ] {
        if ui.button(label).clicked() {
            out = Some(a);
        }
    }
    ui.separator();
    if ui.button(RichText::new("🗑 Delete").color(Color32::from_rgb(255, 120, 110))).clicked() {
        out = Some(PartAction::Delete);
    }
    if out.is_some() {
        ui.close_menu();
    }
    out
}

/// Right-click menu entries for a joint; returns the chosen action.
pub fn joint_menu(ui: &mut egui::Ui, name: &str, enabled: bool) -> Option<JointAction> {
    ui.label(RichText::new(name).strong());
    ui.separator();
    let mut out = None;
    for (a, label) in [
        (JointAction::Select, "Select / edit"),
        (JointAction::Snap, "Snap to Part Center"),
        (JointAction::Mirror, "Mirror Left ↔ Right"),
        (JointAction::ResetCut, "Reset cut plane (follow the joint)"),
        (JointAction::Duplicate, "Duplicate"),
        (JointAction::Toggle, if enabled { "Turn off" } else { "Turn on" }),
    ] {
        if ui.button(label).clicked() {
            out = Some(a);
        }
    }
    ui.separator();
    if ui.button(RichText::new("🗑 Delete").color(Color32::from_rgb(255, 120, 110))).clicked() {
        out = Some(JointAction::Delete);
    }
    if out.is_some() {
        ui.close_menu();
    }
    out
}

impl App {
    // ------------------------------------------------------------------ undo for joints / cut planes

    /// Remember joints and cut planes before an edit, so Undo brings them back.
    pub fn snapshot_edit(&mut self) {
        let snap = EditSnap { suggestions: self.suggestions.clone(), manual_cuts: self.manual_cuts.clone() };
        self.mouse.edit_undo.push((Instant::now(), snap));
        if self.mouse.edit_undo.len() > EDIT_UNDO_MAX {
            self.mouse.edit_undo.remove(0);
        }
        self.mouse.edit_redo.clear();
    }

    fn current_edit(&self) -> EditSnap {
        EditSnap { suggestions: self.suggestions.clone(), manual_cuts: self.manual_cuts.clone() }
    }

    fn restore_edit(&mut self, s: EditSnap) {
        self.suggestions = s.suggestions;
        self.manual_cuts = s.manual_cuts;
        self.sel_item = None;
        self.sugg_sel = None;
        self.contain_cache.clear();
    }

    /// Called by push_undo: a model step was recorded now.
    pub fn note_model_undo(&mut self) {
        self.mouse.model_undo_times.push(Instant::now());
        let keep = self.history.undo.len();
        let n = self.mouse.model_undo_times.len();
        if n > keep {
            self.mouse.model_undo_times.drain(..n - keep);
        }
        self.mouse.model_redo_times.clear();
    }

    /// Undo the newest step, whichever kind it is: true if a joint / cut-plane edit was undone (the
    /// caller then leaves the model alone).
    pub fn undo_edit_if_newer(&mut self) -> bool {
        let edit = self.mouse.edit_undo.last().map(|e| e.0);
        let model = self.mouse.model_undo_times.last().copied();
        let take_edit = match (edit, model) {
            (Some(e), Some(m)) => e > m || self.history.undo.is_empty(),
            (Some(_), None) => true,
            _ => false,
        };
        if !take_edit {
            if self.mouse.model_undo_times.pop().is_some() {
                self.mouse.model_redo_times.push(Instant::now());
            }
            return false;
        }
        let (_, snap) = self.mouse.edit_undo.pop().expect("checked");
        let cur = self.current_edit();
        self.mouse.edit_redo.push((Instant::now(), cur));
        self.restore_edit(snap);
        self.info(format!("Undo: joints and cut planes restored ({} left)", self.mouse.edit_undo.len()));
        true
    }

    /// Redo the newest undone step of either kind: true if it was a joint / cut-plane edit.
    pub fn redo_edit_if_newer(&mut self) -> bool {
        let edit = self.mouse.edit_redo.last().map(|e| e.0);
        let model = self.mouse.model_redo_times.last().copied();
        let take_edit = match (edit, model) {
            (Some(e), Some(m)) => e > m || self.history.redo.is_empty(),
            (Some(_), None) => true,
            _ => false,
        };
        if !take_edit {
            if self.mouse.model_redo_times.pop().is_some() {
                self.mouse.model_undo_times.push(Instant::now());
            }
            return false;
        }
        let (_, snap) = self.mouse.edit_redo.pop().expect("checked");
        let cur = self.current_edit();
        self.mouse.edit_undo.push((Instant::now(), cur));
        self.restore_edit(snap);
        self.info("Redo: joints and cut planes");
        true
    }

    // ------------------------------------------------------------------ the Delete key

    /// Delete / Backspace (macOS): remove the current selection. Never while typing in a text box.
    pub fn delete_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.mouse.pending.is_some() || self.mouse.rename.is_some() || self.draw.active {
            return;
        }
        let pressed = ctx.input(|i| i.key_pressed(egui::Key::Delete) || (cfg!(target_os = "macos") && i.key_pressed(egui::Key::Backspace)));
        if pressed {
            self.delete_selected();
        }
    }

    /// Remove what was selected last (the Delete key and the toolbar's Delete button).
    pub fn delete_selected(&mut self) {
        match self.mouse.focus.clone() {
            DeleteFocus::Learned(id) if self.learn.open => {
                if let Some(it) = self.learn.items.iter().find(|i| i.id == id).cloned() {
                    self.mouse.pending = Some(PendingDelete::Learned(it));
                    return;
                }
            }
            DeleteFocus::Template(id) => {
                if let Some(m) = self.templates.iter().find(|m| m.id == id).cloned() {
                    self.mouse.pending = Some(PendingDelete::Template(m));
                    return;
                }
            }
            DeleteFocus::Reference(i) if self.refs.open => {
                if let Some(r) = self.refs.images.get(i) {
                    self.mouse.pending = Some(PendingDelete::Reference(r.path.clone(), r.name.clone()));
                    return;
                }
            }
            _ => {}
        }
        if let Some(item) = self.sel_item {
            self.delete_item(item);
            return;
        }
        if let Some(i) = self.sugg_sel.filter(|&i| i < self.suggestions.len()) {
            self.delete_item(SelItem::Joint(i));
            return;
        }
        if let Some(pi) = self.selected {
            self.part_action(pi, PartAction::Delete);
            return;
        }
        self.info("Nothing selected to delete: click a part, a joint or a cut plane first.");
    }

    /// Delete a joint or a cut plane (undoable).
    pub fn delete_item(&mut self, item: SelItem) {
        match item {
            SelItem::Joint(i) if i < self.suggestions.len() => {
                self.snapshot_edit();
                let s = self.suggestions.remove(i);
                self.contain_cache.clear();
                self.sel_item = None;
                self.sugg_sel = None;
                self.good(format!("Deleted joint {} (Undo brings it back)", s.name()));
            }
            SelItem::Cut(i) if i < self.suggestions.len() => {
                // a joint's own cut line: ask whether the joint goes too (Delete Both / Keep Joint)
                self.delete_cut_line(SelItem::Cut(i));
            }
            SelItem::Manual(i) if i < self.manual_cuts.len() => {
                self.snapshot_edit();
                let c = self.manual_cuts.remove(i);
                self.sel_item = None;
                self.good(format!("Deleted cut plane {} (Undo brings it back)", c.name));
            }
            _ => {}
        }
    }

    /// Apply a permanent file deletion the user confirmed.
    fn confirm_delete(&mut self, p: PendingDelete) {
        match p {
            PendingDelete::Learned(it) => match crate::learn::delete(&it) {
                Ok(()) => {
                    self.learn.thumbs.remove(&it.id);
                    self.learn.items = crate::learn::list();
                    self.templates = crate::templates::list();
                    self.good(format!("Deleted \"{}\" from the learned library", it.name));
                }
                Err(e) => self.warn(format!("Couldn't delete \"{}\": {e}", it.name)),
            },
            PendingDelete::Template(m) => match crate::templates::delete(&m) {
                Ok(()) => {
                    if self.joint_template.as_deref() == Some(m.id.as_str()) {
                        self.joint_template = None;
                    }
                    self.templates = crate::templates::list();
                    self.good(format!("Deleted template {}", m.name));
                }
                Err(e) => self.warn(format!("Couldn't delete template {}: {e}", m.name)),
            },
            PendingDelete::Reference(path, name) => match std::fs::remove_file(&path) {
                Ok(()) => {
                    if let Some(i) = self.refs.images.iter().position(|r| r.path == path) {
                        self.refs.images.remove(i);
                    }
                    self.refs.sel = self.refs.sel.min(self.refs.images.len().saturating_sub(1));
                    self.good(format!("Deleted reference picture {name}"));
                }
                Err(e) => self.warn(format!("Couldn't delete {name}: {e}")),
            },
        }
        self.mouse.focus = DeleteFocus::Scene;
    }

    /// The confirmation box for permanent deletions and the part rename box.
    pub fn mouse_windows(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.mouse.pending.clone() {
            let mut answer = None;
            egui::Window::new("Delete permanently?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(format!("This deletes {} from your computer.", p.what()));
                    ui.label(RichText::new("It can't be undone.").color(Color32::from_rgb(255, 170, 120)));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new("🗑 Delete").strong().color(Color32::WHITE)).fill(Color32::from_rgb(170, 50, 45))).clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                });
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
            match answer {
                Some(true) => {
                    self.mouse.pending = None;
                    self.confirm_delete(p);
                }
                Some(false) => self.mouse.pending = None,
                None => {}
            }
        }
        if let Some((i, mut text)) = self.mouse.rename.clone() {
            let mut done = None;
            egui::Window::new("Rename part").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
                let r = ui.text_edit_singleline(&mut text);
                r.request_focus();
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => {
                    let name = text.trim().to_string();
                    if !name.is_empty() {
                        self.push_undo();
                        if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(i)) {
                            p.name = name.clone();
                        }
                        self.good(format!("Renamed to {name}"));
                    }
                    self.mouse.rename = None;
                }
                Some(false) => self.mouse.rename = None,
                None => self.mouse.rename = Some((i, text)),
            }
        }
    }

    // ------------------------------------------------------------------ part and joint actions

    pub fn part_action(&mut self, pi: usize, a: PartAction) {
        let Some(part) = self.model.as_ref().and_then(|m| m.parts.get(pi)).cloned() else { return };
        self.mouse.focus = DeleteFocus::Scene;
        match a {
            PartAction::Select => {
                self.selected = Some(pi);
                self.sel_item = None;
            }
            PartAction::Frame => {
                let (lo, hi) = part.bounds();
                self.cam.frame(lo, hi);
            }
            PartAction::Rename => self.mouse.rename = Some((pi, part.name.clone())),
            PartAction::Duplicate => {
                self.push_undo();
                let (lo, hi) = part.bounds();
                let dx = (hi[0] - lo[0]) + 4.0;
                let mut copy = part.clone();
                copy.name = format!("{} copy", part.name);
                for p in copy.positions.iter_mut() {
                    p[0] += dx;
                }
                copy.pivot[0] += dx;
                if let Some(m) = self.model.as_mut() {
                    m.parts.push(copy);
                    self.selected = Some(m.parts.len() - 1);
                }
                self.good(format!("Duplicated {} (placed beside it)", part.name));
            }
            PartAction::Mirror => {
                self.push_undo();
                let cx = self.model.as_ref().map(|m| {
                    let (lo, hi) = m.bounds();
                    (lo[0] + hi[0]) * 0.5
                });
                let cx = cx.unwrap_or(0.0);
                let mut copy = part.clone();
                copy.name = mirrored_name(&part.name);
                for p in copy.positions.iter_mut() {
                    p[0] = 2.0 * cx - p[0];
                }
                copy.pivot[0] = 2.0 * cx - copy.pivot[0];
                // mirroring turns the surface inside out: flip every triangle back
                for t in copy.tris.iter_mut() {
                    t.swap(1, 2);
                }
                copy.pose = [part.pose[0], -part.pose[1], -part.pose[2]];
                if let Some(m) = self.model.as_mut() {
                    m.parts.push(copy);
                    self.selected = Some(m.parts.len() - 1);
                }
                self.good(format!("Mirrored {} across the centre line", part.name));
            }
            PartAction::ResetTransform => {
                self.push_undo();
                if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(pi)) {
                    p.pose = [0.0; 3];
                }
                self.good(format!("{}: pose reset", part.name));
            }
            PartAction::Hide => {
                if let Some(p) = self.model.as_mut().and_then(|m| m.parts.get_mut(pi)) {
                    p.visible = false;
                }
                if self.selected == Some(pi) {
                    self.selected = None;
                }
            }
            PartAction::Isolate => {
                if let Some(m) = self.model.as_mut() {
                    for (k, p) in m.parts.iter_mut().enumerate() {
                        p.visible = k == pi;
                    }
                }
                self.info(format!("Showing only {} (Show all brings the rest back)", part.name));
            }
            PartAction::Delete => {
                if self.model.as_ref().map(|m| m.parts.len() <= 1).unwrap_or(true) {
                    self.warn("That's the only part left. Load or import something else instead.");
                    return;
                }
                self.push_undo();
                if let Some(m) = self.model.as_mut() {
                    m.parts.remove(pi);
                    // parent links point at indices: drop the deleted one, shift the ones after it
                    for p in m.parts.iter_mut() {
                        p.parent = match p.parent {
                            Some(x) if x == pi => None,
                            Some(x) if x > pi => Some(x - 1),
                            other => other,
                        };
                    }
                }
                self.selected = None;
                self.collisions.clear();
                self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                self.good(format!("Deleted part {} (Undo brings it back)", part.name));
            }
        }
    }

    pub fn joint_action(&mut self, i: usize, a: JointAction) {
        if i >= self.suggestions.len() {
            return;
        }
        self.mouse.focus = DeleteFocus::Scene;
        match a {
            JointAction::Select => {
                self.sugg_sel = Some(i);
                self.sel_item = Some(SelItem::Joint(i));
            }
            JointAction::Snap => {
                let c = self.clearance();
                self.snap_selected(i, c);
            }
            JointAction::Mirror => {
                self.snapshot_edit();
                self.sel_item = Some(SelItem::Joint(i));
                self.mirror_selected();
            }
            JointAction::ResetCut => {
                self.snapshot_edit();
                let s = &mut self.suggestions[i];
                s.cut_free = None;
                s.cut_offset = 0.0;
                s.linked = true;
                let n = s.name();
                self.good(format!("{n}: the cut plane follows the joint again"));
            }
            JointAction::Duplicate => {
                self.snapshot_edit();
                let mut s = self.suggestions[i].clone();
                s.point[0] += 4.0;
                s.locked = true;
                s.source = "hand-placed";
                let n = s.name();
                self.suggestions.push(s);
                let j = self.suggestions.len() - 1;
                self.sugg_sel = Some(j);
                self.sel_item = Some(SelItem::Joint(j));
                self.after_joint_edit(j);
                self.good(format!("Duplicated {n} (4 mm to the side: drag it into place)"));
            }
            JointAction::Toggle => {
                self.snapshot_edit();
                let s = &mut self.suggestions[i];
                s.enabled = !s.enabled;
            }
            JointAction::Delete => self.delete_item(SelItem::Joint(i)),
        }
    }

    /// Frame Selected: the selected part, else the selected joint or cut plane, else everything.
    pub fn frame_selected(&mut self) {
        if let Some(p) = self.selected.and_then(|i| self.model.as_ref().and_then(|m| m.parts.get(i))) {
            let (lo, hi) = p.bounds();
            self.cam.frame(lo, hi);
            return;
        }
        let item_point = match self.sel_item {
            Some(SelItem::Joint(i)) | Some(SelItem::Cut(i)) => self.suggestions.get(i).map(|s| s.pivot()),
            Some(SelItem::Manual(i)) => self.manual_cuts.get(i).map(|c| c.point),
            None => self.sugg_sel.and_then(|i| self.suggestions.get(i)).map(|s| s.pivot()),
        };
        match item_point {
            Some(c) => self.cam.frame(sub(c, [12.0; 3]), add(c, [12.0; 3])),
            None => self.frame_model(),
        }
    }

    /// Right-click menu in the 3D view, for whatever was under the pointer.
    pub fn viewport_menu(&mut self, ui: &mut egui::Ui) {
        match self.mouse.ctx_target {
            Some(CtxTarget::Part(pi)) => {
                let name = self.model.as_ref().and_then(|m| m.parts.get(pi)).map(|p| p.name.clone()).unwrap_or_default();
                if let Some(a) = part_menu(ui, &name) {
                    self.part_action(pi, a);
                }
            }
            Some(CtxTarget::Item(SelItem::Joint(i))) | Some(CtxTarget::Item(SelItem::Cut(i))) => {
                let (name, en) = self.suggestions.get(i).map(|s| (s.name(), s.enabled)).unwrap_or_default();
                if let Some(a) = joint_menu(ui, &name, en) {
                    self.joint_action(i, a);
                }
            }
            Some(CtxTarget::Item(SelItem::Manual(i))) => {
                let name = self.manual_cuts.get(i).map(|c| c.name.clone()).unwrap_or_default();
                ui.label(RichText::new(format!("Cut plane · {name}")).strong());
                ui.separator();
                if ui.button("Select").clicked() {
                    self.sel_item = Some(SelItem::Manual(i));
                    ui.close_menu();
                }
                if ui.button("Mirror Left ↔ Right").clicked() {
                    self.snapshot_edit();
                    self.sel_item = Some(SelItem::Manual(i));
                    self.mirror_selected();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(RichText::new("🗑 Delete").color(Color32::from_rgb(255, 120, 110))).clicked() {
                    self.delete_item(SelItem::Manual(i));
                    ui.close_menu();
                }
            }
            _ => {
                ui.label(RichText::new("View").strong());
                ui.separator();
                if ui.button("Frame all").clicked() {
                    self.frame_model();
                    ui.close_menu();
                }
                if ui.button("Show all parts").clicked() {
                    if let Some(m) = self.model.as_mut() {
                        m.parts.iter_mut().for_each(|p| p.visible = true);
                    }
                    ui.close_menu();
                }
                if ui.button("Deselect").clicked() {
                    self.selected = None;
                    self.sel_item = None;
                    ui.close_menu();
                }
                ui.separator();
                if ui.add_enabled(!self.history.undo.is_empty() || !self.mouse.edit_undo.is_empty(), egui::Button::new("Undo")).clicked() {
                    self.do_undo();
                    ui.close_menu();
                }
                if ui.add_enabled(!self.history.redo.is_empty() || !self.mouse.edit_redo.is_empty(), egui::Button::new("Redo")).clicked() {
                    self.do_redo();
                    ui.close_menu();
                }
            }
        }
    }

    /// Plan-editing buttons for the Tools row: Add Cut, Add Ball Joint, X-Ray, Symmetry.
    pub fn edit_toolbar(&mut self, row: &mut egui::Ui) {
        row.separator();
        if row.button("+ Cut").on_hover_text("Add Cut: a new cut line across the selected part (Step 3)").clicked() {
            self.tab = Tab::Cut;
            self.add_cut_line();
        }
        if row.selectable_label(self.steps.place_ball, "+ Ball").on_hover_text("Add Ball Joint: then click on the model (or select a cut line first to snap to it)").clicked() {
            self.steps.place_ball = !self.steps.place_ball;
            if self.steps.place_ball && !matches!(self.tab, Tab::Cut | Tab::Joints) {
                self.tab = Tab::Cut;
            }
        }
        if row.selectable_label(self.steps.ghost > 0.0, "X-Ray").on_hover_text("Ghost mesh: see joints, sockets and pin channels inside (set how see-through in Check Clearances, Step 5)").clicked() {
            self.steps.ghost = if self.steps.ghost > 0.0 { 0.0 } else { 0.6 };
        }
        if row.selectable_label(self.steps.symmetry, "L↔R").on_hover_text("Symmetry lock (on by default): editing a joint on one side mirrors it onto the other").clicked() {
            self.steps.symmetry = !self.steps.symmetry;
        }
    }

    /// The viewport toolbar's mouse controls (second row): Orbit / Pan, Frame Selected, Undo, Redo, Delete.
    pub fn mouse_toolbar(&mut self, row: &mut egui::Ui) {
        if row.selectable_label(self.mouse.nav == NavMode::Orbit, "Orbit").on_hover_text("Left-drag on empty space turns the view (right-drag always orbits)").clicked() {
            self.mouse.nav = NavMode::Orbit;
        }
        if row.selectable_label(self.mouse.nav == NavMode::Pan, "Pan").on_hover_text("Left-drag on empty space slides the view (middle-drag or Shift+right-drag always pans)").clicked() {
            self.mouse.nav = NavMode::Pan;
        }
        if row.button("⛶ Frame Selected").on_hover_text("Fit the selected part or joint in view (everything if nothing is selected)").clicked() {
            self.frame_selected();
        }
        row.separator();
        let can_undo = !self.history.undo.is_empty() || !self.mouse.edit_undo.is_empty();
        let can_redo = !self.history.redo.is_empty() || !self.mouse.edit_redo.is_empty();
        if row.add_enabled(can_undo, egui::Button::new("Undo")).on_hover_text("Undo (Ctrl+Z)").clicked() {
            self.do_undo();
        }
        if row.add_enabled(can_redo, egui::Button::new("Redo")).on_hover_text("Redo (Ctrl+Y)").clicked() {
            self.do_redo();
        }
        let has_sel = self.selected.is_some() || self.sel_item.is_some() || self.sugg_sel.is_some() || self.mouse.focus != DeleteFocus::Scene;
        if row.add_enabled(has_sel, egui::Button::new("🗑 Delete")).on_hover_text("Delete the selected part, joint or cut plane (Delete key)").clicked() {
            self.delete_selected();
        }
    }
}

impl App {
    /// Scripted check (`--delete-demo`): delete a part and a joint the way the Delete key does, then
    /// undo / redo them in order, and report the outcome in the status bar (and on stdout).
    pub fn delete_demo(&mut self) {
        let Some(model) = self.model.clone() else { return };
        let parts0 = model.parts.len();
        let head = model.parts.iter().position(|p| p.name == "Head").unwrap_or(0);
        let mut ok = Vec::new();
        // 1. a part
        self.selected = Some(head);
        self.mouse.focus = DeleteFocus::Scene;
        self.delete_selected();
        ok.push(("delete part", self.model.as_ref().map(|m| m.parts.len()) == Some(parts0 - 1)));
        // 2. a joint, deleted after the part
        let s = Suggestion::new(crate::anatomy::Region::Elbow, 1, [20.0, 86.0, 0.0], [0.0, -1.0, 0.0], 4.0, "demo");
        self.suggestions.push(s);
        let n0 = self.suggestions.len();
        self.sel_item = Some(SelItem::Joint(n0 - 1));
        self.delete_selected();
        ok.push(("delete joint", self.suggestions.len() == n0 - 1));
        // 3. undo brings the joint back first (newest), then the part
        self.do_undo();
        ok.push(("undo joint", self.suggestions.len() == n0));
        self.do_undo();
        ok.push(("undo part", self.model.as_ref().map(|m| m.parts.len()) == Some(parts0)));
        // 4. redo re-deletes the part first, then the joint
        self.do_redo();
        ok.push(("redo part", self.model.as_ref().map(|m| m.parts.len()) == Some(parts0 - 1)));
        self.do_redo();
        ok.push(("redo joint", self.suggestions.len() == n0 - 1));
        // back to the start for the picture
        self.do_undo();
        self.do_undo();
        self.suggestions.clear();
        let all = ok.iter().all(|o| o.1);
        let msg = format!(
            "Delete check: {} ({})",
            if all { "all OK" } else { "FAILED" },
            ok.iter().map(|(n, k)| format!("{n} {}", if *k { "ok" } else { "FAILED" })).collect::<Vec<_>>().join(", ")
        );
        println!("{msg}");
        if all {
            self.good(msg);
        } else {
            self.warn(msg);
        }
    }
}

/// "Arm L" <-> "Arm R", "Left Hand" <-> "Right Hand"; otherwise "<name> (mirror)".
pub fn mirrored_name(name: &str) -> String {
    for (a, b) in [(" L", " R"), (" R", " L")] {
        if let Some(stem) = name.strip_suffix(a) {
            return format!("{stem}{b}");
        }
    }
    for (a, b) in [("Left", "Right"), ("Right", "Left")] {
        if name.contains(a) {
            return name.replacen(a, b, 1);
        }
    }
    format!("{name} (mirror)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_names() {
        assert_eq!(mirrored_name("Upper Arm L"), "Upper Arm R");
        assert_eq!(mirrored_name("Hand R"), "Hand L");
        assert_eq!(mirrored_name("Left Boot"), "Right Boot");
        assert_eq!(mirrored_name("Torso"), "Torso (mirror)");
    }
}
