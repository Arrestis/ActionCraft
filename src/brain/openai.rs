//! Optional AI vision joint-location assistant, for any OpenAI-compatible `/v1/chat/completions`
//! server: local Ollama (`http://localhost:11434/v1`), LM Studio, llama-server, or an online API
//! (OpenAI, OpenRouter, Ollama Cloud at `https://ollama.com/v1`, any compatible endpoint).
//!
//! * **Offline Only** (the default) makes no network calls at all: the classical anatomy canon, the
//!   geometric scanner and the reference-photo overlay do the work.
//! * **Local AI** talks to a server on this computer; **Online AI** to an HTTPS endpoint with an API key
//!   kept in `ai_config.local.json` in ActionCraft's settings folder (never in the project or Git).
//!
//! Pictures are sent as base64 PNG data URLs (`data:image/png;base64,...`, what Ollama's OpenAI
//! compatibility needs). The answer must be strict JSON with 0-1 landmark ratios; every value is
//! clamped to [0, 1], and the result only becomes editable suggestions after the app projects it onto
//! the mesh and checks the joints sit inside it. Plain `http://` uses a small built-in client; `https://`
//! uses the system's `curl` (shipped with Windows 10+, macOS and Linux), so no TLS library is bundled.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum AiMode {
    #[default]
    Offline,
    Local,
    Online,
}

impl AiMode {
    pub const ALL: [AiMode; 3] = [AiMode::Offline, AiMode::Local, AiMode::Online];
    pub fn label(self) -> &'static str {
        match self {
            AiMode::Offline => "Offline Only",
            AiMode::Local => "Local AI (Ollama / LM Studio)",
            AiMode::Online => "Online AI (cloud API)",
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            AiMode::Offline => "Classical anatomy canon + geometric scanner + reference-photo overlay. No network calls at all.",
            AiMode::Local => "An OpenAI-compatible vision model on this computer (Ollama, LM Studio, llama-server). Pictures never leave the PC.",
            AiMode::Online => "An OpenAI-compatible HTTPS endpoint (OpenAI, OpenRouter, Ollama Cloud…) with your API key. The front and side pictures are sent to it.",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub mode: AiMode,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub timeout_s: u64,
    /// Also send the loaded reference photos (front first).
    pub send_references: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self { mode: AiMode::Offline, base_url: "http://localhost:11434/v1".into(), model: "llava".into(), api_key: String::new(), timeout_s: 45, send_references: false }
    }
}

/// Where the AI settings live: next to config.json, in ActionCraft's own settings folder.
pub fn config_file() -> PathBuf {
    crate::settings::config_path().with_file_name("ai_config.local.json")
}

impl AiConfig {
    pub fn load() -> Self {
        std::fs::read_to_string(config_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = config_file();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, serde_json::to_string_pretty(self).unwrap_or_default());
    }
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_s.clamp(5, 300))
    }
    fn base(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }
    /// Bearer token: the API key, or the `ollama` placeholder local servers accept.
    fn bearer(&self) -> String {
        if self.api_key.trim().is_empty() {
            "ollama".into()
        } else {
            self.api_key.trim().to_string()
        }
    }
}

// ------------------------------------------------------------------ HTTP

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

struct Url {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<Url, String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("'{url}' must start with http:// or https://"));
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().map_err(|_| format!("bad port in '{url}'"))?),
        None => (hostport.to_string(), if https { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(format!("no host in '{url}'"));
    }
    Ok(Url { https, host, port, path: path.to_string() })
}

