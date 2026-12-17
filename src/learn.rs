//! Native Rust 3D Model Design Learner: import a model file (STL, OBJ, GLB/GLTF, 3MF) at full resolution
//! and learn a reusable engineering pattern from it, all on this PC (no Blender, Python or AI):
//!
//!  1. **Joint mechanism**: bores (1.5 mm rod / printed pin), peg or ball size, clearance between nested
//!     pieces → saved as a Custom Joint Template (auto-scales to the limb, ~1/5 insertion depth).
//!  2. **Limb & split pattern**: a cut-up kit's shells, cut planes (height, side, angle), joint pockets
//!     → a Character Split & Articulation Profile that places the same cuts on a new figure.
//!  3. **Body / torso shell**: clamshell halves, registration pins, neck / shoulder / hip sockets, wall
//!     thickness → a Torso/Body Engineering Template.
//!  4. **Head & neck socket**: neck socket diameter and depth, pivot height, collar clearance → a Head &
//!     Neck Joint Preset.
//!
//! Library: `<config>/ActionCraft/learned_models/<id>/` with `item.json`, `mesh.acm` (every vertex and
//! triangle of the source, binary) and `thumb.png`. User-learned items stay on this PC.

use crate::mesh::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum LearnMode {
    Joint,
    LimbSplit,
    Torso,
    HeadNeck,
}

impl LearnMode {
    pub const ALL: [LearnMode; 4] = [LearnMode::Joint, LearnMode::LimbSplit, LearnMode::Torso, LearnMode::HeadNeck];
    pub fn label(self) -> &'static str {
        match self {
            LearnMode::Joint => "Learn Joint Mechanism",
            LearnMode::LimbSplit => "Learn Limb & Split Pattern",
            LearnMode::Torso => "Learn Body / Torso Shell Architecture",
            LearnMode::HeadNeck => "Learn Head & Neck Socket Style",
        }
    }
    pub fn saves_as(self) -> &'static str {
        match self {
            LearnMode::Joint => "Custom Joint Template",
            LearnMode::LimbSplit => "Character Split & Articulation Profile",
            LearnMode::Torso => "Torso/Body Engineering Template",
            LearnMode::HeadNeck => "Head & Neck Joint Preset",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            LearnMode::Joint => "A standalone joint or a dissected limb end: clevis hinge, ball and socket, disc hinge, kneecap lug, swivel peg.",
            LearnMode::LimbSplit => "An already-cut limb or a whole figure kit (several pieces): learns where and at what angle it was cut.",
            LearnMode::Torso => "A torso or pelvis shell: clamshell halves, crunch, or a solid socket torso.",
            LearnMode::HeadNeck => "A sculpted head or a neck-post assembly: neck socket size and depth, pivot height, collar room.",
        }
    }
}

/// One cut the split profile remembers (in the figure's own proportions).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LearnedCut {
    pub name: String,
    /// Height of the cut as a share of the figure (0 = sole, 1 = top of head).
    pub height: f32,
    /// Sideways offset as a share of the height (+ = figure's left).
    pub side: f32,
    pub normal: V3,
    /// Joint pocket / hole width as a share of the cut face width (0 = none found).
    pub pocket_ratio: f32,
}

/// A socket the torso / head pattern remembers.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LearnedSocket {
    pub name: String,
    /// Position as shares of the piece's own box (0..1 in x, y, z).
    pub at: V3,
    pub diameter_ratio: f32,
    pub depth_ratio: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LearnedItem {
    pub id: String,
    pub name: String,
    pub mode: LearnMode,
    pub created_unix: u64,
    pub source_file: String,
    pub parts: usize,
    pub vertices: usize,
    pub triangles: usize,
    /// Measured dimensions (mm or ratios), shown in the library.
    pub dims: BTreeMap<String, f32>,
    pub notes: Vec<String>,
    #[serde(default)]
    pub cuts: Vec<LearnedCut>,
    #[serde(default)]
    pub sockets: Vec<LearnedSocket>,
    /// For joints: the Custom Joint Template id it was saved as.
    #[serde(default)]
    pub template_id: Option<String>,
}

