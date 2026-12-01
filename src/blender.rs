//! Headless Blender bridge: finds a local Blender, runs
//! `blender --background --factory-startup --python actioncraft_bridge.py -- job.json`
//! on a worker thread, and hands back OBJ meshes plus a JSON report.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

pub const BRIDGE_SCRIPT: &str = include_str!("../blender/actioncraft_bridge.py");

/// Look for Blender: saved path, BLENDER_PATH, PATH, then the usual install folders.
pub fn detect(saved: Option<&str>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(s) = saved {
        candidates.push(PathBuf::from(s));
    }
    if let Ok(p) = std::env::var("BLENDER_PATH") {
        candidates.push(PathBuf::from(p));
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
    pub work_dir: PathBuf,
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
        std::thread::spawn(move || {
            let mut counter = 0u32;
            while let Ok((job, tag)) = job_rx.recv() {
                counter += 1;
                let t0 = Instant::now();
                let job_path = wd.join(format!("job-{counter}.json"));
                let result_path = wd.join(format!("job-{counter}.result.json"));
                let mut value = serde_json::to_value(&job).unwrap_or(Value::Null);
                value["result"] = Value::String(result_path.to_string_lossy().to_string());
                let _ = std::fs::write(&job_path, serde_json::to_string_pretty(&value).unwrap_or_default());
                let mut cmd = Command::new(&blender);
                cmd.arg("--background").arg("--factory-startup").arg("--python").arg(&script).arg("--").arg(&job_path);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
                }
                let out = cmd.output();
                let seconds = t0.elapsed().as_secs_f32();
                let res = match out {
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
        Ok(Self { tx, rx, busy: 0, work_dir })
    }

    pub fn submit(&mut self, job: Job, tag: &str) {
        if self.tx.send((job, tag.to_string())).is_ok() {
            self.busy += 1;
        }
    }

    pub fn temp(&self, name: &str) -> PathBuf {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0);
        self.work_dir.join(format!("{n}-{name}"))
    }
}

/// Map a viewport (Y-up) point to Blender (Z-up) coordinates, matching the OBJ axis settings.
pub fn to_blender(p: [f32; 3]) -> [f32; 3] { [p[0], -p[2], p[1]] }
