//! Custom joint template library: the user's own joint meshes saved as reusable joint types.
//!
//! Each template lives in `<config>/ActionCraft/templates/joints/<id>/` with
//! `male.obj`, `cutter.obj`, optional `insert.obj`, `template.blend`, `manifest.json` and `thumb.png`.
//! Template space: origin = pivot on the cut plane, +Z (Blender) = insertion direction into the
//! mating part, +X = hinge axis. (The .obj files are stored Y-up like every other ActionCraft mesh.)

use crate::mesh::*;
use crate::settings::JointKind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TemplateManifest {
    pub id: String,
    pub name: String,
    /// "single" (cutter generated from the male part) or "paired" (user's own cutter / insert)
    pub mode: String,
    /// how it moves: "swivel", "hinge" or "ball"
    pub motion: String,
    /// default sizing: "auto" (fit 55-70% of the limb) or "exact" (1:1 mm)
    pub size_mode: String,
    /// clearance the cutter was made with (single mode re-makes it with the active profile when applied)
    pub clearance_mm: f32,
    /// widest cutter diameter and depth in template space (mm)
    pub width_mm: f32,
    pub length_mm: f32,
    pub rom: [f32; 2],
    pub has_insert: bool,
    pub created_unix: u64,
    #[serde(default)]
    pub source_files: Vec<String>,
}

impl TemplateManifest {
    pub fn dir(&self) -> PathBuf {
        library_dir().join(&self.id)
    }
    /// The built-in joint whose pose limits / icon this template borrows.
    pub fn behaves_like(&self) -> JointKind {
        match self.motion.as_str() {
            "hinge" => JointKind::Hinge,
            "ball" => JointKind::Ball,
            _ => JointKind::Peg,
        }
    }
    /// What Blender needs to build it.
    pub fn bridge_json(&self, size_mode: &str) -> serde_json::Value {
        serde_json::json!({
            "dir": self.dir().to_string_lossy(),
            "mode": self.mode,
            "motion": self.motion,
            "size_mode": size_mode,
            "width_mm": self.width_mm,
            "name": self.name,
        })
    }
}

pub fn library_dir() -> PathBuf {
    crate::settings::config_path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("templates").join("joints")
}

/// Every saved template, newest first.
pub fn list() -> Vec<TemplateManifest> {
    let mut out: Vec<TemplateManifest> = std::fs::read_dir(library_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("manifest.json")).ok())
        .filter_map(|s| serde_json::from_str::<TemplateManifest>(&s).ok())
        .filter(|m| m.dir().join("male.obj").exists())
        .collect();
    out.sort_by(|a, b| b.created_unix.cmp(&a.created_unix));
    out
}

/// A folder-safe, unique id from the template name.
pub fn new_id(name: &str) -> String {
    let mut slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "joint" } else { slug };
    let mut id = slug.to_string();
    let mut k = 2;
    while library_dir().join(&id).exists() {
        id = format!("{slug}-{k}");
        k += 1;
    }
    id
}

pub fn save_manifest(m: &TemplateManifest) -> Result<(), String> {
    std::fs::create_dir_all(m.dir()).map_err(|e| e.to_string())?;
    std::fs::write(m.dir().join("manifest.json"), serde_json::to_string_pretty(m).unwrap_or_default()).map_err(|e| e.to_string())
}

/// The template's parts (template space, Y-up) for previews and thumbnails.
pub fn load_parts(m: &TemplateManifest) -> Option<Model> {
    let mut model = Model { name: m.name.clone(), parts: Vec::new() };
    for (file, color) in [("male.obj", [240u8, 170, 70]), ("insert.obj", [120, 200, 240]), ("cutter.obj", [150, 150, 165])] {
        if let Ok(mut part_model) = load_obj(&m.dir().join(file)) {
            for mut p in part_model.parts.drain(..) {
                p.color = color;
                p.visible = file != "cutter.obj";
                model.parts.push(p);
            }
        }
    }
    (!model.parts.is_empty()).then_some(model)
}

/// A small shaded picture of the male part (and insert) for the library list.
pub fn write_thumbnail(m: &TemplateManifest) -> Result<(), String> {
    let model = load_parts(m).ok_or("no parts to draw")?;
    let (img, _) = crate::anatomy::render_front(&model, 160);
    img.save(m.dir().join("thumb.png")).map_err(|e| e.to_string())
}

pub fn delete(m: &TemplateManifest) -> Result<(), String> {
    std::fs::remove_dir_all(m.dir()).map_err(|e| e.to_string())
}

/// A sample custom joint for testing the importer: a hexagonal "star" peg with a domed, grooved tip,
/// standing on Y = 0 and pointing up +Y (closed, single shell).
pub fn sample_custom_peg() -> Part {
    let mut p = make_cylinder([0.0, -0.5, 0.0], [0.0, 6.0, 0.0], 2.0, 2.0, 6);
    let mut head = make_ellipsoid([0.0, 6.0, 0.0], [2.8, 1.6, 2.8], 24, 12);
    head.weld(1e-4);
    p.weld(1e-4);
    p.append(&head);
    p.name = "Male".into();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_folder_safe() {
        let id = new_id("My Cool Peg / v2!");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{id}");
        assert!(id.starts_with("my-cool-peg-v2"));
    }

    #[test]
    fn manifest_round_trip_and_motion() {
        let m = TemplateManifest {
            id: "t".into(),
            name: "T".into(),
            mode: "single".into(),
            motion: "hinge".into(),
            size_mode: "auto".into(),
            clearance_mm: 0.2,
            width_mm: 6.0,
            length_mm: 8.0,
            rom: [-90.0, 0.0],
            has_insert: false,
            created_unix: 1,
            source_files: vec![],
        };
        let s = serde_json::to_string(&m).unwrap();
        let back: TemplateManifest = serde_json::from_str(&s).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.behaves_like(), JointKind::Hinge);
        assert_eq!(back.bridge_json("exact")["size_mode"], "exact");
    }

    #[test]
    fn sample_peg_is_written_for_import_tests() {
        let p = sample_custom_peg();
        let dir = std::env::temp_dir().join("ac_template_test");
        std::fs::create_dir_all(&dir).unwrap();
        save_stl(&[&p], &dir.join("star_peg.stl")).unwrap();
        assert!(dir.join("star_peg.stl").exists());
    }
}