pub fn library_dir() -> PathBuf {
    crate::settings::config_path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("learned_models")
}

impl LearnedItem {
    pub fn dir(&self) -> PathBuf {
        library_dir().join(&self.id)
    }
}

/// Every learned item, newest first.
pub fn list() -> Vec<LearnedItem> {
    let mut out: Vec<LearnedItem> = std::fs::read_dir(library_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("item.json")).ok())
        .filter_map(|s| serde_json::from_str(&s).ok())
        .collect();
    out.sort_by(|a, b| b.created_unix.cmp(&a.created_unix));
    out
}

pub fn save(item: &LearnedItem) -> Result<(), String> {
    std::fs::create_dir_all(item.dir()).map_err(|e| e.to_string())?;
    std::fs::write(item.dir().join("item.json"), serde_json::to_string_pretty(item).unwrap_or_default()).map_err(|e| e.to_string())
}

pub fn delete(item: &LearnedItem) -> Result<(), String> {
    if let Some(t) = &item.template_id {
        let _ = std::fs::remove_dir_all(crate::templates::library_dir().join(t));
    }
    std::fs::remove_dir_all(item.dir()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- full-resolution binary mesh

/// Write every part, vertex and triangle exactly (little-endian `ACM1` file).
pub fn write_mesh(model: &Model, path: &Path) -> Result<(), String> {
    let mut b: Vec<u8> = b"ACM1".to_vec();
    b.extend((model.parts.len() as u32).to_le_bytes());
    for p in &model.parts {
        let name = p.name.as_bytes();
        b.extend((name.len() as u32).to_le_bytes());
        b.extend(name);
        b.extend(p.color);
        b.extend((p.positions.len() as u32).to_le_bytes());
        b.extend((p.tris.len() as u32).to_le_bytes());
        for v in &p.positions {
            for c in v {
                b.extend(c.to_le_bytes());
            }
        }
        for t in &p.tris {
            for i in t {
                b.extend(i.to_le_bytes());
            }
        }
    }
    std::fs::write(path, b).map_err(|e| e.to_string())
}

pub fn read_mesh(path: &Path) -> Result<Model, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    if b.get(0..4) != Some(b"ACM1") {
        return Err("not an ActionCraft mesh".into());
    }
    let mut o = 4;
    let u32_at = |o: &mut usize| -> Result<u32, String> {
        let v = b.get(*o..*o + 4).ok_or("mesh file is cut short")?;
        *o += 4;
        Ok(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    };
    let n = u32_at(&mut o)? as usize;
    let mut parts = Vec::with_capacity(n);
    for _ in 0..n {
        let len = u32_at(&mut o)? as usize;
        let name = String::from_utf8_lossy(b.get(o..o + len).ok_or("mesh file is cut short")?).to_string();
        o += len;
        let color = [b[o], b[o + 1], b[o + 2]];
        o += 3;
        let nv = u32_at(&mut o)? as usize;
        let nt = u32_at(&mut o)? as usize;
        let mut p = Part::new(&name, color);
        for _ in 0..nv {
            let mut v = [0.0f32; 3];
            for c in v.iter_mut() {
                *c = f32::from_bits(u32_at(&mut o)?);
            }
            p.positions.push(v);
        }
        for _ in 0..nt {
            p.tris.push([u32_at(&mut o)?, u32_at(&mut o)?, u32_at(&mut o)?]);
        }
        parts.push(p);
    }
    Ok(Model { name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), parts })
}

// ---------------------------------------------------------------- geometry analysis

/// Closed outlines where the plane (p, n) slices the part: (area, centre, loop) per loop.
pub fn section_loops(part: &Part, p: V3, n: V3) -> Vec<(f32, V3, Vec<V3>)> {
    let n = normalize(n);
    let mut segs = Vec::new();
    for t in &part.tris {
        let v = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
        let d = v.map(|q| dot(sub(q, p), n));
        let mut pts = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if (d[a] < 0.0) != (d[b] < 0.0) {
                let (i, j) = if t[a] < t[b] { (a, b) } else { (b, a) };
                pts.push(lerp(v[i], v[j], d[i] / (d[i] - d[j])));
            }
        }
        if pts.len() == 2 {
            segs.push((pts[0], pts[1]));
        }
    }
    let u = perpendicular(n);
    let w = cross(n, u);
    chain_loops(&segs)
        .into_iter()
        .filter(|l| l.len() >= 3)
        .map(|l| {
            let q: Vec<[f32; 2]> = l.iter().map(|x| [dot(sub(*x, p), u), dot(sub(*x, p), w)]).collect();
            let mut a = 0.0;
            for i in 0..q.len() {
                let (s, e) = (q[i], q[(i + 1) % q.len()]);
                a += s[0] * e[1] - e[0] * s[1];
            }
            let c = scale(l.iter().fold([0.0; 3], |acc, x| add(acc, *x)), 1.0 / l.len() as f32);
            ((a * 0.5).abs(), c, l)
        })
        .collect()
}

