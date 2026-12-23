//! The floating icon toolbar in the 3D view, Photoshop-style.
//!
//! * Every viewport command is a small painted icon button (no rows of text buttons).
//! * **Drag any icon** with the left mouse button onto another spot to move it there; the order is
//!   saved in the user's config and restored on the next start.
//! * **Right-click an icon** to hide it or open **Customize Toolbar…** (also in the View menu): there
//!   every icon is shown, a click switches it on or off, dragging moves it, and **Reset to Default**
//!   puts everything back.
//! * **Drag the grip** (the dotted handle on the left) to move the whole toolbar anywhere in the 3D
//!   view; double-click the grip to dock it back at the top-left.
//!
//! The layout maths and the layout model are pure data so they can be unit-tested.

use crate::app::*;
use crate::mesh::FIGURE_HEIGHT_MM;
use crate::mouse_ui::{DeleteFocus, NavMode};
use crate::render::Shading;
use crate::xform::Mode as GizmoMode;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f32::consts::PI;

pub const TILE: f32 = 26.0;
pub const GAP: f32 = 2.0;
pub const PAD: f32 = 4.0;
pub const GRIP_W: f32 = 14.0;
pub const EXPLODE_W: f32 = 112.0;
pub const HEADER_H: f32 = 20.0;
pub const FOOTER_H: f32 = 30.0;
/// Pointer travel (points) before a press on an icon becomes a drag instead of a click.
pub const DRAG_START: f32 = 6.0;

// --------------------------------------------------------------------------------------------- tools

/// Every button the 3D-view toolbar can hold, in the default order.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ToolId {
    Solid,
    Wireframe,
    XRay,
    FrameAll,
    Front,
    Side,
    Back,
    Top,
    Orbit,
    Pan,
    Move,
    Rotate,
    Scale,
    DrawCut,
    AddCut,
    AddBall,
    Ghost,
    Symmetry,
    FrameSelected,
    Undo,
    Redo,
    Delete,
}

impl ToolId {
    /// Default order (and the order "Reset to Default" restores).
    pub const ALL: [ToolId; 22] = [
        ToolId::Solid,
        ToolId::Wireframe,
        ToolId::XRay,
        ToolId::FrameAll,
        ToolId::Front,
        ToolId::Side,
        ToolId::Back,
        ToolId::Top,
        ToolId::Orbit,
        ToolId::Pan,
        ToolId::Move,
        ToolId::Rotate,
        ToolId::Scale,
        ToolId::DrawCut,
        ToolId::AddCut,
        ToolId::AddBall,
        ToolId::Ghost,
        ToolId::Symmetry,
        ToolId::FrameSelected,
        ToolId::Undo,
        ToolId::Redo,
        ToolId::Delete,
    ];

    /// Stable key saved in the config file.
    pub fn key(self) -> &'static str {
        match self {
            ToolId::Solid => "solid",
            ToolId::Wireframe => "wireframe",
            ToolId::XRay => "xray",
            ToolId::FrameAll => "frame_all",
            ToolId::Front => "view_front",
            ToolId::Side => "view_side",
            ToolId::Back => "view_back",
            ToolId::Top => "view_top",
            ToolId::Orbit => "orbit",
            ToolId::Pan => "pan",
            ToolId::Move => "move",
            ToolId::Rotate => "rotate",
            ToolId::Scale => "scale",
            ToolId::DrawCut => "draw_cut",
            ToolId::AddCut => "add_cut",
            ToolId::AddBall => "add_ball",
            ToolId::Ghost => "ghost",
            ToolId::Symmetry => "symmetry",
            ToolId::FrameSelected => "frame_selected",
            ToolId::Undo => "undo",
            ToolId::Redo => "redo",
            ToolId::Delete => "delete",
        }
    }

    pub fn from_key(s: &str) -> Option<ToolId> {
        ToolId::ALL.iter().copied().find(|t| t.key() == s)
    }

    /// Short name shown in tooltips and menus.
    pub fn label(self) -> &'static str {
        match self {
            ToolId::Solid => "Solid View",
            ToolId::Wireframe => "Wireframe View",
            ToolId::XRay => "X-Ray View",
            ToolId::FrameAll => "Frame All",
            ToolId::Front => "Front View",
            ToolId::Side => "Side View",
            ToolId::Back => "Back View",
            ToolId::Top => "Top View",
            ToolId::Orbit => "Orbit Tool",
            ToolId::Pan => "Pan Tool",
            ToolId::Move => "Move Gizmo",
            ToolId::Rotate => "Rotate Gizmo",
            ToolId::Scale => "Scale Gizmo",
            ToolId::DrawCut => "Draw Cut Line / Lasso",
            ToolId::AddCut => "Add Cut Line",
            ToolId::AddBall => "Place Ball Joint",
            ToolId::Ghost => "See-Through Joints (Ghost)",
            ToolId::Symmetry => "Symmetry Lock L↔R",
            ToolId::FrameSelected => "Frame Selected",
            ToolId::Undo => "Undo",
            ToolId::Redo => "Redo",
            ToolId::Delete => "Delete Selected",
        }
    }

    /// One-line explanation for the hover tooltip.
    pub fn hint(self) -> &'static str {
        match self {
            ToolId::Solid => "Shaded solid model",
            ToolId::Wireframe => "Show the triangle edges only",
            ToolId::XRay => "See through the model",
            ToolId::FrameAll => "Fit the whole figure in the view (F)",
            ToolId::Front => "Look at the front",
            ToolId::Side => "Look at the side",
            ToolId::Back => "Look at the back",
            ToolId::Top => "Look from above",
            ToolId::Orbit => "Left-drag on empty space turns the view (right-drag always orbits)",
            ToolId::Pan => "Left-drag on empty space slides the view (middle-drag or Shift+right-drag always pans)",
            ToolId::Move => "Move gizmo (W)",
            ToolId::Rotate => "Rotate gizmo (E)",
            ToolId::Scale => "Scale gizmo (R)",
            ToolId::DrawCut => "Draw on the model with the mouse, a pen or touch. Enter applies, Esc clears, Ctrl+Z undoes",
            ToolId::AddCut => "Add a cut line across the selected part (Step 3)",
            ToolId::AddBall => "Then click the model (or select a cut line first) to drop a ball joint",
            ToolId::Ghost => "Ghost mesh: see joints, sockets and pin channels inside (amount in Check Clearances)",
            ToolId::Symmetry => "Editing a joint or cut on one side mirrors it onto the other",
            ToolId::FrameSelected => "Fit the selected part or joint in view (F)",
            ToolId::Undo => "Ctrl+Z",
            ToolId::Redo => "Ctrl+Y",
            ToolId::Delete => "Remove the selected part, joint or cut plane (Delete key)",
        }
    }
}

// ---------------------------------------------------------------------------------------- the layout

fn default_order() -> Vec<String> {
    ToolId::ALL.iter().map(|t| t.key().to_string()).collect()
}

/// The saved arrangement of the toolbar: icon order, hidden icons and where the bar sits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolbarLayout {
    /// Every tool key: visible icons first (in their order), then the hidden ones.
    #[serde(default = "default_order")]
    pub order: Vec<String>,
    /// Keys of the icons switched off in Customize Toolbar.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// Offset of the floating bar from its home at the top-left of the 3D view (points).
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
}

impl Default for ToolbarLayout {
    fn default() -> Self {
        Self { order: default_order(), hidden: Vec::new(), pos: None }
    }
}