/// Is this address on this computer?
pub fn is_local(url: &str) -> bool {
    parse_url(url).map(|u| matches!(u.host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]") || u.host.starts_with("127.")).unwrap_or(false)
}

/// One HTTP request. `http://` with the built-in client, `https://` through the system curl.
pub fn request(method: &str, url: &str, headers: &[(&str, String)], body: Option<&str>, timeout: Duration) -> Result<Reply, String> {
    let u = parse_url(url)?;
    if u.https {
        return request_curl(method, url, headers, body, timeout);
    }
    let addr = format!("{}:{}", u.host, u.port);
    let sock = std::net::ToSocketAddrs::to_socket_addrs(&addr).map_err(|e| format!("can't resolve {addr}: {e}"))?.next().ok_or(format!("can't resolve {addr}"))?;
    let mut s = std::net::TcpStream::connect_timeout(&sock, timeout.min(Duration::from_secs(10))).map_err(|e| format!("can't connect to {addr}: {e}"))?;
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.set_write_timeout(Some(timeout));
    let mut req = format!("{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: application/json\r\n", u.path, u.host);
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    if let Some(b) = body {
        req += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len());
    }
    req += "\r\n";
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    if let Some(b) = body {
        s.write_all(b.as_bytes()).map_err(|e| e.to_string())?;
    }
    let t0 = Instant::now();
    let mut raw = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                return Err(format!("timed out after {:.0} s waiting for {addr}", t0.elapsed().as_secs_f32().max(timeout.as_secs_f32())));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    parse_http(&raw)
}

fn parse_http(raw: &[u8]) -> Result<Reply, String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("the server sent an incomplete answer")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut body = raw[split + 4..].to_vec();
    let status = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse::<u16>().ok()).ok_or("no HTTP status in the answer")?;
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    Ok(Reply { status, body: String::from_utf8_lossy(&body).to_string() })
}

fn dechunk(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(e) = b[i..].windows(2).position(|w| w == b"\r\n") else { break };
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[i..i + e]).trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
        i += e + 2;
        if n == 0 || i + n > b.len() {
            break;
        }
        out.extend_from_slice(&b[i..i + n]);
        i += n + 2;
    }
    out
}

fn request_curl(method: &str, url: &str, headers: &[(&str, String)], body: Option<&str>, timeout: Duration) -> Result<Reply, String> {
    // headers (with the API key) go through a private temporary file, not the command line
    let hfile = std::env::temp_dir().join(format!("actioncraft-ai-{}-{}.hdr", std::process::id(), Instant::now().elapsed().as_nanos()));
    let mut h = String::from("Accept: application/json\n");
    for (k, v) in headers {
        h += &format!("{k}: {v}\n");
    }
    if body.is_some() {
        h += "Content-Type: application/json\n";
    }
    std::fs::write(&hfile, h).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sS", "-X", method, "--max-time", &timeout.as_secs().to_string(), "-w", "\n%{http_code}", "-H"]).arg(format!("@{}", hfile.display()));
    if body.is_some() {
        cmd.args(["--data-binary", "@-"]);
    }
    cmd.arg(url).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd.spawn();
    let out = child.and_then(|mut c| {
        if let (Some(b), Some(mut si)) = (body, c.stdin.take()) {
            let _ = si.write_all(b.as_bytes());
        }
        c.wait_with_output()
    });
    let _ = std::fs::remove_file(&hfile);
    let out = out.map_err(|e| format!("couldn't run curl for HTTPS ({e}); install curl or use a local http:// server"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if out.status.code() == Some(28) { format!("timed out after {} s", timeout.as_secs()) } else { format!("HTTPS request failed: {err}") });
    }
    let (b, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    Ok(Reply { status: code.trim().parse().unwrap_or(0), body: b.to_string() })
}

// ------------------------------------------------------------------ OpenAI-compatible calls

fn auth(cfg: &AiConfig) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {}", cfg.bearer()))]
}

/// GET {base}/models: the model ids the server offers.
pub fn list_models(cfg: &AiConfig) -> Result<Vec<String>, String> {
    let r = request("GET", &format!("{}/models", cfg.base()), &auth(cfg), None, cfg.timeout().min(Duration::from_secs(15)))?;
    if r.status != 200 {
        return Err(format!("GET /models answered HTTP {}: {}", r.status, clip(&r.body)));
    }
    let v: serde_json::Value = serde_json::from_str(&r.body).map_err(|e| format!("/models wasn't JSON: {e}"))?;
    Ok(v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect()).unwrap_or_default())
}

/// Ollama's own version endpoint, for a local Ollama base URL (None for anything else).
pub fn ollama_version(cfg: &AiConfig) -> Option<Result<String, String>> {
    let u = parse_url(&cfg.base()).ok()?;
    if !is_local(&cfg.base()) || u.port != 11434 {
        return None;
    }
    Some(request("GET", &format!("http://{}:{}/api/version", u.host, u.port), &[], None, Duration::from_secs(5)).and_then(|r| {
        let v: serde_json::Value = serde_json::from_str(&r.body).map_err(|e| e.to_string())?;
        v["version"].as_str().map(String::from).ok_or_else(|| "no version in the answer".into())
    }))
}

