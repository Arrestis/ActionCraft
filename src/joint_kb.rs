//! Joint Knowledge Base: measured joints from real printed figure kits, ingested from JointCraft
//! "structurecraft.joint-preset-profile" JSON files, and the construction rules learned from them.
//!
//! Each profile describes one kit part (Ogron Left Thigh, Karfel Android Upper Torso, …) and the
//! joints detected on it: pin-bore hinges (single / double knuckle), swivel pegs and ball sockets,
//! with their sizes, clearances, collar walls and fit class. The knowledge base keeps every sample
//! (deduplicated by the source mesh's content hash), tags it with a body area from the part name, and
//! derives the rules ActionCraft's joint builder uses:
//!
//! * pin-to-hole radial clearance for a press / snap fit and for a running (free-turning) fit,
//! * the thinnest collar wall the kits trust round a pin bore,
//! * knuckle outer diameter relative to the bore,
//! * swivel-peg length relative to its diameter,
//! * which joint types each body area uses (the construction techniques).
//!
//! A built-in baseline (the profiles this build was trained on) ships with the program; profiles you
//! add later are merged into `<config>/ActionCraft/joint_knowledge.json`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The built-in baseline (generated from the kits in the training set).
const BASELINE: &str = include_str!("../assets/joint_knowledge_baseline.json");

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct KbSource {
    pub file: String,
    pub part: String,
    pub hash: String,
    pub height_mm: f32,
    pub joints: usize,
}

/// One measured hinge pin bore.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct HingeSample {
    pub part: String,
    pub area: String,
    pub knuckles: u32,
    pub pin_d: f32,
    pub hole_d: f32,
    pub radial_clearance: f32,
    pub collar_wall: f32,
    pub knuckle_od: f32,
    pub span: f32,
    pub fit: String,
    pub tag: String,
    pub confidence: f32,
}

/// One measured swivel peg.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PegSample {
    pub part: String,
    pub area: String,
    pub shaft_d: f32,
    pub shaft_len: f32,
    pub flange: f32,
    pub bore_clearance: f32,
    pub over_limb: f32,
}

/// One measured ball socket.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BallSample {
    pub part: String,
    pub area: String,
    pub ball_r: f32,
    pub clearance: f32,
    pub over_limb: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct JointKb {
    pub sources: Vec<KbSource>,
    pub hinges: Vec<HingeSample>,
    pub pegs: Vec<PegSample>,
    pub balls: Vec<BallSample>,
}

/// The rules the joint builder uses (None where the knowledge base has too few samples).
#[derive(Clone, Debug, Default)]
pub struct KbTuning {
    /// radial pin clearance for a press / snap fit (mm)
    pub snap_radial: Option<f32>,
    /// radial pin clearance for a running, free-turning fit (mm)
    pub running_radial: Option<f32>,
    /// the thinnest collar wall the kits use round a pin bore (10th percentile of real collars, mm)
    pub min_collar_wall: Option<f32>,
    /// knuckle outer diameter over bore diameter (median)
    pub od_over_hole: Option<f32>,
    /// swivel-peg length over diameter (median)
    pub peg_len_over_d: Option<f32>,
    /// the rod sizes the kits use (most common first)
    pub rods: Vec<(f32, usize)>,
    pub samples: usize,
}

// ------------------------------------------------------------------ the JointCraft profile format