impl ToolbarLayout {
    /// Repair a loaded layout: drop unknown or duplicate keys, add tools that are new in this
    /// version (visible, at the end of the row), and keep every visible icon ahead of hidden ones.
    pub fn normalize(&mut self) {
        self.hidden.retain(|k| ToolId::from_key(k).is_some());
        self.hidden.sort_by_key(|k| ToolId::from_key(k).map(rank).unwrap_or(usize::MAX));
        self.hidden.dedup();
        let mut vis: Vec<String> = Vec::new();
        for k in self.order.drain(..) {
            if ToolId::from_key(&k).is_some() && !self.hidden.contains(&k) && !vis.contains(&k) {
                vis.push(k);
            }
        }
        for t in ToolId::ALL {
            let k = t.key().to_string();
            if !vis.contains(&k) && !self.hidden.contains(&k) {
                vis.push(k);
            }
        }
        // at least one icon always stays on the bar
        if vis.is_empty() {
            let k = ToolId::ALL[0].key().to_string();
            self.hidden.retain(|h| h != &k);
            vis.push(k);
        }
        self.order = vis;
        for k in &self.hidden {
            self.order.push(k.clone());
        }
    }

    /// The icons shown on the bar, in order.
    pub fn visible(&self) -> Vec<ToolId> {
        self.order.iter().filter(|k| !self.hidden.contains(k)).filter_map(|k| ToolId::from_key(k)).collect()
    }

    /// Customize mode: the visible icons first, then the hidden ones (in default order).
    pub fn customize_list(&self) -> Vec<ToolId> {
        let mut v = self.visible();
        for t in ToolId::ALL {
            if self.is_hidden(t) {
                v.push(t);
            }
        }
        v
    }

    pub fn is_hidden(&self, id: ToolId) -> bool {
        self.hidden.iter().any(|k| k == id.key())
    }

    pub fn visible_count(&self) -> usize {
        self.order.len() - self.hidden.len()
    }

    /// Hide an icon (the last visible icon cannot be hidden).
    pub fn hide(&mut self, id: ToolId) {
        if self.is_hidden(id) || self.visible_count() <= 1 {
            return;
        }
        self.hidden.push(id.key().to_string());
        self.normalize();
    }

    /// Bring a hidden icon back: it joins the end of the visible row.
    pub fn show(&mut self, id: ToolId) {
        self.hidden.retain(|k| k != id.key());
        self.normalize();
    }

    pub fn toggle(&mut self, id: ToolId) {
        if self.is_hidden(id) {
            self.show(id);
        } else {
            self.hide(id);
        }
    }

    /// Move a visible icon to `to_index` in the visible list (the index counts the *other* icons:
    /// 0 = before all of them, `len-1` = after all of them).
    pub fn move_visible(&mut self, id: ToolId, to_index: usize) {
        let mut vis = self.visible();
        let Some(from) = vis.iter().position(|t| *t == id) else { return };
        vis.remove(from);
        let to = to_index.min(vis.len());
        vis.insert(to, id);
        let mut order: Vec<String> = vis.iter().map(|t| t.key().to_string()).collect();
        for k in &self.hidden {
            if !order.contains(k) {
                order.push(k.clone());
            }
        }
        self.order = order;
        self.normalize();
    }

    /// Back to the factory arrangement: every icon, default order, docked top-left.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn rank(t: ToolId) -> usize {
    ToolId::ALL.iter().position(|x| *x == t).unwrap_or(usize::MAX)
}

/// Where a dragged icon would be inserted: the number of the *other* icons (given by their tile
/// rectangles in reading order) that the pointer has already passed. Icons in rows above count as
/// passed; inside the pointer's own row, icons to its left count.
pub fn insertion_index(pointer: Pos2, others: &[Rect]) -> usize {
    let mut target = 0;
    for (k, r) in others.iter().enumerate() {
        let c = r.center();
        let before = if (pointer.y - c.y).abs() < TILE * 0.6 { c.x < pointer.x } else { c.y < pointer.y };
        if before {
            target = k + 1;
        }
    }
    target
}

// -------------------------------------------------------------------------------------- runtime state

#[derive(Default)]
pub struct ToolbarState {
    /// "Customize Toolbar" mode: all icons are shown; click to show/hide, drag to move.
    pub customize: bool,
    /// Icon being dragged to a new place.
    pub drag: Option<DragState>,
    /// The whole bar being moved by its grip.
    pub moving: Option<MovingState>,
}

pub struct DragState {
    pub id: ToolId,
    pub press: Pos2,
    pub grab: Vec2,
    pub active: bool,
}

#[derive(Clone, Copy)]
pub struct MovingState {
    /// Where inside the bar the pointer grabbed it.
    pub grab: Vec2,
}

// --------------------------------------------------------------------------------------- bar geometry

/// Bar-local geometry of the floating toolbar (points from the bar's top-left corner).
#[derive(Clone, Debug, PartialEq)]
pub struct BarLayout {
    pub bar_w: f32,
    pub bar_h: f32,
    /// Top-left of every displayed icon tile, in display order.
    pub positions: Vec<Pos2>,
    /// Top-left of the Explode slider control (normal mode only).
    pub explode: Option<Pos2>,
    /// Bar-local footer rectangle with Done / Reset (customize mode only).
    pub footer: Option<Rect>,
    /// Bar-local y of the customize hint line.
    pub header_y: f32,
    pub cols: usize,
}

/// Lay the bar out inside `avail_w` points: icons flow left to right and wrap to a new row when
/// they run out of room; the Explode control rides at the end of the last row if it fits.
pub fn compute_layout(n_icons: usize, customize: bool, avail_w: f32) -> BarLayout {
    let avail_w = avail_w.max(GRIP_W + 2.0 * PAD + TILE);
    let cols = (((avail_w - GRIP_W - 2.0 * PAD + GAP) / (TILE + GAP)).floor() as usize).max(1);
    let x0 = GRIP_W + PAD;
    let tiles_top = PAD + if customize { HEADER_H } else { 0.0 };
    let mut positions = Vec::with_capacity(n_icons);
    let mut max_w = x0 + TILE;
    let mut row = 0usize;
    let mut col = 0usize;
    for _ in 0..n_icons {
        if col == cols {
            row += 1;
            col = 0;
        }
        positions.push(pos2(x0 + col as f32 * (TILE + GAP), tiles_top + row as f32 * (TILE + GAP)));
        col += 1;
        max_w = max_w.max(x0 + col as f32 * (TILE + GAP) - GAP);
    }
    let mut rows = if n_icons == 0 { 0 } else { row + 1 };
    let mut explode = None;
    if !customize {
        // The Explode control sits after the icons: at the end of the last row if it fits there,
        // otherwise at the start of a fresh row.
        let placed = if n_icons > 0 && col > 0 {
            let used = x0 + col as f32 * (TILE + GAP) - GAP;
            if used + GAP + EXPLODE_W <= avail_w - PAD {
                Some((used + GAP, tiles_top + row as f32 * (TILE + GAP), row))
            } else {
                None
            }
        } else {
            None
        };
        let (ex, ey, erow) = match placed {
            Some(p) => p,
            None => {
                if n_icons > 0 && col > 0 {
                    row += 1;
                }
                (x0, tiles_top + row as f32 * (TILE + GAP), row)
            }
        };
        explode = Some(pos2(ex, ey));
        max_w = max_w.max(ex + EXPLODE_W);
        rows = rows.max(erow + 1);
    }
    let grid_h = if rows == 0 { 0.0 } else { rows as f32 * (TILE + GAP) - GAP };
    let mut footer = None;
    let mut footer_extra = 0.0;
    if customize {
        // room for the Done / Reset buttons and the "n of 22 shown" note
        max_w = max_w.max(x0 + 310.0);
        footer = Some(Rect::from_min_size(pos2(x0, tiles_top + grid_h + 5.0), vec2(max_w - x0, FOOTER_H - 4.0)));
        footer_extra = FOOTER_H;
    }
    let bar_h = tiles_top + grid_h + footer_extra + PAD;
    let bar_w = max_w + PAD;
    BarLayout { bar_w, bar_h, positions, explode, footer, header_y: PAD + HEADER_H * 0.5, cols }
}