/// A data URL for a PNG picture.
pub fn data_url_png(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", crate::vision::base64(png))
}

/// The chat-completions request body: one user message with the prompt and the pictures.
pub fn chat_body(model: &str, prompt: &str, images: &[String]) -> String {
    let mut content = vec![serde_json::json!({"type": "text", "text": prompt})];
    for url in images {
        content.push(serde_json::json!({"type": "image_url", "image_url": {"url": url}}));
    }
    serde_json::json!({
        "model": model,
        "temperature": 0,
        "stream": false,
        // short answers: a JSON object (the connection test needs a few tokens, landmarks a few hundred)
        "max_tokens": if images.is_empty() { 256 } else { 2048 },
        "messages": [{"role": "user", "content": content}],
    })
    .to_string()
}

/// POST {base}/chat/completions and return the assistant's text.
pub fn chat(cfg: &AiConfig, prompt: &str, images: &[String]) -> Result<String, String> {
    let body = chat_body(&cfg.model, prompt, images);
    let r = request("POST", &format!("{}/chat/completions", cfg.base()), &auth(cfg), Some(&body), cfg.timeout())?;
    if r.status != 200 {
        return Err(format!("chat/completions answered HTTP {}: {}", r.status, clip(&r.body)));
    }
    let v: serde_json::Value = serde_json::from_str(&r.body).map_err(|e| format!("the answer wasn't JSON: {e}"))?;
    v["choices"][0]["message"]["content"].as_str().map(String::from).ok_or_else(|| format!("no message in the answer: {}", clip(&r.body)))
}

fn clip(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() > 200 {
        format!("{}…", s.chars().take(200).collect::<String>())
    } else {
        s.to_string()
    }
}

/// Result of "Test AI Connection".
#[derive(Clone, Debug, Default)]
pub struct TestReport {
    pub ok: bool,
    pub lines: Vec<String>,
    pub models: Vec<String>,
}

/// Test AI Connection: list the models, ask a local Ollama for its version, and send a minimal JSON
/// chat. Every step reports pass / fail and its time in milliseconds.
pub fn test_connection(cfg: &AiConfig) -> TestReport {
    let mut rep = TestReport::default();
    if cfg.mode == AiMode::Offline {
        rep.lines.push("Offline Only is selected: nothing to test (no network calls are made).".into());
        rep.ok = true;
        return rep;
    }
    if cfg.mode == AiMode::Local && !is_local(&cfg.base()) {
        rep.lines.push(format!("FAIL  Local AI needs an address on this computer (localhost / 127.0.0.1), not {}", cfg.base()));
        return rep;
    }
    let t = Instant::now();
    match list_models(cfg) {
        Ok(m) => {
            rep.lines.push(format!("PASS  GET /models: {} model(s) in {} ms", m.len(), t.elapsed().as_millis()));
            rep.models = m;
        }
        Err(e) => rep.lines.push(format!("FAIL  GET /models ({} ms): {e}", t.elapsed().as_millis())),
    }
    let t = Instant::now();
    if let Some(v) = ollama_version(cfg) {
        match v {
            Ok(v) => rep.lines.push(format!("PASS  Ollama {v} ({} ms)", t.elapsed().as_millis())),
            Err(e) => rep.lines.push(format!("FAIL  Ollama /api/version: {e}")),
        }
    }
    let t = Instant::now();
    match chat(cfg, "Reply with JSON: {\"ok\": true}", &[]) {
        Ok(text) => {
            let ok = extract_json(&text).map(|v| v["ok"].as_bool() == Some(true)).unwrap_or(false);
            rep.lines.push(format!(
                "{}  test chat with {} in {} ms: {}",
                if ok { "PASS" } else { "WARN" },
                cfg.model,
                t.elapsed().as_millis(),
                if ok { "answered {\"ok\": true}".to_string() } else { format!("answered, but not the JSON asked for: {}", clip(&text)) }
            ));
            rep.ok = ok;
        }
        Err(e) => rep.lines.push(format!("FAIL  test chat ({} ms): {e}", t.elapsed().as_millis())),
    }
    rep
}

