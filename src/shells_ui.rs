//! Shell splits that keep the outfit intact, the way printed collector figures are built:
//! front/back clamshell torsos and pelvises (the halves sandwich shoulder discs, neck posts and hip
//! T-bars, lined up by registration pins), and garment-preserving recesses (collars, cuffs, robes and
//! boot tops stay whole on their shell while the limb plugs into a well inside).

use crate::app::*;
use crate::settings::Material;
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};
use serde_json::json;

#[derive(Clone)]
pub struct ClamSettings {
    pub pins: u32,
    pub pin_d: f32,
    pub pin_h: f32,
    pub offset: f32,
    pub glue: bool,
    pub chosen: std::collections::BTreeSet<String>,
    /// Hollow the shell part to an even wall before splitting it.
    pub hollow: bool,
}

impl Default for ClamSettings {
    fn default() -> Self {
        Self { pins: 3, pin_d: 1.50, pin_h: 2.20, offset: 0.0, glue: true, chosen: Default::default(), hollow: true }
    }
}

/// A built-in hollow + clamshell split running in the background: per part (name, front or the
/// hollowed part, back).
pub type ShellResult = Result<Vec<(String, crate::mesh::Part, Option<crate::mesh::Part>)>, String>;

/// Socket clearances for registration pins: (radial, axial) mm.
pub fn reg_pin_clearance(m: Material) -> (f32, f32) {
    match m {
        Material::Resin => (0.15, 0.25),
        Material::Filament => (0.25, 0.35),
    }
}

/// Parts that usually become clamshells (torso, chest, pelvis, hips, body).
fn shell_candidate(name: &str) -> bool {
    let n = name.to_lowercase();
    !n.contains("front") && !n.contains("back") && ["torso", "chest", "pelvis", "hips", "body", "abdomen"].iter().any(|w| n.contains(w))
}

