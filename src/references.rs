//! Joint & Shell Reference Viewer: your own reference pictures (assembly sheets, breakdowns, finished
//! figures) side by side with the work, at their native pixel size (only shrunk if the graphics card
//! can't hold a texture that big), sRGB colour and mipmapped filtering, with zoom and pan.
//! Pictures live in the user's own folder (ActionCraft/references next to the settings file); none
//! are shipped with the app.

use crate::app::{App, ACCENT};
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
                            if ui.selectable_label(self.refs.sel == i, &self.refs.images[i].name).clicked() {
                                self.refs.sel = i;
                            }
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
                    ui.add(egui::Image::new((img.tex.id(), size)));
                });
                ui.label(RichText::new(img.path.display().to_string()).size(10.5).color(ACCENT));
            });
        if reload {
            self.refs.loaded = false;
        }
        if !open {
            self.refs.open = false;
        }
    }
}

fn open_folder(dir: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ())
}
