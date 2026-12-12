//! AI Brain: checks this PC, recommends free offline image-to-3D agents,
//! downloads and installs them (git + a private Python environment + model
//! weights from Hugging Face), and runs them on the reference pictures.
//!
//! Each agent lives in its own folder:  <brain dir>/<id>/{src, venv, run_actioncraft.py, installed.json}

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Any,
    LinuxOnly,
}

pub struct AgentSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub license: &'static str,
    pub min_vram_gb: f32,
    pub cpu_ok: bool,
    pub download_gb: f32,
    pub multiview: bool,
    pub platform: Platform,
    pub gated: bool,
    pub purpose: Purpose,
    pub needs_torch: bool,
    pub links: &'static str,
    pub git: &'static str,
    /// extra pip arguments after requirements.txt
    pub pip_extra: &'static [&'static str],
    /// Python statement that downloads the weights ahead of time
    pub prefetch: &'static str,
    pub runner: &'static str,
}

const RUN_HEADER: &str = r#"import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "src")
sys.path.insert(0, SRC)
OUT = sys.argv[1]
VIEWS = {k: (v if v != "-" else None) for k, v in zip(["front", "side", "back"], sys.argv[2:5])}
os.makedirs(OUT, exist_ok=True)
# Memory mode from ActionCraft: auto | gpu | offload | multi | cpu
#  gpu     = everything on the graphics card
#  offload = share: model parts wait in RAM and move to the graphics card only while they work
#            (bigger models fit; slower)
#  multi   = spread the model over every NVIDIA card
#  auto    = graphics card first, and on "out of memory" try again sharing with RAM
AC_MODE = os.environ.get("AC_MEMORY_MODE", "auto")
# full quality: never simplify or thin out what the AI makes
AC_OCTREE = int(os.environ.get("AC_OCTREE", "512"))
os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")
try:
    import torch
    DEVICE = "cuda" if torch.cuda.is_available() and AC_MODE != "cpu" else "cpu"
    NGPU = torch.cuda.device_count() if DEVICE == "cuda" else 0
except ImportError:
    torch = None
    DEVICE, NGPU = "cpu", 0
print("ActionCraft agent on", DEVICE, "| memory mode", AC_MODE, "| NVIDIA cards", NGPU, flush=True)


def ac_place(pipe, mode=None):
    """Put a pipeline where the memory mode says: on the graphics card, shared with RAM (offload), or
    spread over several NVIDIA cards. Works with any pipeline that offers these switches."""
    mode = mode or AC_MODE
    if DEVICE != "cuda":
        return pipe
    try:
        if mode == "offload":
            for name in ("enable_model_cpu_offload", "enable_sequential_cpu_offload"):
                if hasattr(pipe, name):
                    getattr(pipe, name)()
                    print("ActionCraft: sharing graphics memory with RAM (" + name + ")", flush=True)
                    return pipe
            print("ActionCraft: this agent can't move parts to RAM itself; the driver's shared memory is used", flush=True)
        elif mode == "multi" and NGPU > 1:
            if hasattr(pipe, "models") and isinstance(pipe.models, dict):
                for i, m in enumerate(pipe.models.values()):
                    m.to("cuda:%d" % (i % NGPU))
                print("ActionCraft: spread over", NGPU, "graphics cards", flush=True)
    except Exception as e:
        print("ActionCraft: memory placement skipped:", e, flush=True)
    return pipe


def ac_generate(make, pipe=None):
    """Run the generation; in auto mode a graphics-card 'out of memory' retries with RAM sharing."""
    try:
        return make()
    except Exception as e:
        oom = "out of memory" in str(e).lower()
        if not (oom and AC_MODE == "auto" and pipe is not None and torch is not None):
            raise
        print("ActionCraft: the graphics card ran out of memory - trying again with RAM sharing", flush=True)
        torch.cuda.empty_cache()
        ac_place(pipe, "offload")
        return make()
"#;

