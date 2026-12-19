//! Joint & Shell Reference Viewer: your own reference pictures (assembly sheets, breakdowns, finished
//! figures) side by side with the work, at their native pixel size (only shrunk if the graphics card
//! can't hold a texture that big), sRGB colour and mipmapped filtering, with zoom and pan.
//! Pictures live in the user's own folder (ActionCraft/references next to the settings file); none
//! are shipped with the app.

use crate::app::{App, ACCENT, OK};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};

pub struct RefImage {
    pub name: String,
    pub path: PathBuf,
    pub tex: egui::TextureHandle,
    /// The picture's own size in pixels.
    pub native: [usize; 2],
    /// Only true if it was bigger than the graphics card's largest texture.
    pub shrunk: bool,
}

#[derive(Default)]
pub struct RefViewer {
    pub open: bool,
    pub images: Vec<RefImage>,
    pub loaded: bool,
    pub sel: usize,
    /// 0 = fit to the window, otherwise the zoom factor (1.0 = 100%, one picture pixel per screen pixel).
    pub zoom: f32,
    /// Draw the standard Z height lines over the picture.
    pub height_lines: bool,
    /// Joint landmarks read from the current picture by the local Ollama helper: (x, y) as a
    /// fraction of the picture (top-left origin) and their name.
    pub landmarks: Vec<((f32, f32), String)>,
    /// Set while the helper is reading, and holding its last success or error afterwards.
    pub reading: bool,
    pub landmark_rx: Option<std::sync::mpsc::Receiver<Result<Vec<((f32, f32), String)>, String>>>,
    pub landmark_note: String,
}

/// The folder ActionCraft reads reference pictures from.
pub fn references_dir() -> PathBuf {
    crate::settings::config_path().parent().map(|p| p.join("references")).unwrap_or_else(|| PathBuf::from("references"))
}

/// Upload a picture at full resolution: native pixels unless the graphics card's largest texture
/// (`max_texture_side`) is smaller, sRGB, and trilinear mipmapped filtering for clean zooming out.
pub fn full_res_texture(ctx: &egui::Context, name: &str, img: &image::DynamicImage) -> (egui::TextureHandle, [usize; 2], bool) {
    let native = [img.width() as usize, img.height() as usize];
    let max = ctx.input(|i| i.max_texture_side).max(1024);
    let (rgba, shrunk) = if native[0] > max || native[1] > max {
        (img.resize(max as u32, max as u32, image::imageops::FilterType::Lanczos3).to_rgba8(), true)
    } else {
        (img.to_rgba8(), false)
    };
    let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
    let opts = egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: Some(egui::TextureFilter::Linear) };
    (ctx.load_texture(name, ci, opts), native, shrunk)
}

fn is_picture(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "webp"))
}

