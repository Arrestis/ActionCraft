//! Optional local vision helpers for the Anatomical Auto-Splitter. Off by default and never needed:
//! the built-in offline engine always runs first. If the person already has one of these on this PC,
//! it can nudge the joints:
//!  * a local pose model file (MediaPipe `.task` or a MoveNet-style 17-keypoint `.onnx`) run by their
//!    own Python (with `mediapipe` or `onnxruntime` already installed), or
//!  * a local Ollama vision endpoint (e.g. a llava-type model) on this machine.
//!
//! Nothing is downloaded, and the picture never leaves the machine (Ollama must be a local address).

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum HelperKind {
    #[default]
    Off,
    PoseModel,
    Ollama,
}

impl HelperKind {
    pub fn label(self) -> &'static str {
        match self {
            HelperKind::Off => "Off (built-in engine only)",
            HelperKind::PoseModel => "Local pose model (ONNX / MediaPipe)",
            HelperKind::Ollama => "Local Ollama vision model",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VisionConfig {
    pub kind: HelperKind,
    /// `.onnx` or `.task` file already on this PC.
    pub model_path: String,
    /// The Python that has mediapipe / onnxruntime installed.
    pub python: String,
    pub ollama_url: String,
    pub ollama_model: String,
}

impl Default for VisionConfig {
    fn default() -> Self {
        Self { kind: HelperKind::Off, model_path: String::new(), python: "python".into(), ollama_url: "http://127.0.0.1:11434".into(), ollama_model: "llava".into() }
    }
}

/// Joint name ("left_elbow"…) → image position (u, v in 0..1 from the top left) and confidence.
pub type Keypoints = Vec<(String, [f32; 3])>;

pub struct VisionTask {
    pub rx: Receiver<Result<Keypoints, String>>,
    /// The front render's mapping (x0, y_top, mm per pixel) and size, to turn keypoints into 3D.
    pub map: (f32, f32, f32),
    pub size: u32,
    pub started: Instant,
    pub what: &'static str,
}

/// Run the configured helper on a front picture of the model (in a background thread).
pub fn start(cfg: &VisionConfig, png_path: PathBuf, map: (f32, f32, f32), size: u32) -> Result<VisionTask, String> {
    let cfg = cfg.clone();
    let what = match cfg.kind {
        HelperKind::Off => return Err("No local vision helper is set up (it's optional).".into()),
        HelperKind::PoseModel => {
            if !Path::new(&cfg.model_path).is_file() {
                return Err(format!("Pose model file not found: '{}'. Pick a .onnx or .task file already on this PC.", cfg.model_path));
            }
            "local pose model"
        }
        HelperKind::Ollama => {
            if !is_local(&cfg.ollama_url) {
                return Err("The Ollama address must be on this PC (localhost / 127.0.0.1), so the picture never leaves it.".into());
            }
            "local Ollama"
        }
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let r = match cfg.kind {
            HelperKind::PoseModel => run_pose(&cfg, &png_path),
            HelperKind::Ollama => run_ollama(&cfg, &png_path),
            HelperKind::Off => Err("off".into()),
        };
        let _ = tx.send(r);
    });
    Ok(VisionTask { rx, map, size, started: Instant::now(), what })
}

pub fn is_local(url: &str) -> bool {
    let host = url.trim_start_matches("http://").split(['/', ':']).next().unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]")
}

/// Joint name → (body spot, side: +1 figure's left, -1 right).
pub fn region_of(name: &str) -> Option<(crate::anatomy::Region, i8)> {
    use crate::anatomy::Region;
    let n = name.to_lowercase();
    let side = if n.starts_with("left") { 1 } else if n.starts_with("right") { -1 } else { return None };
    let r = if n.ends_with("shoulder") {
        Region::Shoulder
    } else if n.ends_with("elbow") {
        Region::Elbow
    } else if n.ends_with("wrist") {
        Region::Wrist
    } else if n.ends_with("hip") {
        Region::Hip
    } else if n.ends_with("knee") {
        Region::Knee
    } else if n.ends_with("ankle") {
        Region::Ankle
    } else {
        return None;
    };
    Some((r, side))
}

const POSE_PY: &str = r#"import sys, json
model, img_path = sys.argv[1], sys.argv[2]
mp33 = {11: "left_shoulder", 12: "right_shoulder", 13: "left_elbow", 14: "right_elbow", 15: "left_wrist", 16: "right_wrist",
        23: "left_hip", 24: "right_hip", 25: "left_knee", 26: "right_knee", 27: "left_ankle", 28: "right_ankle"}
