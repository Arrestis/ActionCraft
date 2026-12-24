//! Optional headless Blender bridge (fallback / export helper).
//!
//! ActionCraft's cuts, manifold checks and wall-margin scans run in-process in Rust
//! (`crate::engine`) and do not need Blender. Blender stays as a warm, on-demand worker
//! for legacy imports and final scene export: it finds a local Blender and runs
//! `blender --background --factory-startup --python actioncraft_bridge.py -- job.json`
//! on a worker thread, handing back OBJ meshes plus a JSON report.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

pub const BRIDGE_SCRIPT: &str = include_str!("../blender/actioncraft_bridge.py");

/// Set when ActionCraft closes: a running Blender job is stopped instead of carrying on in the
/// background with no window to report to.
static SHUTDOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How many Blender jobs are running right now (so closing only waits when there is one).
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Stop any background Blender job (called when the window closes). Waits up to a second for it to end.
pub fn stop_all() {
    use std::sync::atomic::Ordering;
    SHUTDOWN.store(true, Ordering::SeqCst);
    let t0 = Instant::now();
    while RUNNING.load(Ordering::SeqCst) > 0 && t0.elapsed() < std::time::Duration::from_secs(1) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The Blender that ships inside the ActionCraft package (its own `blender/` folder), if this build has
/// one: next to the program on Windows and in the Linux archive / AppImage, `Contents/Resources/blender`
/// in the macOS app, `/usr/lib/actioncraft/blender` for .deb / .rpm installs.
pub fn bundled() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let dir = me.parent()?.to_path_buf();
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    let mut c = vec![dir.join("blender").join(exe)];
    if cfg!(target_os = "macos") {
        // ActionCraft.app/Contents/MacOS/actioncraft -> ActionCraft.app/Contents/Resources/blender/Blender.app
        // (the Universal app carries one Blender per processor: blender/arm64 and blender/x64)
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        c.push(dir.join(format!("../Resources/blender/{arch}/Blender.app/Contents/MacOS/Blender")));
        c.push(dir.join("../Resources/blender/Blender.app/Contents/MacOS/Blender"));
    }
    if cfg!(target_os = "linux") {
        c.push(dir.join("../lib/actioncraft/blender/blender"));
        c.push(PathBuf::from("/usr/lib/actioncraft/blender/blender"));
        if let Some(appdir) = std::env::var_os("APPDIR") {
            c.push(PathBuf::from(appdir).join("usr/lib/actioncraft/blender/blender"));
        }
    }
    c.into_iter().find(|p| p.is_file())
}