fn inside_loop(l: &[V3], q: V3, n: V3) -> bool {
    let u = perpendicular(n);
    let w = cross(n, u);
    let to2 = |x: V3| [dot(x, u), dot(x, w)];
    let pt = to2(q);
    let poly: Vec<[f32; 2]> = l.iter().map(|x| to2(*x)).collect();
    let mut c = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < a[0] + (pt[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            c = !c;
        }
    }
    c
}

/// Holes inside the part's outline at that slice: (diameter, centre) of each inner loop.
pub fn holes_at(part: &Part, p: V3, n: V3) -> Vec<(f32, V3)> {
    let loops = section_loops(part, p, n);
    let mut out = Vec::new();
    for (i, (a, c, _)) in loops.iter().enumerate() {
        let enclosed = loops.iter().enumerate().any(|(j, (b, _, lj))| j != i && *b > *a * 1.5 && inside_loop(lj, *c, n));
        if enclosed {
            out.push((2.0 * (a / std::f32::consts::PI).sqrt(), *c));
        }
    }
    out
}

/// How round a shell is: 1 = a sphere (spread of the vertex distances from the centre).
fn sphericity(part: &Part) -> (f32, f32) {
    let c = part.centroid();
    let d: Vec<f32> = part.positions.iter().map(|p| length(sub(*p, c))).collect();
    let mean = d.iter().sum::<f32>() / d.len().max(1) as f32;
    let var = d.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / d.len().max(1) as f32;
    ((1.0 - var.sqrt() / mean.max(1e-6)).clamp(0.0, 1.0), 2.0 * mean)
}

/// Large flat faces (cut faces): (normal, a point on it, area).
fn flat_faces(part: &Part, min_area: f32) -> Vec<(V3, V3, f32)> {
    let mut groups: BTreeMap<(i32, i32, i32, i32), (V3, V3, f32)> = BTreeMap::new();
    for t in &part.tris {
        let v = [part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]];
        let cr = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        let a = length(cr) * 0.5;
        if a < 1e-9 {
            continue;
        }
        let n = normalize(cr);
        let off = dot(n, v[0]);
        let key = ((n[0] * 20.0).round() as i32, (n[1] * 20.0).round() as i32, (n[2] * 20.0).round() as i32, (off * 2.0).round() as i32);
        let e = groups.entry(key).or_insert((n, v[0], 0.0));
        e.2 += a;
    }
    let mut out: Vec<(V3, V3, f32)> = groups.into_values().filter(|g| g.2 >= min_area).collect();
    out.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Split every part into its separate shells (kits glued into one file, or one shell per piece).