impl App {
    fn load_references(&mut self, ctx: &egui::Context) {
        let dir = references_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.path()).filter(|p| is_picture(p)).collect()).unwrap_or_default();
        files.sort();
        self.refs.images.clear();
        for (i, path) in files.into_iter().enumerate() {
            if let Ok(img) = image::open(&path) {
                let (tex, native, shrunk) = full_res_texture(ctx, &format!("ref{i}"), &img);
                let name = path.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default();
                self.refs.images.push(RefImage { name, path, tex, native, shrunk });
            }
        }
        self.refs.loaded = true;
        self.refs.sel = self.refs.sel.min(self.refs.images.len().saturating_sub(1));
    }

    /// The reference viewer window (kept open beside the 3D view while cutting and placing joints).
    pub fn reference_window(&mut self, ctx: &egui::Context) {
        if !self.refs.open {
            return;
        }
        if !self.refs.loaded {
            self.load_references(ctx);
        }
        let mut open = true;
        let mut reload = false;
        // da Vinci Engine lines and the live reading of the selected cut / joint (synchronised with
        // the Cut and Joint tabs), drawn at full resolution over the reference picture.
        let guide_lines = crate::canon::table(self.steps.canon);
        let guide_preset = self.steps.canon;
        let guide_overlay = self.steps.davinci_overlay;
        let selected_reading = self.selected_davinci_target().and_then(|(lm, y, _)| {
            let (lo, hi) = self.model.as_ref()?.bounds();
            crate::canon::evaluate(guide_preset, lo, hi, y, lm)
        });
        // pick up the local Ollama reading when it finishes
        if let Some(rx) = self.refs.landmark_rx.take() {
            match rx.try_recv() {
                Ok(Ok(kp)) => {
                    self.refs.reading = false;
                    self.refs.landmark_note = format!("Read {} landmarks locally — they are marked on the picture.", kp.len());
                    self.refs.landmarks = kp;
                }
                Ok(Err(e)) => {
                    self.refs.reading = false;
                    self.refs.landmark_note = e;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.refs.landmark_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.refs.reading = false;
                    self.refs.landmark_note = "The local vision helper stopped before answering.".into();
                }
            }
        }
        egui::Window::new(RichText::new("📚 Joint & Shell Reference Viewer").strong())
            .open(&mut open)
            .default_size([560.0, 620.0])
            .default_pos(ctx.screen_rect().right_top() + egui::vec2(-600.0, 110.0))
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("➕ Add pictures…").on_hover_text("Copies them into your references folder at full size").clicked() {
                        if let Some(paths) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_files() {
                            let dir = references_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            for p in paths {
                                if let Some(n) = p.file_name() {
                                    let _ = std::fs::copy(&p, dir.join(n));
                                }
                            }
                            reload = true;
                        }
                    }
                    if ui.button("🔄 Reload").clicked() {
                        reload = true;
                    }
                    if ui.button("📂 Folder").on_hover_text(references_dir().display().to_string()).clicked() {
                        let _ = open_folder(&references_dir());
                    }
                });
                if self.refs.images.is_empty() {
                    ui.add_space(8.0);
                    ui.label("No reference pictures yet. Add assembly sheets, breakdowns or finished figures you want to match. They stay on this computer.");
                    return;
                }
                egui::ScrollArea::horizontal().id_salt("ref_strip").max_height(34.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for i in 0..self.refs.images.len() {
                            let r = ui.selectable_label(self.refs.sel == i, &self.refs.images[i].name).on_hover_text("Click to show · right-click for more");
                            if r.clicked() {
                                self.refs.sel = i;
                                self.refs.landmarks.clear();
                                self.refs.landmark_note.clear();
                                self.mouse.focus = crate::mouse_ui::DeleteFocus::Reference(i);
                            }
                            let (path, name) = (self.refs.images[i].path.clone(), self.refs.images[i].name.clone());
                            r.context_menu(|ui| {
                                ui.label(RichText::new(&name).strong());
                                ui.separator();
                                if ui.button("Open (show it)").clicked() {
                                    self.refs.sel = i;
                                    ui.close_menu();
                                }
                                if ui.button("Show in folder").clicked() {
                                    let _ = open_folder(&references_dir());
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(RichText::new("🗑 Delete…").color(Color32::from_rgb(255, 120, 110))).clicked() {
                                    self.mouse.pending = Some(crate::mouse_ui::PendingDelete::Reference(path.clone(), name.clone()));
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                });
                let Some(img) = self.refs.images.get(self.refs.sel) else { return };
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.refs.zoom, 0.0, "Fit");
                    ui.selectable_value(&mut self.refs.zoom, 1.0, "100%");
                    ui.selectable_value(&mut self.refs.zoom, 2.0, "200%");
                    let mut z = if self.refs.zoom == 0.0 { 1.0 } else { self.refs.zoom };
                    if ui.add(egui::Slider::new(&mut z, 0.1..=6.0).logarithmic(true).show_value(false)).changed() {
                        self.refs.zoom = z;
                    }
                    let note = if img.shrunk { " (shrunk to the graphics card's limit)" } else { " (full resolution)" };
                    ui.label(RichText::new(format!("{} × {} px{note}", img.native[0], img.native[1])).size(11.5).color(Color32::from_gray(160)));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.refs.height_lines, "📐 da Vinci guide lines").on_hover_text(
                        "The built-in Vitruvian Man / 8-head canon and Gray's Anatomy lines: head top 100%, chin / neck 86–87.5%, shoulders 81–83%, diaphragm 63–65%, elbows 62–64%, pelvic / beltline 58–60%, hips 50–52%, wrists 47–49%, knees 27–29%, ankles 5–6.5%. Measured up from the bottom edge, so the figure should be standing on it.",
                    );
                    ui.label(RichText::new(if guide_overlay { "overlay synced with Cut & Joint" } else { "overlay lines are off in the da Vinci Anatomy Guide" }).size(10.5).color(if guide_overlay { OK } else { Color32::from_gray(150) }));
                    let txt = if self.refs.reading { "🗣 Reading…" } else { "🗣 Read Joint Landmarks from Reference Photos" };
                    let cfg_on = self.config.vision.kind == crate::vision::HelperKind::Ollama && crate::vision::is_local(&self.config.vision.ollama_url);
                    let hint = if cfg_on {
                        "Asks your own local Ollama (llava-type) model where the joints are in this picture, then marks them. The picture never leaves this computer."
                    } else {
                        "Needs the optional local Ollama vision helper from the scanner settings. Everything else in ActionCraft is 100% offline without it."
                    };
                    if ui.add_enabled(!self.refs.reading, egui::Button::new(txt)).on_hover_text(hint).clicked() {
                        let cfg = self.config.vision.clone();
                        let path = self.refs.images[self.refs.sel].path.clone();
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(crate::vision::landmarks_from_picture(&cfg, &path));
                        });
                        self.refs.landmark_rx = Some(rx);
                        self.refs.reading = true;
                        self.refs.landmarks.clear();
                        self.refs.landmark_note.clear();
                    }
                });
                if !self.refs.landmark_note.is_empty() {
                    ui.label(RichText::new(&self.refs.landmark_note).size(11.5).color(Color32::from_gray(170)));
                }
                let tex_size = img.tex.size_vec2();
                // display size in screen points: 100% = one picture pixel per physical screen pixel
                let ppp = ui.ctx().pixels_per_point();
                let scale_to_native = img.native[0] as f32 / tex_size.x.max(1.0);
                let size = if self.refs.zoom == 0.0 {
                    let avail = ui.available_size() - egui::vec2(4.0, 4.0);
                    let k = (avail.x / tex_size.x).min(avail.y / tex_size.y).max(0.01);
                    tex_size * k
                } else {
                    tex_size * scale_to_native * self.refs.zoom / ppp
                };
                egui::ScrollArea::both().id_salt("ref_view").show(ui, |ui| {
                    let resp = ui.add(egui::Image::new((img.tex.id(), size)));
                    let r = resp.rect;
                    let painter = ui.painter_at(r);
                    if self.refs.height_lines && guide_overlay {
                        let stroke = egui::Stroke::new(1.0f32, Color32::from_rgba_premultiplied(80, 200, 255, 160));
                        let ink = Color32::from_rgba_premultiplied(80, 200, 255, 235);
                        // target band and actual height of the selected cut / joint (synchronised)
                        if let Some(rd) = &selected_reading {
                            let y_hi = r.bottom() - rd.target_hi * r.height();
                            let y_lo = r.bottom() - rd.target_lo * r.height();
                            let band = egui::Rect::from_min_max(egui::pos2(r.left(), y_hi.min(y_lo)), egui::pos2(r.right(), y_hi.max(y_lo)));
                            painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(90, 220, 140, 38));
                        }
                        for l in &guide_lines {
                            let y = r.bottom() - l.mid() * r.height();
                            let is_sel = selected_reading.as_ref().map(|rd| rd.landmark == l.landmark.unwrap_or(crate::canon::DaVinciLandmark::HeadTop)).unwrap_or(false);
                            let st = if is_sel { egui::Stroke::new(2.0f32, Color32::from_rgb(255, 215, 90)) } else { stroke };
                            let c = if is_sel { Color32::from_rgb(255, 225, 120) } else { ink };
                            painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], st);
                            painter.text(egui::pos2(r.left() + 6.0, y - 2.0), egui::Align2::LEFT_BOTTOM, format!("{} {}", l.name, l.range_label()), egui::FontId::proportional(12.0), c);
                        }
                        if let Some(rd) = &selected_reading {
                            let y = r.bottom() - rd.actual_pct * r.height();
                            let c = if rd.in_range { Color32::from_rgb(110, 235, 140) } else { Color32::from_rgb(255, 195, 90) };
                            painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], egui::Stroke::new(2.4f32, c));
                            painter.text(egui::pos2(r.right() - 6.0, y - 3.0), egui::Align2::RIGHT_BOTTOM, format!("Actual {:.1}% · {} · {}", rd.actual_pct * 100.0, rd.delta_label(), rd.landmark.short()), egui::FontId::proportional(12.5), c);
                        }
                    } else if self.refs.height_lines {
                        // lines switched off in the guide: still show the table so the reference is useful
                        let stroke = egui::Stroke::new(1.0f32, Color32::from_rgba_premultiplied(150, 150, 150, 130));
                        for l in &guide_lines {
                            let y = r.bottom() - l.mid() * r.height();
                            painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], stroke);
                        }
                    }
                    for (p, name) in &self.refs.landmarks {
                        let c = egui::pos2(r.left() + p.0 * r.width(), r.top() + p.1 * r.height());
                        painter.circle_filled(c, 4.0, Color32::from_rgba_premultiplied(255, 120, 90, 220));
                        painter.text(c + egui::vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, name, egui::FontId::proportional(12.0), Color32::from_rgb(255, 170, 130));
                    }
                });
                ui.label(RichText::new(img.path.display().to_string()).size(10.5).color(ACCENT));
            });
        if reload {
            self.refs.loaded = false;
            self.refs.landmarks.clear();
            self.refs.landmark_note.clear();
        }
        if !open {
            self.refs.open = false;
        }
    }
}

pub fn open_folder(dir: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ())
}