impl App {
    /// Step 5: split torso / pelvis into front & back shells with registration pins.
    pub fn clamshell_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "Clamshell shells (front / back)");
        ui.label(
            RichText::new("Splits the torso or pelvis into a front and a back shell. The joint sockets inside stay as cavities, so the shoulder discs, neck post and hip T-bar are sandwiched when you close the shells. Registration pins on the back shell make the front fit only one way round. Do this after building the joints.")
                .size(11.5)
                .color(Color32::from_gray(160)),
        );
        let names: Vec<String> = self
            .model
            .as_ref()
            .map(|m| m.parts.iter().enumerate().filter(|(i, p)| shell_candidate(&p.name) || self.selected == Some(*i)).map(|(_, p)| p.name.clone()).collect())
            .unwrap_or_default();
        if names.is_empty() {
            ui.label(RichText::new("No torso or pelvis part yet (select a part to split it).").size(11.5));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for n in &names {
                let mut on = self.clam.chosen.contains(n);
                if ui.checkbox(&mut on, n).changed() {
                    if on {
                        self.clam.chosen.insert(n.clone());
                    } else {
                        self.clam.chosen.remove(n);
                    }
                }
            }
        });
        let (rad, axl) = reg_pin_clearance(self.material);
        ui.horizontal_wrapped(|ui| {
            ui.label("Registration pins");
            ui.add(egui::Slider::new(&mut self.clam.pins, 2..=4));
            ui.label("Ø");
            ui.add(crate::ui::mm(&mut self.clam.pin_d, 0.8, 3.0));
            ui.label("tall");
            ui.add(crate::ui::mm(&mut self.clam.pin_h, 1.0, 5.0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Seam");
            ui.add(egui::Slider::new(&mut self.clam.offset, -6.0..=6.0).suffix(" mm").text("forward / back"));
        });
        ui.checkbox(&mut self.clam.glue, "Glue relief ring around each socket");
        ui.label(RichText::new(format!("Pins: 45° bullet tips, {} placed asymmetrically so the shells only close one way. Sockets +{rad:.2} mm around, +{axl:.2} mm deeper, chamfered mouth.", self.clam.pins)).size(11.5).color(Color32::from_gray(160)));
        let n = self.clam.chosen.iter().filter(|c| names.contains(c)).count();
        // built-in: hollow to an even wall, then split front / back (no Blender needed)
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.clam.hollow, "Hollow inside, wall").on_hover_text("Carves out the inside so the shell is an even wall all round: lighter, less resin or filament, less warping");
            ui.add_enabled(self.clam.hollow, crate::ui::mm(&mut self.wall_mm, 1.0, 5.0));
        });
        #[cfg(feature = "manifold")]
        {
            let busy = self.shell_job.is_some();
            let label = if busy {
                format!("Working… {:.0} s", self.shell_job.as_ref().map(|j| j.1.elapsed().as_secs_f32()).unwrap_or(0.0))
            } else if self.clam.hollow {
                format!("🐚 Hollow & split {n} part(s) front / back (built-in)")
            } else {
                format!("🐚 Split {n} part(s) front / back (built-in)")
            };
            if ui.add_enabled(n > 0 && !busy, egui::Button::new(RichText::new(label).strong())).on_hover_text("Runs in ActionCraft itself on all CPU cores; Blender isn't needed").clicked() {
                self.run_builtin_shells(names.clone());
            }
        }
        if self.blender_ready() && ui.add_enabled(n > 0, egui::Button::new(format!("Split {n} part(s) in Blender (with registration pins)"))).clicked() {
            self.run_clamshell();
        }
    }

    /// Hollow (optional) and split the chosen shell parts on a background thread.
    #[cfg(feature = "manifold")]
    pub fn run_builtin_shells(&mut self, names: Vec<String>) {
        let Some(model) = &self.model else { return };
        let chosen: Vec<crate::mesh::Part> = model.parts.iter().filter(|p| self.clam.chosen.contains(&p.name) && names.contains(&p.name)).cloned().collect();
        if chosen.is_empty() {
            return;
        }
        let (hollow, wall, offset) = (self.clam.hollow, self.wall_mm, self.clam.offset);
        let auto = crate::engine::joints::silurian::params().auto_size;
        let pins = (self.clam.pins > 0).then_some((self.clam.pins as usize, self.clam.pin_d, self.clam.pin_h));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let mut out = Vec::new();
            for p in &chosen {
                let (lo, hi) = p.bounds();
                let seam = (lo[2] + hi[2]) * 0.5 + offset;
                // auto-size: the wall is 6% of the torso's width, kept between 1.2 and 2.5 mm
                let wall = if auto { (0.06 * (hi[0] - lo[0])).clamp(1.2, 2.5) } else { wall };
                match hollow_split_pinned(p, wall, hollow, Some(seam), pins) {
                    Ok((front, back, fitted)) => {
                        eprintln!("ActionCraft shells: {} — {:.2} mm wall, {fitted} alignment pin(s)", p.name, wall);
                        out.push((format!("{}|{wall:.2}|{fitted}", p.name), front, back))
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
            crate::app::time_log("hollow + clamshell (background)", t);
            let _ = tx.send(Ok(out));
        });
        self.shell_job = Some((rx, std::time::Instant::now()));
        self.info(if hollow { "Hollowing and splitting the shell parts in the background…" } else { "Splitting the shell parts in the background…" });
    }

    /// Put finished built-in shells into the figure: the back shell takes the part's place (so
    /// everything hanging from it stays attached), the front shell hangs from the back.
    pub fn poll_shells(&mut self) {
        let Some((rx, started)) = &self.shell_job else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.shell_job = None;
                return;
            }
        };
        let secs = started.elapsed().as_secs_f32();
        self.shell_job = None;
        match r {
            Err(e) => self.warn(format!("Couldn't make the shells: {e}. (Fix holes first, or use Blender.)")),
            Ok(list) => {
                self.push_undo();
                let Some(m) = self.model.as_mut() else { return };
                let mut done = Vec::new();
                for (tag, front, back) in list {
                    // "name|wall|pins" from the shell thread
                    let mut it = tag.split('|');
                    let name = it.next().unwrap_or_default().to_string();
                    let wall: f32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                    let pins: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let detail = format!("{name} ({wall:.1} mm wall, {pins} alignment pin{})", if pins == 1 { "" } else { "s" });
                    let Some(i) = m.parts.iter().position(|p| p.name == name) else { continue };
                    let old = m.parts[i].clone();
                    let keep = |mut p: crate::mesh::Part, n: String| {
                        p.name = n;
                        p.color = old.color;
                        p.pivot = old.pivot;
                        p.pose = old.pose;
                        p.visible = true;
                        p
                    };
                    match back {
                        Some(back) => {
                            let mut b = keep(back, format!("{name} Back"));
                            b.parent = old.parent;
                            let mut f = keep(front, format!("{name} Front"));
                            f.parent = Some(i);
                            f.color = [old.color[0].saturating_add(25), old.color[1].saturating_add(25), old.color[2].saturating_add(25)];
                            m.parts[i] = b;
                            m.parts.push(f);
                        }
                        None => {
                            let mut h = keep(front, name.clone());
                            h.parent = old.parent;
                            m.parts[i] = h;
                        }
                    }
                    done.push(detail);
                }
                self.clam.chosen.clear();
                self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                self.good(format!("🐚 {} done in {secs:.1} s: front & back shells{}", done.join(", "), if self.clam.hollow { " (hollow)" } else { "" }));
            }
        }
    }

    fn run_clamshell(&mut self) {
        let (rad, axl) = reg_pin_clearance(self.material);
        let c = self.clam.clone();
        let parts: Vec<serde_json::Value> = c
            .chosen
            .iter()
            .map(|n| {
                json!({
                    "part": n.replace(' ', "_"),
                    // the figure faces +Z in ActionCraft; Blender gets it in its own axes
                    "normal": crate::blender::to_blender([0.0, 0.0, 1.0]),
                    "offset_mm": c.offset, "pins": c.pins, "pin_d": c.pin_d, "pin_h": c.pin_h,
                    "radial": rad, "axial": axl, "glue_groove": c.glue,
                })
            })
            .collect();
        self.send_model_job("clamshell", json!({ "parts": parts }), "clamshell");
        self.clam.chosen.clear();
        self.info("Blender is splitting the shells and adding registration pins…");
    }
}

