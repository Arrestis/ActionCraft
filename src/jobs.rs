//! Background model-loading worker. STL/OBJ/GLB parsing, vertex sharing/welding, 140 mm scale
//! normalisation and the manifold check all run on a worker thread; the egui thread only polls
//! `try_recv()` and displays progress, so big files never freeze the window.
#![allow(dead_code)]

use crate::mesh::{ManifoldReport, Model, FIGURE_HEIGHT_MM};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

/// A fully prepared model, ready to be installed into the scene in one step.
pub struct LoadedModel {
    pub model: Model,
    pub scale: f32,
    pub manifold: ManifoldReport,
}

/// Messages sent by the loading worker to the UI thread.
pub enum LoadMsg {
    Stage(String),
    Done(Result<LoadedModel, String>),
}

/// A model currently loading in the background.
pub struct LoadingJob {
    pub name: String,
    pub started: Instant,
    pub path: PathBuf,
    pub stage: String,
    pub rx: Receiver<LoadMsg>,
    pub cancel: Arc<AtomicBool>,
}

impl LoadingJob {
    pub fn start(path: PathBuf) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (rx, cancel) = spawn_model_load(path.clone());
        Self {
            name,
            started: Instant::now(),
            path,
            stage: "Reading the model file".into(),
            rx,
            cancel,
        }
    }

    /// Ask the worker to stop and abandon its result.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Spawn the background pipeline: parse -> 140 mm normalise -> manifold check.
///
/// Nothing large runs on the calling thread; the returned receiver is polled with `try_recv()`.
pub fn spawn_model_load(path: PathBuf) -> (Receiver<LoadMsg>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    std::thread::spawn(move || {
        let stage = |s: &str| {
            let _ = tx.send(LoadMsg::Stage(s.to_string()));
        };
        let run = || -> Result<LoadedModel, String> {
            if worker_cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            stage("Reading, welding vertices and fixing holes if needed");
            let mut model = crate::formats::load_any(&path)?;
            if worker_cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            stage("Scaling to 5.5 in / 140 mm");
            let scale = model.normalize_height(FIGURE_HEIGHT_MM);
            if worker_cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            stage("Checking manifold edges");
            let manifold = model.manifold_report();
            if worker_cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            Ok(LoadedModel { model, scale, manifold })
        };
        let _ = tx.send(LoadMsg::Done(run()));
    });
    (rx, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_stl(name: &str, size_mm: f32) -> PathBuf {
        let path = std::env::temp_dir().join(format!("actioncraft_jobs_{}_{}.stl", std::process::id(), name));
        let tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| {
            let mut v = Vec::new();
            // Binary STL triangles start with their normal (3 floats), then 3 vertices, then 2 attribute bytes.
            v.extend_from_slice(&[0u8; 12]);
            for p in [a, b, c] {
                for x in p {
                    v.extend_from_slice(&x.to_le_bytes());
                }
            }
            v.extend_from_slice(&[0, 0]);
            v
        };
        let s = size_mm;
        let mut data = vec![0u8; 80];
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&tri([0.0, 0.0, 0.0], [s, 0.0, 0.0], [0.0, 0.0, s]));
        data.extend_from_slice(&tri([0.0, 0.0, 0.0], [0.0, s, 0.0], [s, 0.0, 0.0]));
        data.extend_from_slice(&tri([0.0, 0.0, 0.0], [0.0, 0.0, s], [0.0, s, 0.0]));
        data.extend_from_slice(&tri([s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, s]));
        std::fs::write(&path, data).unwrap();
        path
    }

    #[test]
    fn worker_loads_scales_and_checks_off_thread() {
        let path = temp_stl("ok", 12.0);
        let (rx, _cancel) = spawn_model_load(path.clone());
        let done = loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("worker reply") {
                LoadMsg::Stage(_) => continue,
                LoadMsg::Done(res) => break res,
            }
        };
        let loaded = done.expect("tetrahedron loads");
        let (lo, hi) = loaded.model.bounds();
        assert!((hi[1] - lo[1] - FIGURE_HEIGHT_MM).abs() < 1e-3, "scaled to 140 mm");
        assert!((loaded.scale - FIGURE_HEIGHT_MM / 12.0).abs() < 1e-3);
        assert!(loaded.manifold.is_watertight());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cancelled_worker_stops_before_parsing() {
        let path = temp_stl("cancel", 8.0);
        let (rx, cancel) = spawn_model_load(path.clone());
        cancel.store(true, Ordering::Relaxed);
        let mut done = None;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(LoadMsg::Stage(_)) => continue,
                Ok(LoadMsg::Done(res)) => {
                    done = Some(res);
                    break;
                }
                Err(_) => break,
            }
        }
        assert!(done.expect("worker reply").is_err(), "cancelled load returns an error, not a model");
        let _ = std::fs::remove_file(path);
    }
}