// -------------------------------------------------------------------------------------- app actions

impl App {
    /// Run the command behind a toolbar icon.
    pub fn apply_tool(&mut self, id: ToolId) {
        match id {
            ToolId::Solid => self.shading = Shading::Solid,
            ToolId::Wireframe => self.shading = Shading::Wireframe,
            ToolId::XRay => self.shading = Shading::XRay,
            ToolId::FrameAll => self.frame_model(),
            ToolId::Front | ToolId::Side | ToolId::Back | ToolId::Top => {
                let (yaw, pitch) = match id {
                    ToolId::Front => (0.0, 5.0),
                    ToolId::Side => (90.0, 5.0),
                    ToolId::Back => (180.0, 5.0),
                    _ => (0.0, 89.0),
                };
                self.cam.yaw = yaw;
                self.cam.pitch = pitch;
            }
            ToolId::Orbit => self.mouse.nav = NavMode::Orbit,
            ToolId::Pan => self.mouse.nav = NavMode::Pan,
            ToolId::Move | ToolId::Rotate | ToolId::Scale => {
                self.gizmo_mode = match id {
                    ToolId::Move => GizmoMode::Move,
                    ToolId::Rotate => GizmoMode::Rotate,
                    _ => GizmoMode::Scale,
                };
                self.draw.active = false;
            }
            ToolId::DrawCut => {
                self.draw.active = !self.draw.active;
                self.brush_on = false;
                if self.draw.active && self.tab != Tab::Cut {
                    self.tab = Tab::Cut;
                }
            }
            ToolId::AddCut => {
                self.tab = Tab::Cut;
                self.add_cut_line();
            }
            ToolId::AddBall => {
                self.steps.place_ball = !self.steps.place_ball;
                if self.steps.place_ball && !matches!(self.tab, Tab::Cut | Tab::Joints) {
                    self.tab = Tab::Cut;
                }
            }
            ToolId::Ghost => {
                self.steps.ghost = if self.steps.ghost > 0.0 { 0.0 } else { 0.6 };
            }
            ToolId::Symmetry => self.steps.symmetry = !self.steps.symmetry,
            ToolId::FrameSelected => self.frame_selected(),
            ToolId::Undo => self.do_undo(),
            ToolId::Redo => self.do_redo(),
            ToolId::Delete => self.delete_selected(),
        }
    }

    /// Is the toggle behind this icon currently on?
    pub fn tool_active(&self, id: ToolId) -> bool {
        match id {
            ToolId::Solid => self.shading == Shading::Solid,
            ToolId::Wireframe => self.shading == Shading::Wireframe,
            ToolId::XRay => self.shading == Shading::XRay,
            ToolId::Orbit => self.mouse.nav == NavMode::Orbit,
            ToolId::Pan => self.mouse.nav == NavMode::Pan,
            ToolId::Move => !self.draw.active && self.gizmo_mode == GizmoMode::Move,
            ToolId::Rotate => !self.draw.active && self.gizmo_mode == GizmoMode::Rotate,
            ToolId::Scale => !self.draw.active && self.gizmo_mode == GizmoMode::Scale,
            ToolId::DrawCut => self.draw.active,
            ToolId::AddBall => self.steps.place_ball,
            ToolId::Ghost => self.steps.ghost > 0.0,
            ToolId::Symmetry => self.steps.symmetry,
            _ => false,
        }
    }

    /// Can this icon be used right now? (Undo / Redo / Delete grey out when there is nothing to act on.)
    pub fn tool_enabled(&self, id: ToolId) -> bool {
        match id {
            ToolId::Undo => !self.history.undo.is_empty() || !self.mouse.edit_undo.is_empty(),
            ToolId::Redo => !self.history.redo.is_empty() || !self.mouse.edit_redo.is_empty(),
            ToolId::Delete => self.selected.is_some() || self.sel_item.is_some() || self.sugg_sel.is_some() || self.mouse.focus != DeleteFocus::Scene,
            _ => true,
        }
    }

    /// One-click sample generators (also reachable from File › Samples and the Scene panel's New menu).
    pub fn new_test_figure(&mut self) {
        self.push_undo();
        self.load_model(crate::mesh::test_figure(), "Test Figure ready (140 mm / 5.5 in)");
        if self.blender_ready() {
            self.send_model_job("check", json!({"normalize": true, "height_mm": FIGURE_HEIGHT_MM}), "check");
        }
    }

    pub fn new_limb_block(&mut self) {
        let c = self.clearance();
        self.push_undo();
        self.load_model(crate::mesh::limb_block(c, 5.0), &format!("Limb Block ready: 5 mm peg, {c:.2} mm gap"));
    }

    pub fn new_tolerance_strip(&mut self) {
        let (a, b) = (self.calib_from, self.calib_to);
        self.push_undo();
        self.load_model(crate::mesh::calibration_strip(5.0, a, b, 0.05), &format!("Calibration strip ready: {a:.2}–{b:.2} mm in 0.05 mm steps"));
    }

    /// Put the toolbar layout back to the factory default and save it.
    pub fn reset_toolbar(&mut self) {
        self.config.toolbar.reset();
        self.mouse.toolbar.drag = None;
        self.mouse.toolbar.moving = None;
        self.save_config();
        self.info("Toolbar reset to default: every icon back in its original place");
    }