coco = {5: "left_shoulder", 6: "right_shoulder", 7: "left_elbow", 8: "right_elbow", 9: "left_wrist", 10: "right_wrist",
        11: "left_hip", 12: "right_hip", 13: "left_knee", 14: "right_knee", 15: "left_ankle", 16: "right_ankle"}
out = {}
if model.lower().endswith(".task"):
    import mediapipe as mp
    from mediapipe.tasks.python import vision, BaseOptions
    det = vision.PoseLandmarker.create_from_options(vision.PoseLandmarkerOptions(base_options=BaseOptions(model_asset_path=model)))
    res = det.detect(mp.Image.create_from_file(img_path))
    if res.pose_landmarks:
        for i, l in enumerate(res.pose_landmarks[0]):
            if i in mp33:
                out[mp33[i]] = [l.x, l.y, float(getattr(l, "visibility", 1.0) or 1.0)]
else:
    import numpy as np, onnxruntime as ort
    from PIL import Image
    sess = ort.InferenceSession(model, providers=["CPUExecutionProvider"])
    inp = sess.get_inputs()[0]
    shp = list(inp.shape)
    nhwc = shp[-1] == 3
    H, W = (shp[1], shp[2]) if nhwc else (shp[2], shp[3])
    H = H if isinstance(H, int) else 256
    W = W if isinstance(W, int) else 256
    a = np.asarray(Image.open(img_path).convert("RGB").resize((W, H)))
    x = a.astype(np.int32) if "int" in inp.type else a.astype(np.float32) / 255.0
    x = x[None] if nhwc else x.transpose(2, 0, 1)[None]
    y = np.array(sess.run(None, {inp.name: x})[0]).reshape(-1, 17, 3)[0]  # MoveNet layout: (y, x, score)
    for i, n in coco.items():
        out[n] = [float(y[i][1]), float(y[i][0]), float(y[i][2])]
print("KEYPOINTS " + json.dumps(out), flush=True)
"#;

fn parse_keypoints(v: &serde_json::Value) -> Keypoints {
    let mut out = Vec::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let Some(a) = val.as_array() {
                let g = |i: usize| a.get(i).and_then(|x| x.as_f64()).map(|x| x as f32);
                if let (Some(u), Some(v)) = (g(0), g(1)) {
                    // some models answer in pixels of the 768 px picture
                    let (u, v) = if u > 1.5 || v > 1.5 { (u / 768.0, v / 768.0) } else { (u, v) };
                    out.push((k.clone(), [u, v, g(2).unwrap_or(1.0)]));
                }
            }
        }
    }
    out
}

fn run_pose(cfg: &VisionConfig, png: &Path) -> Result<Keypoints, String> {
    let script = std::env::temp_dir().join("actioncraft_pose_helper.py");
    std::fs::write(&script, POSE_PY).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&cfg.python);
    cmd.arg(&script).arg(&cfg.model_path).arg(png);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("Couldn't start Python '{}': {e}", cfg.python))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.starts_with("KEYPOINTS ")).ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        format!("The pose model gave no keypoints. {}", err.lines().last().unwrap_or("(no message)"))
    })?;
    let v: serde_json::Value = serde_json::from_str(&line["KEYPOINTS ".len()..]).map_err(|e| e.to_string())?;
    Ok(parse_keypoints(&v))
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

const OLLAMA_PROMPT: &str = "This is a front view of a standing action figure facing the viewer. Return ONLY a JSON object with the picture position of these joints as fractions of the picture width and height (0 to 1, origin top-left): left_shoulder, right_shoulder, left_elbow, right_elbow, left_wrist, right_wrist, left_hip, right_hip, left_knee, right_knee, left_ankle, right_ankle. 'left' is the figure's own left, which appears on the right of the picture. Format: {\"left_shoulder\": [x, y], ...}";

/// Plain HTTP/1.1 POST to a local address (no TLS needed for localhost).
fn http_post(url: &str, path: &str, body: &str) -> Result<String, String> {
    let hostport = url.trim_start_matches("http://").trim_end_matches('/');
    let hostport = hostport.split('/').next().unwrap_or(hostport);
    let addr = if hostport.contains(':') { hostport.to_string() } else { format!("{hostport}:80") };
    let addr = addr.replace("localhost", "127.0.0.1");
    let mut s = std::net::TcpStream::connect(&addr).map_err(|e| format!("Couldn't reach Ollama at {addr}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(300))).ok();
    let req = format!("POST {path} HTTP/1.1\r\nHost: {hostport}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, rest) = text.split_once("\r\n\r\n").ok_or("Ollama sent an empty answer")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return Err(format!("Ollama answered: {}", head.lines().next().unwrap_or("")));
    }
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut r = rest;
        while let Some((size, tail)) = r.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 || tail.len() < n {
                break;
            }
            out.push_str(&tail[..n]);
            r = tail[n..].trim_start_matches("\r\n");
        }
        return Ok(out);
    }
    Ok(rest.to_string())
}