pub fn shells(model: &Model) -> Vec<Part> {
    model
        .parts
        .par_iter()
        .flat_map(|p| {
            let mut q = p.clone();
            q.share_identical();
            let mut cs = crate::app::components(&q);
            for (i, c) in cs.iter_mut().enumerate() {
                c.name = if i == 0 { p.name.clone() } else { format!("{} {}", p.name, i + 1) };
            }
            cs
        })
        .collect()
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn new_id(name: &str) -> String {
    let mut slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-').to_string();
    let slug = if slug.is_empty() { "learned".to_string() } else { slug };
    let mut id = slug.clone();
    let mut k = 2;
    while library_dir().join(&id).exists() {
        id = format!("{slug}-{k}");
        k += 1;
    }
    id
}

/// Learn from a model that is already loaded (the file was read natively at full resolution).
pub fn learn(model: &Model, mode: LearnMode, name: &str, source: &str, clearance: f32) -> Result<LearnedItem, String> {
    if model.tri_count() == 0 {
        return Err("The file has no triangles to learn from.".into());
    }
    let pieces = shells(model);
    let (lo, hi) = model.bounds();
    let size = sub(hi, lo);
    let mut item = LearnedItem {
        id: new_id(name),
        name: name.to_string(),
        mode,
        created_unix: now(),
        source_file: source.to_string(),
        parts: pieces.len(),
        vertices: model.parts.iter().map(|p| p.positions.len()).sum(),
        triangles: model.tri_count(),
        dims: BTreeMap::new(),
        notes: Vec::new(),
        cuts: Vec::new(),
        sockets: Vec::new(),
        template_id: None,
    };
    item.dims.insert("width_mm".into(), size[0]);
    item.dims.insert("height_mm".into(), size[1]);
    item.dims.insert("depth_mm".into(), size[2]);
    match mode {
        LearnMode::Joint => learn_joint(&pieces, &mut item, clearance)?,
        LearnMode::LimbSplit => learn_split(&pieces, lo, hi, &mut item),
        LearnMode::Torso => learn_torso(&pieces, lo, hi, &mut item),
        LearnMode::HeadNeck => learn_head(&pieces, lo, hi, &mut item),
    }
    save(&item)?;
    write_mesh(model, &item.dir().join("mesh.acm"))?;
    let (img, _) = crate::anatomy::render_front(model, 160);
    let _ = img.save(item.dir().join("thumb.png"));
    Ok(item)
}

fn learn_joint(pieces: &[Part], item: &mut LearnedItem, clearance: f32) -> Result<(), String> {
    // the moving piece is the smallest shell (peg, ball, knuckle); the biggest is the housing
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    let vol = |p: &Part| {
        let (lo, hi) = p.bounds();
        (hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2])
    };
    order.sort_by(|&a, &b| vol(&pieces[a]).partial_cmp(&vol(&pieces[b])).unwrap_or(std::cmp::Ordering::Equal));
    let male = &pieces[order[0]];
    let (c, axis, len) = crate::anatomy::part_axis(male);
    let (round, ball_d) = sphericity(male);
    let mid_loops = section_loops(male, c, axis);
    let width = mid_loops.iter().map(|l| 2.0 * (l.0 / std::f32::consts::PI).sqrt()).fold(0.0, f32::max);
    // bores across the piece (pin holes) in all three directions through its centre
    let u = perpendicular(axis);
    let w = cross(axis, u);
    let mut bores: Vec<f32> = [axis, u, w].par_iter().flat_map(|d| pieces.iter().flat_map(|p| holes_at(p, c, *d)).map(|h| h.0).collect::<Vec<_>>()).collect();
    bores.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    bores.dedup_by(|a, b| (*a - *b).abs() < 0.1);
    let pin = bores.iter().copied().find(|d| (1.2..=2.4).contains(d));
    let motion = if round > 0.9 {
        "ball"
    } else if pin.is_some() {
        "hinge"
    } else {
        "swivel"
    };
    item.dims.insert("peg_width_mm".into(), width);
    item.dims.insert("peg_length_mm".into(), len);
    if round > 0.9 {
        item.dims.insert("ball_diameter_mm".into(), ball_d);
    }
    if let Some(p) = pin {
        item.dims.insert("pin_bore_mm".into(), p);
        item.notes.push(format!("{p:.2} mm pin bore found: {}", if (p - 1.5).abs() < 0.25 { "a 1.5 mm craft rod hole" } else { "a printed-pin hole" }));
    }
    // clearance between the moving piece and the housing it sits in
    if pieces.len() > 1 {
        let housing = &pieces[order[order.len() - 1]];
        if let Some((hd, _)) = holes_at(housing, c, axis).into_iter().min_by(|a, b| length(sub(a.1, c)).partial_cmp(&length(sub(b.1, c))).unwrap()) {
            let gap = ((hd - width) * 0.5).max(0.0);
            item.dims.insert("measured_clearance_mm".into(), gap);
            item.notes.push(format!("Socket {hd:.2} mm around a {width:.2} mm peg: {gap:.2} mm clearance"));
        }
    }
    item.dims.insert("depth_to_width".into(), len / width.max(1e-3));
    item.notes.push(format!("Moves like a {motion}; saved so it auto-scales to the limb (about 1/5 of the part's thickness deep)."));
    // save it as a Custom Joint Template: male piece in template space (base on the cut plane, +Y in)
    let base = male.positions.iter().map(|p| dot(sub(*p, c), axis)).fold(f32::MAX, f32::min);
    let origin = add(c, scale(axis, base));
    let (x, y, z) = (perpendicular(axis), axis, cross(perpendicular(axis), axis));
    let mut t = male.clone();
    for p in t.positions.iter_mut() {
        let d = sub(*p, origin);
        *p = [dot(d, x), dot(d, y), dot(d, z)];
    }
    t.name = "Male".into();
    let id = crate::templates::new_id(&item.name);
    let m = crate::templates::TemplateManifest {
        id: id.clone(),
        name: item.name.clone(),
        mode: "single".into(),
        motion: motion.into(),
        size_mode: "auto".into(),
        clearance_mm: item.dims.get("measured_clearance_mm").copied().unwrap_or(clearance),
        width_mm: width + 2.0 * clearance,
        length_mm: len,
        rom: match motion {
            "hinge" => [-130.0, 5.0],
            "ball" => [-30.0, 30.0],
            _ => [0.0, 0.0],
        },
        has_insert: false,
        created_unix: now(),
        source_files: vec![item.source_file.clone()],
    };
    crate::templates::save_manifest(&m)?;
    save_obj(&Model { name: m.name.clone(), parts: vec![t] }, &m.dir().join("male.obj"), false)?;
    let _ = crate::templates::write_thumbnail(&m);
    item.template_id = Some(id);
    Ok(())
}

