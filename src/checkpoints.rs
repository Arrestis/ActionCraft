//! Step 2's "Cut Checkpoints" page (under Sculpt & Fix): review and approve the auto-detected cut points on orthographic
//! Front & Side snapshots of the imported model, before the Cut tab turns them into cut planes.
//!
//! The offline anatomy scanner (da Vinci 8-head canon + Gray's Anatomy landmarks + the arms-down
//! geometric solver) fills the checkpoint list; here the user ticks, moves, deletes or adds
//! checkpoints, and "Next" hands the ticked set to the Cut tab as the locked guide.
//!
//! The tab is full-window: the two snapshots fill the middle of the window (instead of being
//! squeezed into the left step panel) and both support scroll-to-zoom and drag-to-pan.

use crate::anatomy::{self, Suggestion};
use crate::app::*;
use crate::canon::CanonPreset;
use crate::mesh::*;
use crate::scan_ui::VisionMode;
use crate::settings::Material;
use crate::steps_ui::PosePreset;
use crate::xform::SelItem;
use eframe::egui::{self, Align2, Color32, Pos2, RichText, Sense};
use std::hash::{Hash, Hasher};

/// Snapshot resolution in pixels (square).
pub const CHECKPOINT_PX: u32 = 768;

/// Keep a view centre inside the image (0..1) so zooming never shows blank margins.
fn clamp_center(c: f32, zoom: f32) -> f32 {
    let half = 0.5 / zoom.max(1.0);
    c.clamp(half, 1.0 - half)
}

struct CanvasEvents {
    toggle: Option<(usize, bool)>,
    begin_drag: Option<usize>,
    drag_apply: Option<(usize, bool, f32, f32)>,
    drag_done: Option<usize>,
    /// double-clicked pin: zoom onto it
    focus: Option<usize>,
    hovered: Option<usize>,
}

