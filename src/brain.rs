//! AI Brain: checks this PC, recommends free offline image-to-3D agents,
//! downloads and installs them (git + a private Python environment + model
//! weights from Hugging Face), and runs them on the reference pictures.
//!
//! Each agent lives in its own folder:  <brain dir>/<id>/{src, venv, run_actioncraft.py, installed.json}

use std::io::{BufRead, BufReader};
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

pub enum TaskMsg {
    Log(String),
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
    pub step: (usize, usize, String),
    pub started: std::time::Instant,
}

impl Task {
    pub fn cancel(&self) {
        *self.cancel.lock().unwrap() = true;
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

/// Run a program, streaming its output lines; returns the RESULT path if printed.
fn run_streaming(tx: &Sender<TaskMsg>, child_slot: &Arc<Mutex<Option<Child>>>, mut cmd: Command) -> Result<Option<PathBuf>, String> {
    tx.send(TaskMsg::Log(format!("> {:?}", cmd))).ok();
    quiet(&mut cmd).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    cmd.env("PYTHONUNBUFFERED", "1").env("PYTHONIOENCODING", "utf-8");
    let mut child = cmd.spawn().map_err(|e| format!("could not start: {e}"))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    *child_slot.lock().unwrap() = Some(child);
    let tx2 = tx.clone();
    let err_thread = std::thread::spawn(move || {
        let mut tail = Vec::new();
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            tail.push(line.clone());
            if tail.len() > 8 {
                tail.remove(0);
            }
            tx2.send(TaskMsg::Log(line)).ok();
        }
        tail
    });
    let mut result = None;
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        if let Some(p) = line.strip_prefix("RESULT ") {
            result = Some(PathBuf::from(p.trim()));
        }
        tx.send(TaskMsg::Log(line)).ok();
    }
    let tail = err_thread.join().unwrap_or_default();
    let status = child_slot.lock().unwrap().take().map(|mut c| c.wait());
    match status {
        Some(Ok(s)) if s.success() => Ok(result),
        Some(Ok(s)) => Err(format!("stopped with {s}. {}", tail.last().cloned().unwrap_or_default())),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("cancelled".into()),
    }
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
    Task { agent, kind, rx, child, cancel, log: Vec::new(), step: (0, 0, String::new()), started: std::time::Instant::now() }
}

/// Download and install an agent: source code, private Python environment, PyTorch, requirements, weights.
pub fn start_install(spec: &'static AgentSpec, sys: &SystemInfo, brain_dir: &Path, hf_token: Option<String>) -> Task {
    let dir = brain_dir.join(spec.id);
    let python = sys.python.clone();
    let cuda = sys.vram_gb.is_some();
    spawn_task(spec.id, "install", move |tx, child, cancel| {
        let (py, _) = python.ok_or("Python 3.10 or 3.11 is needed. Install it from python.org, then press Check again.")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let src = dir.join("src");
        let vpy = venv_python(&dir);
        let mut steps: Vec<(String, Command)> = Vec::new();
        if !src.join(".git").exists() {
            let mut c = Command::new("git");
            c.args(["clone", "--depth", "1", spec.git]).arg(&src);
            steps.push(("Downloading the agent's code".into(), c));
        }
        if !vpy.exists() {
            let mut c = Command::new(&py[0]);
            c.args(&py[1..]).args(["-m", "venv"]).arg(dir.join("venv"));
            steps.push(("Making a private Python environment".into(), c));
        }
        let pip = |args: &[&str]| {
            let mut c = Command::new(&vpy);
            c.args(["-m", "pip", "install", "--disable-pip-version-check"]).args(args);
            c
        };
        steps.push(("Updating the installer".into(), pip(&["--upgrade", "pip", "wheel", "setuptools"])));
        let torch = if cuda {
            pip(&["torch", "torchvision", "--index-url", "https://download.pytorch.org/whl/cu124"])
        } else {
            pip(&["torch", "torchvision"])
        };
        if spec.needs_torch {
            steps.push((format!("Downloading PyTorch ({})", if cuda { "graphics card" } else { "processor only" }), torch));
        }
        if spec.platform == Platform::LinuxOnly {
            let mut c = Command::new("bash");
            c.arg(src.join("setup.sh")).args(["--basic", "--xformers", "--spconv", "--mipgaussian", "--kaolin", "--nvdiffrast"]).current_dir(&src);
            c.env("PATH", format!("{}:{}", vpy.parent().unwrap().display(), std::env::var("PATH").unwrap_or_default()));
            steps.push(("Running the agent's own setup".into(), c));
        } else {
            let mut c = Command::new(&vpy);
            c.args(["-c", "import os, subprocess, sys
if os.path.exists('requirements.txt'): subprocess.check_call([sys.executable, '-m', 'pip', 'install', '-r', 'requirements.txt'])
else: print('no requirements.txt')"]).current_dir(&src);
            steps.push(("Installing the agent's parts".into(), c));
        }
        let mut extra: Vec<String> = spec.pip_extra.iter().map(|s| s.replace("{src}", &src.to_string_lossy())).collect();
        extra.push("huggingface_hub".into());
        let refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();
        let mut c = pip(&refs);
        c.current_dir(&src);
        steps.push(("Installing extras".into(), c));
        let mut c = Command::new(&vpy);
        c.args(["-c", spec.prefetch]);
        if let Some(t) = &hf_token {
            c.env("HF_TOKEN", t);
        }
        steps.push((format!("Downloading the AI model (about {:.0} GB)", spec.download_gb), c));

        let n = steps.len();
        for (i, (label, cmd)) in steps.into_iter().enumerate() {
            if *cancel.lock().unwrap() {
                return Err("cancelled".into());
            }
            tx.send(TaskMsg::Step(i + 1, n, label.clone())).ok();
            run_streaming(tx, child, cmd).map_err(|e| format!("{label}: {e}"))?;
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