fn learn_split(pieces: &[Part], lo: V3, hi: V3, item: &mut LearnedItem) {
    let h = (hi[1] - lo[1]).max(1e-3);
    let cx = (lo[0] + hi[0]) * 0.5;
    // a cut leaves a matching pair of flat faces: one on each piece, facing each other on the same plane
    struct Face {
        piece: usize,
        n: V3,
        c: V3,
        area: f32,
    }
    let faces: Vec<Face> = pieces
        .par_iter()
        .enumerate()
        .flat_map(|(pi, p)| {
            let (plo, phi) = p.bounds();
            let span = length(sub(phi, plo));
            flat_faces(p, (0.01 * span * span).max(0.5))
                .into_iter()
                .take(6)
                .map(|(n, at, area)| {
                    let loops = section_loops(p, sub(at, scale(n, 0.05)), n);
                    let c = loops.iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()).map(|l| l.1).unwrap_or(at);
                    Face { piece: pi, n, c, area }
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let mut cuts: Vec<LearnedCut> = Vec::new();
    for f in &faces {
        let paired = faces.iter().any(|g| g.piece != f.piece && dot(f.n, g.n) < -0.95 && dot(sub(g.c, f.c), f.n).abs() < 0.4 && length(sub(g.c, f.c)) < f.area.sqrt().max(1.0));
        if !paired {
            continue;
        }
        let p = &pieces[f.piece];
        let pocket = holes_at(p, sub(f.c, scale(f.n, 0.3)), f.n).into_iter().map(|h| h.0).fold(0.0, f32::max);
        let height = (f.c[1] - lo[1]) / h;
        let side = (f.c[0] - cx) / h;
        // the same cut seen from the piece on the other side: keep one
        if cuts.iter().any(|c| (c.height - height).abs() < 0.01 && (c.side - side).abs() < 0.01) {
            continue;
        }
        let nn = if f.n[1] > 0.0 { scale(f.n, -1.0) } else { f.n };
        cuts.push(LearnedCut {
            name: guess_region(height, side),
            height,
            side,
            normal: nn,
            pocket_ratio: if pocket > 0.0 { pocket / (2.0 * (f.area / std::f32::consts::PI).sqrt()).max(1e-3) } else { 0.0 },
        });
    }
    cuts.sort_by(|a, b| b.height.partial_cmp(&a.height).unwrap_or(std::cmp::Ordering::Equal));
    item.dims.insert("cuts".into(), cuts.len() as f32);
    item.dims.insert("shells".into(), pieces.len() as f32);
    item.notes.push(format!("{} separate pieces, {} cuts learned (heights and angles kept as shares of the figure).", pieces.len(), cuts.len()));
    let pockets = cuts.iter().filter(|c| c.pocket_ratio > 0.0).count();
    if pockets > 0 {
        item.notes.push(format!("{pockets} cut face(s) have a joint pocket; their size is kept relative to the face."));
    }
    item.cuts = cuts;
}

fn guess_region(height: f32, side: f32) -> String {
    let s = if side > 0.04 { " L" } else if side < -0.04 { " R" } else { "" };
    let base = if height > 0.83 {
        "Neck"
    } else if height > 0.74 && s.is_empty() {
        "Chest"
    } else if height > 0.70 {
        "Shoulder"
    } else if height > 0.56 && s.is_empty() {
        "Waist"
    } else if height > 0.56 {
        "Elbow"
    } else if height > 0.44 && !s.is_empty() && side.abs() > 0.1 {
        "Wrist"
    } else if height > 0.44 {
        "Hip"
    } else if height > 0.18 {
        "Knee"
    } else {
        "Ankle"
    };
    format!("{base}{s}")
}

fn sockets_of(p: &Part, lo: V3, hi: V3) -> Vec<LearnedSocket> {
    let size = sub(hi, lo);
    let rel = |q: V3| [(q[0] - lo[0]) / size[0].max(1e-3), (q[1] - lo[1]) / size[1].max(1e-3), (q[2] - lo[2]) / size[2].max(1e-3)];
    let w = size[0].max(size[2]).max(1e-3);
    let mut out = Vec::new();
    // probe for wells just inside each face of the box: top (neck), sides (shoulders), bottom (hips)
    let probes: [(&str, V3, V3); 4] = [
        ("Neck socket", [0.5, 0.97, 0.5], [0.0, 1.0, 0.0]),
        ("Shoulder socket L", [0.95, 0.85, 0.5], [1.0, 0.0, 0.0]),
        ("Shoulder socket R", [0.05, 0.85, 0.5], [-1.0, 0.0, 0.0]),
        ("Hip socket", [0.5, 0.04, 0.5], [0.0, -1.0, 0.0]),
    ];
    for (name, at, n) in probes {
        let q = [lo[0] + at[0] * size[0], lo[1] + at[1] * size[1], lo[2] + at[2] * size[2]];
        let holes = holes_at(p, q, n);
        if let Some((d, c)) = holes.into_iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()) {
            // depth: step inwards until the hole closes
            let mut depth = 0.0;
            for k in 1..40 {
                let t = k as f32 * 0.5;
                if holes_at(p, sub(q, scale(n, t)), n).is_empty() {
                    break;
                }
                depth = t;
            }
            out.push(LearnedSocket { name: name.into(), at: rel(c), diameter_ratio: d / w, depth_ratio: depth / w });
        }
    }
    out
}

fn learn_torso(pieces: &[Part], lo: V3, hi: V3, item: &mut LearnedItem) {
    let mut torso = Part::new("Torso", [70, 120, 200]);
    for p in pieces {
        torso.append(p);
    }
    let clam = pieces.len() >= 2 && {
        // two big halves split front / back: their centres differ mostly in Z
        let mut big: Vec<&Part> = pieces.iter().collect();
        big.sort_by(|a, b| b.tris.len().cmp(&a.tris.len()));
        let (a, b) = (big[0].centroid(), big[1].centroid());
        let d = sub(a, b);
        d[2].abs() > d[0].abs() && d[2].abs() > d[1].abs()
    };
    item.dims.insert("clamshell".into(), if clam { 1.0 } else { 0.0 });
    // registration pins: small separate pieces, or small holes on the seam plane
    let mid_z = (lo[2] + hi[2]) * 0.5;
    let pins_holes = holes_at(&torso, [0.0, (lo[1] + hi[1]) * 0.5, mid_z], [0.0, 0.0, 1.0]).into_iter().filter(|h| h.0 < 3.5).count();
    let small_pieces = pieces.iter().filter(|p| {
        let (a, b) = p.bounds();
        length(sub(b, a)) < 0.12 * length(sub(hi, lo))
    });
    let pins = pins_holes.max(small_pieces.count());
    item.dims.insert("registration_pins".into(), pins as f32);
    item.sockets = sockets_of(&torso, lo, hi);
    // wall thickness at each socket: how far the solid reaches around the well
    let patch = crate::contain::Patch::around(&Model { name: String::new(), parts: vec![torso.clone()] }, scale(add(lo, hi), 0.5), length(sub(hi, lo)));
    let size = sub(hi, lo);
    let w = size[0].max(size[2]);
    let walls: Vec<f32> = item
        .sockets
        .par_iter()
        .map(|s| {
            let r = s.diameter_ratio * w * 0.5;
            let c = [lo[0] + s.at[0] * size[0], lo[1] + s.at[1] * size[1], lo[2] + s.at[2] * size[2]];
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]].iter().map(|d| patch.clearance(add(c, scale(*d, r + 0.3))) + 0.3).fold(f32::MAX, f32::min)
        })
        .filter(|w| *w > 0.0 && *w < 1e5)
        .collect();
    if let Some(m) = walls.iter().copied().reduce(f32::min) {
        item.dims.insert("thinnest_socket_wall_mm".into(), m);
    }
    item.notes.push(format!(
        "{}{} registration pin(s), {} socket(s) found ({}).",
        if clam { "Front/back clamshell, " } else { "Solid torso, " },
        pins,
        item.sockets.len(),
        item.sockets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
    ));
}

