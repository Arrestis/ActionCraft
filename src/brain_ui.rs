//! The AI Brain window: PC check, recommended offline agents, one-click
//! download/install/remove, progress log, and running an agent on the pictures.

use crate::app::*;
use crate::brain::{self, FitLevel, TaskMsg, AGENTS};
use crate::ui::section;
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;

impl App {
    pub fn brain_dir(&self) -> PathBuf {
        self.config.brain_dir.as_ref().map(PathBuf::from).unwrap_or_else(brain::default_brain_dir)
    }

    fn hf_token(&self) -> Option<String> {
        let t = self.config.hf_token.trim();
        (!t.is_empty()).then(|| t.to_string())
    }

    pub fn recheck_system(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(brain::detect_system());
        });
        self.sys_rx = Some(rx);
    }

    pub fn poll_brain(&mut self) {
        if let Some(rx) = &self.sys_rx {
            if let Ok(sys) = rx.try_recv() {
                self.vram = sys.gpu.clone();
                if self.config.brain_agent.is_none() {
                    self.brain_agent = brain::recommend(&sys).id;
                }
                self.sys = Some(sys);
                self.sys_rx = None;
                if self.brain_task.is_none() {
                    let names: Vec<&str> = brain::unfinished_installs(&self.brain_dir()).iter().map(|a| a.name).collect();
                    if !names.is_empty() {
                        self.info(format!("AI Brain: the download of {} didn't finish. Open AI Brain and press Resume to carry on where it stopped.", names.join(", ")));
                    }
                }
            }
        }
        let mut finished = None;
        if let Some(task) = self.brain_task.as_mut() {
            while let Ok(msg) = task.rx.try_recv() {
                match msg {
                    TaskMsg::Log(l) => {
                        task.log.push(l);
                        if task.log.len() > 400 {
                            task.log.remove(0);
                        }
                    }
                    TaskMsg::Progress(p) => task.progress = p,
                    TaskMsg::Step(i, n, s) => task.step = (i, n, s),
                    TaskMsg::Done(r) => finished = Some((task.agent, task.kind, r)),
                }
            }
        }
        if let Some((agent, kind, r)) = finished {
            let name = brain::agent(agent).map(|a| a.name).unwrap_or(agent);
            self.brain_task = None;
            match (kind, r) {
                ("install", Ok(_)) => self.good(format!("AI Brain: {name} is installed. Pick it and press 'Make 3D model from pictures'.")),
                ("install", Err(e)) => {
                    self.brain_open = true;
                    self.warn(format!("AI Brain ({name}) download paused: {e}"));
                }
                ("setup", Ok(_)) => {
                    self.good(format!("AI Brain: {agent} installed. Checking the PC again…"));
                    self.recheck_system();
                }
                ("run", Ok(Some(path))) if brain::agent(agent).map(|a| a.purpose == brain::Purpose::Anatomy).unwrap_or(false) => {
                    self.anatomy_ai_result(agent, &path);
                }
                ("run", Ok(Some(path))) => {
                    self.good(format!("{name} made a model. Cleaning it up and scaling to 140 mm…"));
                    self.import_path(&path);
                }
                (_, Ok(_)) => {}
                (_, Err(e)) => self.warn(format!("AI Brain ({name}): {e}")),
            }
        }
    }

    /// The "Make 3D model from pictures" button.
    pub fn make_from_pictures(&mut self) {
        let Some(spec) = brain::agent(self.brain_agent) else { return };
        if !brain::is_installed(&self.brain_dir(), spec.id) {
            self.brain_open = true;
            self.warn(format!("{} isn't downloaded yet. Install it in the AI Brain window first.", spec.name));
            return;
        }
        if self.brain_task.is_some() {
            self.warn("The AI Brain is already busy. Wait for it to finish, or cancel it.");
            return;
        }
        let p = |i: usize| self.photos[i].as_ref().map(|p| p.path.clone());
        let views = [p(0).or_else(|| p(3)), if spec.multiview { p(1) } else { None }, if spec.multiview { p(2) } else { None }];
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let out = self.brain_dir().join("outputs").join(format!("{}-{stamp}", spec.id));
        let mem = self.config.brain_memory.resolve(spec, self.sys.as_ref().and_then(|s| s.vram_gb));
        self.brain_task = Some(brain::start_run(spec, &self.brain_dir(), views, out, self.hf_token(), mem));
        self.info(format!("{} is making a 3D model from your pictures (this can take a few minutes)…", spec.name));
    }

    pub fn brain_window(&mut self, ctx: &egui::Context) {
        if !self.brain_open {
            return;
        }
        let mut open = true;
        egui::Window::new("💡 AI Brain: free offline model makers")
            .open(&mut open)
            .default_size([640.0, 640.0])
            .min_width(560.0)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.brain_contents(ui));
            });
        if !open {
            self.brain_open = false;
        }
    }

    fn brain_contents(&mut self, ui: &mut egui::Ui) {
        ui.label("The AI Brain downloads free AI models that turn your pictures into 3D models, right on this computer. No account or internet is needed once they're installed.");
        section(ui, "This computer");
        let dir = self.brain_dir();
        let busy = self.brain_task.is_some();
        match self.sys.clone() {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking this PC…");
                });
            }
            Some(sys) => {
                egui::Grid::new("sys").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                    ui.label("Graphics card");
                    match (&sys.gpu, sys.vram_gb) {
                        (Some(g), Some(v)) => ui.label(RichText::new(format!("{} ({v:.0} GB)", g.split(',').next().unwrap_or(g))).color(OK)),
                        _ => ui.label(RichText::new("No NVIDIA card found: only processor-friendly agents will work, slowly").color(WARN)),
                    };
                    ui.label("");
                    ui.end_row();
                    ui.label("Memory (RAM)");
                    ui.label(sys.ram_gb.map(|r| format!("{r:.0} GB")).unwrap_or_else(|| "unknown".into()));
                    ui.label("");
                    ui.end_row();
                    ui.label("Python");
                    match &sys.python {
                        Some((_, v)) => {
                            let good = v.contains("3.10") || v.contains("3.11");
                            ui.label(RichText::new(if good { v.clone() } else { format!("{v} (3.10 or 3.11 works best)") }).color(if good { OK } else { WARN }));
                        }
                        None => {
                            ui.label(RichText::new("Not found (needed)").color(BAD));
                        }
                    }
                    if cfg!(windows) && sys.python.as_ref().map(|p| !(p.1.contains("3.10") || p.1.contains("3.11"))).unwrap_or(true) {
                        if ui.add_enabled(!busy, egui::Button::new("Install Python 3.11")).clicked() {
                            self.brain_task = Some(brain::start_setup("Python 3.11", "winget", &["install", "-e", "--id", "Python.Python.3.11", "--accept-package-agreements", "--accept-source-agreements"]));
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                    ui.label("Git");
                    match &sys.git {
                        Some(v) => {
                            ui.label(RichText::new(v).color(OK));
                            ui.label("");
                        }
                        None => {
                            ui.label(RichText::new("Not found (needed)").color(BAD));
                            if cfg!(windows) && ui.add_enabled(!busy, egui::Button::new("Install Git")).clicked() {
                                self.brain_task = Some(brain::start_setup("Git", "winget", &["install", "-e", "--id", "Git.Git", "--accept-package-agreements", "--accept-source-agreements"]));
                            }
                        }
                    }
                    ui.end_row();
                    ui.label("Agents folder");
                    ui.label(RichText::new(dir.display().to_string()).size(12.0));
                    ui.horizontal(|ui| {
                        if ui.small_button("Change…").clicked() {
                            if let Some(d) = rfd::FileDialog::new().set_title("Where should AI agents be stored? (needs lots of space)").pick_folder() {
                                self.config.brain_dir = Some(d.to_string_lossy().to_string());
                                self.config.save();
                            }
                        }
                        if ui.small_button("Check again").clicked() {
                            self.recheck_system();
                        }
                    });
                    ui.end_row();
                });
                let rec = brain::recommend(&sys);
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Best match for this PC: {}", rec.name)).strong().color(ACCENT));
            }
        }

        // where the AI keeps the model while it works: graphics card, shared with RAM, several cards, or RAM only
        section(ui, "Graphics memory and RAM");
        let before = self.config.brain_memory;
        egui::ComboBox::from_id_salt("brain_memory").width(ui.available_width() - 8.0).selected_text(self.config.brain_memory.label()).show_ui(ui, |ui| {
            for m in brain::MemoryMode::ALL {
                ui.selectable_value(&mut self.config.brain_memory, m, m.label());
            }
        });
        if before != self.config.brain_memory {
            self.config.save();
        }
        ui.label(
            RichText::new(
                "Sharing lets a model bigger than your graphics card run: the parts it isn't using wait in RAM and move to the card when needed. \
                 It's slower but works. Auto uses the card alone when the model fits, shares with RAM when it doesn't, and tries again sharing if the card runs out of memory. \
                 Models are always made at full quality (no simplifying). On Windows, the NVIDIA driver can also spill into RAM by itself: NVIDIA Control Panel › Manage 3D settings › CUDA - Sysmem Fallback Policy › Prefer Sysmem Fallback.",
            )
            .size(11.5)
            .color(Color32::from_gray(160)),
        );
        if let Some(r) = self.sys.as_ref().and_then(|s| s.ram_gb) {
            let v = self.sys.as_ref().and_then(|s| s.vram_gb).unwrap_or(0.0);
            ui.label(RichText::new(format!("Room for models when sharing: about {:.0} GB ({v:.0} GB graphics card + half of {r:.0} GB RAM).", v + r * 0.5)).size(11.5).color(Color32::from_gray(180)));
        }

        let sys = self.sys.clone().unwrap_or_default();
        let ready_tools = sys.python.is_some() && sys.git.is_some();
        let rec_id = self.sys.as_ref().map(|s| brain::recommend(s).id);
        for (gi, spec) in AGENTS.iter().enumerate() {
            let anatomy = spec.purpose == brain::Purpose::Anatomy;
            if gi == 0 {
                section(ui, "Model makers: pictures → 3D");
            }
            if anatomy && AGENTS[gi - 1].purpose != brain::Purpose::Anatomy {
                section(ui, "Anatomy scanners: find joints on the 3D model");
                ui.label(RichText::new("Used by 'Scan Anatomy & Suggest Joints' in the Cut and Add Joints steps. Without them, ActionCraft still scans with its built-in and Blender cross-section scanners.").size(12.5));
            }
            let installed = brain::is_installed(&dir, spec.id);
            let unfinished = !installed && brain::has_unfinished_install(&dir, spec.id) && self.brain_task.as_ref().map(|t| t.agent != spec.id).unwrap_or(true);
            let fit = brain::fit(spec, &sys);
            let (badge, col) = match fit {
                FitLevel::Great => ("Runs well here", OK),
                FitLevel::Ok => ("Should run here", OK),
                FitLevel::Shared if self.config.brain_memory == brain::MemoryMode::GpuOnly => ("Too big for the graphics card alone: choose sharing with RAM", BAD),
                FitLevel::Shared => ("Runs by sharing graphics card + RAM (slower)", WARN),
                FitLevel::SlowCpu => ("Runs slowly (no graphics card)", WARN),
                FitLevel::TooBig => ("Needs a bigger graphics card", BAD),
                FitLevel::WrongOs => ("Linux only", BAD),
            };
            let chosen = !anatomy && self.brain_agent == spec.id;
            let frame = egui::Frame::group(ui.style()).fill(if chosen { Color32::from_rgb(52, 44, 34) } else { Color32::from_rgb(36, 38, 46) }).corner_radius(8.0);
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if anatomy {
                        ui.label(RichText::new(spec.name).strong().size(15.0));
                    } else if ui.radio(chosen, RichText::new(spec.name).strong().size(15.0)).clicked() {
                        self.brain_agent = spec.id;
                        self.config.brain_agent = Some(spec.id.to_string());
                        self.config.save();
                    }
                    if Some(spec.id) == rec_id {
                        ui.label(RichText::new("★ Recommended").color(ACCENT));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if installed {
                            ui.label(RichText::new("✔ Installed").color(OK));
                        } else if unfinished {
                            ui.label(RichText::new("⏸ Download unfinished").color(WARN));
                        }
                        ui.label(RichText::new(badge).color(col));
                    });
                });
                ui.label(spec.blurb);
                if !spec.links.is_empty() {
                    ui.label(RichText::new(spec.links).size(11.5).color(Color32::from_rgb(140, 190, 255)));
                }
                ui.label(
                    RichText::new(format!(
                        "{} · needs {:.0} GB graphics memory · download ≈ {:.0} GB{}{}",
                        spec.license,
                        spec.min_vram_gb,
                        spec.download_gb,
                        if spec.multiview { " · uses Front + Side + Back" } else { "" },
                        if spec.gated { " · needs a Hugging Face login" } else { "" }
                    ))
                    .size(11.5)
                    .color(Color32::from_gray(160)),
                );
                ui.horizontal(|ui| {
                    let can = !busy && ready_tools && fit != FitLevel::WrongOs;
                    let label = if installed {
                        "↻ Repair / update"
                    } else if unfinished {
                        "⟳ Resume download"
                    } else {
                        "⬇ Download & install"
                    };
                    let r = ui.add_enabled(can, egui::Button::new(label));
                    let r = if !ready_tools {
                        r.on_disabled_hover_text("Install Python and Git first (buttons above)")
                    } else if unfinished {
                        r.on_hover_text("Carries on where the download stopped: finished steps are skipped and part-downloaded files are kept.")
                    } else {
                        r
                    };
                    if r.clicked() {
                        self.brain_agent = spec.id;
                        self.config.brain_agent = Some(spec.id.to_string());
                        self.config.save();
                        self.brain_task = Some(brain::start_install(spec, &sys, &dir, self.hf_token(), installed));
                        self.info(format!("AI Brain: {} {}…", if unfinished { "resuming the download of" } else { "downloading" }, spec.name));
                    }
                    if installed || unfinished {
                        let size = brain::folder_size_gb(&dir.join(spec.id));
                        if ui.add_enabled(!busy, egui::Button::new(format!("🗑 Remove ({size:.1} GB)"))).clicked() {
                            match std::fs::remove_dir_all(dir.join(spec.id)) {
                                Ok(()) => self.good(format!("{} removed", spec.name)),
                                Err(e) => self.warn(format!("Could not remove {}: {e}", spec.name)),
                            }
                        }
                    }
                });
            });
            ui.add_space(4.0);
        }
        if AGENTS.iter().any(|a| a.gated) {
            ui.horizontal(|ui| {
                ui.label("Hugging Face token (only for agents that need a login)");
                if ui.add(egui::TextEdit::singleline(&mut self.config.hf_token).password(true).desired_width(180.0)).lost_focus() {
                    self.config.save();
                }
            });
        }

        if let Some(task) = &self.brain_task {
            section(ui, "Working");
            let (i, n, step) = &task.step;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(if *n > 0 { format!("Step {i} of {n}: {step}") } else { "Starting…".into() }).strong());
                ui.label(RichText::new(format!("{:.0} s", task.started.elapsed().as_secs_f32())).color(Color32::from_gray(150)));
            });
            if *n > 0 {
                ui.add(egui::ProgressBar::new((*i as f32 - 0.5).max(0.0) / *n as f32).desired_width(ui.available_width()));
            }
            if !task.progress.is_empty() {
                ui.label(RichText::new(&task.progress).monospace().size(11.5).color(Color32::from_rgb(255, 205, 120)));
            }
            if task.kind == "install" {
                ui.label(
                    RichText::new("Safe to cancel or close ActionCraft: the download carries on from where it stopped next time (press Resume). Drops in the connection are retried by themselves.")
                        .size(11.0)
                        .color(Color32::from_gray(150)),
                );
            }
            egui::ScrollArea::vertical().id_salt("brainlog").max_height(160.0).stick_to_bottom(true).show(ui, |ui| {
                for l in task.log.iter().rev().take(200).rev() {
                    ui.label(RichText::new(l).monospace().size(11.0).color(Color32::from_gray(185)));
                }
            });
            if ui.button("✖ Cancel").clicked() {
                task.cancel();
            }
        }
    }
}