// ------------------------------------------------------------------ built-in hollow + clamshell

/// Distance (mm) from each grid point inside `part` to its surface, on a regular grid (0 outside).
/// Inside is found by casting a ray up every grid column (crossings counted), the distance by an
/// exact Euclidean distance transform. Returns (grid origin, cell size, dims, distances).
#[cfg(feature = "manifold")]
fn inside_distance(part: &crate::mesh::Part, cell: f32) -> ([f32; 3], f32, [usize; 3], Vec<f32>) {
    use rayon::prelude::*;
    let (lo, hi) = part.bounds();
    let pad = 2.0 * cell;
    let o = [lo[0] - pad, lo[1] - pad, lo[2] - pad];
    let dims = [0, 1, 2].map(|k| (((hi[k] - lo[k]) + 2.0 * pad) / cell).ceil() as usize + 1);
    let (nx, ny, nz) = (dims[0], dims[1], dims[2]);
    // triangles bucketed by the x/z columns they cover
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); nx * nz];
    for (ti, t) in part.tris.iter().enumerate() {
        let v = t.map(|i| part.positions[i as usize]);
        let x0 = ((v.iter().map(|p| p[0]).fold(f32::MAX, f32::min) - o[0]) / cell).floor().max(0.0) as usize;
        let x1 = (((v.iter().map(|p| p[0]).fold(f32::MIN, f32::max) - o[0]) / cell).ceil() as usize).min(nx - 1);
        let z0 = ((v.iter().map(|p| p[2]).fold(f32::MAX, f32::min) - o[2]) / cell).floor().max(0.0) as usize;
        let z1 = (((v.iter().map(|p| p[2]).fold(f32::MIN, f32::max) - o[2]) / cell).ceil() as usize).min(nz - 1);
        for x in x0..=x1 {
            for z in z0..=z1 {
                buckets[x * nz + z].push(ti as u32);
            }
        }
    }
    let inf = 1e20f32;
    // f = 0 outside, inf inside (squared distances in cells)
    let mut f = vec![0.0f32; nx * ny * nz];
    let idx = |x: usize, y: usize, z: usize| (x * ny + y) * nz + z;
    let cols: Vec<(usize, usize, Vec<bool>)> = (0..nx * nz)
        .into_par_iter()
        .map(|c| {
            let (x, z) = (c / nz, c % nz);
            // a hair off the grid line so rays don't run exactly along edges
            let px = o[0] + x as f32 * cell + 1.3e-4;
            let pz = o[2] + z as f32 * cell + 0.7e-4;
            let mut hits: Vec<f32> = Vec::new();
            for &ti in &buckets[c] {
                let t = part.tris[ti as usize];
                let (a, b, cc) = (part.positions[t[0] as usize], part.positions[t[1] as usize], part.positions[t[2] as usize]);
                let d = (b[0] - a[0]) * (cc[2] - a[2]) - (cc[0] - a[0]) * (b[2] - a[2]);
                if d.abs() < 1e-12 {
                    continue;
                }
                let w1 = ((px - a[0]) * (cc[2] - a[2]) - (cc[0] - a[0]) * (pz - a[2])) / d;
                let w2 = ((b[0] - a[0]) * (pz - a[2]) - (px - a[0]) * (b[2] - a[2])) / d;
                if w1 < 0.0 || w2 < 0.0 || w1 + w2 > 1.0 {
                    continue;
                }
                hits.push(a[1] + w1 * (b[1] - a[1]) + w2 * (cc[1] - a[1]));
            }
            hits.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
            let mut inside = vec![false; ny];
            for pair in hits.as_chunks::<2>().0 {
                for (y, slot) in inside.iter_mut().enumerate() {
                    let py = o[1] + y as f32 * cell;
                    if py > pair[0] && py < pair[1] {
                        *slot = true;
                    }
                }
            }
            (x, z, inside)
        })
        .collect();
    for (x, z, inside) in cols {
        for (y, &i) in inside.iter().enumerate() {
            if i {
                f[idx(x, y, z)] = inf;
            }
        }
    }
    // exact squared distance transform, one axis at a time (Felzenszwalb & Huttenlocher)
    fn edt1(f: &mut [f32]) {
        let n = f.len();
        let mut d = vec![0.0f32; n];
        let mut v = vec![0usize; n];
        let mut zz = vec![0.0f32; n + 1];
        let mut k = 0usize;
        v[0] = 0;
        zz[0] = f32::NEG_INFINITY;
        zz[1] = f32::INFINITY;
        let sect = |f: &[f32], q: usize, p: usize| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
        for q in 1..n {
            let mut s = sect(f, q, v[k]);
            // zz[0] is -inf, so this never runs below k = 0
            while s <= zz[k] {
                k -= 1;
                s = sect(f, q, v[k]);
            }
            k += 1;
            v[k] = q;
            zz[k] = s;
            zz[k + 1] = f32::INFINITY;
        }
        k = 0;
        for (q, out) in d.iter_mut().enumerate() {
            while zz[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            *out = (q as f32 - p as f32).powi(2) + f[p];
        }
        f.copy_from_slice(&d);
    }
    // along z (contiguous)
    f.par_chunks_mut(nz).for_each(edt1);
    // along y
    let mut tmp = f.clone();
    tmp.par_chunks_mut(ny * nz).enumerate().for_each(|(x, slab)| {
        let mut line = vec![0.0f32; ny];
        for z in 0..nz {
            for y in 0..ny {
                line[y] = f[(x * ny + y) * nz + z];
            }
            edt1(&mut line);
            for y in 0..ny {
                slab[y * nz + z] = line[y];
            }
        }
    });
    // along x
    let f2 = tmp.clone();
    let mut out = vec![0.0f32; nx * ny * nz];
    let yz: Vec<Vec<f32>> = (0..ny * nz)
        .into_par_iter()
        .map(|c| {
            let (y, z) = (c / nz, c % nz);
            let mut line: Vec<f32> = (0..nx).map(|x| f2[(x * ny + y) * nz + z]).collect();
            edt1(&mut line);
            line
        })
        .collect();
    for (c, line) in yz.into_iter().enumerate() {
        let (y, z) = (c / nz, c % nz);
        for (x, d2) in line.into_iter().enumerate() {
            out[(x * ny + y) * nz + z] = if d2 >= inf * 0.5 { 0.0 } else { d2.sqrt() * cell };
        }
    }
    (o, cell, dims, out)
}