#[derive(Deserialize, Default)]
#[serde(default)]
struct Profile {
    schema: String,
    source: PSource,
    figure: PFigure,
    joints: Vec<PJoint>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PSource {
    file_name: String,
    content_hash_fnv1a64: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PFigure {
    name: String,
    height_mm: f32,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PJoint {
    kind: String,
    confidence: f32,
    tolerance_tag: String,
    hinge: Option<PHinge>,
    swivel_peg: Option<PPeg>,
    ball_socket: Option<serde_json::Value>,
    normalization: Option<PNorm>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PHinge {
    knuckle_count: u32,
    disc_thickness_mm: f32,
    knuckle_outer_diameter_mm: f32,
    pin_diameter_mm: f32,
    hole_diameter_mm: f32,
    pin_to_hole_clearance_mm: f32,
    collar_wall_thickness_mm: f32,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PPeg {
    shaft_diameter_mm: f32,
    shaft_length_mm: f32,
    retention_flange_overhang_mm: f32,
    bore_clearance_mm: f32,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct PNorm {
    fit_class: String,
    shaft_diameter_over_limb: Option<f32>,
    ball_radius_over_limb: Option<f32>,
}

/// The body area a kit part belongs to, from its name.
pub fn area_of(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |w: &str| n.contains(w);
    if has("gun") || has("weapon") || has("remote") || has("statue") || has("accessory") || has("button") || has("base") {
        "accessory"
    } else if has("head") {
        "head"
    } else if has("shoulder") || has("upper arm") || has("upper_arm") {
        "shoulder / upper arm"
    } else if has("lower arm") || has("forearm") {
        "forearm"
    } else if has("hand") {
        "hand"
    } else if has("crotch") || has("hip") || has("belt") || has("lower torso") {
        "hips / crotch"
    } else if has("thigh") || has("upper leg") {
        "thigh"
    } else if has("lower leg") || has(" leg") || has("ankle") {
        "lower leg"
    } else if has("foot") || has("feet") {
        "foot"
    } else if has("torso") || has("body") || has("chest") || has("tunic") || has("flap") {
        "torso"
    } else if has("tail") {
        "tail"
    } else {
        "other"
    }
}

impl JointKb {
    /// Add one JointCraft profile (text). Returns how many joints it added (0 if already known).
    pub fn ingest_str(&mut self, text: &str, file: &str) -> Result<usize, String> {
        let p: Profile = serde_json::from_str(text).map_err(|e| format!("{file}: not a joint profile ({e})"))?;
        if !p.schema.contains("joint-preset-profile") {
            return Err(format!("{file}: not a JointCraft joint-preset profile"));
        }
        let hash = if p.source.content_hash_fnv1a64.is_empty() { format!("{file}:{}", text.len()) } else { p.source.content_hash_fnv1a64.clone() };
        if self.sources.iter().any(|s| s.hash == hash) {
            return Ok(0);
        }
        let part = if p.figure.name.trim().is_empty() { p.source.file_name.clone() } else { p.figure.name.split_whitespace().collect::<Vec<_>>().join(" ") };
        let area = area_of(&part).to_string();
        let mut added = 0;
        for j in &p.joints {
            let fit = j.normalization.as_ref().map(|n| n.fit_class.clone()).unwrap_or_default();
            if let Some(h) = &j.hinge {
                if h.hole_diameter_mm > 0.3 {
                    self.hinges.push(HingeSample {
                        part: part.clone(),
                        area: area.clone(),
                        knuckles: h.knuckle_count.max(if j.kind.contains("double") { 2 } else { 1 }),
                        pin_d: h.pin_diameter_mm,
                        hole_d: h.hole_diameter_mm,
                        radial_clearance: h.pin_to_hole_clearance_mm,
                        collar_wall: h.collar_wall_thickness_mm,
                        knuckle_od: h.knuckle_outer_diameter_mm,
                        span: h.disc_thickness_mm,
                        fit: fit.clone(),
                        tag: j.tolerance_tag.clone(),
                        confidence: j.confidence,
                    });
                    added += 1;
                }
            }
            if let Some(g) = &j.swivel_peg {
                if g.shaft_diameter_mm > 0.3 {
                    self.pegs.push(PegSample {
                        part: part.clone(),
                        area: area.clone(),
                        shaft_d: g.shaft_diameter_mm,
                        shaft_len: g.shaft_length_mm,
                        flange: g.retention_flange_overhang_mm,
                        bore_clearance: g.bore_clearance_mm,
                        over_limb: j.normalization.as_ref().and_then(|n| n.shaft_diameter_over_limb).unwrap_or(0.0),
                    });
                    added += 1;
                }
            }
            if let Some(b) = &j.ball_socket {
                let r = b.get("ball_radius_mm").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                if r > 0.3 {
                    self.balls.push(BallSample {
                        part: part.clone(),
                        area: area.clone(),
                        ball_r: r,
                        clearance: b.get("clearance_mm").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        over_limb: j.normalization.as_ref().and_then(|n| n.ball_radius_over_limb).unwrap_or(0.0),
                    });
                    added += 1;
                }
            }
        }
        self.sources.push(KbSource { file: file.to_string(), part, hash, height_mm: p.figure.height_mm, joints: added });
        Ok(added)
    }

    /// Ingest every `*.json` profile in a folder. Returns (files read, joints added, problems).
    pub fn ingest_folder(&mut self, dir: &Path) -> (usize, usize, Vec<String>) {
        let mut files = 0;
        let mut joints = 0;
        let mut problems = Vec::new();
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        paths.sort();
        for p in paths.iter().filter(|p| p.extension().map(|e| e.eq_ignore_ascii_case("json")).unwrap_or(false)) {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            match std::fs::read_to_string(p) {
                Ok(text) => match self.ingest_str(&text, &name) {
                    Ok(n) => {
                        files += 1;
                        joints += n;
                    }
                    Err(e) => problems.push(e),
                },
                Err(e) => problems.push(format!("{name}: {e}")),
            }
        }
        (files, joints, problems)
    }

    pub fn merge(&mut self, other: &JointKb) {
        for (i, s) in other.sources.iter().enumerate() {
            if self.sources.iter().any(|x| x.hash == s.hash) {
                continue;
            }
            let _ = i;
            self.sources.push(s.clone());
            self.hinges.extend(other.hinges.iter().filter(|h| h.part == s.part).cloned());
            self.pegs.extend(other.pegs.iter().filter(|g| g.part == s.part).cloned());
            self.balls.extend(other.balls.iter().filter(|b| b.part == s.part).cloned());
        }
    }

    /// The rules learned from the samples.
    pub fn tuning(&self) -> KbTuning {
        fn median(mut v: Vec<f32>) -> Option<f32> {
            if v.len() < 3 {
                return None;
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            Some(v[v.len() / 2])
        }
        fn quartile(mut v: Vec<f32>) -> Option<f32> {
            if v.len() < 4 {
                return None;
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            Some(v[v.len() / 10])
        }
        let good = |h: &&HingeSample| h.confidence >= 0.5 && h.hole_d > 0.5 && h.hole_d < 6.0;
        let snap = median(self.hinges.iter().filter(good).filter(|h| h.fit.contains("snap")).map(|h| h.radial_clearance.max(0.0)).collect());
        let running = median(self.hinges.iter().filter(good).filter(|h| h.fit.contains("running")).map(|h| h.radial_clearance.max(0.0)).collect());
        // walls under 0.6 mm are thin flanges round shallow counterbores, not load-bearing collars
        let wall = quartile(self.hinges.iter().filter(good).map(|h| h.collar_wall).filter(|w| *w >= 0.6).collect());
        let od = median(self.hinges.iter().filter(good).filter(|h| h.knuckle_od > h.hole_d).map(|h| h.knuckle_od / h.hole_d).collect());
        let ld = median(self.pegs.iter().filter(|g| g.shaft_d > 0.3 && g.shaft_len > 0.3).map(|g| g.shaft_len / g.shaft_d).collect());
        let mut rods: Vec<(f32, usize)> = Vec::new();
        for h in self.hinges.iter().filter(good) {
            let d = (h.pin_d * 10.0).round() / 10.0;
            match rods.iter_mut().find(|r| (r.0 - d).abs() < 0.05) {
                Some(r) => r.1 += 1,
                None => rods.push((d, 1)),
            }
        }
        rods.sort_by(|a, b| b.1.cmp(&a.1));
        KbTuning { snap_radial: snap, running_radial: running, min_collar_wall: wall, od_over_hole: od, peg_len_over_d: ld, rods, samples: self.hinges.len() + self.pegs.len() + self.balls.len() }
    }

    /// Construction techniques per body area: (area, [(joint type, count)]).
    pub fn techniques(&self) -> Vec<(String, Vec<(String, usize)>)> {
        let mut out: Vec<(String, Vec<(String, usize)>)> = Vec::new();
        let mut add = |area: &str, kind: String| {
            let e = match out.iter_mut().position(|a| a.0 == area) {
                Some(i) => &mut out[i],
                None => {
                    out.push((area.to_string(), Vec::new()));
                    out.last_mut().unwrap()
                }
            };
            match e.1.iter_mut().find(|k| k.0 == kind) {
                Some(k) => k.1 += 1,
                None => e.1.push((kind, 1)),
            }
        };
        for h in &self.hinges {
            add(&h.area, format!("{} pin hinge Ø{:.1} rod", if h.knuckles >= 2 { "double-knuckle" } else { "single" }, h.pin_d));
        }
        for g in &self.pegs {
            add(&g.area, format!("swivel peg Ø{:.1}", (g.shaft_d * 2.0).round() / 2.0));
        }
        for b in &self.balls {
            add(&b.area, "ball socket".to_string());
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn summary(&self) -> String {
        let t = self.tuning();
        let f = |v: Option<f32>| v.map(|x| format!("{x:.3} mm")).unwrap_or_else(|| "—".into());
        format!(
            "{} kit parts, {} hinges, {} swivel pegs, {} ball sockets · snap fit {} · running fit {} · thinnest collar {} · knuckle Ø {}× bore · peg length {}× Ø",
            self.sources.len(),
            self.hinges.len(),
            self.pegs.len(),
            self.balls.len(),
            f(t.snap_radial),
            f(t.running_radial),
            f(t.min_collar_wall),
            t.od_over_hole.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into()),
            t.peg_len_over_d.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into()),
        )
    }
}

// ------------------------------------------------------------------ the shared knowledge base

static KB: RwLock<Option<JointKb>> = RwLock::new(None);

pub fn user_path() -> PathBuf {
    crate::settings::config_path().with_file_name("joint_knowledge.json")
}

/// The baseline plus everything you've added (loaded once).
pub fn get() -> JointKb {
    if let Some(kb) = KB.read().ok().and_then(|k| k.clone()) {
        return kb;
    }
    let mut kb: JointKb = serde_json::from_str(BASELINE).unwrap_or_default();
    if let Ok(text) = std::fs::read_to_string(user_path()) {
        if let Ok(user) = serde_json::from_str::<JointKb>(&text) {
            kb.merge(&user);
        }
    }
    if let Ok(mut w) = KB.write() {
        *w = Some(kb.clone());
    }
    kb
}

/// The learned rules for the joint builder.
pub fn tuning() -> KbTuning {
    get().tuning()
}

/// Add a folder of profiles to your knowledge base (saved for next time).
pub fn ingest_and_save(dir: &Path) -> Result<(usize, usize, Vec<String>), String> {
    let mut user: JointKb = std::fs::read_to_string(user_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let base: JointKb = serde_json::from_str(BASELINE).unwrap_or_default();
    // don't store again what the baseline already knows
    let mut probe = base.clone();
    let (files, _, problems) = probe.ingest_folder(dir);
    let mut fresh = JointKb::default();
    for s in probe.sources.iter().filter(|s| !base.sources.iter().any(|b| b.hash == s.hash)) {
        fresh.sources.push(s.clone());
        fresh.hinges.extend(probe.hinges.iter().filter(|h| h.part == s.part).cloned());
        fresh.pegs.extend(probe.pegs.iter().filter(|g| g.part == s.part).cloned());
        fresh.balls.extend(probe.balls.iter().filter(|b| b.part == s.part).cloned());
    }
    let added = fresh.hinges.len() + fresh.pegs.len() + fresh.balls.len();
    user.merge(&fresh);
    if let Some(d) = user_path().parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(user_path(), serde_json::to_string_pretty(&user).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if let Ok(mut w) = KB.write() {
        *w = None;
    }
    Ok((files, added, problems))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_loads_and_teaches_rules() {
        let kb: JointKb = serde_json::from_str(BASELINE).expect("baseline");
        assert!(kb.sources.len() >= 90, "the training kits are in the baseline");
        let t = kb.tuning();
        assert!(t.snap_radial.is_some() && t.running_radial.is_some());
        assert!(t.snap_radial.unwrap() < t.running_radial.unwrap(), "a snap fit is tighter than a running fit");
        assert!(t.rods.iter().any(|r| (r.0 - 1.5).abs() < 0.05));
        assert!(!kb.techniques().is_empty());
    }

    #[test]
    fn ingest_dedups_by_mesh_hash() {
        let p = r#"{"schema":"structurecraft.joint-preset-profile","source":{"file_name":"X Left Thigh.stl","content_hash_fnv1a64":"abc"},"figure":{"name":"X Left Thigh","height_mm":20},"joints":[{"kind":"single_hinge","confidence":0.7,"tolerance_tag":"Resin Snap-Fit","hinge":{"knuckle_count":1,"pin_diameter_mm":1.5,"hole_diameter_mm":1.54,"pin_to_hole_clearance_mm":0.02,"collar_wall_thickness_mm":1.2,"knuckle_outer_diameter_mm":4.0,"disc_thickness_mm":3.0},"normalization":{"fit_class":"snap fit"}}]}"#;
        let mut kb = JointKb::default();
        assert_eq!(kb.ingest_str(p, "a.json").unwrap(), 1);
        assert_eq!(kb.ingest_str(p, "b.json").unwrap(), 0, "the same mesh isn't counted twice");
        assert_eq!(kb.hinges[0].area, "thigh");
    }
}