fn run_ollama(cfg: &VisionConfig, png: &Path) -> Result<Keypoints, String> {
    let bytes = std::fs::read(png).map_err(|e| e.to_string())?;
    let body = serde_json::json!({
        "model": cfg.ollama_model, "prompt": OLLAMA_PROMPT, "images": [base64(&bytes)], "stream": false, "format": "json",
    })
    .to_string();
    let text = http_post(&cfg.ollama_url, "/api/generate", &body)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Ollama answer wasn't JSON: {e}"))?;
    let answer = v.get("response").and_then(|r| r.as_str()).ok_or("Ollama gave no response text")?;
    let (a, b) = (answer.find('{').ok_or("no JSON in the answer")?, answer.rfind('}').ok_or("no JSON in the answer")?);
    let kp: serde_json::Value = serde_json::from_str(&answer[a..=b]).map_err(|e| e.to_string())?;
    Ok(parse_keypoints(&kp))
}

const REFERENCE_PROMPT: &str = "This is a reference photo of a standing figure or person, front view, facing the camera. Return ONLY a JSON object giving the position of these body landmarks as fractions of the picture width and height (0 to 1, origin top-left): head, neck, left_shoulder, right_shoulder, left_elbow, right_elbow, left_wrist, right_wrist, waist, left_hip, right_hip, left_knee, right_knee, left_ankle, right_ankle. Format: {\"head\": [x, y], \"neck\": [x, y], ...}";

/// Read the joint landmarks out of one of YOUR reference photos with the local Ollama vision
/// helper. Optional: the offline scanner never needs it. Nothing is downloaded and the picture
/// never leaves this machine (Ollama must be a local address).
pub fn landmarks_from_picture(cfg: &VisionConfig, picture: &Path) -> Result<Vec<((f32, f32), String)>, String> {
    if cfg.kind != HelperKind::Ollama {
        return Err("The local vision helper is off. Turn it on in the scanner settings first — everything else works offline without it.".into());
    }
    if !is_local(&cfg.ollama_url) {
        return Err("Ollama must be a local address: reference pictures never leave this computer.".into());
    }
    let bytes = std::fs::read(picture).map_err(|e| e.to_string())?;
    // accept answers in pixels as well as fractions
    let dims = image::load_from_memory(&bytes).map(|i| (i.width() as f32, i.height() as f32)).unwrap_or((0.0, 0.0));
    let body = serde_json::json!({
        "model": cfg.ollama_model, "prompt": REFERENCE_PROMPT, "images": [base64(&bytes)], "stream": false, "format": "json",
    })
    .to_string();
    let text = http_post(&cfg.ollama_url, "/api/generate", &body)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Ollama answer wasn't JSON: {e}"))?;
    let answer = v.get("response").and_then(|r| r.as_str()).ok_or("Ollama gave no response text")?;
    let (a, b) = (answer.find('{').ok_or("no JSON in the answer")?, answer.rfind('}').ok_or("no JSON in the answer")?);
    let kp: serde_json::Value = serde_json::from_str(&answer[a..=b]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(obj) = kp.as_object() {
        for (k, val) in obj {
            let Some(arr) = val.as_array().filter(|a| a.len() >= 2) else { continue };
            let (Some(mut x), Some(mut y)) = (arr[0].as_f64(), arr[1].as_f64()) else { continue };
            if (x > 1.0 || y > 1.0) && dims.0 > 1.0 && dims.1 > 1.0 {
                x /= dims.0 as f64;
                y /= dims.1 as f64;
            }
            if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) {
                out.push(((x as f32, y as f32), k.replace('_', " ")));
            }
        }
    }
    if out.is_empty() {
        return Err("Ollama didn't find any landmarks in that picture. Try a clearer front view.".into());
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_stay_local_and_parse_keypoints() {
        assert!(is_local("http://127.0.0.1:11434") && is_local("http://localhost:11434/") && !is_local("http://example.com:11434"));
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        let kp = parse_keypoints(&serde_json::json!({"left_elbow": [0.6, 0.4], "right_knee": [300.0, 600.0, 0.9]}));
        assert_eq!(kp.len(), 2);
        assert!(kp.iter().all(|(_, p)| p[0] <= 1.0 && p[1] <= 1.0));
        assert_eq!(region_of("left_elbow"), Some((crate::anatomy::Region::Elbow, 1)));
        assert_eq!(region_of("right_ankle"), Some((crate::anatomy::Region::Ankle, -1)));
        assert!(start(&VisionConfig::default(), PathBuf::new(), (0.0, 0.0, 1.0), 768).is_err(), "off by default");
    }
}