    /// Draw the floating toolbar over the 3D view, handle dragging / hiding / customize mode.
    /// Returns the y of the bar's bottom edge, measured from the top of the 3D view.
    pub fn viewport_toolbar(&mut self, ui: &mut egui::Ui, rect: Rect, painter: &Painter) -> f32 {
        let customize = self.mouse.toolbar.customize;
        let mut layout = self.config.toolbar.clone();
        layout.normalize();
        let displayed: Vec<ToolId> = if customize { layout.customize_list() } else { layout.visible() };
        let avail_w = (rect.width() - 20.0).max(240.0);
        let lay = compute_layout(displayed.len(), customize, avail_w);

        // position: home is the top-left corner of the 3D view, or wherever the grip was left
        let home = rect.left_top() + vec2(10.0, 8.0);
        let raw = match layout.pos {
            Some([dx, dy]) => home + vec2(dx, dy),
            None => home,
        };
        let clamp_x = |x: f32| x.clamp(rect.left() + 4.0, (rect.right() - lay.bar_w - 4.0).max(rect.left() + 4.0));
        let clamp_y = |y: f32| y.clamp(rect.top() + 4.0, (rect.bottom() - lay.bar_h - 4.0).max(rect.top() + 4.0));
        let origin = pos2(clamp_x(raw.x), clamp_y(raw.y));
        let bar = Rect::from_min_size(origin, vec2(lay.bar_w, lay.bar_h));

        // background: soft shadow, dark rounded panel, thin outline
        painter.rect_filled(bar.translate(vec2(0.0, 2.0)).expand(1.5), 12.0, Color32::from_black_alpha(70));
        let panel = Color32::from_rgba_unmultiplied(27, 29, 36, 244);
        painter.rect_filled(bar, 10.0, panel);
        painter.rect_stroke(bar, 10.0, Stroke::new(1.0_f32, Color32::from_rgb(66, 72, 90)), StrokeKind::Inside);

        let pointer = ui.input(|i| i.pointer.interact_pos());
        let mut save_now = false;
        let mut layout_changed = false;
        let mut hide_request: Option<ToolId> = None;
        let mut open_customize = false;
        let mut reset_request = false;
        let mut dock_request = false;

        // ---- grip: drag the whole bar around, double-click to dock it back
        let grip_rect = Rect::from_min_size(bar.min + vec2(PAD, PAD), vec2(GRIP_W - 4.0, (lay.bar_h - 2.0 * PAD).max(TILE)));
        let grip = ui.interact(grip_rect, ui.id().with("ac_toolbar_grip"), Sense::click_and_drag());
        if grip.drag_started() {
            if let Some(p) = pointer {
                self.mouse.toolbar.moving = Some(MovingState { grab: p - bar.min });
            }
        }
        if grip.dragged() {
            if let (Some(m), Some(p)) = (self.mouse.toolbar.moving.as_ref().copied(), pointer) {
                let want = p - m.grab - home;
                let ox = clamp_x(home.x + want.x) - home.x;
                let oy = clamp_y(home.y + want.y) - home.y;
                layout.pos = Some([ox, oy]);
                layout_changed = true;
            }
        }
        if grip.drag_stopped() {
            self.mouse.toolbar.moving = None;
            save_now = true;
        }
        if grip.double_clicked() {
            layout.pos = None;
            dock_request = true;
            layout_changed = true;
            save_now = true;
        }
        let grip_hot = grip.hovered() || self.mouse.toolbar.moving.is_some();
        let dot_col = if grip_hot { Color32::from_gray(225) } else { Color32::from_gray(120) };
        for row in 0..4 {
            for col in 0..2 {
                let c = grip_rect.center() + vec2(-3.0 + col as f32 * 6.0, -9.0 + row as f32 * 6.0);
                painter.circle_filled(c, 1.25, dot_col);
            }
        }
        let grip = grip.on_hover_text("Drag to move the toolbar · double-click to dock it at the top-left");
        grip.context_menu(|ui| {
            ui.label(RichText::new("3D view toolbar").strong());
            ui.separator();
            if ui.button("🧰 Customize Toolbar…").clicked() {
                open_customize = true;
                ui.close_menu();
            }
            if ui.button("📌 Dock at Top-Left").clicked() {
                dock_request = true;
                ui.close_menu();
            }
            if ui.button("↺ Reset Toolbar to Default").clicked() {
                reset_request = true;
                ui.close_menu();
            }
        });

        // ---- customize hint line
        if customize {
            painter.text(bar.min + vec2(PAD + 2.0, lay.header_y), Align2::LEFT_CENTER, "Customize Toolbar · drag to move · click an icon to show or hide", FontId::proportional(12.0), Color32::from_gray(205));
        }

        // ---- icon tiles
        let tile_rect = |i: usize| Rect::from_min_size(bar.min + lay.positions[i].to_vec2(), Vec2::splat(TILE));
        let visible_now = layout.visible();
        for (i, &id) in displayed.iter().enumerate() {
            let tile = tile_rect(i);
            let hidden_here = layout.is_hidden(id);
            let enabled = self.tool_enabled(id);
            let active = !customize && self.tool_active(id) && enabled;
            let ir = ui.interact(tile, ui.id().with(("ac_tool", id.key())), Sense::click_and_drag());
            let dragging_me = self.mouse.toolbar.drag.as_ref().map(|d| d.active && d.id == id).unwrap_or(false);

            // --- drag bookkeeping (hidden icons in customize mode are toggled, not dragged)
            let draggable = !(customize && hidden_here);
            if ir.drag_started() && draggable {
                if let Some(p) = pointer {
                    // where the button went down (not where egui's drag threshold was crossed), so the
                    // lifted icon stays right under the pointer where it was grabbed
                    let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                    self.mouse.toolbar.drag = Some(DragState { id, press, grab: press - tile.min, active: false });
                }
            }
            let mut stopped_drag = false;
            if let Some(d) = self.mouse.toolbar.drag.as_mut() {
                if d.id == id {
                    if ir.dragged() {
                        if let Some(p) = pointer {
                            if !d.active && p.distance(d.press) >= DRAG_START {
                                d.active = true;
                            }
                        }
                    }
                    if ir.drag_stopped() {
                        stopped_drag = true;
                    }
                }
            }
            // live reorder while dragging: count the other icons that sit before the pointer
            if let Some(d) = self.mouse.toolbar.drag.as_ref().filter(|d| d.active && d.id == id) {
                if let Some(p) = pointer {
                    let peers: Vec<ToolId> = if customize { visible_now.clone() } else { displayed.clone() };
                    let others: Vec<Rect> = peers.iter().copied().filter(|t| *t != id).filter_map(|t| displayed.iter().position(|x| *x == t).map(tile_rect)).collect();
                    let target = insertion_index(p, &others);
                    let before = layout.visible();
                    layout.move_visible(id, target);
                    if layout.visible() != before {
                        layout_changed = true;
                    }
                }
                let _ = d;
            }
            if stopped_drag {
                let was_active = self.mouse.toolbar.drag.as_ref().map(|d| d.active).unwrap_or(false);
                self.mouse.toolbar.drag = None;
                if was_active {
                    layout_changed = true;
                    save_now = true;
                }
            }

            // --- paint the tile
            if dragging_me {
                // the lifted icon leaves a dashed placeholder behind
                let dash = Stroke::new(1.2_f32, Color32::from_rgb(90, 98, 120));
                for (a, b) in [
                    (tile.left_top(), tile.right_top()),
                    (tile.right_top(), tile.right_bottom()),
                    (tile.right_bottom(), tile.left_bottom()),
                    (tile.left_bottom(), tile.left_top()),
                ] {
                    dashed_line(painter, a, b, dash);
                }
            } else {
                let (bg, tint) = if customize {
                    if hidden_here {
                        (if ir.hovered() { Color32::from_rgb(42, 45, 55) } else { Color32::TRANSPARENT }, Color32::from_gray(96))
                    } else {
                        (Color32::from_rgb(38, 58, 96), if ir.hovered() { Color32::WHITE } else { Color32::from_gray(232) })
                    }
                } else if active {
                    (ACCENT, Color32::from_rgb(12, 16, 24))
                } else if !enabled {
                    (Color32::from_rgb(33, 35, 43), Color32::from_gray(92))
                } else if ir.hovered() {
                    (Color32::from_rgb(62, 68, 86), Color32::WHITE)
                } else {
                    (Color32::from_rgb(38, 41, 51), Color32::from_gray(215))
                };
                if bg != Color32::TRANSPARENT {
                    painter.rect_filled(tile, 6.0, bg);
                }
                if customize && !hidden_here {
                    painter.rect_stroke(tile, 6.0, Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.75)), StrokeKind::Inside);
                }
                paint_tool_icon(painter, tile, id, tint);
                if customize {
                    if !hidden_here {
                        // a small tick: this icon is on the toolbar
                        let c = tile.right_bottom() + vec2(-8.0, -8.0);
                        let tick = Stroke::new(1.6_f32, ACCENT);
                        painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.2)], tick);
                        painter.line_segment([c + vec2(-1.0, 2.2), c + vec2(2.8, -2.4)], tick);
                    } else {
                        // a slash: hidden
                        painter.line_segment([tile.left_bottom() + vec2(6.0, -6.0), tile.right_top() + vec2(-6.0, 6.0)], Stroke::new(1.3_f32, Color32::from_rgb(150, 90, 86)));
                    }
                }
            }

            // --- click / tooltip / right-click menu
            if ir.clicked() && !dragging_me {
                if customize {
                    let before = layout.clone();
                    layout.toggle(id);
                    if layout != before {
                        layout_changed = true;
                        save_now = true;
                    }
                } else if enabled {
                    self.apply_tool(id);
                }
            }
            if self.mouse.toolbar.drag.is_none() {
                let tip = if customize {
                    if hidden_here {
                        format!("{}\nHidden — click to put it back on the toolbar", id.label())
                    } else {
                        format!("{}\n{}\nClick to hide · Drag to move", id.label(), id.hint())
                    }
                } else {
                    format!("{}\n{}\nDrag to move · right-click for more", id.label(), id.hint())
                };
                let ir = ir.on_hover_text(tip);
                ir.context_menu(|ui| {
                    ui.label(RichText::new(id.label()).strong());
                    ui.separator();
                    if customize {
                        if hidden_here && ui.button("Show on Toolbar").clicked() {
                            hide_request = Some(id);
                            ui.close_menu();
                        } else if !hidden_here && ui.button("Hide from Toolbar").clicked() {
                            hide_request = Some(id);
                            ui.close_menu();
                        }
                    } else if ui.add_enabled(layout.visible_count() > 1, egui::Button::new("Hide from Toolbar")).clicked() {
                        hide_request = Some(id);
                        ui.close_menu();
                    }
                    if ui.button("🧰 Customize Toolbar…").clicked() {
                        open_customize = true;
                        ui.close_menu();
                    }
                    if ui.button("↺ Reset Toolbar to Default").clicked() {
                        reset_request = true;
                        ui.close_menu();
                    }
                });
            }
        }

        // ---- the Explode slider (normal mode; a fixed control, not an icon you drag)
        if let Some(ex) = lay.explode {
            let ex_rect = Rect::from_min_size(bar.min + ex.to_vec2(), vec2(EXPLODE_W, TILE));
            painter.rect_filled(ex_rect, 6.0, Color32::from_rgb(38, 41, 51));
            let icon_btn = Rect::from_min_size(ex_rect.min + vec2(2.0, 5.0), Vec2::splat(18.0));
            let icon_tint = if self.explode > 0.01 { ACCENT } else { Color32::from_gray(205) };
            paint_explode_glyph(painter, icon_btn, icon_tint);
            let icon_ir = ui.interact(icon_btn, ui.id().with("ac_explode_icon"), Sense::click()).on_hover_text("Explode view — slide the parts apart to inspect joints (click here to toggle)");
            if icon_ir.clicked() {
                self.explode = if self.explode > 0.01 { 0.0 } else { 0.35 };
            }
            let slider_rect = Rect::from_min_size(ex_rect.min + vec2(20.0, 0.0), vec2(62.0, TILE));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slider_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            child.spacing_mut().slider_width = 60.0;
            child.add(egui::Slider::new(&mut self.explode, 0.0..=1.0).show_value(false)).on_hover_text("Explode: 0% = assembled, 100% = parts pulled apart");
            painter.text(ex_rect.min + vec2(EXPLODE_W - 3.0, TILE * 0.5), Align2::RIGHT_CENTER, format!("{:.0}%", self.explode * 100.0), FontId::proportional(11.5), Color32::from_gray(205));
        }

        // ---- customize footer: Done / Reset to Default / "n of 22 shown"
        if let (true, Some(f)) = (customize, lay.footer) {
            let footer_abs = f.translate(bar.min.to_vec2());
            painter.line_segment([pos2(footer_abs.left(), footer_abs.top() - 3.0), pos2(footer_abs.right(), footer_abs.top() - 3.0)], Stroke::new(1.0_f32, Color32::from_rgb(58, 63, 78)));
            let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(footer_abs).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if foot.button(RichText::new("✔ Done").strong()).on_hover_text("Close Customize Toolbar (the layout is already saved)").clicked() {
                self.mouse.toolbar.customize = false;
            }
            if foot.button("Reset to Default").on_hover_text("Put every icon back in its original place, show them all and dock the bar top-left").clicked() {
                reset_request = true;
            }
            foot.label(RichText::new(format!("{} of {} shown", layout.visible_count(), ToolId::ALL.len())).size(11.5).color(Color32::from_gray(160)));
        }

        // ---- the lifted icon follows the pointer
        if let (Some(d), Some(p)) = (self.mouse.toolbar.drag.as_ref(), pointer) {
            if d.active {
                let fr = Rect::from_min_size(p - d.grab, Vec2::splat(TILE));
                painter.rect_filled(fr.translate(vec2(0.0, 3.0)), 8.0, Color32::from_black_alpha(90));
                painter.rect_filled(fr, 7.0, Color32::from_rgb(56, 70, 104));
                painter.rect_stroke(fr, 7.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
                paint_tool_icon(painter, fr, d.id, Color32::WHITE);
            }
        }

        // ---- deferred actions (kept outside the closures that borrow the layout)
        if open_customize {
            self.mouse.toolbar.customize = true;
        }
        if dock_request {
            layout.pos = None;
        }
        if let Some(id) = hide_request {
            let before = layout.clone();
            layout.toggle(id);
            if layout != before {
                layout_changed = true;
                save_now = true;
            }
        }
        if reset_request {
            self.reset_toolbar();
        } else if layout_changed || layout != self.config.toolbar {
            self.config.toolbar = layout;
            if save_now {
                self.save_config();
            }
        }

        // bottom of the bar relative to the 3D view's top edge
        (bar.bottom() - rect.top()).max(0.0)
    }

    /// Scripted check (`--toolbar-demo`): move, hide, show, save and reset icons the way dragging and
    /// Customize Toolbar do, and report the result in the status bar (and on stdout).
    pub fn toolbar_demo(&mut self) {
        let mut lay = ToolbarLayout::default();
        let mut ok: Vec<(&str, bool)> = Vec::new();
        let n = ToolId::ALL.len();
        ok.push(("default", lay.visible() == ToolId::ALL.to_vec() && lay.visible_count() == n));

        lay.move_visible(ToolId::Delete, 0);
        lay.move_visible(ToolId::Solid, ToolId::ALL.len() - 1);
        let vis = lay.visible();
        ok.push(("move", vis.first() == Some(&ToolId::Delete) && vis.last() == Some(&ToolId::Solid) && vis.len() == n));

        lay.hide(ToolId::Wireframe);
        lay.hide(ToolId::XRay);
        ok.push(("hide", lay.is_hidden(ToolId::Wireframe) && lay.is_hidden(ToolId::XRay) && lay.visible_count() == n - 2));

        lay.show(ToolId::Wireframe);
        ok.push(("show", !lay.is_hidden(ToolId::Wireframe) && lay.visible().last() == Some(&ToolId::Wireframe) && lay.visible_count() == n - 1));

        let json = serde_json::to_string(&lay).unwrap_or_default();
        let back: ToolbarLayout = serde_json::from_str(&json).unwrap_or_default();
        ok.push(("save", back == lay && back.visible_count() == lay.visible_count()));

        lay.pos = Some([120.0, 40.0]);
        let mut all_hidden = ToolbarLayout::default();
        for t in ToolId::ALL {
            all_hidden.hide(t);
        }
        ok.push(("keep-one", all_hidden.visible_count() == 1));

        let mut r = back.clone();
        r.reset();
        ok.push(("reset", r.visible() == ToolId::ALL.to_vec() && r.hidden.is_empty() && r.pos.is_none()));

        let all = ok.iter().all(|o| o.1);
        let msg = format!("Toolbar check: {} ({})", if all { "all OK" } else { "FAILED" }, ok.iter().map(|(n, k)| format!("{n} {}", if *k { "ok" } else { "FAILED" })).collect::<Vec<_>>().join(", "));
        println!("{msg}");
        if all {
            self.good(msg);
            // Leave a rearranged bar on screen for the picture: three icons dragged to the front,
            // the four lettered view buttons hidden, and the bar moved down a little. Session only.
            let mut demo = ToolbarLayout::default();
            demo.move_visible(ToolId::Delete, 0);
            demo.move_visible(ToolId::Redo, 1);
            demo.move_visible(ToolId::Undo, 2);
            for t in [ToolId::Front, ToolId::Side, ToolId::Back, ToolId::Top] {
                demo.hide(t);
            }
            demo.pos = Some([36.0, 34.0]);
            self.config.toolbar = demo;
        } else {
            self.warn(msg);
        }
    }
}

