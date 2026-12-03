//! Hybrid-laptop-safe graphics card detection. On Optimus / hybrid laptops the window is often drawn
//! by the built-in (Intel / AMD) graphics while the NVIDIA card sleeps, so asking only "what draws my
//! window" misses the NVIDIA card. ActionCraft asks several places and reports every answer:
//!  1. `nvidia-smi` (the NVIDIA driver's own NVML tool; also looked up in its default install folders),
//!  2. every display adapter the system knows (Windows: Win32_VideoController / DXGI adapters; Linux:
//!     lspci; macOS: system_profiler), and Vulkan devices (`vulkaninfo`) when available,
//!  3. what draws this window (the OpenGL renderer, the desktop app's equivalent of WebGL's
//!     UNMASKED_RENDERER),
//!  4. PyTorch CUDA in each installed AI agent, and Blender Cycles' GPU devices (asked through Blender).

use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub source: String,
    pub found: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct NvidiaGpu {
    pub name: String,
    pub vram_mib: u32,
    pub driver: String,
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn run(prog: &str, args: &[&str]) -> Option<String> {
    let out = quiet(Command::new(prog).args(args)).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// nvidia-smi from PATH or its usual install folders.
fn nvidia_smi_paths() -> Vec<String> {
    let mut v = vec!["nvidia-smi".to_string()];
    #[cfg(windows)]
    {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        v.push(format!("{win}\\System32\\nvidia-smi.exe"));
        v.push("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvidia-smi.exe".into());
    }
    #[cfg(target_os = "linux")]
    {
        v.push("/usr/bin/nvidia-smi".into());
        v.push("/usr/lib/wsl/lib/nvidia-smi".into());
    }
    v
}

/// The NVIDIA card(s) as reported by the driver (works even when the screen runs on the other GPU).
pub fn nvidia() -> Vec<NvidiaGpu> {
    for exe in nvidia_smi_paths() {
        if let Some(out) = run(&exe, &["--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"]) {
            let gpus: Vec<NvidiaGpu> = out
                .lines()
                .filter_map(|l| {
                    let f: Vec<&str> = l.split(',').map(|s| s.trim()).collect();
                    (f.len() >= 3).then(|| NvidiaGpu { name: f[0].to_string(), vram_mib: f[1].parse().unwrap_or(0), driver: f[2].to_string() })
                })
                .collect();
            if !gpus.is_empty() {
                return gpus;
            }
        }
    }
    Vec::new()
}

/// Every display adapter the operating system lists (integrated and discrete).
fn adapters() -> Probe {
    #[cfg(windows)]
    {
        let ps = "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) | driver $($_.DriverVersion) | $($_.AdapterCompatibility)\" }";
        let out = run("powershell", &["-NoProfile", "-NonInteractive", "-Command", ps]).unwrap_or_default();
        let found = out.to_lowercase().contains("nvidia");
        return Probe { source: "Windows display adapters (DXGI / WMI)".into(), found, detail: if out.is_empty() { "none listed".into() } else { out.lines().collect::<Vec<_>>().join("; ") } };
    }
    #[cfg(target_os = "macos")]
    {
        let out = run("system_profiler", &["SPDisplaysDataType"]).unwrap_or_default();
        let names: Vec<String> = out.lines().filter(|l| l.contains("Chipset Model") || l.contains("VRAM")).map(|l| l.trim().to_string()).collect();
        return Probe { source: "macOS displays (system_profiler)".into(), found: out.contains("NVIDIA"), detail: names.join("; ") };
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let out = run("lspci", &[]).unwrap_or_default();
        let gpus: Vec<&str> = out.lines().filter(|l| l.contains("VGA") || l.contains("3D controller") || l.contains("Display controller")).collect();
        Probe { source: "PCI display adapters (lspci)".into(), found: out.contains("NVIDIA"), detail: if gpus.is_empty() { "none listed".into() } else { gpus.join("; ") } }
    }
}

fn vulkan() -> Probe {
    match run("vulkaninfo", &["--summary"]) {
        Some(out) => {
            let devs: Vec<String> = out.lines().filter(|l| l.contains("deviceName")).map(|l| l.split('=').nth(1).unwrap_or("").trim().to_string()).collect();
            Probe { source: "Vulkan devices (vulkaninfo)".into(), found: devs.iter().any(|d| d.contains("NVIDIA")), detail: devs.join("; ") }
        }
        None => Probe { source: "Vulkan devices (vulkaninfo)".into(), found: false, detail: "vulkaninfo not installed (optional)".into() },
    }
}

/// PyTorch CUDA as seen by each installed AI agent's own Python.
fn torch(brain_dir: &std::path::Path) -> Vec<Probe> {
    let mut out = Vec::new();
    let code = "import json\ntry:\n import torch\n c=torch.cuda.is_available()\n print(json.dumps({'cuda':c,'name':torch.cuda.get_device_name(0) if c else '','torch':torch.__version__,'cuda_ver':torch.version.cuda}))\nexcept Exception as e:\n print(json.dumps({'error':str(e)}))";
    for a in crate::brain::AGENTS {
        let dir = brain_dir.join(a.id);
        if !crate::brain::is_installed(brain_dir, a.id) {
            continue;
        }
        let py: PathBuf = crate::brain::venv_python(&dir);
        if !py.exists() {
            continue;
        }
        let res = run(&py.to_string_lossy(), &["-c", code]).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(res.lines().last().unwrap_or("{}")).unwrap_or_default();
        let found = v["cuda"].as_bool().unwrap_or(false);
        let detail = if let Some(e) = v["error"].as_str() {
            format!("PyTorch not usable: {e}")
        } else if found {
            format!("CUDA {} · {} (torch {})", v["cuda_ver"].as_str().unwrap_or("?"), v["name"].as_str().unwrap_or(""), v["torch"].as_str().unwrap_or("?"))
        } else {
            format!("no CUDA (torch {}, processor only)", v["torch"].as_str().unwrap_or("?"))
        };
        out.push(Probe { source: format!("PyTorch CUDA in {}", a.name), found, detail });
    }
    if out.is_empty() {
        out.push(Probe { source: "PyTorch CUDA".into(), found: false, detail: "no AI agent installed yet (checked again after installing one)".into() });
    }
    out
}

/// All probes that run outside the window (slow ones: call from a background thread).
pub fn run_probes(brain_dir: &std::path::Path) -> Vec<Probe> {
    let gpus = nvidia();
    let mut v = vec![Probe {
        source: "NVIDIA driver (nvidia-smi / NVML)".into(),
        found: !gpus.is_empty(),
        detail: if gpus.is_empty() {
            "not found (no NVIDIA card, or its driver isn't installed)".into()
        } else {
            gpus.iter().map(|g| format!("{} · {:.1} GB · driver {}", g.name, g.vram_mib as f32 / 1024.0, g.driver)).collect::<Vec<_>>().join("; ")
        },
    }];
    v.push(adapters());
    v.push(vulkan());
    v.extend(torch(brain_dir));
    v
}

/// Plain-text report for "Copy GPU Diagnostics".
pub fn diagnostics_text(probes: &[Probe], gl_renderer: &str, cycles: &str) -> String {
    let mut s = format!("ActionCraft {} GPU diagnostics ({} {})\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    s += &format!("- Window renderer (OpenGL): {gl_renderer}\n");
    for p in probes {
        s += &format!("- {}: {} — {}\n", p.source, if p.found { "NVIDIA found" } else { "no NVIDIA" }, p.detail);
    }
    s += &format!("- Blender Cycles devices: {cycles}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_run_and_report() {
        let probes = run_probes(std::path::Path::new("Z:/no/agents/here"));
        assert!(probes.len() >= 4);
        let text = diagnostics_text(&probes, "test renderer", "n/a");
        assert!(text.contains("NVIDIA driver") && text.contains("Window renderer"));
        // on this development laptop the hybrid NVIDIA card is found through the driver probe
        if let Some(g) = nvidia().first() {
            assert!(!g.name.is_empty() && g.vram_mib > 0 && !g.driver.is_empty());
            println!("{text}");
        }
    }
}

/// What the GPU diagnostics panel shows.
#[derive(Default)]
pub struct GpuState {
    pub probes: Option<Vec<Probe>>,
    pub rx: Option<std::sync::mpsc::Receiver<Vec<Probe>>>,
    /// The OpenGL renderer drawing this window.
    pub gl_renderer: String,
    /// Blender Cycles' GPU devices (asked through Blender).
    pub cycles: Option<String>,
    pub asked_blender: bool,
}

impl crate::app::App {
    /// Start (or restart) the background GPU probes and ask Blender for its Cycles devices.
    pub fn start_gpu_probes(&mut self) {
        let dir = self.brain_dir();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run_probes(&dir));
        });
        self.gpu.rx = Some(rx);
        self.gpu.probes = None;
        self.gpu.asked_blender = false;
        self.gpu.cycles = None;
    }

    /// GPU diagnostics: every probe's answer, Copy GPU Diagnostics, and hybrid-laptop advice.
    pub fn gpu_panel(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui::{self, Color32, RichText};
        if let Some(rx) = &self.gpu.rx {
            if let Ok(p) = rx.try_recv() {
                self.gpu.probes = Some(p);
                self.gpu.rx = None;
            }
        }
        if self.gpu.probes.is_none() && self.gpu.rx.is_none() {
            self.start_gpu_probes();
        }
        if !self.gpu.asked_blender && self.blender_ready() {
            self.gpu.asked_blender = true;
            if let Some(b) = self.bridge.as_mut() {
                b.submit(crate::blender::Job { op: "gpu".into(), input: None, output: None, params: serde_json::json!({}) }, "gpu");
            }
        }
        egui::CollapsingHeader::new("🖥 GPU diagnostics (hybrid / Optimus laptops)").default_open(false).show(ui, |ui| {
            ui.label(RichText::new(format!("This window is drawn by: {}", if self.gpu.gl_renderer.is_empty() { "…" } else { &self.gpu.gl_renderer })).size(12.0));
            match &self.gpu.probes {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking the graphics cards…");
                    });
                }
                Some(probes) => {
                    for p in probes {
                        let (icon, col) = if p.found { ("✔", Color32::from_rgb(110, 200, 120)) } else { ("·", Color32::from_gray(150)) };
                        ui.label(RichText::new(format!("{icon} {}: {}", p.source, p.detail)).size(11.5).color(col));
                    }
                }
            }
            let cycles = self.gpu.cycles.clone().unwrap_or_else(|| if self.blender_ready() { "asking Blender…".into() } else { "needs Blender".into() });
            ui.label(RichText::new(format!("Blender Cycles: {cycles}")).size(11.5).color(Color32::from_gray(170)));
            ui.horizontal(|ui| {
                if ui.button("📋 Copy GPU Diagnostics").clicked() {
                    let text = diagnostics_text(self.gpu.probes.as_deref().unwrap_or(&[]), &self.gpu.gl_renderer, &cycles);
                    ui.ctx().copy_text(text);
                    self.good("GPU diagnostics copied to the clipboard");
                }
                if ui.button("🔄 Check again").clicked() {
                    self.start_gpu_probes();
                }
            });
            let nvidia_found = self.gpu.probes.as_ref().map(|p| p.iter().any(|x| x.found)).unwrap_or(false);
            let window_on_nvidia = self.gpu.gl_renderer.to_lowercase().contains("nvidia");
            if nvidia_found && !window_on_nvidia {
                ui.label(RichText::new("Your NVIDIA card is there (the AI agents will use it), but this window is drawn by the built-in graphics. That's normal on hybrid laptops.").size(11.5).color(Color32::from_rgb(150, 200, 255)));
            }
            ui.label(
                RichText::new("Windows: to run ActionCraft itself on the NVIDIA card, open Settings › System › Display › Graphics, add ActionCraft, choose Options › High performance (NVIDIA), and restart ActionCraft. In the NVIDIA Control Panel you can also set Manage 3D settings › Program settings › ActionCraft › High-performance NVIDIA processor.")
                    .size(11.0)
                    .color(Color32::from_gray(150)),
            );
        });
    }
}