pub const AGENTS: [AgentSpec; 8] = [
    AgentSpec {
        id: "triposr",
        name: "TripoSR",
        blurb: "Fast and light. Turns one front picture into a rough model in seconds. Runs on modest graphics cards, or slowly on the processor.",
        license: "MIT (free, including commercial use)",
        min_vram_gb: 6.0,
        cpu_ok: true,
        download_gb: 2.0,
        multiview: false,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/VAST-AI-Research/TripoSR.git",
        pip_extra: &["rembg[cpu]"],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('stabilityai/TripoSR')",
        runner: r#"import subprocess, glob
cmd = [sys.executable, os.path.join(SRC, "run.py"), VIEWS["front"], "--output-dir", OUT, "--model-save-format", "obj", "--device", "cuda:0" if DEVICE == "cuda" else "cpu", "--mc-resolution", str(max(256, AC_OCTREE * 3 // 4))]
subprocess.check_call(cmd, cwd=SRC)
found = sorted(glob.glob(os.path.join(OUT, "**", "mesh.obj"), recursive=True))
print("RESULT", found[-1], flush=True)
"#,
    },
    AgentSpec {
        id: "hunyuan2mini",
        name: "Hunyuan3D-2 mini (shape)",
        blurb: "Good detail for figures from one picture, with background removal built in. A strong all-rounder for 8 GB cards.",
        license: "Tencent Hunyuan Community Licence (free; check the terms for your region)",
        min_vram_gb: 6.0,
        cpu_ok: false,
        download_gb: 5.0,
        multiview: false,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/Tencent-Hunyuan/Hunyuan3D-2.git",
        pip_extra: &["-e", "{src}"],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('tencent/Hunyuan3D-2mini', allow_patterns=['hunyuan3d-dit-v2-mini/*'])",
        runner: r#"from PIL import Image
from hy3dgen.rembg import BackgroundRemover
from hy3dgen.shapegen import Hunyuan3DDiTFlowMatchingPipeline
img = Image.open(VIEWS["front"]).convert("RGBA")
img = BackgroundRemover()(img.convert("RGB"))
pipe = Hunyuan3DDiTFlowMatchingPipeline.from_pretrained("tencent/Hunyuan3D-2mini", subfolder="hunyuan3d-dit-v2-mini", use_safetensors=True, device=DEVICE)
ac_place(pipe)
mesh = ac_generate(lambda: pipe(image=img, num_inference_steps=30, octree_resolution=AC_OCTREE, num_chunks=20000)[0], pipe)
out = os.path.join(OUT, "mesh.glb"); mesh.export(out)
print("RESULT", out, flush=True)
"#,
    },
    AgentSpec {
        id: "hunyuan2mv",
        name: "Hunyuan3D-2 multi-view (shape)",
        blurb: "Uses your Front, Side and Back pictures together, so the back of the figure is right too. Best match for ActionCraft's picture slots.",
        license: "Tencent Hunyuan Community Licence (free; check the terms for your region)",
        min_vram_gb: 8.0,
        cpu_ok: false,
        download_gb: 9.0,
        multiview: true,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/Tencent-Hunyuan/Hunyuan3D-2.git",
        pip_extra: &["-e", "{src}"],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('tencent/Hunyuan3D-2mv', allow_patterns=['hunyuan3d-dit-v2-mv/*'])",
        runner: r#"from PIL import Image
from hy3dgen.rembg import BackgroundRemover
from hy3dgen.shapegen import Hunyuan3DDiTFlowMatchingPipeline
rem = BackgroundRemover()
names = {"front": "front", "side": "left", "back": "back"}
images = {names[k]: rem(Image.open(v).convert("RGB")) for k, v in VIEWS.items() if v}
pipe = Hunyuan3DDiTFlowMatchingPipeline.from_pretrained("tencent/Hunyuan3D-2mv", subfolder="hunyuan3d-dit-v2-mv", use_safetensors=True, device=DEVICE)
ac_place(pipe)
mesh = ac_generate(lambda: pipe(image=images, num_inference_steps=30, octree_resolution=AC_OCTREE, num_chunks=20000)[0], pipe)
out = os.path.join(OUT, "mesh.glb"); mesh.export(out)
print("RESULT", out, flush=True)
"#,
    },
    AgentSpec {
        id: "hunyuan21",
        name: "Hunyuan3D 2.1 (shape only)",
        blurb: "The highest-detail free shape model. Needs a big graphics card.",
        license: "Tencent Hunyuan Community Licence (free; check the terms for your region)",
        min_vram_gb: 10.0,
        cpu_ok: false,
        download_gb: 8.0,
        multiview: false,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1.git",
        pip_extra: &[],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('tencent/Hunyuan3D-2.1', allow_patterns=['hunyuan3d-dit-v2-1/*'])",
        runner: r#"sys.path.insert(0, os.path.join(SRC, "hy3dshape"))
from PIL import Image
from hy3dshape.rembg import BackgroundRemover
from hy3dshape.pipelines import Hunyuan3DDiTFlowMatchingPipeline
img = BackgroundRemover()(Image.open(VIEWS["front"]).convert("RGB"))
pipe = Hunyuan3DDiTFlowMatchingPipeline.from_pretrained("tencent/Hunyuan3D-2.1")
ac_place(pipe)
mesh = ac_generate(lambda: pipe(image=img, octree_resolution=AC_OCTREE)[0], pipe)
out = os.path.join(OUT, "mesh.glb"); mesh.export(out)
print("RESULT", out, flush=True)
"#,
    },
    AgentSpec {
        id: "sf3d",
        name: "Stable Fast 3D",
        blurb: "Very fast, clean low-poly results from one picture. Needs a free Hugging Face account to accept the licence first.",
        license: "Stability AI Community Licence (free under US$1M yearly revenue)",
        min_vram_gb: 7.0,
        cpu_ok: false,
        download_gb: 2.5,
        multiview: false,
        platform: Platform::Any,
        gated: true,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/Stability-AI/stable-fast-3d.git",
        pip_extra: &[],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('stabilityai/stable-fast-3d')",
        runner: r#"import subprocess, glob
subprocess.check_call([sys.executable, os.path.join(SRC, "run.py"), VIEWS["front"], "--output-dir", OUT, "--texture-resolution", "2048", "--remesh_option", "none"], cwd=SRC)
found = sorted(glob.glob(os.path.join(OUT, "**", "mesh.glb"), recursive=True))
print("RESULT", found[-1], flush=True)
"#,
    },
    AgentSpec {
        id: "trellis",
        name: "TRELLIS (image-large)",
        blurb: "Microsoft's high-quality model. Linux only and a large install, for advanced users.",
        license: "MIT (free, including commercial use)",
        min_vram_gb: 16.0,
        cpu_ok: false,
        download_gb: 12.0,
        multiview: false,
        platform: Platform::LinuxOnly,
        gated: false,
        purpose: Purpose::Model3D,
        needs_torch: true,
        links: "",
        git: "https://github.com/microsoft/TRELLIS.git",
        pip_extra: &[],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('microsoft/TRELLIS-image-large')",
        runner: r#"os.environ.setdefault("SPCONV_ALGO", "native")
from PIL import Image
from trellis.pipelines import TrellisImageTo3DPipeline
from trellis.utils import postprocessing_utils
pipe = TrellisImageTo3DPipeline.from_pretrained("microsoft/TRELLIS-image-large")
if DEVICE == "cuda": pipe.cuda()  # TRELLIS needs the graphics card; the driver can still spill into shared RAM
outputs = pipe.run(Image.open(VIEWS["front"]), seed=1)
glb = postprocessing_utils.to_glb(outputs["gaussian"][0], outputs["mesh"][0], simplify=0.0, texture_size=2048)  # full quality: no simplification
out = os.path.join(OUT, "mesh.glb"); glb.export(out)
print("RESULT", out, flush=True)
"#,
    },
    AgentSpec {
        id: "unirig",
        name: "UniRig (SIGGRAPH 2025) skeleton AI",
        blurb: "Predicts a full 3D skeleton (joint positions and bone hierarchy) straight from the mesh. ActionCraft snaps its cut and joint suggestions onto those joints.",
        license: "MIT (free, including commercial use)",
        min_vram_gb: 8.0,
        cpu_ok: false,
        download_gb: 4.0,
        multiview: false,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Anatomy,
        needs_torch: true,
        links: "github.com/VAST-AI-Research/UniRig · huggingface.co/VAST-AI/UniRig",
        git: "https://github.com/VAST-AI-Research/UniRig.git",
        pip_extra: &["spconv-cu120", "torch_scatter", "torch_cluster", "pyrender", "fast-simplification", "python-box", "open3d"],
        prefetch: "from huggingface_hub import snapshot_download; snapshot_download('VAST-AI/UniRig')",
        runner: r#"import shutil, subprocess
mesh = VIEWS["front"]
out = os.path.join(OUT, "skeleton.fbx")
bash = shutil.which("bash")
for cand in [r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files (x86)\Git\bin\bash.exe"]:
    if not bash and os.path.exists(cand):
        bash = cand
if not bash:
    raise SystemExit("UniRig needs bash (Git for Windows includes it)")
env = dict(os.environ)
env["PATH"] = os.path.dirname(sys.executable) + os.pathsep + env.get("PATH", "")
subprocess.check_call([bash, "launch/inference/generate_skeleton.sh", "--input", mesh.replace("\\", "/"), "--output", out.replace("\\", "/")], cwd=SRC, env=env)
print("RESULT", out, flush=True)
"#,
    },
    AgentSpec {
        id: "instancerig",
        name: "Instance-Rig keypoints (light)",
        blurb: "Fast and light: finds body keypoints on a front picture of the model, then ActionCraft ray-casts them into the 3D mesh. No big graphics card needed.",
        license: "MIT tools + Google MediaPipe (Apache-2.0)",
        min_vram_gb: 0.0,
        cpu_ok: true,
        download_gb: 0.4,
        multiview: false,
        platform: Platform::Any,
        gated: false,
        purpose: Purpose::Anatomy,
        needs_torch: false,
        links: "github.com/cansik/instance-rig",
        git: "https://github.com/cansik/instance-rig.git",
        pip_extra: &["mediapipe", "opencv-python"],
        prefetch: "import mediapipe; print('MediaPipe', mediapipe.__version__)",
        runner: r#"import json, cv2, mediapipe as mp
img = cv2.imread(VIEWS["front"])
pts = {}
with mp.solutions.pose.Pose(static_image_mode=True, model_complexity=2, min_detection_confidence=0.3) as pose:
    res = pose.process(cv2.cvtColor(img, cv2.COLOR_BGR2RGB))
if res.pose_landmarks:
    for i, l in enumerate(res.pose_landmarks.landmark):
        pts[str(i)] = [l.x, l.y, l.visibility]
out = os.path.join(OUT, "keypoints.json")
json.dump(pts, open(out, "w"))
print("found", len(pts), "keypoints", flush=True)
print("RESULT", out, flush=True)
"#,
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    Model3D,
    Anatomy,
}

pub fn agent(id: &str) -> Option<&'static AgentSpec> {
    AGENTS.iter().find(|a| a.id == id)
}

// ---------------------------------------------------------------- system check

#[derive(Clone, Debug, Default)]
pub struct SystemInfo {
    pub gpu: Option<String>,
    pub vram_gb: Option<f32>,
    pub python: Option<(Vec<String>, String)>,
    pub git: Option<String>,
    /// Total RAM (GB): big models can share it with the graphics card.
    pub ram_gb: Option<f32>,
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn version_of(prog: &[String]) -> Option<String> {
    let out = quiet(Command::new(&prog[0]).args(&prog[1..]).arg("--version")).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some(s.trim().to_string())
}

pub fn detect_system() -> SystemInfo {
    let gpu = crate::settings::detect_vram();
    let vram_gb = gpu.as_deref().and_then(crate::settings::vram_gb);
    // Most agents want Python 3.10 or 3.11.
    let candidates: Vec<Vec<String>> = if cfg!(windows) {
        vec![vec!["py".into(), "-3.11".into()], vec!["py".into(), "-3.10".into()], vec!["python".into()], vec!["py".into(), "-3".into()]]
    } else {
        vec![vec!["python3.11".into()], vec!["python3.10".into()], vec!["python3".into()], vec!["python".into()]]
    };
    let python = candidates.into_iter().find_map(|c| version_of(&c).filter(|v| v.starts_with("Python 3")).map(|v| (c, v)));
    let git = version_of(&["git".to_string()]);
    SystemInfo { gpu, vram_gb, python, git, ram_gb: system_ram_gb() }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitLevel {
    Great,
    Ok,
    /// Too big for the graphics card alone, but fits when it shares the computer's RAM (slower).
    Shared,
    SlowCpu,
    TooBig,
    WrongOs,
}

pub fn fit(spec: &AgentSpec, sys: &SystemInfo) -> FitLevel {
    if spec.platform == Platform::LinuxOnly && !cfg!(target_os = "linux") {
        return FitLevel::WrongOs;
    }
    match sys.vram_gb {
        Some(v) if v + 0.5 >= spec.min_vram_gb + 4.0 => FitLevel::Great,
        Some(v) if v + 0.5 >= spec.min_vram_gb => FitLevel::Ok,
        // an NVIDIA card plus half the RAM for the parts waiting their turn
        Some(v) if v >= 2.0 && v + sys.ram_gb.unwrap_or(0.0) * 0.5 >= spec.min_vram_gb => FitLevel::Shared,
        _ if spec.cpu_ok => FitLevel::SlowCpu,
        _ => FitLevel::TooBig,
    }
}

/// The best agent for this PC: the most capable one that fits.
pub fn recommend(sys: &SystemInfo) -> &'static AgentSpec {
    let order = ["hunyuan2mv", "hunyuan2mini", "triposr"];
    for id in order {
        let a = agent(id).unwrap();
        if matches!(fit(a, sys), FitLevel::Great | FitLevel::Ok) {
            return a;
        }
    }
    agent("triposr").unwrap()
}

pub fn default_brain_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("ActionCraft")
        .join("brain")
}

pub fn is_installed(dir: &Path, id: &str) -> bool {
    dir.join(id).join("installed.json").is_file()
}

pub fn venv_python(agent_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        agent_dir.join("venv").join("Scripts").join("python.exe")
    } else {
        agent_dir.join("venv").join("bin").join("python")
    }
}

pub fn folder_size_gb(dir: &Path) -> f32 {
    fn walk(p: &Path) -> u64 {
        let Ok(rd) = std::fs::read_dir(p) else { return 0 };
        rd.flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => 0,
            })
            .sum()
    }
    walk(dir) as f32 / 1_073_741_824.0
}

// ---------------------------------------------------------------- tasks
//
// Downloads are restartable:
//  * every install step is remembered in install_progress.json, so pressing Resume (or reopening
//    ActionCraft after it was closed mid-download) carries on from the unfinished step;
//  * model weights resume from the partly-downloaded files Hugging Face keeps (*.incomplete);
//  * a step that fails or stops moving is retried by itself, with a pause between tries;
//  * helper programs are stopped (with everything they started) on Cancel and when ActionCraft
//    closes, and a helper left running by a crash is stopped before a new download begins, so it
//    can't hold the download locks and make the next try hang.

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub enum TaskMsg {
    Log(String),
    /// A line that updates in place (download bars): shown under the step, not added to the log.
    Progress(String),
    Step(usize, usize, String),
    Done(Result<Option<PathBuf>, String>),
}

pub struct Task {
    pub agent: &'static str,
    pub kind: &'static str,
    pub rx: Receiver<TaskMsg>,
    pub child: Arc<Mutex<Option<Child>>>,
    pub cancel: Arc<Mutex<bool>>,
    pub log: Vec<String>,
    pub progress: String,
    pub step: (usize, usize, String),
    pub started: Instant,
}

impl Task {
    pub fn cancel(&self) {
        *self.cancel.lock().unwrap() = true;
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            kill_tree(c);
        }
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Helper programs running right now (so they can be stopped when ActionCraft closes).
static LIVE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = quiet(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"])).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(unix)]
    {
        // helpers start in their own process group, so this stops everything they started too
        let _ = Command::new("kill").args(["-s", "KILL", "--", &format!("-{pid}")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let _ = Command::new("kill").args(["-s", "KILL", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

fn kill_tree(c: &mut Child) {
    kill_pid_tree(c.id());
    let _ = c.kill();
}

/// Stop every helper program (called when ActionCraft closes).
pub fn stop_all_helpers() {
    let pids: Vec<u32> = std::mem::take(&mut *LIVE.lock().unwrap());
    for p in pids {
        kill_pid_tree(p);
    }
}

fn pid_file(dir: &Path) -> PathBuf {
    dir.join("download.pid")
}

/// Is this process one of our download helpers (Python, pip or git) and still running?
fn is_helper_alive(pid: u32) -> bool {
    #[cfg(windows)]
    let out = quiet(Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])).output();
    #[cfg(not(windows))]
    let out = Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
            s.contains("python") || s.contains("git") || s.contains("pip")
        }
        Err(_) => false,
    }
}

/// A download left running when ActionCraft closed or crashed would keep the download locks and make
/// the next try wait forever: stop it first.
fn stop_leftover(dir: &Path, tx: &Sender<TaskMsg>) {
    let f = pid_file(dir);
    let Ok(s) = std::fs::read_to_string(&f) else { return };
    let _ = std::fs::remove_file(&f);
    for pid in s.split_whitespace().filter_map(|p| p.parse::<u32>().ok()) {
        if is_helper_alive(pid) {
            tx.send(TaskMsg::Log(format!("Stopping a download left running from last time (process {pid})…"))).ok();
            kill_pid_tree(pid);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

struct RunErr {
    msg: String,
    /// stopped making progress (killed by a watchdog): always worth another try
    stalled: bool,
    code: Option<i32>,
}

fn clip(s: &str) -> String {
    const MAX: usize = 400;
    if s.len() <= MAX {
        return s.to_string();
    }
    let mut end = MAX;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// Read a helper's output as raw bytes. Lines end at '\n'; text ended by '\r' is a progress bar that
/// redraws itself and goes to `Progress`. Reading never stops on odd characters, so the helper can
/// never block on a full pipe (which used to freeze downloads), and a progress bar can never grow
/// into one enormous line (which used to freeze the window).
fn spawn_reader(r: impl Read + Send + 'static, tx: Sender<TaskMsg>, last: Arc<AtomicU64>, t0: Instant) -> std::thread::JoinHandle<(Option<PathBuf>, Vec<String>)> {
    std::thread::spawn(move || {
        let mut r = r;
        let mut buf = [0u8; 8192];
        let mut line: Vec<u8> = Vec::new();
        let mut result = None;
        let mut tail: Vec<String> = Vec::new();
        let emit = |bytes: &[u8], progress: bool, result: &mut Option<PathBuf>, tail: &mut Vec<String>| {
            let text = String::from_utf8_lossy(bytes);
            let text = text.trim();
            if text.is_empty() {
                return;
            }
            if let Some(p) = text.strip_prefix("RESULT ") {
                *result = Some(PathBuf::from(p.trim()));
            }
            if let Some(p) = text.strip_prefix("PROGRESS ") {
                tx.send(TaskMsg::Progress(clip(p))).ok();
            } else if progress {
                tx.send(TaskMsg::Progress(clip(text))).ok();
            } else {
                tail.push(clip(text));
                if tail.len() > 8 {
                    tail.remove(0);
                }
                tx.send(TaskMsg::Log(clip(text))).ok();
            }
        };
        loop {
            let n = match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            last.store(t0.elapsed().as_millis() as u64, Ordering::Relaxed);
            for &b in &buf[..n] {
                match b {
                    b'\n' => {
                        emit(&line, false, &mut result, &mut tail);
                        line.clear();
                    }
                    b'\r' => {
                        emit(&line, true, &mut result, &mut tail);
                        line.clear();
                    }
                    _ => {
                        if line.len() < 64 * 1024 {
                            line.push(b);
                        }
                    }
                }
            }
        }
        emit(&line, false, &mut result, &mut tail);
        (result, tail)
    })
}

/// Run a helper program, streaming its output. `idle`: stop it if it prints nothing for that long.
fn run_cmd(tx: &Sender<TaskMsg>, child_slot: &Arc<Mutex<Option<Child>>>, mut cmd: Command, idle: Option<Duration>, pidf: Option<&Path>) -> Result<Option<PathBuf>, RunErr> {
    let fail = |msg: String| RunErr { msg, stalled: false, code: None };
    tx.send(TaskMsg::Log(clip(&format!("> {:?}", cmd)))).ok();
    quiet(&mut cmd).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    cmd.env("PYTHONUNBUFFERED", "1")
        .env("PYTHONIOENCODING", "utf-8")
        // pip: retry dropped connections and resume big downloads (PyTorch is several GB)
        .env("PIP_RETRIES", "10")
        .env("PIP_TIMEOUT", "60")
        .env("PIP_RESUME_RETRIES", "20")
        .env("PIP_NO_INPUT", "1")
        .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
        // git: never wait for a password prompt; give up on a dead connection so it can be retried
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_HTTP_LOW_SPEED_LIMIT", "1000")
        .env("GIT_HTTP_LOW_SPEED_TIME", "90")
        // Hugging Face: plain resumable downloads (the newer Xet downloader can hang on some PCs)
        .env("HF_HUB_DISABLE_XET", "1")
        .env("HF_HUB_DOWNLOAD_TIMEOUT", "60")
        .env("HF_HUB_ETAG_TIMEOUT", "30");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| fail(format!("could not start: {e}")))?;
    let pid = child.id();
    LIVE.lock().unwrap().push(pid);
    if let Some(f) = pidf {
        let _ = std::fs::write(f, pid.to_string());
    }
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    *child_slot.lock().unwrap() = Some(child);

    let t0 = Instant::now();
    let last = Arc::new(AtomicU64::new(0));
    let ho = spawn_reader(out, tx.clone(), last.clone(), t0);
    let he = spawn_reader(err, tx.clone(), last.clone(), t0);
    let done = Arc::new(AtomicBool::new(false));
    let stalled = Arc::new(AtomicBool::new(false));
    if let Some(limit) = idle {
        let (done, stalled, last, slot) = (done.clone(), stalled.clone(), last.clone(), child_slot.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
                let quiet_ms = (t0.elapsed().as_millis() as u64).saturating_sub(last.load(Ordering::Relaxed));
                if quiet_ms > limit.as_millis() as u64 && !done.load(Ordering::Relaxed) {
                    stalled.store(true, Ordering::Relaxed);
                    kill_pid_tree(pid);
                    if let Some(c) = slot.lock().unwrap().as_mut() {
                        let _ = c.kill();
                    }
                    break;
                }
            }
        });
    }
    let (result, _) = ho.join().unwrap_or((None, Vec::new()));
    let (_, tail) = he.join().unwrap_or((None, Vec::new()));
    let status = child_slot.lock().unwrap().take().map(|mut c| c.wait());
    done.store(true, Ordering::Relaxed);
    LIVE.lock().unwrap().retain(|p| *p != pid);
    if let Some(f) = pidf {
        let _ = std::fs::remove_file(f);
    }
    let was_stalled = stalled.load(Ordering::Relaxed);
    match status {
        Some(Ok(s)) if s.success() => Ok(result),
        _ if was_stalled => Err(RunErr { msg: format!("nothing happened for {} minutes, so it was restarted", idle.map(|d| d.as_secs() / 60).unwrap_or(0)), stalled: true, code: None }),
        // 75: our model downloader saw the download stop moving and quit so it can be resumed
        Some(Ok(s)) if s.code() == Some(75) => Err(RunErr { msg: "the download stopped moving".into(), stalled: true, code: Some(75) }),
        Some(Ok(s)) => Err(RunErr { msg: format!("stopped with {s}. {}", tail.last().cloned().unwrap_or_default()), stalled: false, code: s.code() }),
        Some(Err(e)) => Err(fail(e.to_string())),
        None => Err(fail("cancelled".into())),
    }
}

/// Run a program, streaming its output lines; returns the RESULT path if printed.
fn run_streaming(tx: &Sender<TaskMsg>, child_slot: &Arc<Mutex<Option<Child>>>, cmd: Command) -> Result<Option<PathBuf>, String> {
    run_cmd(tx, child_slot, cmd, None, None).map_err(|e| e.msg)
}

fn spawn_task(agent: &'static str, kind: &'static str, work: impl FnOnce(&Sender<TaskMsg>, &Arc<Mutex<Option<Child>>>, &Arc<Mutex<bool>>) -> Result<Option<PathBuf>, String> + Send + 'static) -> Task {
    let (tx, rx) = channel();
    let child = Arc::new(Mutex::new(None));
    let cancel = Arc::new(Mutex::new(false));
    let (c2, k2) = (child.clone(), cancel.clone());
    std::thread::spawn(move || {
        let r = work(&tx, &c2, &k2);
        tx.send(TaskMsg::Done(r)).ok();
    });
    Task { agent, kind, rx, child, cancel, log: Vec::new(), progress: String::new(), step: (0, 0, String::new()), started: Instant::now() }
}

// ---------------------------------------------------------------- restartable install

const PROGRESS_FILE: &str = "install_progress.json";

fn load_done(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(PROGRESS_FILE)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn mark_done(dir: &Path, key: &str) {
    let mut done = load_done(dir);
    if !done.iter().any(|k| k == key) {
        done.push(key.to_string());
    }
    let _ = std::fs::write(dir.join(PROGRESS_FILE), serde_json::to_string(&done).unwrap_or_default());
}

/// A download that was started but never finished (cancelled, failed, or ActionCraft closed).
pub fn has_unfinished_install(dir: &Path, id: &str) -> bool {
    !is_installed(dir, id) && dir.join(id).is_dir()
}

/// Agents with an unfinished download, for the "carry on" reminder at start-up.
pub fn unfinished_installs(dir: &Path) -> Vec<&'static AgentSpec> {
    AGENTS.iter().filter(|a| has_unfinished_install(dir, a.id)).collect()
}

/// The model downloader: retries by itself, resumes partly-downloaded files, reports how much has
/// arrived, and quits with code 75 when the download stops moving so ActionCraft restarts it.
const FETCH_PY: &str = r#"import os, sys, time, threading
os.environ.setdefault("HF_HUB_DISABLE_XET", "1")
os.environ.setdefault("HF_HUB_DOWNLOAD_TIMEOUT", "60")
os.environ.setdefault("HF_HUB_ETAG_TIMEOUT", "30")
STALL = int(os.environ.get("AC_STALL_SECONDS", "240"))
CODE = os.environ["AC_PREFETCH"]
CACHE = None
try:
    import huggingface_hub as hh
    from huggingface_hub import constants
    CACHE = constants.HF_HUB_CACHE
    _orig = hh.snapshot_download
    def _snap(*a, **k):
        k.setdefault("max_workers", 4)  # fewer parallel files: steadier on slow or flaky internet
        return _orig(*a, **k)
    hh.snapshot_download = _snap
except Exception as e:
    print("huggingface_hub not ready:", e, flush=True)

def downloaded():
    total = 0
    if CACHE and os.path.isdir(CACHE):
        for root, dirs, files in os.walk(CACHE):
            if os.path.basename(root) != "blobs":
                continue
            for f in files:
                try:
                    total += os.path.getsize(os.path.join(root, f))
                except OSError:
                    pass
    return total

state = {"busy": True}
def watch():
    if not CACHE:
        return
    start = last = downloaded()
    moved = time.time()
    while state["busy"]:
        time.sleep(5)
        now = downloaded()
        if now != last:
            moved = time.time()
        rate = max(now - last, 0) / 5.0
        last = now
        print("PROGRESS Downloaded %.2f GB so far this time · %.1f MB/s" % ((now - start) / 1e9, rate / 1e6), flush=True)
        if state["busy"] and time.time() - moved > STALL:
            print("The download stopped moving for %d s - restarting it (finished parts are kept)" % STALL, flush=True)
            os._exit(75)
threading.Thread(target=watch, daemon=True).start()

FATAL = ("Gated", "RepositoryNotFound", "401", "403", "Unauthorized", "Forbidden", "No space left", "ModuleNotFoundError")
TRIES = 5
for attempt in range(1, TRIES + 1):
    try:
        exec(compile(CODE, "prefetch", "exec"), {"__name__": "__ac_prefetch__"})
        state["busy"] = False
        print("The AI model is fully downloaded.", flush=True)
        sys.exit(0)
    except SystemExit:
        raise
    except BaseException as e:
        text = type(e).__name__ + ": " + str(e)
        if isinstance(e, KeyboardInterrupt) or any(f in text for f in FATAL):
            state["busy"] = False
            print("Download refused:", text, flush=True)
            if any(f in text for f in ("Gated", "401", "403")):
                print("This model needs a free Hugging Face account: accept its licence on huggingface.co and paste your token in the AI Brain window.", flush=True)
            sys.exit(2)
        print("Download interrupted (try %d of %d): %s" % (attempt, TRIES, text), flush=True)
        time.sleep(min(60, 10 * attempt))
state["busy"] = False
print("The download kept failing - check the internet connection, then press Resume.", flush=True)
sys.exit(1)
"#;

struct Step {
    key: &'static str,
    label: String,
    make: Box<dyn Fn() -> Command + Send>,
    tries: u32,
    idle: Option<Duration>,
    /// run every time (it checks what's already there itself)
    always: bool,
    /// tidy up before each try (e.g. remove a half-finished code download)
    before: Option<Box<dyn Fn() + Send>>,
}

fn cancelled(cancel: &Arc<Mutex<bool>>) -> bool {
    *cancel.lock().unwrap()
}

/// Run one step, trying again by itself when it fails or stops moving.
fn run_step(tx: &Sender<TaskMsg>, child: &Arc<Mutex<Option<Child>>>, cancel: &Arc<Mutex<bool>>, step: &Step, pidf: &Path) -> Result<(), String> {
    let mut attempt = 1;
    loop {
        if cancelled(cancel) {
            return Err("cancelled - press Resume to carry on from here".into());
        }
        if let Some(b) = &step.before {
            b();
        }
        let e = match run_cmd(tx, child, (step.make)(), step.idle, Some(pidf)) {
            Ok(_) => return Ok(()),
            Err(e) => e,
        };
        if cancelled(cancel) {
            return Err("cancelled - press Resume to carry on from here".into());
        }
        // code 2: refused (login needed, wrong option): another try won't help
        if attempt >= step.tries || (e.code == Some(2) && !e.stalled) {
            return Err(format!("{}: {} (tried {attempt} time{}). Finished parts are kept: press Resume to carry on.", step.label, e.msg, if attempt == 1 { "" } else { "s" }));
        }
        let wait = if e.stalled { 5 } else { (10 * attempt as u64).min(60) };
        tx.send(TaskMsg::Log(format!("⚠ {}: {} - trying again in {wait} s (try {} of {}). Finished parts are kept.", step.label, e.msg, attempt + 1, step.tries))).ok();
        tx.send(TaskMsg::Progress(format!("Waiting {wait} s before trying again…"))).ok();
        for _ in 0..wait {
            if cancelled(cancel) {
                return Err("cancelled - press Resume to carry on from here".into());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        tx.send(TaskMsg::Progress(String::new())).ok();
        attempt += 1;
    }
}

fn command_ok(cmd: &mut Command) -> bool {
    quiet(cmd).stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Download and install an agent: source code, private Python environment, PyTorch, requirements,
/// weights. Restartable: finished steps are skipped and the model download resumes. `repair` runs
/// every step again (they still reuse what's already downloaded).
pub fn start_install(spec: &'static AgentSpec, sys: &SystemInfo, brain_dir: &Path, hf_token: Option<String>, repair: bool) -> Task {
    let dir = brain_dir.join(spec.id);
    let python = sys.python.clone();
    let cuda = sys.vram_gb.is_some();
    spawn_task(spec.id, "install", move |tx, child, cancel| {
        let (py, _) = python.ok_or("Python 3.10 or 3.11 is needed. Install it from python.org, then press Check again.")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        stop_leftover(&dir, tx);
        if repair {
            let _ = std::fs::remove_file(dir.join(PROGRESS_FILE));
        }
        let mut done = load_done(&dir);
        let src = dir.join("src");
        let vpy = venv_python(&dir);

        // a code download cut off half-way can't be continued by git: start that part again
        let src_ok = src.join(".git").exists() && command_ok(Command::new("git").arg("-C").arg(&src).args(["rev-parse", "HEAD"]));
        if !src_ok && src.exists() {
            tx.send(TaskMsg::Log("The agent's code download was unfinished - fetching it again.".into())).ok();
            let _ = std::fs::remove_dir_all(&src);
        }
        // a private Python environment cut off half-way is rebuilt, and everything that goes in it
        let venv_ok = vpy.exists() && command_ok(Command::new(&vpy).args(["-c", "import pip"]));
        if !venv_ok {
            done.retain(|k| k == "code");
        }

        let mut steps: Vec<Step> = Vec::new();
        if !src_ok {
            let (src1, src2) = (src.clone(), src.clone());
            steps.push(Step {
                key: "code",
                label: "Downloading the agent's code".into(),
                make: Box::new(move || {
                    let mut c = Command::new("git");
                    c.args(["clone", "--depth", "1", "--progress", spec.git]).arg(&src1);
                    c
                }),
                tries: 4,
                idle: Some(Duration::from_secs(10 * 60)),
                always: true,
                before: Some(Box::new(move || {
                    if src2.exists() {
                        let _ = std::fs::remove_dir_all(&src2);
                    }
                })),
            });
        }
        if !venv_ok {
            let (py, venv) = (py.clone(), dir.join("venv"));
            steps.push(Step {
                key: "venv",
                label: "Making a private Python environment".into(),
                make: Box::new(move || {
                    let mut c = Command::new(&py[0]);
                    c.args(&py[1..]).args(["-m", "venv", "--clear"]).arg(&venv);
                    c
                }),
                tries: 2,
                idle: None,
                always: true,
                before: None,
            });
        }
        let pip = |args: Vec<String>, cwd: Option<PathBuf>| -> Box<dyn Fn() -> Command + Send> {
            let vpy = vpy.clone();
            Box::new(move || {
                let mut c = Command::new(&vpy);
                c.args(["-m", "pip", "install", "--disable-pip-version-check"]).args(&args);
                if let Some(d) = &cwd {
                    c.current_dir(d);
                }
                c
            })
        };
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        steps.push(Step { key: "pip", label: "Updating the installer".into(), make: pip(v(&["--upgrade", "pip", "wheel", "setuptools"]), None), tries: 3, idle: None, always: false, before: None });
        if spec.needs_torch {
            let args = if cuda { v(&["torch", "torchvision", "--index-url", "https://download.pytorch.org/whl/cu124"]) } else { v(&["torch", "torchvision"]) };
            steps.push(Step {
                key: "torch",
                label: format!("Downloading PyTorch ({})", if cuda { "graphics card" } else { "processor only" }),
                make: pip(args, None),
                tries: 4,
                idle: None,
                always: false,
                before: None,
            });
        }
        if spec.platform == Platform::LinuxOnly {
            let (src, vpy) = (src.clone(), vpy.clone());
            steps.push(Step {
                key: "setup",
                label: "Running the agent's own setup".into(),
                make: Box::new(move || {
                    let mut c = Command::new("bash");
                    c.arg(src.join("setup.sh")).args(["--basic", "--xformers", "--spconv", "--mipgaussian", "--kaolin", "--nvdiffrast"]).current_dir(&src);
                    c.env("PATH", format!("{}:{}", vpy.parent().unwrap().display(), std::env::var("PATH").unwrap_or_default()));
                    c
                }),
                tries: 2,
                idle: None,
                always: false,
                before: None,
            });
        } else {
            let (src, vpy) = (src.clone(), vpy.clone());
            steps.push(Step {
                key: "requirements",
                label: "Installing the agent's parts".into(),
                make: Box::new(move || {
                    let mut c = Command::new(&vpy);
                    c.args(["-c", "import os, subprocess, sys
if os.path.exists('requirements.txt'): subprocess.check_call([sys.executable, '-m', 'pip', 'install', '-r', 'requirements.txt'])
else: print('no requirements.txt')"]).current_dir(&src);
                    c
                }),
                tries: 3,
                idle: None,
                always: false,
                before: None,
            });
        }
        let mut extra: Vec<String> = spec.pip_extra.iter().map(|s| s.replace("{src}", &src.to_string_lossy())).collect();
        extra.push("huggingface_hub".into());
        steps.push(Step { key: "extras", label: "Installing extras".into(), make: pip(extra, Some(src.clone())), tries: 3, idle: None, always: false, before: None });
        {
            let (vpy, fetch, token) = (vpy.clone(), dir.join("ac_fetch.py"), hf_token.clone());
            steps.push(Step {
                key: "model",
                label: format!("Downloading the AI model (about {:.0} GB)", spec.download_gb),
                make: Box::new(move || {
                    let mut c = Command::new(&vpy);
                    c.arg(&fetch).env("AC_PREFETCH", spec.prefetch);
                    if let Some(t) = &token {
                        c.env("HF_TOKEN", t);
                    }
                    c
                }),
                tries: 8,
                // the downloader reports every 5 s; silence for this long means it has hung
                idle: Some(Duration::from_secs(6 * 60)),
                always: true,
                before: None,
            });
        }
        std::fs::write(dir.join("ac_fetch.py"), FETCH_PY).map_err(|e| e.to_string())?;

        let skipped: Vec<String> = steps.iter().filter(|s| !s.always && done.iter().any(|k| k == s.key)).map(|s| s.label.clone()).collect();
        if !skipped.is_empty() {
            tx.send(TaskMsg::Log(format!("Carrying on from last time. Already done: {}.", skipped.join(", ")))).ok();
        }
        let todo: Vec<Step> = steps.into_iter().filter(|s| s.always || !done.iter().any(|k| k == s.key)).collect();
        let n = todo.len();
        let pidf = pid_file(&dir);
        for (i, step) in todo.iter().enumerate() {
            tx.send(TaskMsg::Step(i + 1, n, step.label.clone())).ok();
            tx.send(TaskMsg::Progress(String::new())).ok();
            run_step(tx, child, cancel, step, &pidf)?;
            mark_done(&dir, step.key);
        }
        std::fs::write(dir.join("run_actioncraft.py"), format!("{RUN_HEADER}{}", spec.runner)).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        std::fs::write(dir.join("installed.json"), format!("{{\"agent\":\"{}\",\"installed_unix\":{stamp}}}", spec.id)).map_err(|e| e.to_string())?;
        tx.send(TaskMsg::Log(format!("{} is installed and ready.", spec.name))).ok();
        Ok(None)
    })
}

/// Generate a model from the pictures; returns the mesh file it made.
pub fn start_run(spec: &'static AgentSpec, brain_dir: &Path, views: [Option<PathBuf>; 3], out_dir: PathBuf, hf_token: Option<String>, memory: MemoryMode) -> Task {
    let dir = brain_dir.join(spec.id);
    spawn_task(spec.id, "run", move |tx, child, _| {
        let front = views[0].clone().or_else(|| views.iter().flatten().next().cloned()).ok_or("Add a Front picture first")?;
        // keep the runner script current with this version of ActionCraft
        std::fs::write(dir.join("run_actioncraft.py"), format!("{RUN_HEADER}{}", spec.runner)).map_err(|e| e.to_string())?;
        tx.send(TaskMsg::Step(1, 1, format!("{} is making the 3D model…", spec.name))).ok();
        let arg = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "-".into());
        let mut c = Command::new(venv_python(&dir));
        c.arg(dir.join("run_actioncraft.py")).arg(&out_dir).arg(front).arg(arg(&views[1])).arg(arg(&views[2])).current_dir(&dir);
        c.env("AC_MEMORY_MODE", memory.env());
        if let Some(t) = &hf_token {
            c.env("HF_TOKEN", t);
        }
        match run_streaming(tx, child, c)? {
            Some(p) if p.exists() => Ok(Some(p)),
            _ => Err("the agent finished without saving a model".into()),
        }
    })
}

/// Install a helper program (Python or Git) with the Windows package manager.
pub fn start_setup(what: &'static str, program: &str, args: &[&str]) -> Task {
    let program = program.to_string();
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    spawn_task(what, "setup", move |tx, child, _| {
        tx.send(TaskMsg::Step(1, 1, format!("Installing {what}…"))).ok();
        let mut c = Command::new(&program);
        c.args(&args);
        run_streaming(tx, child, c)?;
        Ok(None)
    })
}

/// Where an AI agent keeps its model while it works.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum MemoryMode {
    /// Graphics card first; if it runs out of memory, try again sharing with RAM.
    #[default]
    Auto,
    /// Everything on the graphics card (fastest, needs the most graphics memory).
    GpuOnly,
    /// Share the graphics card with the computer's RAM: model parts wait in RAM and move to the card
    /// only while they work. Bigger models fit; slower.
    Offload,
    /// Spread the model over every NVIDIA card in the computer.
    MultiGpu,
    /// Processor and RAM only (no graphics card; slowest).
    CpuOnly,
}

impl MemoryMode {
    pub const ALL: [MemoryMode; 5] = [MemoryMode::Auto, MemoryMode::GpuOnly, MemoryMode::Offload, MemoryMode::MultiGpu, MemoryMode::CpuOnly];
    pub fn label(self) -> &'static str {
        match self {
            MemoryMode::Auto => "Auto (graphics card, share with RAM if it runs out)",
            MemoryMode::GpuOnly => "Graphics card only (fastest)",
            MemoryMode::Offload => "Share graphics card + RAM (bigger models, slower)",
            MemoryMode::MultiGpu => "Spread over all NVIDIA cards",
            MemoryMode::CpuOnly => "Processor + RAM only (slowest)",
        }
    }
    pub fn env(self) -> &'static str {
        match self {
            MemoryMode::Auto => "auto",
            MemoryMode::GpuOnly => "gpu",
            MemoryMode::Offload => "offload",
            MemoryMode::MultiGpu => "multi",
            MemoryMode::CpuOnly => "cpu",
        }
    }
    /// The mode actually used for an agent: Auto shares with RAM straight away when the agent needs more
    /// graphics memory than the card has.
    pub fn resolve(self, spec: &AgentSpec, vram_gb: Option<f32>) -> MemoryMode {
        match (self, vram_gb) {
            (MemoryMode::Auto, Some(v)) if v + 0.5 < spec.min_vram_gb => MemoryMode::Offload,
            (m, _) => m,
        }
    }
}

/// Total RAM in GB (for sharing big models between the graphics card and RAM).
pub fn system_ram_gb() -> Option<f32> {
    #[cfg(windows)]
    {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory"]);
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
        let out = c.output().ok()?;
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        return Some((bytes / 1073741824.0) as f32);
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("sysctl").args(["-n", "hw.memsize"]).output().ok()?;
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        return Some((bytes / 1073741824.0) as f32);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: f64 = s.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
        Some((kb / 1048576.0) as f32)
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;

    #[test]
    fn progress_bars_stay_out_of_the_log_and_bad_bytes_never_stop_reading() {
        let (tx, rx) = channel();
        let data: Vec<u8> = b"\rbar 1%\rbar 50%\rbar 100%\nhello \xff\xfe world\nPROGRESS 1.00 GB\nRESULT C:/x/mesh.glb\nlast".to_vec();
        let h = spawn_reader(std::io::Cursor::new(data), tx, Arc::new(AtomicU64::new(0)), Instant::now());
        let (result, tail) = h.join().unwrap();
        let msgs: Vec<TaskMsg> = rx.try_iter().collect();
        let logs: Vec<String> = msgs.iter().filter_map(|m| if let TaskMsg::Log(l) = m { Some(l.clone()) } else { None }).collect();
        let progress: Vec<String> = msgs.iter().filter_map(|m| if let TaskMsg::Progress(p) = m { Some(p.clone()) } else { None }).collect();
        assert_eq!(progress, vec!["bar 1%", "bar 50%", "1.00 GB"]);
        assert_eq!(logs.len(), 4, "{logs:?}");
        assert!(logs[1].starts_with("hello") && logs[1].ends_with("world"));
        assert_eq!(logs[3], "last");
        assert_eq!(result, Some(PathBuf::from("C:/x/mesh.glb")));
        assert_eq!(tail.last().map(|s| s.as_str()), Some("last"));
    }

    #[test]
    fn a_huge_progress_line_is_clipped() {
        let s = "x".repeat(100_000);
        assert!(clip(&s).len() < 500);
    }

    #[test]
    fn a_failing_step_is_retried_and_finished_steps_are_remembered() {
        let dir = std::env::temp_dir().join(format!("ac-retry-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("tried-once");
        let m2 = marker.clone();
        // fails the first time (creates the marker), succeeds the second time
        let step = Step {
            key: "flaky",
            label: "Flaky step".into(),
            make: Box::new(move || {
                let mut c = if cfg!(windows) { Command::new("powershell") } else { Command::new("sh") };
                let p = m2.to_string_lossy().to_string();
                if cfg!(windows) {
                    c.args(["-NoProfile", "-Command", &format!("if (Test-Path '{p}') {{ exit 0 }} else {{ Set-Content -Path '{p}' -Value first; exit 1 }}")]);
                } else {
                    c.args(["-c", &format!("if [ -f '{p}' ]; then exit 0; else echo first > '{p}'; exit 1; fi")]);
                }
                c
            }),
            tries: 3,
            idle: None,
            always: false,
            before: None,
        };
        let (tx, rx) = channel();
        let child = Arc::new(Mutex::new(None));
        let cancel = Arc::new(Mutex::new(false));
        run_step(&tx, &child, &cancel, &step, &dir.join("download.pid")).expect("second try should pass");
        assert!(rx.try_iter().any(|m| matches!(m, TaskMsg::Log(l) if l.contains("trying again"))));
        mark_done(&dir, "flaky");
        assert_eq!(load_done(&dir), vec!["flaky".to_string()]);
        assert!(!dir.join("download.pid").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_silent_helper_is_stopped_by_the_watchdog() {
        let (tx, _rx) = channel();
        let child = Arc::new(Mutex::new(None));
        let mut c = if cfg!(windows) { Command::new("powershell") } else { Command::new("sh") };
        if cfg!(windows) {
            c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"]);
        } else {
            c.args(["-c", "sleep 60"]);
        }
        let t = Instant::now();
        let r = run_cmd(&tx, &child, c, Some(Duration::from_secs(3)), None);
        assert!(matches!(r, Err(RunErr { stalled: true, .. })));
        assert!(t.elapsed() < Duration::from_secs(30));
    }
}