// ---------------------------------------------------------------------------------------- painting

fn dashed_line(p: &Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    let d = b - a;
    let l = d.length();
    if l < 1.0 {
        return;
    }
    let half = (l / 4.5).ceil().max(2.0) as usize;
    for i in (0..half).step_by(2) {
        let t0 = i as f32 / half as f32;
        let t1 = ((i + 1) as f32 / half as f32).min(1.0);
        p.line_segment([a + d * t0, a + d * t1], stroke);
    }
}

/// Paint the glyph for `id` filling `tile` (the 28×28 button), centred and 18 points across.
pub fn paint_tool_icon(p: &Painter, tile: Rect, id: ToolId, tint: Color32) {
    paint_glyph(p, Rect::from_center_size(tile.center(), Vec2::splat(17.0)), id, tint);
}

fn paint_glyph(p: &Painter, g: Rect, id: ToolId, tint: Color32) {
    let s = g.width() / 24.0;
    let pt = |x: f32, y: f32| pos2(g.left() + x * s, g.top() + y * s);
    let stroke = |w: f32| Stroke::new(w * s.max(0.62), tint);
    let line = |a: (f32, f32), b: (f32, f32), w: f32| {
        p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke(w));
    };
    let poly = |pts: &[(f32, f32)], fill: Color32, w: f32| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| pt(x, y)).collect(), fill, if w > 0.0 { stroke(w) } else { Stroke::NONE }));
    };
    let polyline = |pts: &[(f32, f32)], w: f32| {
        p.add(egui::epaint::PathShape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), stroke(w)));
    };
    let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, w: f32| {
        let n = 22;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let t = a0 + (a1 - a0) * i as f32 / n as f32;
                pt(cx + rx * t.cos(), cy + ry * t.sin())
            })
            .collect();
        p.add(egui::epaint::PathShape::line(pts, stroke(w)));
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(pt(x, y), r * s, tint);
    };
    // arrow head at `tip` pointing along `dir` (a small V opening back from the tip)
    let arrow = |tip: (f32, f32), dir: (f32, f32), size: f32, w: f32| {
        let l = (dir.0 * dir.0 + dir.1 * dir.1).sqrt().max(1e-4);
        let (dx, dy) = (dir.0 / l, dir.1 / l);
        let ang = 0.52_f32;
        for sgn in [-1.0_f32, 1.0] {
            let (c, sn) = (ang.cos(), ang.sin() * sgn);
            let bx = -(dx * c - dy * sn);
            let by = -(dx * sn + dy * c);
            line(tip, (tip.0 + bx * size, tip.1 + by * size), w);
        }
    };
    let dashed = |a: (f32, f32), b: (f32, f32), w: f32| dashed_line(p, pt(a.0, a.1), pt(b.0, b.1), stroke(w));
    let alpha = |a: u8| Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), a);

    let cube_top = [(12.0, 2.5), (21.0, 7.0), (12.0, 11.5), (3.0, 7.0)];
    let cube_left = [(3.0, 7.0), (12.0, 11.5), (12.0, 21.0), (3.0, 16.5)];
    let cube_right = [(21.0, 7.0), (12.0, 11.5), (12.0, 21.0), (21.0, 16.5)];

    match id {
        ToolId::Solid => {
            poly(&cube_top, tint, 0.0);
            poly(&cube_left, tint.gamma_multiply(0.74), 0.0);
            poly(&cube_right, tint.gamma_multiply(0.52), 0.0);
        }
        ToolId::Wireframe => {
            for pts in [cube_top, cube_left, cube_right] {
                poly(&pts, Color32::TRANSPARENT, 1.55);
            }
        }
        ToolId::XRay => {
            for pts in [cube_top, cube_left, cube_right] {
                poly(&pts, alpha(44), 0.0);
            }
            for (a, b) in [
                ((12.0, 2.5), (21.0, 7.0)),
                ((21.0, 7.0), (21.0, 16.5)),
                ((21.0, 16.5), (12.0, 21.0)),
                ((12.0, 21.0), (3.0, 16.5)),
                ((3.0, 16.5), (3.0, 7.0)),
                ((3.0, 7.0), (12.0, 2.5)),
                ((12.0, 2.5), (12.0, 11.5)),
                ((3.0, 7.0), (12.0, 11.5)),
                ((21.0, 7.0), (12.0, 11.5)),
            ] {
                dashed(a, b, 1.5);
            }
        }
        ToolId::FrameAll | ToolId::FrameSelected => {
            let (a, b, k) = if id == ToolId::FrameAll { (3.0, 21.0, 4.6) } else { (5.0, 19.0, 4.2) };
            polyline(&[(a, a + k), (a, a), (a + k, a)], 1.7);
            polyline(&[(b - k, a), (b, a), (b, a + k)], 1.7);
            polyline(&[(a, b - k), (a, b), (a + k, b)], 1.7);
            polyline(&[(b - k, b), (b, b), (b, b - k)], 1.7);
            let r = if id == ToolId::FrameAll { 2.3 } else { 3.2 };
            poly(&[(12.0, 12.0 - r), (12.0 + r, 12.0), (12.0, 12.0 + r), (12.0 - r, 12.0)], tint, 0.0);
        }
        ToolId::Front | ToolId::Side | ToolId::Back | ToolId::Top => {
            let frame = Rect::from_min_max(pt(2.5, 2.0), pt(21.5, 22.0));
            p.rect_stroke(frame, 4.0 * s.max(0.6), stroke(1.35), StrokeKind::Inside);
            let letter = match id {
                ToolId::Front => "F",
                ToolId::Side => "S",
                ToolId::Back => "B",
                _ => "T",
            };
            p.text(pt(12.0, 12.3), Align2::CENTER_CENTER, letter, FontId::new(12.5, FontFamily::Proportional), tint);
        }
        ToolId::Orbit => {
            let a1 = 1.6 * PI;
            arc(12.0, 12.0, 9.4, 4.2, 0.12 * PI, a1, 1.7);
            let end = (12.0 + 9.4 * a1.cos(), 12.0 + 4.2 * a1.sin());
            let tan = (-9.4 * a1.sin(), 4.2 * a1.cos());
            arrow(end, tan, 4.8, 1.7);
            dot(12.0, 12.0, 2.5);
        }
        ToolId::Pan => {
            // an open hand: four fingers, palm and thumb
            for (x, top) in [(8.6, 8.0), (11.3, 5.6), (14.0, 6.2), (16.7, 8.4)] {
                line((x, top), (x, 13.0), 1.7);
            }
            polyline(&[(7.0, 12.6), (7.0, 18.6), (8.2, 20.6), (15.2, 20.6), (17.0, 18.6), (17.0, 10.2)], 1.7);
            polyline(&[(7.0, 15.8), (4.8, 13.6), (4.4, 11.6)], 1.7);
        }
        ToolId::Move => {
            line((12.0, 5.0), (12.0, 19.0), 1.8);
            line((5.0, 12.0), (19.0, 12.0), 1.8);
            poly(&[(12.0, 2.0), (15.4, 6.2), (8.6, 6.2)], tint, 0.0);
            poly(&[(12.0, 22.0), (8.6, 17.8), (15.4, 17.8)], tint, 0.0);
            poly(&[(2.0, 12.0), (6.2, 8.6), (6.2, 15.4)], tint, 0.0);
            poly(&[(22.0, 12.0), (17.8, 15.4), (17.8, 8.6)], tint, 0.0);
        }
        ToolId::Rotate => {
            arc(12.0, 12.0, 7.8, 7.8, 0.08 * PI, 1.5 * PI, 1.8);
            arrow((12.0, 4.2), (1.0, 0.0), 5.0, 1.8);
            dot(12.0, 12.0, 2.0);
        }
        ToolId::Scale => {
            polyline(&[(4.0, 12.0), (4.0, 20.0), (12.0, 20.0), (12.0, 11.6), (4.0, 11.6)], 1.7);
            line((11.4, 12.6), (19.6, 4.4), 1.8);
            arrow((21.2, 2.8), (1.0, -1.0), 5.2, 1.8);
        }
        ToolId::DrawCut => {
            let (dx, dy) = (std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
            let (nx, ny) = (1.55_f32, 1.55_f32);
            let tip = (4.0, 19.8);
            let a1 = (tip.0 + dx * 4.6, tip.1 + dy * 4.6);
            let base = (a1.0 + dx * 13.2, a1.1 + dy * 13.2);
            poly(&[tip, (a1.0 + nx, a1.1 + ny), (base.0 + nx, base.1 + ny), (base.0 - nx, base.1 - ny), (a1.0 - nx, a1.1 - ny)], alpha(64), 1.5);
            line((11.5, 9.6), (15.0, 6.1), 1.2);
            line((2.6, 21.9), (21.4, 21.9), 1.5);
        }
        ToolId::AddCut => {
            polyline(&[(3.0, 6.0), (3.0, 19.5), (15.5, 19.5), (15.5, 6.0), (3.0, 6.0)], 1.6);
            dashed((5.0, 17.6), (13.6, 8.0), 1.6);
            line((17.2, 5.4), (22.6, 5.4), 1.9);
            line((19.9, 2.7), (19.9, 8.1), 1.9);
        }
        ToolId::AddBall => {
            p.circle_stroke(pt(10.4, 13.2), 6.4 * s, stroke(1.7));
            arc(10.4, 13.2, 3.2, 3.2, 0.15 * PI, 0.85 * PI, 1.3);
            line((17.0, 6.0), (22.6, 6.0), 1.9);
            line((19.8, 3.2), (19.8, 8.8), 1.9);
        }
        ToolId::Ghost => {
            let mut pts: Vec<(f32, f32)> = vec![(5.8, 20.2), (5.8, 11.4)];
            for i in 0..=12 {
                let a = PI + PI * i as f32 / 12.0;
                pts.push((12.0 + 6.2 * a.cos(), 11.4 + 6.2 * a.sin()));
            }
            pts.extend([(18.2, 20.2), (15.1, 17.6), (12.0, 20.2), (8.9, 17.6), (5.8, 20.2)]);
            polyline(&pts, 1.7);
            dot(9.6, 11.2, 1.35);
            dot(14.4, 11.2, 1.35);
        }
        ToolId::Symmetry => {
            dashed((12.0, 2.6), (12.0, 21.4), 1.4);
            poly(&[(9.2, 12.0), (3.4, 7.0), (3.4, 17.0)], alpha(70), 1.6);
            poly(&[(14.8, 12.0), (20.6, 7.0), (20.6, 17.0)], alpha(70), 1.6);
        }
        ToolId::Undo => {
            polyline(&[(20.0, 19.2), (20.0, 14.6), (18.8, 11.8), (16.0, 9.8), (12.0, 9.0), (8.6, 8.9)], 1.8);
            arrow((4.2, 8.9), (-1.0, 0.0), 5.2, 1.8);
        }
        ToolId::Redo => {
            polyline(&[(4.0, 19.2), (4.0, 14.6), (5.2, 11.8), (8.0, 9.8), (12.0, 9.0), (15.4, 8.9)], 1.8);
            arrow((19.8, 8.9), (1.0, 0.0), 5.2, 1.8);
        }
        ToolId::Delete => {
            line((4.6, 7.0), (19.4, 7.0), 1.8);
            polyline(&[(9.2, 7.0), (9.2, 4.4), (14.8, 4.4), (14.8, 7.0)], 1.6);
            polyline(&[(6.4, 7.0), (7.5, 20.6), (16.5, 20.6), (17.6, 7.0)], 1.7);
            line((10.2, 10.4), (10.2, 17.4), 1.5);
            line((13.8, 10.4), (13.8, 17.4), 1.5);
        }
    }
}