// ------------------------------------------------------------------ joint landmarks

/// The landmarks asked for, in this order.
pub const LANDMARK_KEYS: [&str; 16] = [
    "Head", "Neck", "Shoulder_L", "Shoulder_R", "Elbow_L", "Elbow_R", "Wrist_L", "Wrist_R", "Waist", "Hip_L", "Hip_R", "Knee_L", "Knee_R", "Ankle_L", "Ankle_R", "Pelvis",
];

pub const PROMPT: &str = "You are given orthographic pictures of a 3D action-figure model: the first is the FRONT view, the second (if any) the SIDE view, then optional reference photos. \
Find the joint pivots in the FRONT picture. Reply with STRICT JSON only, no prose, exactly this shape: \
{\"landmarks\": {\"Head\": {\"x\": 0.5, \"y\": 0.05}, \"Neck\": {...}, \"Shoulder_L\": {...}, \"Shoulder_R\": {...}, \"Elbow_L\": {...}, \"Elbow_R\": {...}, \"Wrist_L\": {...}, \"Wrist_R\": {...}, \"Waist\": {...}, \"Hip_L\": {...}, \"Hip_R\": {...}, \"Knee_L\": {...}, \"Knee_R\": {...}, \"Ankle_L\": {...}, \"Ankle_R\": {...}}, \"pose\": \"arms_down\" | \"a_pose\" | \"t_pose\", \"garment_notes\": \"kilt / coat / armour or empty\"}. \
x and y are fractions of the FRONT picture (0,0 = top-left, 1,1 = bottom-right). _L is the figure's own left side.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiLandmarks {
    /// (key, [x, y]) as 0-1 fractions of the front picture, clamped.
    pub points: Vec<(String, [f32; 2])>,
    pub pose: Option<String>,
    pub garment_notes: Option<String>,
    /// How many values were outside 0-1 and had to be clamped.
    pub clamped: usize,
}

/// The first JSON object in a model's reply (tolerates ```json fences and text around it).
pub fn extract_json(text: &str) -> Result<serde_json::Value, String> {
    let (a, b) = (text.find('{'), text.rfind('}'));
    let (Some(a), Some(b)) = (a, b) else { return Err("the reply has no JSON object".into()) };
    if b < a {
        return Err("the reply has no JSON object".into());
    }
    serde_json::from_str(&text[a..=b]).map_err(|e| format!("the reply's JSON is malformed: {e}"))
}