fn learn_head(pieces: &[Part], lo: V3, hi: V3, item: &mut LearnedItem) {
    let mut head = Part::new("Head", [214, 170, 140]);
    for p in pieces {
        head.append(p);
    }
    let size = sub(hi, lo);
    let w = size[0].max(size[2]).max(1e-3);
    // the neck socket opens in the underside: probe upwards from just above the bottom
    let mut found = None;
    for k in 1..12 {
        let y = lo[1] + k as f32 * 0.02 * size[1];
        if let Some(h) = holes_at(&head, [(lo[0] + hi[0]) * 0.5, y, (lo[2] + hi[2]) * 0.5], [0.0, 1.0, 0.0]).into_iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()) {
            found = Some((y, h));
            break;
        }
    }
    let base_w = section_loops(&head, [0.0, lo[1] + 0.03 * size[1], 0.0], [0.0, 1.0, 0.0]).iter().map(|l| 2.0 * (l.0 / std::f32::consts::PI).sqrt()).fold(0.0, f32::max);
    item.dims.insert("head_height_mm".into(), size[1]);
    item.dims.insert("collar_clearance_mm".into(), base_w);
    if let Some((y0, (d, c))) = found {
        let mut top = y0;
        for k in 1..80 {
            let y = y0 + k as f32 * 0.25;
            if holes_at(&head, [c[0], y, c[2]], [0.0, 1.0, 0.0]).is_empty() {
                break;
            }
            top = y;
        }
        let depth = top - lo[1];
        item.dims.insert("neck_socket_diameter_mm".into(), d);
        item.dims.insert("neck_socket_depth_mm".into(), depth);
        item.dims.insert("pivot_height_ratio".into(), depth / size[1]);
        item.sockets.push(LearnedSocket { name: "Neck socket".into(), at: [(c[0] - lo[0]) / size[0].max(1e-3), depth / size[1], (c[2] - lo[2]) / size[2].max(1e-3)], diameter_ratio: d / w, depth_ratio: depth / w });
        item.notes.push(format!("Neck socket {d:.2} mm across and {depth:.2} mm deep; the head pivots {:.0}% up the head.", 100.0 * depth / size[1]));
    } else {
        item.notes.push("No neck socket found in the underside: the head's size and collar room were learned.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_a_pin_hinge_joint_and_a_split_kit() {
        let dir = std::env::temp_dir().join("ac_learn_test_cfg");
        std::fs::create_dir_all(&dir).unwrap();
        // a joint: a housing with a 6 mm socket and a 5.6 mm peg sitting in it
        let housing = make_tube([0.0, 5.0, 0.0], 3.0, 7.0, 10.0, 48);
        let mut peg = make_cylinder([0.0, 1.0, 0.0], [0.0, 9.0, 0.0], 2.8, 2.8, 48);
        peg.weld(1e-4);
        let model = Model { name: "hinge".into(), parts: vec![housing.clone(), peg.clone()] };
        let pieces = shells(&model);
        assert_eq!(pieces.len(), 2, "the housing and the peg");
        let holes = holes_at(&housing, [0.0, 5.0, 0.0], [0.0, 1.0, 0.0]);
        assert!(holes.iter().any(|h| (h.0 - 6.0).abs() < 0.2), "{holes:?}");
        // a 1.5 mm pin bore through a 6 mm hinge knuckle (seen end-on)
        let knuckle = make_tube([0.0, 0.0, 0.0], 0.75, 3.0, 6.0, 48);
        let bore = holes_at(&knuckle, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert!(bore.iter().any(|h| (h.0 - 1.5).abs() < 0.1), "{bore:?}");
        // a full-resolution binary mesh round trip keeps every triangle
        let p = dir.join("m.acm");
        write_mesh(&model, &p).unwrap();
        let back = read_mesh(&p).unwrap();
        assert_eq!(back.tri_count(), model.tri_count());
        assert_eq!(back.parts[1].positions, model.parts[1].positions);
        // a split kit: the one-piece Test Figure cut by the auto-splitter
        let mut fig = test_figure();
        let mut one = Part::new("Figure", [200, 180, 160]);
        for p in &fig.parts {
            one.append(p);
        }
        fig.parts = vec![one];
        let seg = crate::anatomy::auto_detect(&fig, crate::anatomy::OutfitPreset::Standard).unwrap();
        let planes = crate::separate_ui::separation_planes(&seg.suggestions, 140.0);
        let (sep, _, _) = crate::separate_ui::separate_model(&fig, &planes);
        let (lo, hi) = sep.bounds();
        let mut item = LearnedItem { id: "x".into(), name: "x".into(), mode: LearnMode::LimbSplit, created_unix: 0, source_file: String::new(), parts: 0, vertices: 0, triangles: 0, dims: Default::default(), notes: vec![], cuts: vec![], sockets: vec![], template_id: None };
        learn_split(&shells(&sep), lo, hi, &mut item);
        println!("{:?}", item.cuts.iter().map(|c| format!("{} {:.2} {:.2}", c.name, c.height, c.side)).collect::<Vec<_>>());
        assert!((10..=20).contains(&item.cuts.len()), "{:?}", item.notes);
        assert!(item.cuts.iter().any(|c| c.name.starts_with("Knee")) && item.cuts.iter().any(|c| c.name.starts_with("Neck")));
    }
}