/// Look for Blender: the path you picked (custom override), BLENDER_PATH, the Blender bundled with
/// ActionCraft, then PATH and the usual install folders.
pub fn detect(saved: Option<&str>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(s) = saved {
        candidates.push(PathBuf::from(s));
    }
    if let Ok(p) = std::env::var("BLENDER_PATH") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(b) = bundled() {
        candidates.push(b);
    }
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push(dir.join(exe));
        }
    }
    if cfg!(windows) {
        let mut roots = vec![PathBuf::from(r"C:\Program Files\Blender Foundation"), PathBuf::from(r"C:\Program Files (x86)\Blender Foundation")];
        if let Ok(pf) = std::env::var("ProgramFiles") {
            roots.push(Path::new(&pf).join("Blender Foundation"));
        }
        if let Ok(la) = std::env::var("LOCALAPPDATA") {
            roots.push(Path::new(&la).join("Programs").join("Blender Foundation"));
        }
        let mut versions: Vec<PathBuf> = Vec::new();
        for root in roots {
            if let Ok(rd) = std::fs::read_dir(&root) {
                for e in rd.flatten() {
                    versions.push(e.path().join(exe));
                }
            }
        }
        // newest version folder first ("Blender 5.3" > "Blender 4.2")
        versions.sort_by(|a, b| b.cmp(a));
        candidates.extend(versions);
        for steam in [r"C:\Program Files (x86)\Steam\steamapps\common\Blender", r"C:\Program Files\Steam\steamapps\common\Blender"] {
            candidates.push(Path::new(steam).join(exe));
        }
    } else if cfg!(target_os = "macos") {
        candidates.push(PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender"));
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(Path::new(&home).join("Applications/Blender.app/Contents/MacOS/Blender"));
        }
    } else {
        for p in ["/usr/bin/blender", "/usr/local/bin/blender", "/snap/bin/blender", "/opt/blender/blender", "/var/lib/flatpak/exports/bin/org.blender.Blender"] {
            candidates.push(PathBuf::from(p));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub op: String,
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub params: Value,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct JobResult {
    pub op: String,
    pub ok: bool,
    pub message: String,
    pub report: Value,
    pub output: Option<PathBuf>,
    pub seconds: f32,
    pub tag: String,
}

pub struct Bridge {
    tx: Sender<(Job, String)>,
    pub rx: Receiver<JobResult>,
    pub busy: usize,
    /// Jobs waiting or running, oldest first: (what it is, when it was sent), for the status bar.
    pub running: Vec<(String, std::time::Instant)>,
    pub work_dir: PathBuf,
    /// The running job's progress file (Blender writes what it's doing into it).
    pub progress: std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>,
    /// Set to stop the running job (the Cancel button).
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Bridge {
    pub fn start(blender: PathBuf) -> std::io::Result<Self> {
        let work_dir = std::env::temp_dir().join(format!("actioncraft-{}", std::process::id()));
        std::fs::create_dir_all(&work_dir)?;
        let script = work_dir.join("actioncraft_bridge.py");
        std::fs::write(&script, BRIDGE_SCRIPT)?;
        let (tx, job_rx) = channel::<(Job, String)>();
        let (res_tx, rx) = channel::<JobResult>();
        let wd = work_dir.clone();
        let progress = std::sync::Arc::new(std::sync::Mutex::new(None));
        let prog = progress.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_flag = cancel.clone();
        std::thread::spawn(move || {
            let mut counter = 0u32;
            while let Ok((job, tag)) = job_rx.recv() {
                counter += 1;
                let t0 = Instant::now();
                let job_path = wd.join(format!("job-{counter}.json"));
                let result_path = wd.join(format!("job-{counter}.result.json"));
                let mut value = serde_json::to_value(&job).unwrap_or(Value::Null);
                value["result"] = Value::String(result_path.to_string_lossy().to_string());
                let progress_path = wd.join(format!("job-{counter}.progress.txt"));
                value["progress"] = Value::String(progress_path.to_string_lossy().to_string());
                *prog.lock().unwrap() = Some(progress_path.clone());
                let _ = std::fs::write(&job_path, serde_json::to_string_pretty(&value).unwrap_or_default());
                let mut cmd = Command::new(&blender);
                cmd.arg("--background").arg("--factory-startup").arg("--python").arg(&script).arg("--").arg(&job_path);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
                }
                // run it in the background and check for Cancel ten times a second (Blender's own
                // output goes to a log file, read back for the error message)
                cancel_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                let log_path = wd.join(format!("job-{counter}.log"));
                let out = std::fs::File::create(&log_path).and_then(|log| {
                    let err = log.try_clone()?;
                    if SHUTDOWN.load(std::sync::atomic::Ordering::SeqCst) {
                        return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "closing"));
                    }
                    let mut child = cmd.stdout(log).stderr(err).spawn()?;
                    RUNNING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let r = loop {
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                let text = std::fs::read(&log_path).unwrap_or_default();
                                break Ok(std::process::Output { status, stdout: Vec::new(), stderr: text });
                            }
                            Ok(None) => {}
                            Err(e) => break Err(e),
                        }
                        if cancel_flag.swap(false, std::sync::atomic::Ordering::Relaxed) || SHUTDOWN.load(std::sync::atomic::Ordering::SeqCst) {
                            let _ = child.kill();
                            let _ = child.wait();
                            break Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    };
                    RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    r
                });
                let _ = std::fs::remove_file(&log_path);
                *prog.lock().unwrap() = None;
                let _ = std::fs::remove_file(&progress_path);
                let seconds = t0.elapsed().as_secs_f32();
                let res = match out {
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                        JobResult { op: job.op.clone(), ok: false, message: format!("Cancelled: {} (nothing was changed)", job_label(&job.op, &tag)), report: Value::Null, output: None, seconds, tag }
                    }
                    Err(e) => JobResult { op: job.op.clone(), ok: false, message: format!("Could not start Blender: {e}"), report: Value::Null, output: None, seconds, tag },
                    Ok(o) => {
                        let report: Value = std::fs::read_to_string(&result_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
                        let ok = report.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                        let message = report.get("message").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| {
                            let err = String::from_utf8_lossy(&o.stderr);
                            let tail: String = err.lines().rev().take(3).collect::<Vec<_>>().join(" | ");
                            format!("Blender exited ({}) without a report. {}", o.status, tail)
                        });
                        let output = report.get("output").and_then(|v| v.as_str()).map(PathBuf::from).filter(|p| p.exists());
                        JobResult { op: job.op.clone(), ok, message, report, output, seconds, tag }
                    }
                };
                if res_tx.send(res).is_err() {
                    break;
                }
            }
        });
        Ok(Self { tx, rx, busy: 0, running: Vec::new(), work_dir, progress, cancel })
    }

    pub fn submit(&mut self, job: Job, tag: &str) {
        let what = job_label(&job.op, tag);
        if self.tx.send((job, tag.to_string())).is_ok() {
            self.busy += 1;
            self.running.push((what, std::time::Instant::now()));
        }
    }

    /// What the running Blender job says it's doing right now (e.g. "Building joint 3 of 15: Elbow L").
    pub fn current_step(&self) -> Option<String> {
        let p = self.progress.lock().ok()?.clone()?;
        let s = std::fs::read_to_string(p).ok()?;
        let s = s.trim();
        (!s.is_empty()).then(|| s.chars().take(80).collect())
    }

    /// Stop the job Blender is running now (the next queued one still runs).
    pub fn cancel_current(&self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn temp(&self, name: &str) -> PathBuf {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0);
        self.work_dir.join(format!("{n}-{name}"))
    }
}