pub fn model_fingerprint(model: &Model) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    model.parts.len().hash(&mut h);
    for p in &model.parts {
        p.name.hash(&mut h);
        p.positions.len().hash(&mut h);
        p.tris.len().hash(&mut h);
        let (lo, hi) = p.bounds();
        for v in lo.iter().chain(hi.iter()) {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// The same figure turned 90° so `render_front` sees its side profile.
fn rotated_side(model: &Model) -> Model {
    let mut m = model.clone();
    for p in m.parts.iter_mut() {
        for v in p.positions.iter_mut() {
            *v = [v[2], v[1], -v[0]];
        }
        p.pivot = [p.pivot[2], p.pivot[1], -p.pivot[0]];
    }
    m
}

/// White background -> transparent, figure tinted a neutral dark slate.
fn snapshot_texture(ctx: &egui::Context, name: &str, img: image::RgbImage) -> egui::TextureHandle {
    let mut rgba = Vec::with_capacity((img.width() * img.height() * 4) as usize);
    for px in img.pixels() {
        let (r, g, b) = (px[0], px[1], px[2]);
        if r >= 250 && g >= 250 && b >= 250 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let v = (r as f32 / 238.0).clamp(0.0, 1.0);
            let rr = (48.0 + 116.0 * v) as u8;
            let gg = (58.0 + 126.0 * v) as u8;
            let bb = (74.0 + 132.0 * v) as u8;
            rgba.extend_from_slice(&[rr, gg, bb, 255]);
        }
    }
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &rgba);
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

fn world_to_screen(map: (f32, f32, f32), img: egui::Rect, zoom: f32, center: (f32, f32), x: f32, y: f32) -> Pos2 {
    let px = (x - map.0) / map.2.max(1e-6);
    let py = (map.1 - y) / map.2.max(1e-6);
    let u = px / CHECKPOINT_PX as f32;
    let v = py / CHECKPOINT_PX as f32;
    let su = (u - center.0) * zoom + 0.5;
    let sv = (v - center.1) * zoom + 0.5;
    egui::pos2(img.left() + su * img.width(), img.top() + sv * img.height())
}

fn screen_to_world(map: (f32, f32, f32), img: egui::Rect, zoom: f32, center: (f32, f32), p: Pos2) -> (f32, f32) {
    let su = (p.x - img.left()) / img.width().max(1e-6);
    let sv = (p.y - img.top()) / img.height().max(1e-6);
    let u = (su - 0.5) / zoom + center.0;
    let v = (sv - 0.5) / zoom + center.1;
    (map.0 + u * CHECKPOINT_PX as f32 * map.2, map.1 - v * CHECKPOINT_PX as f32 * map.2)
}

impl App {
    /// Zoom the Front & Side pictures onto checkpoint `i` (3.5×, centred on it); free scroll / pinch
    /// zoom and pan carry on from there and nothing snaps back while editing.
    pub fn focus_checkpoint(&mut self, i: usize) {
        let Some(s) = self.suggestions.get(i) else { return };
        let map = self.checkpoints_front_map;
        if map.2 <= 0.0 {
            return;
        }
        let u = (s.point[0] - map.0) / map.2 / CHECKPOINT_PX as f32;
        let v = (map.1 - s.point[1]) / map.2 / CHECKPOINT_PX as f32;
        self.checkpoint_zoom = 3.5;
        self.checkpoint_center = (clamp_center(u, 3.5), clamp_center(v, 3.5));
    }

    /// Called when a model import finishes: refresh the snapshots, run the offline anatomy scanner
    /// and jump to the Cut Checkpoints tab.
    pub fn after_import_checkpoints(&mut self) {
        // a new figure starts without body symmetry (off by default; the old copy belongs to the old figure)
        self.body_sym = false;
        self.sym_backup = None;
        self.checkpoints_key = 0;
        self.checkpoints_side_key = 0;
        self.suggestions.clear();
        self.scan_status = None;
        self.start_scan();
        self.tab = Tab::Checkpoints;
    }

    /// Render the Front + Side orthographic snapshots once per model shape.
    pub fn ensure_checkpoint_snapshots(&mut self, ctx: &egui::Context) {
        let Some(model) = self.model.as_ref() else {
            self.checkpoints_front = None;
            self.checkpoints_side = None;
            self.checkpoints_key = 0;
            self.checkpoints_side_key = 0;
            return;
        };
        let key = model_fingerprint(model);
        if self.checkpoints_front.is_none() || self.checkpoints_key != key {
            let (img, map) = anatomy::render_front(model, CHECKPOINT_PX);
            self.checkpoints_front = Some(snapshot_texture(ctx, &format!("ckpt-front-{key}"), img));
            self.checkpoints_key = key;
            self.checkpoints_front_map = map;
        }
        if self.checkpoints_side.is_none() || self.checkpoints_side_key != key {
            let side = rotated_side(model);
            let (img, map) = anatomy::render_front(&side, CHECKPOINT_PX);
            self.checkpoints_side = Some(snapshot_texture(ctx, &format!("ckpt-side-{key}"), img));
            self.checkpoints_side_key = key;
            self.checkpoints_side_map = map;
        }
    }

    /// Draw one snapshot canvas (front or side) and report the pointer edits on it.
    ///
    /// Zoom and pan are applied directly to `self` (both canvases share one view, so a zoom on the
    /// front also zooms the side and keeps left/right checkpoints in step).
    fn checkpoint_canvas(&mut self, ui: &mut egui::Ui, front: bool, label: &str, size: f32) -> CanvasEvents {
        let tex = if front { self.checkpoints_front.clone() } else { self.checkpoints_side.clone() };
        let map = if front { self.checkpoints_front_map } else { self.checkpoints_side_map };
        let suggestions = &self.suggestions;
        let sel = self.sugg_sel;
        let dragging = self.checkpoints_drag;

        let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click_and_drag());
        let img = egui::Rect::from_center_size(rect.center(), egui::vec2(size, size));
        let painter = ui.painter_at(rect);

        // Scroll-to-zoom (around the pointer). Mutates the shared view before anything is drawn so
        // there is no one-frame lag while zooming.
        if resp.hovered() || resp.contains_pointer() {
            // mouse wheel and pinch-to-zoom (trackpad pinch / two-finger touch / Ctrl+wheel)
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 || (pinch - 1.0).abs() > 1e-4 {
                let old_zoom = self.checkpoint_zoom;
                let old_center = self.checkpoint_center;
                let factor = if (pinch - 1.0).abs() > 1e-4 { pinch } else { 1.0 - scroll * 0.0015 };
                let new_zoom = (old_zoom * factor).clamp(1.0, 12.0);
                if (new_zoom - old_zoom).abs() > 1e-6 {
                    if let Some(p) = resp.hover_pos() {
                        let su = (p.x - img.left()) / img.width().max(1e-6);
                        let sv = (p.y - img.top()) / img.height().max(1e-6);
                        let u = (su - 0.5) / old_zoom + old_center.0;
                        let v = (sv - 0.5) / old_zoom + old_center.1;
                        self.checkpoint_center = (
                            clamp_center(u - (su - 0.5) / new_zoom, new_zoom),
                            clamp_center(v - (sv - 0.5) / new_zoom, new_zoom),
                        );
                    } else {
                        self.checkpoint_center = (clamp_center(old_center.0, new_zoom), clamp_center(old_center.1, new_zoom));
                    }
                    self.checkpoint_zoom = new_zoom;
                }
            }
        }

        let zoom = self.checkpoint_zoom;
        let center = self.checkpoint_center;
        // how many millimetres one screen pixel is on this picture (for the snap limit)
        {
            let a = world_to_screen(map, img, zoom, center, 0.0, 0.0);
            let b = world_to_screen(map, img, zoom, center, 10.0, 0.0);
            let px_per_mm = (b.x - a.x).abs() / 10.0;
            if px_per_mm > 1e-4 {
                self.pin_mm_per_px = 1.0 / px_per_mm;
            }
        }

        painter.rect_filled(img, 9.0, Color32::from_rgb(16, 20, 28));
        for k in 1..8 {
            let t = k as f32 / 8.0;
            let col = Color32::from_rgba_unmultiplied(120, 150, 200, 20);
            painter.line_segment([egui::pos2(img.left() + img.width() * t, img.top()), egui::pos2(img.left() + img.width() * t, img.bottom())], egui::Stroke::new(1.0_f32, col));
            painter.line_segment([egui::pos2(img.left(), img.top() + img.height() * t), egui::pos2(img.right(), img.top() + img.height() * t)], egui::Stroke::new(1.0_f32, col));
        }
        if let Some(t) = &tex {
            // Only the visible sub-rectangle of the snapshot is drawn, so zooming scales the figure up.
            let half = 0.5 / zoom;
            let uv = egui::Rect::from_min_max(
                egui::pos2((center.0 - half).clamp(0.0, 1.0), (center.1 - half).clamp(0.0, 1.0)),
                egui::pos2((center.0 + half).clamp(0.0, 1.0), (center.1 + half).clamp(0.0, 1.0)),
            );
            painter.image(t.id(), img.shrink(4.0), uv, Color32::WHITE);
        }
        // centre vertical line
        let cx = world_to_screen(map, img, zoom, center, 0.0, 0.0).x;
        painter.line_segment([egui::pos2(cx, img.top() + 6.0), egui::pos2(cx, img.bottom() - 6.0)], egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 150, 200, 40)));

        let hit_at = |p: Pos2| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, s) in suggestions.iter().enumerate() {
                let x = if front { s.point[0] } else { s.point[2] };
                let q = world_to_screen(map, img, zoom, center, x, s.point[1]);
                let q = egui::pos2(q.x.clamp(img.left() + 10.0, img.right() - 10.0), q.y.clamp(img.top() + 10.0, img.bottom() - 10.0));
                let d = q.distance(p);
                if d <= 13.0 && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some((i, d));
                }
            }
            best.map(|b| b.0)
        };

        let mut toggle = None;
        let mut begin_drag = None;
        let mut drag_apply = None;
        let mut drag_done = None;
        let press = resp.interact_pointer_pos();
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(i) = press.and_then(hit_at) {
                begin_drag = Some(i);
                // remember where the pin and the pointer were, so the pin keeps its offset (no jump to
                // the pointer) and Shift can slow it down for fine placing
                if let (Some(p), Some(s)) = (press, self.suggestions.get(i)) {
                    let ptr = screen_to_world(map, img, zoom, center, p);
                    let pin = (if front { s.point[0] } else { s.point[2] }, s.point[1]);
                    let shift = ui.input(|inp| inp.modifiers.shift);
                    self.pin_grab = Some((i, front, ptr, pin, shift));
                }
            } else if zoom > 1.01 {
                // dragging empty space pans the (zoomed) view
                self.checkpoint_panning = true;
            }
        }
        if self.checkpoint_panning && resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            self.checkpoint_center = (
                clamp_center(center.0 - d.x / img.width().max(1e-6) / zoom, zoom),
                clamp_center(center.1 - d.y / img.height().max(1e-6) / zoom, zoom),
            );
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(i), Some(p)) = (dragging, press) {
                let ptr = screen_to_world(map, img, zoom, center, p);
                let shift = ui.input(|inp| inp.modifiers.shift);
                let (x, y) = match self.pin_grab {
                    Some((gi, gf, start_ptr, start_pin, gshift)) if gi == i && gf == front => {
                        if gshift != shift {
                            // Shift pressed or let go mid-drag: carry on from where the pin is now
                            let cur = self.pin_target.filter(|t| t.0 == i).map(|t| (t.2, t.3)).unwrap_or(start_pin);
                            self.pin_grab = Some((i, front, ptr, cur, shift));
                            cur
                        } else {
                            let k = if shift { 0.25 } else { 1.0 };
                            (start_pin.0 + (ptr.0 - start_ptr.0) * k, start_pin.1 + (ptr.1 - start_ptr.1) * k)
                        }
                    }
                    _ => ptr,
                };
                drag_apply = Some((i, front, x, y));
            }
        } else if resp.clicked() {
            if let Some(p) = press {
                if let Some(i) = hit_at(p) {
                    toggle = Some((i, !suggestions[i].enabled));
                }
            }
        }
        if dragging.is_some() && !resp.dragged() {
            drag_done = dragging;
        }
        if self.checkpoint_panning && !resp.dragged() {
            self.checkpoint_panning = false;
        }

        // synchronized horizontal checkpoint lines (muted when unchecked)
        for s in suggestions.iter() {
            let x = if front { s.point[0] } else { s.point[2] };
            let raw = world_to_screen(map, img, zoom, center, x, s.point[1]);
            let y = raw.y.clamp(img.top() + 10.0, img.bottom() - 10.0);
            let col = if s.enabled { anatomy::joint_color(s.kind).gamma_multiply(0.55) } else { Color32::from_gray(70) };
            painter.line_segment([egui::pos2(img.left() + 6.0, y), egui::pos2(img.right() - 6.0, y)], egui::Stroke::new(1.0_f32, col));
        }

        // pins (checkbox-like)
        let hovered = if dragging.is_none() && !self.checkpoint_panning { resp.hover_pos().and_then(hit_at) } else { None };
        let focus = if resp.double_clicked() { resp.interact_pointer_pos().and_then(hit_at) } else { None };
        for (i, s) in suggestions.iter().enumerate() {
            let checked = s.enabled;
            let col = if checked { anatomy::joint_color(s.kind) } else { Color32::from_gray(150) };
            let x = if front { s.point[0] } else { s.point[2] };
            let raw = world_to_screen(map, img, zoom, center, x, s.point[1]);
            let pos = egui::pos2(raw.x.clamp(img.left() + 11.0, img.right() - 11.0), raw.y.clamp(img.top() + 11.0, img.bottom() - 11.0));
            let selected = sel == Some(i);
            let hov = hovered == Some(i);
            let sz = if hov || selected { 19.0 } else { 17.0 };
            let r = egui::Rect::from_center_size(pos, egui::vec2(sz, sz));
            if selected {
                painter.circle_stroke(pos, 14.5, egui::Stroke::new(1.6_f32, Color32::WHITE));
            }
            painter.rect_filled(r, 4.0, if checked { col } else { Color32::from_rgb(23, 27, 36) });
            painter.rect_stroke(r, 4.0, egui::Stroke::new(2.0_f32, if selected { Color32::WHITE } else { col }), egui::StrokeKind::Inside);
            if checked {
                let tick = vec![
                    egui::pos2(pos.x - 4.0, pos.y + 0.2),
                    egui::pos2(pos.x - 1.2, pos.y + 3.0),
                    egui::pos2(pos.x + 4.3, pos.y - 3.2),
                ];
                painter.add(egui::Shape::line(tick, egui::Stroke::new(2.0_f32, Color32::from_rgb(16, 20, 28))));
            }
            if selected || hov {
                painter.text(egui::pos2(pos.x + 14.0, pos.y - 12.0), Align2::LEFT_BOTTOM, s.name(), egui::FontId::proportional(11.0), Color32::WHITE);
            }
        }
        painter.text(egui::pos2(img.left() + 8.0, img.top() + 6.0), Align2::LEFT_TOP, label, egui::FontId::proportional(9.5), Color32::from_gray(130));
        // the head / collar / neck zones the scanner found
        if front {
            let to_screen = |y: f32| world_to_screen(map, img, zoom, center, 0.0, y);
            self.neck_scan_overlay(&painter, &to_screen, img.left() + 6.0, img.right() - 6.0);
        }

        CanvasEvents { toggle, begin_drag, drag_apply, drag_done, focus, hovered }
    }

    /// Anatomy Scan Options, inside the Cut Checkpoints tab next to the Front & Side snapshots:
    /// proportion preset, pose / garment mode, material preset and the optional AI vision toggle,
    /// plus a Re-Scan button that re-runs the scanner with these choices. Any change re-scans.
    fn checkpoint_scan_options(&mut self, ui: &mut egui::Ui) {
        let mut rescan = false;
        egui::CollapsingHeader::new(RichText::new("🔎 Anatomy Scan Options").strong().size(13.0))
            .id_salt("ckpt_scan_opts")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("ckpt_scan_opts_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label(RichText::new("Proportion preset").strong().size(12.0));
                    let mut canon = self.steps.canon;
                    egui::ComboBox::from_id_salt("ckpt_canon").selected_text(canon.label()).width(260.0).show_ui(ui, |ui| {
                        for c in CanonPreset::ALL {
                            ui.selectable_value(&mut canon, c, c.label()).on_hover_text(c.tip());
                        }
                    });
                    if canon != self.steps.canon {
                        self.steps.canon = canon;
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(RichText::new("Pose / garment mode").strong().size(12.0));
                    let mut pose = self.steps.pose_preset;
                    egui::ComboBox::from_id_salt("ckpt_pose").selected_text(pose.map(|p| p.label()).unwrap_or("Auto (detect)")).width(260.0).show_ui(ui, |ui| {
                        for p in PosePreset::ALL {
                            ui.selectable_value(&mut pose, Some(p), p.label());
                        }
                    });
                    if pose != self.steps.pose_preset {
                        self.steps.pose_preset = pose;
                        if let Some(p) = pose {
                            let (pm, out) = match p {
                                PosePreset::NeutralArmsDown => (anatomy::PoseMode::ArmsDown, anatomy::OutfitPreset::Standard),
                                PosePreset::APoseTPose => (anatomy::PoseMode::ArmsApart, anatomy::OutfitPreset::Standard),
                                PosePreset::ArmoredBulky => (anatomy::PoseMode::Auto, anatomy::OutfitPreset::Armored),
                            };
                            self.pose_mode = pm;
                            self.outfit = out;
                            if p == PosePreset::ArmoredBulky {
                                self.steps.canon = CanonPreset::StylizedBulky;
                            }
                        }
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(RichText::new("Material preset").strong().size(12.0));
                    ui.horizontal(|ui| {
                        if ui.selectable_label(self.material == Material::Resin, "Resin ABS-Like (≥ 1.5 mm)").clicked()
                            && self.material != Material::Resin {
                                self.material = Material::Resin;
                                rescan = true;
                            }
                        if ui.selectable_label(self.material == Material::Filament, "Filament PLA/PETG (≥ 2.0 mm)").clicked()
                            && self.material != Material::Filament {
                                self.material = Material::Filament;
                                rescan = true;
                            }
                    });
                    ui.end_row();

                    ui.label(RichText::new("AI vision").strong().size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        for v in VisionMode::ALL {
                            if ui
                                .selectable_label(self.checkpoint_vision == v, v.label())
                                .on_hover_text(match v {
                                    VisionMode::OfflineOnly => "Built-in da Vinci / Gray's Anatomy engine only — 100% offline.",
                                    VisionMode::LocalAI => "Also refine with the local vision helper already on this PC.",
                                    VisionMode::OnlineAI => "Cloud generators live in Step 1; the anatomy scanner itself stays on this PC.",
                                })
                                .clicked()
                                && self.checkpoint_vision != v {
                                    self.checkpoint_vision = v;
                                    self.scan_method = v.scan_method();
                                    rescan = true;
                                }
                        }
                    });
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    let btn = egui::Button::new(RichText::new("↻ Re-Scan Model").strong().color(Color32::WHITE))
                        .fill(Color32::from_rgb(34, 120, 200))
                        .corner_radius(8.0);
                    if ui.add(btn).on_hover_text("Re-runs the scanner with the options above and refreshes the pins and tick boxes").clicked() {
                        rescan = true;
                    }
                    ui.label(RichText::new("Changing any option re-scans automatically.").size(11.0).color(Color32::from_gray(150)));
                });
            });
        if rescan {
            self.start_scan();
            self.tab = Tab::Checkpoints;
            self.good("Re-scanned the model with the current scan options.");
        }
    }

    /// Step 2: the Cut Checkpoints tab, full window.
    pub fn tab_checkpoints(&mut self, ui: &mut egui::Ui) {
        // only the size is needed here: never copy the whole (possibly multi-million triangle) model
        // every frame, that's what made dragging pins sluggish
        let Some((model_lo, model_hi)) = self.model.as_ref().map(|m| m.bounds()) else {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("2 · Sculpt & Fix › Cut Checkpoints — approve your cut points").strong().size(18.0).color(ACCENT));
                ui.add_space(10.0);
                ui.label(RichText::new("Import a model first (Step 1), then its cut points appear here.").size(14.0).color(Color32::from_gray(170)));
                ui.add_space(10.0);
                if ui.button("◀ Back to Sculpt & Fix").clicked() {
                    self.tab = Tab::Sculpt;
                }
            });
            return;
        };
        self.ensure_checkpoint_snapshots(ui.ctx());

        // Humanoid torso rule (the checkbox below): a humanoid may only be cut across the torso
        // at the neck and the waist. While it is on, any Diaphragm / Ab Crunch checkpoint — even a
        // hand-ticked one — is muted and turned off so it cannot be carried into the Cut tab.
        let mut guard_warnings: Vec<String> = Vec::new();
        if self.steps.humanoid_torso_rule {
            guard_warnings.extend(crate::canon::enforce_humanoid_torso_rule(&mut self.suggestions));
        }

        // read-only guard warnings (shoulder / waist mis-cuts)
        {
            let (lo, hi) = (model_lo, model_hi);
            let h = (hi[1] - lo[1]).max(1e-4);
            for s in &self.suggestions {
                if !s.enabled {
                    continue;
                }
                let frac = (s.point[1] - lo[1]) / h;
                if crate::canon::in_shoulder_zone(frac) && !matches!(s.region, anatomy::Region::Shoulder | anatomy::Region::Neck | anatomy::Region::NeckBase) {
                    guard_warnings.push(format!("{} at {:.0}% crosses the deltoid / acromion zone (78–85%)", s.name(), frac * 100.0));
                }
            }
        }

        let total = self.suggestions.len();
        let approved = self.suggestions.iter().filter(|s| s.enabled).count();

        // Header row: title on the left, the Next button always in view on the right.
        ui.horizontal(|ui| {
            if ui.button("◀ Sculpt & Fix").on_hover_text("Back to 2 · Sculpt & Fix").clicked() {
                self.tab = Tab::Sculpt;
            }
            ui.label(RichText::new("2 · Sculpt & Fix › Cut Checkpoints — approve your cut points").strong().size(17.0).color(ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if approved > 0 {
                    format!("Next → Apply {approved} checkpoint(s) to Cut Options")
                } else {
                    "Next → Apply to Cut Options (tick at least one)".to_string()
                };
                let btn = egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
                    .fill(if approved > 0 { Color32::from_rgb(34, 154, 88) } else { Color32::from_rgb(56, 66, 62) })
                    .stroke(egui::Stroke::new(1.5_f32, if approved > 0 { Color32::from_rgb(140, 235, 170) } else { Color32::from_gray(90) }))
                    .corner_radius(12.0)
                    .min_size(egui::vec2(320.0, 40.0));
                if ui.add_enabled(approved > 0, btn).on_hover_text("Locks the approved cut points and hands them to the Cut tab as the guide").clicked() {
                    for s in &mut self.suggestions {
                        if s.enabled {
                            s.locked = true;
                            s.verified = true;
                        }
                    }
                    self.tab = Tab::Cut;
                    self.good(format!("✅ {approved} approved checkpoint(s) are now the locked guide in the Cut tab. Muted ones stay as dashed guides."));
                }
            });
        });
        ui.add_space(2.0);
        // snapping on/off sits right at the top, where pins are moved
        egui::Frame::new()
            .fill(Color32::from_rgb(30, 40, 58))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(90, 130, 200)))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Moving pins:").strong());
                    self.pin_snap_ui(ui);
                    ui.checkbox(&mut self.checkpoints_symmetry, "L ↔ R symmetry lock");
                    ui.checkbox(&mut self.ckpt_3d, "🧊 3D view (rotate freely)").on_hover_text("Show a live 3D view next to the front picture: orbit all the way round (right-drag), zoom, pan, and drag the pins' handles in 3D. Off: the flat side picture.");
                });
                ui.horizontal_wrapped(|ui| {
                    self.cut_style_ui(ui);
                    ui.separator();
                    self.undo_redo_buttons(ui);
                });
            });
        ui.label(RichText::new("Tick the cut points you want, drag a pin to move it. Scroll to zoom, drag empty space to pan. Only ticked points are carried to the Cut tab as active guides.").size(12.0).color(Color32::from_gray(185)));
        // The choice: enforce the humanoid torso rule (on by default).
        let mut rule = self.steps.humanoid_torso_rule;
        ui.checkbox(&mut rule, "🧍 Humanoid torso rule — only the neck & waist may cut across the torso")
            .on_hover_text("On a humanoid, a cut may not cross the torso except at the neck and the waist. When on, any Diaphragm / Ab Crunch checkpoint is turned off so the approved cut points keep the torso whole in between.");
        if rule != self.steps.humanoid_torso_rule {
            self.set_humanoid_torso_rule(rule);
        }
        for w in &guard_warnings {
            ui.label(RichText::new(format!("⚠ {w}")).color(WARN));
        }

        // Scan options sit directly inside this tab, next to the snapshots: proportion, pose /
        // garment, material and AI vision, with a Re-Scan button.
        self.checkpoint_scan_options(ui);
        // Body Symmetry sits here too, before any cut point is measured or cut
        egui::Frame::new()
            .fill(Color32::from_rgb(28, 36, 50))
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(80, 110, 160)))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.label(RichText::new("Pipeline / Model Processing").strong().color(ACCENT));
                self.body_symmetry_controls(ui);
            });
        self.neck_scan_ui(ui);

        if self.suggestions.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No cut points yet — the anatomy scan found nothing on this mesh.").color(WARN));
                if ui.button("🔎 Scan now").clicked() {
                    self.start_scan();
                    self.tab = Tab::Checkpoints;
                }
            });
            return;
        }

        // The two snapshots fill the middle of the window, as large as they can be while leaving a
        // strip for the controls below.
        let gap = 14.0;
        let control_h = 176.0;
        let avail = ui.available_size();
        let size = ((avail.x - gap) * 0.5).min(avail.y - control_h).max(160.0);
        let pad = ((avail.x - (size * 2.0 + gap)) * 0.5).max(0.0);
        let (front_ev, side_ev) = ui
            .horizontal(|ui| {
                ui.add_space(pad);
                let t0 = std::time::Instant::now();
                let f = self.checkpoint_canvas(ui, true, "FRONT", size);
                if t0.elapsed().as_millis() > 50 {
                    crate::app::time_log("cut points: front picture", t0);
                }
                ui.add_space(gap);
                // the live 3D view (rotates freely, pins drag in 3D) or the flat side picture
                let s = if self.ckpt_3d {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r), |ui| {
                        ui.set_clip_rect(r);
                        let t0 = std::time::Instant::now();
                        self.viewport(ui);
                        if t0.elapsed().as_millis() > 50 {
                            crate::app::time_log("cut points: 3D view", t0);
                        }
                    });
                    CanvasEvents { toggle: None, begin_drag: None, drag_apply: None, drag_done: None, focus: None, hovered: None }
                } else {
                    self.checkpoint_canvas(ui, false, "SIDE", size)
                };
                (f, s)
            })
            .inner;

        if let Some((i, now)) = front_ev.toggle.or(side_ev.toggle) {
            self.snapshot_edit();
            if let Some(s) = self.suggestions.get_mut(i) {
                let name = s.name();
                s.enabled = now;
                if now {
                    self.good(format!("✔ {name} approved"));
                } else {
                    self.info(format!("◻ {name} muted — it stays as a guide but won't be cut"));
                }
            }
        }
        if let Some(i) = front_ev.begin_drag.or(side_ev.begin_drag) {
            self.snapshot_edit();
            self.checkpoints_drag = Some(i);
            self.sugg_sel = Some(i);
            self.sel_item = Some(SelItem::Joint(i));
        }
        if let Some((i, front, wx, wy)) = front_ev.drag_apply.or(side_ev.drag_apply) {
            let (lo, hi) = (model_lo, model_hi);
            let mut mirror = None;
            self.pin_target = Some((i, front, wx, wy));
            if let Some(s) = self.suggestions.get_mut(i) {
                // glide towards the pointer (smooth, never jumpy); the last step lands exactly on it
                let k = 0.6;
                if front {
                    s.point[0] += (wx.clamp(lo[0], hi[0]) - s.point[0]) * k;
                    s.point[1] += (wy.clamp(lo[1], hi[1]) - s.point[1]) * k;
                } else {
                    s.point[2] += (wx.clamp(lo[2], hi[2]) - s.point[2]) * k;
                    s.point[1] += (wy.clamp(lo[1], hi[1]) - s.point[1]) * k;
                }
                s.locked = true;
                s.source = "hand-placed";
                if self.checkpoints_symmetry && s.side != 0 {
                    mirror = Some((s.region, s.side, s.point));
                }
            }
            if let Some((region, side, pt)) = mirror {
                if let Some(j) = self.suggestions.iter().position(|o| o.region == region && o.side == -side) {
                    let o = &mut self.suggestions[j];
                    o.point = [-pt[0], pt[1], pt[2]];
                    o.locked = true;
                    o.source = "hand-placed";
                }
            }
        }
        if let Some(i) = front_ev.focus.or(side_ev.focus) {
            self.focus_checkpoint(i);
        }
        if let Some(i) = front_ev.drag_done.or(side_ev.drag_done) {
            self.checkpoints_drag = None;
            // land exactly where the pointer left the pin (the glide may still be a hair behind)
            if let Some((ti, tfront, wx, wy)) = self.pin_target.take() {
                let (lo, hi) = (model_lo, model_hi);
                if let Some(s) = self.suggestions.get_mut(ti) {
                    if tfront {
                        s.point[0] = wx.clamp(lo[0], hi[0]);
                    } else {
                        s.point[2] = wx.clamp(lo[2], hi[2]);
                    }
                    s.point[1] = wy.clamp(lo[1], hi[1]);
                }
            }
            self.pin_grab = None;
            if i < self.suggestions.len() {
                self.after_joint_edit(i);
                let s = &self.suggestions[i];
                self.good(format!("✥ Moved {} — tick it to carry it into Cut", s.name()));
            }
        }

        let zoom = self.checkpoint_zoom;
        let hover = front_ev.hovered.or(side_ev.hovered).and_then(|i| self.suggestions.get(i)).map(|s| {
            format!("{} · {}", s.name(), if s.enabled { "approved" } else { "muted" })
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(hover.unwrap_or_else(|| "Click a pin to approve / mute it; drag a pin to move it (Ctrl+Z to undo).".into())).size(11.5).color(Color32::from_gray(155)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("Zoom {:.1}×", zoom)).size(11.5).color(Color32::from_gray(155)));
                if ui.small_button("Fit (1×)").on_hover_text("Zoom back out to see the whole figure").clicked() {
                    self.checkpoint_zoom = 1.0;
                    self.checkpoint_center = (0.5, 0.5);
                }
            });
        });

        ui.horizontal_wrapped(|ui| {
            if ui.small_button("✓ Approve all").clicked() {
                self.snapshot_edit();
                for s in &mut self.suggestions {
                    s.enabled = true;
                }
                self.good("All cut points approved");
            }
            if ui.small_button("◻ Mute all").clicked() {
                self.snapshot_edit();
                for s in &mut self.suggestions {
                    s.enabled = false;
                }
                self.info("All cut points muted");
            }
            ui.label(RichText::new(format!("{approved} of {total} approved")).size(11.5).color(if approved == total && total > 0 { OK } else { Color32::from_gray(165) }));
        });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("📐 Snap to da Vinci ratio").on_hover_text("Move every checkpoint onto its classical 8-head canon band").clicked() {
                self.snapshot_edit();
                let (lo, hi) = (model_lo, model_hi);
                let n = crate::canon::snap_all_suggestions(&mut self.suggestions, lo, hi, self.steps.canon, self.steps.effective_torso_split());
                self.good(format!("Snapped {} checkpoint(s) to the da Vinci ratio", n.len()));
            }
            if ui.small_button("↺ Reset to auto-scan").clicked() {
                self.start_scan();
                self.tab = Tab::Checkpoints;
            }
            if ui.small_button("🛠 Fix waist & shoulder cuts").on_hover_text("Block horizontal cuts across the deltoid zone and snap the torso cut to its valid boundary").clicked() {
                self.snapshot_edit();
                let (lo, hi) = (model_lo, model_hi);
                let n = crate::canon::guard_suggestions(&mut self.suggestions, lo, hi, self.steps.canon, self.steps.effective_torso_split());
                self.good(format!("Guard: {}", if n.is_empty() { "no mis-cuts found".into() } else { n.join("; ") }));
            }
        });

        // Add a checkpoint
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Add:").strong().size(12.0).color(Color32::from_gray(170)));
            for (r, name) in [
                (anatomy::Region::Neck, "Neck"),
                (anatomy::Region::Shoulder, "Shoulder"),
                (anatomy::Region::Elbow, "Elbow"),
                (anatomy::Region::Wrist, "Wrist"),
                (anatomy::Region::Diaphragm, "Diaphragm"),
                (anatomy::Region::Waist, "Waist"),
                (anatomy::Region::Hip, "Hip"),
                (anatomy::Region::Knee, "Knee"),
                (anatomy::Region::Ankle, "Ankle"),
            ] {
                let blocked = self.steps.humanoid_torso_rule && r == anatomy::Region::Diaphragm;
                let btn = ui.add_enabled(!blocked, egui::Button::new(name).small());
                if blocked {
                    btn.clone().on_hover_text("The humanoid rule forbids a cut across the torso except at the neck and the waist");
                }
                if btn.clicked() {
                    self.add_checkpoint(r);
                }
            }
            if ui.button("➕ Add custom checkpoint").clicked() {
                self.add_checkpoint(anatomy::Region::Waist);
            }
        });

        // Checklist (collapsible so it does not crowd the snapshots)
        egui::CollapsingHeader::new(RichText::new(format!("Checklist ({total})")).strong())
            .id_salt("ckpt_list_full")
            .show(ui, |ui| {
                let mut toggle: Option<(usize, bool)> = None;
                let mut del: Option<usize> = None;
                egui::ScrollArea::vertical().id_salt("ckpt_list_scroll").max_height(220.0).show(ui, |ui| {
                    for i in 0..self.suggestions.len() {
                        let name = self.suggestions[i].name();
                        let mut checked = self.suggestions[i].enabled;
                        let is_sel = self.sugg_sel == Some(i);
                        let mut tgl = false;
                        let mut del_this = false;
                        let mut select = false;
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").on_hover_text("Approve (carry into Cut)").changed() {
                                tgl = true;
                            }
                            if ui.selectable_label(is_sel, RichText::new(&name).strong()).on_hover_text("Select this checkpoint").clicked() {
                                select = true;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("🗑").on_hover_text("Delete (Undo brings it back)").clicked() {
                                    del_this = true;
                                }
                            });
                        });
                        if select {
                            self.sugg_sel = Some(i);
                            self.sel_item = Some(SelItem::Joint(i));
                            // focus: zoom both pictures onto this spot for fine adjustment
                            self.focus_checkpoint(i);
                        }
                        if tgl {
                            toggle = Some((i, checked));
                        }
                        if del_this {
                            del = Some(i);
                        }
                        ui.add_space(2.0);
                    }
                });
                if let Some((i, now)) = toggle {
                    self.snapshot_edit();
                    if let Some(s) = self.suggestions.get_mut(i) {
                        s.enabled = now;
                        let name = s.name();
                        if now {
                            self.good(format!("✔ {name} approved"));
                        } else {
                            self.info(format!("◻ {name} muted"));
                        }
                    }
                }
                if let Some(i) = del {
                    self.delete_item(SelItem::Joint(i));
                }
            });
    }

    /// Add a checkpoint at its da Vinci band height (centre line), ready to drag.
    fn add_checkpoint(&mut self, region: anatomy::Region) {
        let Some(model) = self.model.as_ref() else {
            self.warn("Import a model first.");
            return;
        };
        let (lo, hi) = model.bounds();
        let cx = (lo[0] + hi[0]) * 0.5;
        let cz = (lo[2] + hi[2]) * 0.5;
        let h = (hi[1] - lo[1]).max(1e-4);
        let frac = match region {
            anatomy::Region::Neck => 0.865,
            anatomy::Region::Shoulder => 0.815,
            anatomy::Region::Elbow => 0.63,
            anatomy::Region::Wrist => 0.48,
            anatomy::Region::Diaphragm => 0.64,
            anatomy::Region::Waist => 0.59,
            anatomy::Region::Hip => 0.51,
            anatomy::Region::Knee => 0.28,
            anatomy::Region::Ankle => 0.055,
            _ => 0.5,
        };
        let y = lo[1] + frac * h;
        let side: i8 = if matches!(region, anatomy::Region::Shoulder | anatomy::Region::Elbow | anatomy::Region::Wrist | anatomy::Region::Hip | anatomy::Region::Knee | anatomy::Region::Ankle) { 1 } else { 0 };
        let point = if side == 0 { [cx, y, cz] } else { [cx + 6.0, y, cz] };
        let mut s = Suggestion::new(region, side, point, [0.0, -1.0, 0.0], 4.5, "hand-placed");
        s.enabled = true;
        s.verified = true;
        s.locked = true;
        s.auto = Some((s.point, s.normal, s.kind));
        self.snapshot_edit();
        self.suggestions.push(s);
        let i = self.suggestions.len() - 1;
        self.sugg_sel = Some(i);
        self.sel_item = Some(SelItem::Joint(i));
        self.good(format!("➕ Added {} — drag it on the picture", self.suggestions[i].name()));
    }
}