/// Parse and validate the landmark JSON: accepts {"x":..,"y":..} or [x, y] per key, under
/// "landmarks" or at the top level; clamps every value to [0, 1].
pub fn parse_landmarks(text: &str) -> Result<AiLandmarks, String> {
    let v = extract_json(text)?;
    let lm = if v.get("landmarks").map(|l| l.is_object()).unwrap_or(false) { &v["landmarks"] } else { &v };
    let mut out = AiLandmarks::default();
    let clamp = |x: f64, n: &mut usize| -> f32 {
        let c = (x as f32).clamp(0.0, 1.0);
        if !(0.0..=1.0).contains(&(x as f32)) || !x.is_finite() {
            *n += 1;
        }
        if c.is_finite() { c } else { 0.5 }
    };
    for key in LANDMARK_KEYS {
        let Some(p) = lm.get(key).or_else(|| lm.get(key.to_lowercase())) else { continue };
        let xy = if let (Some(x), Some(y)) = (p.get("x").and_then(|x| x.as_f64()), p.get("y").and_then(|y| y.as_f64())) {
            Some((x, y))
        } else if let Some(a) = p.as_array().filter(|a| a.len() >= 2) {
            a[0].as_f64().zip(a[1].as_f64())
        } else {
            None
        };
        if let Some((x, y)) = xy {
            let mut n = out.clamped;
            let pt = [clamp(x, &mut n), clamp(y, &mut n)];
            out.clamped = n;
            out.points.push((key.to_string(), pt));
        }
    }
    if out.points.is_empty() {
        return Err("the reply's JSON has none of the joint landmarks".into());
    }
    out.pose = v["pose"].as_str().map(|s| s.trim().to_lowercase().replace(['-', ' '], "_"));
    out.garment_notes = v["garment_notes"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Ok(out)
}

/// Which joint a landmark key places (side by the key; the app re-checks it against the picture).
pub fn region_of(key: &str) -> Option<(crate::anatomy::Region, i8)> {
    use crate::anatomy::Region;
    let side = if key.ends_with("_L") { 1 } else if key.ends_with("_R") { -1 } else { 0 };
    let r = match key.split('_').next()? {
        "Neck" => Region::Neck,
        "Shoulder" => Region::Shoulder,
        "Elbow" => Region::Elbow,
        "Wrist" => Region::Wrist,
        "Waist" => Region::Waist,
        "Hip" => Region::Hip,
        "Knee" => Region::Knee,
        "Ankle" => Region::Ankle,
        _ => return None,
    };
    Some((r, side))
}

/// Ask the model for the landmarks in the given pictures (front first).
pub fn locate(cfg: &AiConfig, images: &[String]) -> Result<AiLandmarks, String> {
    if cfg.mode == AiMode::Offline {
        return Err("Offline Only is selected".into());
    }
    if cfg.mode == AiMode::Local && !is_local(&cfg.base()) {
        return Err(format!("Local AI needs an address on this computer, not {}", cfg.base()));
    }
    let text = chat(cfg, PROMPT, images)?;
    parse_landmarks(&text)
}

/// A background AI request with a cancel flag (the window never waits on the network).
pub struct AiTask {
    pub rx: Receiver<Result<AiLandmarks, String>>,
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
    pub map: (f32, f32, f32),
    pub size: u32,
}

pub fn spawn_locate(cfg: AiConfig, images: Vec<String>, map: (f32, f32, f32), size: u32) -> AiTask {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let r = locate(&cfg, &images);
        if !c2.load(Ordering::Relaxed) {
            let _ = tx.send(r);
        }
    });
    AiTask { rx, cancel, started: Instant::now(), map, size }
}

/// Test AI Connection on a background thread.
pub fn spawn_test(cfg: AiConfig) -> Receiver<TestReport> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(test_connection(&cfg));
    });
    rx
}