/// The Explode control's "parts moving apart" glyph.
fn paint_explode_glyph(p: &Painter, g: Rect, tint: Color32) {
    let s = g.width() / 24.0;
    let pt = |x: f32, y: f32| pos2(g.left() + x * s, g.top() + y * s);
    let st = Stroke::new(1.9 * s.max(0.8), tint);
    // four arrows pointing out from a solid centre
    for (dx, dy) in [(1.0_f32, 1.0_f32), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let from = (12.0 + dx * 2.6, 12.0 + dy * 2.6);
        let to = (12.0 + dx * 8.6, 12.0 + dy * 8.6);
        p.line_segment([pt(from.0, from.1), pt(to.0, to.1)], st);
        let l = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = (dx / l, dy / l);
        for sgn in [-1.0_f32, 1.0] {
            let (c, sn) = (0.55_f32.cos(), 0.55_f32.sin() * sgn);
            let bx = -(ux * c - uy * sn);
            let by = -(ux * sn + uy * c);
            p.line_segment([pt(to.0, to.1), pt(to.0 + bx * 3.4, to.1 + by * 3.4)], st);
        }
    }
    p.circle_filled(pt(12.0, 12.0), 2.3 * s, tint);
}

// ---------------------------------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_shows_every_tool_in_order() {
        let l = ToolbarLayout::default();
        assert_eq!(l.visible(), ToolId::ALL.to_vec());
        assert_eq!(l.visible_count(), 22);
        assert!(l.hidden.is_empty());
        assert!(l.pos.is_none());
        for t in ToolId::ALL {
            assert_eq!(ToolId::from_key(t.key()), Some(t), "key round trip for {t:?}");
            assert!(!t.label().is_empty() && !t.hint().is_empty());
        }
    }

    #[test]
    fn normalize_repairs_old_unknown_and_duplicate_keys() {
        let mut l = ToolbarLayout { order: vec!["delete".into(), "no_such_tool".into(), "delete".into(), "solid".into()], hidden: vec!["xray".into(), "bogus".into()], pos: None };
        l.normalize();
        let vis = l.visible();
        // the two saved icons keep their order; every tool missing from the old file is added after them
        assert_eq!(vis[0], ToolId::Delete);
        assert_eq!(vis[1], ToolId::Solid);
        assert_eq!(vis.len(), 21);
        assert!(!vis.contains(&ToolId::XRay));
        assert_eq!(l.order.len(), 22);
        assert_eq!(l.order.last().map(String::as_str), Some("xray"));
    }

    #[test]
    fn move_visible_reorders_icons_and_keeps_hidden_icons_out_of_the_row() {
        let mut l = ToolbarLayout::default();
        l.hide(ToolId::Pan);
        l.move_visible(ToolId::Delete, 0);
        assert_eq!(l.visible()[0], ToolId::Delete);
        assert_eq!(l.visible().len(), 21);
        assert!(!l.visible().contains(&ToolId::Pan));
        l.move_visible(ToolId::Delete, 20);
        assert_eq!(l.visible().last(), Some(&ToolId::Delete));
        // out-of-range targets clamp to the end
        l.move_visible(ToolId::Delete, 999);
        assert_eq!(l.visible().last(), Some(&ToolId::Delete));
        // hidden stays hidden after moves
        assert!(l.is_hidden(ToolId::Pan));
        assert_eq!(l.visible().len(), 21);
    }

    #[test]
    fn hide_keeps_at_least_one_icon_and_show_appends_to_the_end() {
        let mut l = ToolbarLayout::default();
        l.hide(ToolId::Wireframe);
        assert!(l.is_hidden(ToolId::Wireframe));
        l.show(ToolId::Wireframe);
        assert!(!l.is_hidden(ToolId::Wireframe));
        assert_eq!(l.visible().last(), Some(&ToolId::Wireframe));
        // hiding the same icon twice is harmless
        l.hide(ToolId::Undo);
        l.hide(ToolId::Undo);
        assert_eq!(l.visible_count(), 21);
        // the last remaining icon cannot be hidden
        let mut only = ToolbarLayout::default();
        for t in ToolId::ALL {
            only.hide(t);
        }
        assert_eq!(only.visible_count(), 1);
        // the last icon left standing is the one whose hide was refused
        assert_eq!(only.visible(), vec![ToolId::Delete]);
        // toggle switches both ways
        only.toggle(ToolId::Top);
        assert!(only.visible().contains(&ToolId::Top));
        only.toggle(ToolId::Top);
        assert!(!only.visible().contains(&ToolId::Top));
    }

    #[test]
    fn customize_list_puts_visible_first_then_hidden_in_default_order() {
        let mut l = ToolbarLayout::default();
        l.hide(ToolId::Delete);
        l.hide(ToolId::Solid);
        let all = l.customize_list();
        assert_eq!(all.len(), 22);
        assert_eq!(&all[..20], &l.visible()[..]);
        assert_eq!(all[20], ToolId::Solid);
        assert_eq!(all[21], ToolId::Delete);
    }

    #[test]
    fn reset_restores_the_factory_arrangement() {
        let mut l = ToolbarLayout::default();
        l.hide(ToolId::Top);
        l.move_visible(ToolId::Delete, 0);
        l.pos = Some([50.0, 20.0]);
        l.reset();
        assert_eq!(l, ToolbarLayout::default());
    }

    #[test]
    fn json_round_trip_and_missing_fields() {
        let mut l = ToolbarLayout::default();
        l.hide(ToolId::Ghost);
        l.move_visible(ToolId::Undo, 0);
        l.pos = Some([12.5, 30.0]);
        let json = serde_json::to_string(&l).unwrap();
        let back: ToolbarLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(back, l);
        // an old config file with no toolbar entry at all falls back to the default layout
        let empty: ToolbarLayout = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, ToolbarLayout::default());
        let partial: ToolbarLayout = serde_json::from_str(r#"{"hidden":["delete"]}"#).unwrap();
        assert!(partial.is_hidden(ToolId::Delete));
        assert_eq!(partial.visible_count(), 21);
    }

    #[test]
    fn bar_fits_the_view_and_wraps_on_narrow_views() {
        // the default 1440 × 900 window leaves about 820 points for the bar: one row, Explode at the end
        let wide = compute_layout(22, false, 820.0);
        assert_eq!(wide.positions.len(), 22);
        assert!(wide.bar_w <= 820.0, "bar {} wider than 820", wide.bar_w);
        assert!(wide.bar_h <= TILE + 2.0 * PAD + 0.01, "expected a single row, got height {}", wide.bar_h);
        let ex = wide.explode.expect("explode control");
        assert!(ex.x + EXPLODE_W <= wide.bar_w - PAD + 0.01);
        assert!(ex.y + TILE <= wide.bar_h);

        // a narrower view (small window) wraps into two rows and still fits
        let narrow = compute_layout(22, false, 560.0);
        assert!(narrow.bar_w <= 560.0, "bar {} wider than 560", narrow.bar_w);
        assert!(narrow.bar_h > wide.bar_h);
        let last = narrow.positions[21];
        assert!(last.x + TILE <= narrow.bar_w - PAD + 0.01);
        let ex = narrow.explode.expect("explode control");
        assert!(ex.x + EXPLODE_W <= narrow.bar_w - PAD + 0.01);

        // customize mode has a header and a footer
        let cust = compute_layout(22, true, 820.0);
        assert!(cust.explode.is_none());
        assert!(cust.footer.is_some());
        assert!(cust.bar_w <= 820.0);
        assert!(cust.bar_h > cust.footer.unwrap().bottom());
        assert!(cust.positions[0].y >= PAD + HEADER_H);
    }

    #[test]
    fn dragging_past_icons_inserts_at_the_right_place() {
        // a 3 × 2 grid of 26-point tiles starting at (100, 50), 2-point gaps
        let lay = compute_layout(5, false, 200.0);
        let origin = pos2(100.0, 50.0);
        let rects: Vec<Rect> = lay.positions.iter().map(|p| Rect::from_min_size(origin + p.to_vec2(), Vec2::splat(TILE))).collect();
        let others = &rects[..4]; // the 5th icon is the one being dragged
        // before everything
        assert_eq!(insertion_index(pos2(90.0, 60.0), others), 0);
        // between the 2nd and 3rd icon of the first row
        assert_eq!(insertion_index(pos2(rects[1].right() + 1.0, rects[0].center().y), others), 2);
        // after the last icon of the first row (right of its centre)
        assert_eq!(insertion_index(pos2(rects[3].right() + 5.0, rects[0].center().y), others), 4);
        // a pointer above the first row goes before everything
        assert_eq!(insertion_index(pos2(rects[3].right() + 5.0, rects[0].top() - 4.0), others), 0);
    }
}