/// Map a viewport (Y-up) point to Blender (Z-up) coordinates, matching the OBJ axis settings.
pub fn to_blender(p: [f32; 3]) -> [f32; 3] { [p[0], -p[2], p[1]] }

/// Plain words for a Blender job, shown in the status bar while it runs.
pub fn job_label(op: &str, tag: &str) -> String {
    match op {
        "ping" => "Starting Blender".into(),
        "import" => "Loading the model (full quality)".into(),
        "check" if tag == "fix" => "Closing holes".into(),
        "check" => "Checking the model".into(),
        "remesh" => "Remeshing".into(),
        "hollow" => "Hollowing parts".into(),
        "joint" | "joints" => "Building joints and relief cuts".into(),
        "clamshell" => "Splitting front / back shells".into(),
        "anatomy" => "Scanning the anatomy".into(),
        "autosplit" => "Auto-detecting joints (offline solver)".into(),
        "draw_cut" => "Cutting along the drawn line".into(),
        "export" => "Saving the file".into(),
        "transform" => "Applying transforms".into(),
        "gpu" => "Checking graphics cards".into(),
        "template_import" | "template_save" => "Working on the joint template".into(),
        other => format!("Blender: {other}"),
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    #[test]
    fn bundled_blender_is_found_but_a_chosen_one_wins() {
        // pretend this test program was installed with Blender in its own blender/ folder
        let dir = std::env::current_exe().unwrap().parent().unwrap().join("blender");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(if cfg!(windows) { "blender.exe" } else { "blender" });
        std::fs::write(&exe, b"stand-in").unwrap();
        assert_eq!(bundled().as_deref(), Some(exe.as_path()));
        if std::env::var_os("BLENDER_PATH").is_none() {
            assert_eq!(detect(None).as_deref(), Some(exe.as_path()), "bundled Blender comes before PATH and installs");
        }
        // a Blender picked with Find Blender… (custom override) comes first
        let custom = dir.join("custom-blender.bin");
        std::fs::write(&custom, b"x").unwrap();
        assert_eq!(detect(Some(&custom.to_string_lossy())).as_deref(), Some(custom.as_path()));
        let _ = std::fs::remove_file(&custom);
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_dir(&dir);
    }
}