/// A tiny OpenAI-compatible server (GET /v1/models, POST /v1/chat/completions) for the self-tests and
/// `actioncraft --test-ai --mock`: landmark JSON for a request with a picture, {"ok": true} otherwise.
pub mod mock {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    pub const GOOD: &str = r#"{"landmarks": {"Head": {"x": 0.5, "y": 0.06}, "Neck": {"x": 0.5, "y": 0.14}, "Shoulder_L": {"x": 0.62, "y": 0.2},
        "Shoulder_R": {"x": 0.38, "y": 0.2}, "Elbow_L": [0.68, 0.37], "Elbow_R": [0.32, 0.37], "Wrist_L": {"x": 0.7, "y": 0.52},
        "Wrist_R": {"x": 0.3, "y": 0.52}, "Waist": {"x": 0.5, "y": 0.39}, "Hip_L": {"x": 0.56, "y": 0.49}, "Hip_R": {"x": 0.44, "y": 0.49},
        "Knee_L": {"x": 0.56, "y": 0.72}, "Knee_R": {"x": 0.44, "y": 0.72}, "Ankle_L": {"x": 0.56, "y": 0.94}, "Ankle_R": {"x": 0.44, "y": 0.94}},
        "pose": "arms-down", "garment_notes": "kilt"}"#;

    /// A tiny OpenAI-compatible server for tests: /v1/models and /v1/chat/completions (landmarks for a
    /// picture, {"ok": true} for the connection test). Returns its base URL.
    pub fn mock_server() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                std::thread::spawn(move || serve(s));
            }
        });
        format!("http://127.0.0.1:{port}/v1")
    }

    fn serve(mut s: std::net::TcpStream) {
        let mut req = Vec::new();
        let mut buf = [0u8; 65536];
        // read the head, then the body by Content-Length
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                return;
            }
            req.extend_from_slice(&buf[..n]);
            if let Some(i) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&req[..i]).to_lowercase();
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                while req.len() < i + 4 + len {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.extend_from_slice(&buf[..n]);
                }
                break;
            }
        }
        let text = String::from_utf8_lossy(&req).to_string();
        let body = if text.starts_with("GET /v1/models") {
            r#"{"object":"list","data":[{"id":"mock-vision"},{"id":"llava"}]}"#.to_string()
        } else if text.starts_with("POST /v1/chat/completions") {
            let content = if text.contains("image_url") { GOOD.to_string() } else { "{\"ok\": true}".to_string() };
            serde_json::json!({"choices": [{"message": {"role": "assistant", "content": content}}]}).to_string()
        } else {
            "{}".to_string()
        };
        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::net::TcpListener;

    use super::mock::{mock_server, GOOD};

    #[test]
    fn valid_json_is_parsed_with_pose_and_notes() {
        let l = parse_landmarks(&format!("Sure! ```json\n{GOOD}\n```")).unwrap();
        assert_eq!(l.points.len(), 15);
        assert_eq!(l.pose.as_deref(), Some("arms_down"));
        assert_eq!(l.garment_notes.as_deref(), Some("kilt"));
        assert_eq!(l.clamped, 0);
        let e = l.points.iter().find(|p| p.0 == "Elbow_L").unwrap().1;
        assert_eq!(e, [0.68, 0.37]);
    }

    #[test]
    fn malformed_json_falls_back_with_an_error() {
        assert!(parse_landmarks("no json here").is_err());
        assert!(parse_landmarks("{\"landmarks\": {\"Head\": ").is_err());
        assert!(parse_landmarks("{\"pose\": \"t_pose\"}").is_err(), "no landmarks at all is an error");
    }

    #[test]
    fn out_of_range_coordinates_are_clamped() {
        let l = parse_landmarks(r#"{"Knee_L": {"x": 1.7, "y": -0.2}, "Hip_R": [0.4, 0.5]}"#).unwrap();
        assert_eq!(l.points[0].1, [0.4, 0.5]); // Hip_R comes before Knee_L in key order
        let k = l.points.iter().find(|p| p.0 == "Knee_L").unwrap().1;
        assert_eq!(k, [1.0, 0.0]);
        assert_eq!(l.clamped, 2);
    }

    #[test]
    fn base64_payload_is_a_png_data_url() {
        assert_eq!(data_url_png(b"Man"), "data:image/png;base64,TWFu");
        let body = chat_body("llava", "find joints", &[data_url_png(b"\x89PNG")]);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["model"], "llava");
        assert_eq!(v["messages"][0]["content"][0]["type"], "text");
        assert!(v["messages"][0]["content"][1]["image_url"]["url"].as_str().unwrap().starts_with("data:image/png;base64,"));
    }

    #[test]
    fn locality_and_urls() {
        assert!(is_local("http://localhost:11434/v1") && is_local("http://127.0.0.1:1234/v1"));
        assert!(!is_local("https://ollama.com/v1"));
        assert!(parse_url("ftp://x").is_err());
        let u = parse_url("http://localhost:11434/v1").unwrap();
        assert_eq!((u.port, u.path.as_str(), u.https), (11434, "/v1", false));
        assert_eq!(dechunk(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n"), b"Wikipedia");
    }

    #[test]
    fn a_server_that_never_answers_times_out() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let _held = l.accept(); // accept, then say nothing
            std::thread::sleep(Duration::from_secs(5));
        });
        let t = Instant::now();
        let r = request("GET", &format!("http://127.0.0.1:{port}/v1/models"), &[], None, Duration::from_secs(1));
        assert!(r.is_err() && r.unwrap_err().contains("timed out"));
        assert!(t.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn end_to_end_against_a_mock_local_server() {
        let base = mock_server();
        let cfg = AiConfig { mode: AiMode::Local, base_url: base, model: "mock-vision".into(), timeout_s: 10, ..Default::default() };
        let rep = test_connection(&cfg);
        assert!(rep.ok, "{:?}", rep.lines);
        assert_eq!(rep.models, vec!["mock-vision", "llava"]);
        let l = locate(&cfg, &[data_url_png(b"\x89PNG fake")]).unwrap();
        assert_eq!(l.points.len(), 15);
        // unreachable server: a clean error the app turns into the offline fallback
        let dead = AiConfig { base_url: "http://127.0.0.1:9/v1".into(), timeout_s: 5, ..cfg };
        assert!(locate(&dead, &[]).is_err());
    }
}