/// Hollow a part to an even wall (the inside is carved out, `wall` mm from the skin everywhere) and,
/// if `split_z` is given, split it front / back there. Built-in (Manifold kernel), no Blender.
/// Returns the pieces: (front, back) when split, else (hollowed part, None).
#[cfg(feature = "manifold")]
#[allow(dead_code)]
pub fn hollow_and_split(part: &crate::mesh::Part, wall: f32, hollow: bool, split_z: Option<f32>) -> Result<(crate::mesh::Part, Option<crate::mesh::Part>), String> {
    hollow_split_pinned(part, wall, hollow, split_z, None).map(|r| (r.0, r.1))
}

/// [`hollow_and_split`] plus alignment pins on the mating rim: `pins` = (how many, pin Ø, height).
/// Pins (45° tips) go on the back shell, sockets (+0.10 mm on Ø, chamfered mouth) in the front;
/// rim spots narrower than 2.8 mm are skipped. Returns the pieces and how many pins fitted.
#[cfg(feature = "manifold")]
pub fn hollow_split_pinned(part: &crate::mesh::Part, wall: f32, hollow: bool, split_z: Option<f32>, pins: Option<(usize, f32, f32)>) -> Result<(crate::mesh::Part, Option<crate::mesh::Part>, usize), String> {
    use manifold_csg::Manifold;
    let verts: Vec<f32> = part.positions.iter().flat_map(|v| [v[0], v[1], v[2]]).collect();
    let tris: Vec<u32> = part.tris.iter().flat_map(|t| *t).collect();
    let mut solid = Manifold::from_mesh_f32(&verts, 3, &tris).map_err(|e| format!("the {} isn't a closed solid ({e:?})", part.name))?;
    if solid.is_empty() {
        return Err(format!("the {} isn't a closed solid", part.name));
    }
    let (lo, hi) = part.bounds();
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let cell = (size / 140.0).clamp(0.3, 0.8);
    let field = if hollow || (pins.is_some() && split_z.is_some()) {
        let t = std::time::Instant::now();
        let f = inside_distance(part, cell);
        crate::app::time_log("hollow: distance field", t);
        Some(f)
    } else {
        None
    };
    // alignment pin spots on the seam plane: solid rim at least 2.8 mm wide round the pin
    let mut pin_spots: Vec<[f32; 2]> = Vec::new();
    if let (Some((n, pin_d, _)), Some(z), Some((o, c, dims, dist))) = (pins, split_z, field.as_ref()) {
        let need = (pin_d * 0.5 + 0.7).max(1.4);
        let at = |x: f32, y: f32| -> f32 {
            let g = [((x - o[0]) / c).round(), ((y - o[1]) / c).round(), ((z - o[2]) / c).round()];
            if g.iter().zip(dims.iter()).any(|(v, d)| *v < 0.0 || *v >= *d as f32) {
                return 0.0;
            }
            dist[((g[0] as usize) * dims[1] + g[1] as usize) * dims[2] + g[2] as usize]
        };
        let mut cand = Vec::new();
        let mut y = lo[1];
        while y <= hi[1] {
            let mut x = lo[0];
            while x <= hi[0] {
                let d = at(x, y);
                // inside the solid, at least `need` from the skin, and (hollow) at least `need` from the cavity
                if d >= need && (!hollow || d <= wall - need) {
                    cand.push(([x, y], d));
                }
                x += *c;
            }
            y += *c;
        }
        // spread them out: farthest-point picking, starting at the thickest spot
        if let Some(first) = cand.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
            pin_spots.push(first.0);
            while pin_spots.len() < n {
                let next = cand.iter().map(|(p, _)| (*p, pin_spots.iter().map(|q| (p[0] - q[0]).hypot(p[1] - q[1])).fold(f32::MAX, f32::min))).max_by(|a, b| a.1.total_cmp(&b.1));
                match next {
                    Some((p, d)) if d > 4.0 * need => pin_spots.push(p),
                    _ => break,
                }
            }
        }
    }
    if hollow {
        let (o, c, dims, dist) = field.clone().unwrap_or_else(|| inside_distance(part, cell));
        let inside_cells = dist.iter().filter(|d| **d > 0.0).count();
        let deep = dist.iter().cloned().fold(0.0f32, f32::max);
        let sample = move |x: f64, y: f64, z: f64| -> f64 {
            let g = [(x as f32 - o[0]) / c, (y as f32 - o[1]) / c, (z as f32 - o[2]) / c];
            if g.iter().zip(dims.iter()).any(|(v, n)| *v < 0.0 || *v > (*n - 1) as f32) {
                return -(wall as f64);
            }
            let i = g.map(|v| v.floor() as usize);
            let i = [i[0].min(dims[0] - 2), i[1].min(dims[1] - 2), i[2].min(dims[2] - 2)];
            let fr = [g[0] - i[0] as f32, g[1] - i[1] as f32, g[2] - i[2] as f32];
            let at = |a: usize, b: usize, cc: usize| dist[((i[0] + a) * dims[1] + (i[1] + b)) * dims[2] + (i[2] + cc)];
            let mut v = 0.0f32;
            for (a, wa) in [(0, 1.0 - fr[0]), (1, fr[0])] {
                for (b, wb) in [(0, 1.0 - fr[1]), (1, fr[1])] {
                    for (cc, wc) in [(0, 1.0 - fr[2]), (1, fr[2])] {
                        v += wa * wb * wc * at(a, b, cc);
                    }
                }
            }
            (v - wall) as f64
        };
        let t = std::time::Instant::now();
        let bounds = ([lo[0] as f64, lo[1] as f64, lo[2] as f64], [hi[0] as f64, hi[1] as f64, hi[2] as f64]);
        let core = Manifold::from_sdf(sample, bounds, cell as f64, 0.0, (cell * 0.1) as f64);
        crate::app::time_log("hollow: inner wall surface", t);
        eprintln!("ActionCraft hollow: {} — grid {:?} at {:.2} mm, {} cells inside, deepest {:.1} mm, inner wall {} triangles", part.name, dims, cell, inside_cells, deep, core.num_tri());
        if !core.is_empty() {
            let t = std::time::Instant::now();
            solid = solid.difference(&core);
            crate::app::time_log("hollow: carve", t);
        }
    }
    let to_part = |m: &Manifold, name: &str| {
        let (vp, np, tv) = m.to_mesh_f32();
        let np = np.max(3);
        let mut out = crate::mesh::Part::new(name, part.color);
        out.positions = vp.chunks_exact(np).map(|c| [c[0], c[1], c[2]]).collect();
        out.tris = tv.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
        out
    };
    match split_z {
        Some(z) => {
            let (mut front, mut back) = solid.split_by_plane([0.0, 0.0, 1.0], z as f64);
            if front.is_empty() || back.is_empty() {
                return Err(format!("the seam doesn't cross the {}", part.name));
            }
            // alignment pins: on the back shell, pointing forward; sockets in the front shell
            let mut fitted = 0;
            if let Some((_, pin_d, pin_h)) = pins {
                let r = pin_d * 0.5;
                let ch = (r * 0.4).min(0.4);
                for p in &pin_spots {
                    let pin = Manifold::cylinder((pin_h - ch + 1.0) as f64, r as f64, r as f64, 32, false)
                        .translate(p[0] as f64, p[1] as f64, (z - 1.0) as f64)
                        .union(&Manifold::cylinder(ch as f64, r as f64, (r - ch).max(0.1) as f64, 32, false).translate(p[0] as f64, p[1] as f64, (z + pin_h - ch) as f64));
                    let sock = Manifold::cylinder((pin_h + 0.2) as f64, (r + 0.05) as f64, (r + 0.05) as f64, 32, false)
                        .translate(p[0] as f64, p[1] as f64, z as f64 - 0.01)
                        .union(&Manifold::cylinder(0.3, (r + 0.35) as f64, (r + 0.05) as f64, 32, false).translate(p[0] as f64, p[1] as f64, z as f64 - 0.01));
                    let nb = back.union(&pin);
                    let nf = front.difference(&sock);
                    if !nb.is_empty() && !nf.is_empty() {
                        back = nb;
                        front = nf;
                        fitted += 1;
                    }
                }
            }
            Ok((to_part(&front, &format!("{} Front", part.name)), Some(to_part(&back, &format!("{} Back", part.name))), fitted))
        }
        None => Ok((to_part(&solid, &part.name), None, 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::*;

    #[test]
    fn clamshell_back_takes_the_torsos_place() {
        let fig = test_figure();
        let torso = fig.parts.iter().position(|p| p.name == "Torso").unwrap();
        // what Blender sends back after a clamshell split: Torso_Back, Torso_Front, everything else as-is
        let mut new = fig.clone();
        let mut front = new.parts[torso].clone();
        front.name = "Torso_Front".into();
        new.parts[torso].name = "Torso_Back".into();
        new.parts.push(front);
        for p in new.parts.iter_mut() {
            p.name = p.name.replace(' ', "_");
            p.parent = None;
        }
        let merged = crate::app::merge_back(Some(&fig), new);
        let idx = |n: &str| merged.parts.iter().position(|p| p.name == n).unwrap_or_else(|| panic!("{n}"));
        let back = idx("Torso Back");
        assert_eq!(merged.parts[idx("Upper Arm L")].parent, Some(back), "arms hang from the back shell");
        assert_eq!(merged.parts[idx("Torso Front")].parent, Some(back), "front shell hangs from the back");
        assert_eq!(merged.parts[back].parent, fig.parts[torso].parent.map(|_| idx("Pelvis")));
        assert_eq!(reg_pin_clearance(Material::Filament), (0.25, 0.35));
        assert!(shell_candidate("Torso") && shell_candidate("Pelvis") && !shell_candidate("Torso Front"));
    }
}
