//! ActionCraft application state and the actions behind the buttons.
//! The window layout lives in ui.rs and the five workflow tabs in tabs.rs.

use crate::blender::{self, Bridge, Job, JobResult};
use crate::mesh::{self, *};
use crate::render::{self, Camera, Shading, Xf};
use crate::settings::*;
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Blue highlight (headings, the active step, selected tools and buttons): a brighter shade of the
/// icon's deep-blue background (icon::ICON_BG), so it reads on the dark window.
pub const ACCENT: Color32 = Color32::from_rgb(82, 142, 240);
pub const OK: Color32 = Color32::from_rgb(110, 210, 120);
pub const WARN: Color32 = Color32::from_rgb(240, 190, 80);
pub const BAD: Color32 = Color32::from_rgb(235, 90, 80);

#[derive(Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: String,
    pub version: u32,
    pub material: Material,
    pub resin: PrintSettings,
    pub filament: PrintSettings,
    pub tough_flex_blend: bool,
    pub joints: HashMap<String, JointKind>,
    pub model: Model,
    /// Custom joint templates this project uses (manifests only; the meshes stay in the library).
    #[serde(default)]
    pub templates: Vec<crate::templates::TemplateManifest>,
    /// Template picked for 'Build … here'.
    #[serde(default)]
    pub joint_template: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Pics,
    /// Step 2: review and approve the auto-detected cut points on Front & Side snapshots.
    Checkpoints,
    Sculpt,
    Cut,
    Joints,
    /// Step 5, second page: Check Clearances
    Check,
    /// Step 5: Test & Export
    Test,
    /// Step 2: split the figure into core, arms and legs.
    Split,
    /// Step 3: choose the part to work on (big part cards).
    Limbs,
    /// Step 4: work on the chosen part (cut into segments, add joints), then Complete.
    Work,
    /// Step 5: combine the parts, clearance / movement / stance tests.
    Combine,
    /// Step 6: export the parts and the model.
    Export,
}
// The five guided steps and their pages are in steps_ui::STEPS.

#[derive(Clone, PartialEq)]
pub enum BlenderState {
    NotFound,
    Starting,
    Connected(String),
    Failed(String),
}

pub struct Photo {
    pub tex: egui::TextureHandle,
    pub path: PathBuf,
}

pub struct CutPreset {
    pub name: &'static str,
    pub y: f32,
    pub x: f32,
    pub normal: V3,
    pub paired: bool,
}

/// Anatomical cut planes for a 140 mm figure, following the da Vinci Engine heights (scaled to the
/// model's height). The legacy "Waist / Torso" flat cut is gone: torso splits are explicit
/// Diaphragm / Ab Crunch (64%) or Pelvic / Beltline (59%) choices in the da Vinci Anatomy Guide, and
/// the shoulder preset is a vertical / angled axillary-to-acromion arm-socket plane.
pub const CUT_PRESETS: [CutPreset; 12] = [
    CutPreset { name: "Neck", y: 121.5, x: 0.0, normal: [0.0, 1.0, 0.0], paired: false },
    CutPreset { name: "Shoulders (arm socket)", y: 114.8, x: 17.0, normal: [0.985, -0.18, 0.0], paired: true },
    CutPreset { name: "Biceps", y: 96.0, x: 21.0, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Diaphragm / Ab Crunch", y: 89.6, x: 0.0, normal: [0.0, -1.0, 0.0], paired: false },
    CutPreset { name: "Elbows", y: 88.2, x: 22.0, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Wrists", y: 67.2, x: 23.0, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Pelvis / Beltline", y: 82.6, x: 0.0, normal: [0.0, -1.0, 0.0], paired: false },
    CutPreset { name: "Hip balls", y: 71.4, x: 6.5, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Upper Thighs", y: 58.0, x: 6.3, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Knees", y: 39.2, x: 6.0, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Ankles / Rockers", y: 8.05, x: 6.0, normal: [0.0, -1.0, 0.0], paired: true },
    CutPreset { name: "Custom", y: 70.0, x: 0.0, normal: [0.0, 1.0, 0.0], paired: false },
];

pub struct Shot {
    pub path: PathBuf,
    pub frames: u32,
    pub requested: bool,
    pub started: Instant,
}

pub struct App {
    pub model: Option<Model>,
    pub history: History,
    pub cam: Camera,
    pub shading: Shading,
    pub explode: f32,
    pub tab: Tab,
    pub selected: Option<usize>,
    pub material: Material,
    pub resin: PrintSettings,
    pub filament: PrintSettings,
    pub tough_flex_blend: bool,
    pub config: Config,
    pub blender_path: Option<PathBuf>,
    pub bridge: Option<Bridge>,
    pub blender_state: BlenderState,
    pub manifold: Option<ManifoldReport>,
    pub blender_note: Option<String>,
    pub log: Vec<(Color32, String)>,
    pub photos: [Option<Photo>; 4],
    pub generator: Generator,
    pub vram: Option<String>,
    pub sys: Option<crate::brain::SystemInfo>,
    pub sys_rx: Option<std::sync::mpsc::Receiver<crate::brain::SystemInfo>>,
    pub brain_open: bool,
    /// The built-in User Manual window ("?" in the top bar, or F1).
    pub manual: crate::manual::ManualState,
    /// Measured thickness per body part (name, triangle count) for the Body Parts Tree.
    pub part_thick: std::collections::HashMap<(String, usize), f32>,
    /// The part shown alone (solo) in the Body Parts Tree.
    pub solo: Option<usize>,
    /// Step 4: clicking a body part drops a joint on its nearest seam.
    pub place_mode: bool,
    /// Step 3's "one-off cuts" section is open (only then is its preview plane drawn).
    pub oneoff_open: bool,
    /// Triangle count when an opt-in remesh was started, for the Before / After readout.
    pub remesh_before: Option<usize>,
    /// A model loading in the background: (file name, started, path, result).
    pub loading: Option<(String, std::time::Instant, std::path::PathBuf, std::sync::mpsc::Receiver<Result<(Model, f32, mesh::ManifoldReport), String>>)>,
    /// A big model's anatomy scan running in the background: (model fingerprint, started, result).
    pub scan_job: Option<(u64, std::time::Instant, std::sync::mpsc::Receiver<Result<crate::scan_ui::ScanOutput, String>>)>,
    /// A big figure's Auto Cut running in the background.
    pub cut_job: Option<crate::separate_ui::CutJob>,
    /// Camera glide towards a focused joint / limb: (target, distance).
    pub cam_goal: Option<([f32; 3], f32)>,
    /// Pin being dragged on Cut Points: (pin, front view?, pointer at grab, pin at grab, Shift held).
    pub pin_grab: Option<(usize, bool, (f32, f32), (f32, f32), bool)>,
    /// Where the dragged pin is gliding to: (pin, front view?, x, y).
    pub pin_target: Option<(usize, bool, f32, f32)>,
    /// Orbit speed left over after letting go of the 3D view (yaw, pitch degrees per frame).
    pub orbit_spin: (f32, f32),
    /// Cut Points shows a live 3D view (free rotation, draggable pins) instead of the side picture.
    pub ckpt_3d: bool,
    /// Built-in joint build running in the background.
    pub joint_job: Option<(std::sync::mpsc::Receiver<(Model, Vec<crate::engine::joints::JointReport>)>, std::time::Instant)>,
    /// Joint & clearance preview: see-through parts so pegs, sockets and gaps show.
    pub joint_preview: bool,
    /// Name labels on the preview markers.
    pub joint_labels: bool,
    /// Last built-in joint build report.
    pub joint_report: Vec<crate::engine::joints::JointReport>,
    /// The test stance being shown (None = neutral).
    pub stance: Option<usize>,
    /// Built-in hollow + clamshell split running in the background.
    pub shell_job: Option<(std::sync::mpsc::Receiver<crate::shells_ui::ShellResult>, std::time::Instant)>,
    /// Pose collision check running in the background (and whether another is wanted after it).
    pub collide_job: Option<std::sync::mpsc::Receiver<Vec<usize>>>,
    pub collide_dirty: Option<std::time::Instant>,
    /// Live joint containment checks running in the background: (joint, key, result).
    pub contain_job: Option<std::sync::mpsc::Receiver<Vec<(usize, u64, crate::anatomy::Containment)>>>,
    /// The model shared with background checks (fingerprint, copy), so it isn't copied every frame.
    pub shared_model: Option<(u64, std::sync::Arc<Model>)>,
    /// Joints being fitted inside the figure in the background after a move:
    /// (joint, key when moved, fitted joint, containment, note).
    #[allow(clippy::type_complexity)]
    pub fit_jobs: Vec<std::sync::mpsc::Receiver<(usize, u64, crate::anatomy::Suggestion, crate::anatomy::Containment, Option<String>)>>,
    /// The Joint & Shell Reference Viewer.
    pub refs: crate::references::RefViewer,
    /// GPU diagnostics (hybrid-laptop-safe probes).
    pub gpu: crate::gpu::GpuState,
    /// Pins / craft rods from the last joint build (joint, length, source…), for the assembly sheet.
    pub pins_built: Vec<serde_json::Value>,
    /// Clamshell split settings (Step 5).
    pub clam: crate::shells_ui::ClamSettings,
    /// Exploded assembly sheet view and export.
    pub sheet: crate::sheet::SheetState,
    pub sheet_exit_after_save: bool,
    pub brain_task: Option<crate::brain::Task>,
    pub brain_agent: &'static str,
    pub voxel_mm: f32,
    pub fix_on_import: bool,
    pub brush_on: bool,
    pub brush: Brush,
    pub radius: f32,
    pub strength: f32,
    pub invert: bool,
    pub symmetry: bool,
    pub stroke: bool,
    pub brush_hover: Option<(V3, f32)>,
    pub cut_preset: usize,
    pub cut_point: V3,
    pub cut_normal: V3,
    pub cut_reach: f32,
    pub joint_kind: JointKind,
    pub joint_d: f32,
    pub joint_len: f32,
    pub fit: Fit,
    pub override_on: bool,
    pub override_mm: f32,
    pub joint_kinds: HashMap<String, JointKind>,
    pub wall_mm: f32,
    pub drain_mm: f32,
    pub collisions: Vec<usize>,
    pub calib_from: f32,
    pub calib_to: f32,
    pub shot: Option<Shot>,
    pub startup_check_pending: bool,
    pub suggestions: Vec<crate::anatomy::Suggestion>,
    pub sugg_sel: Option<usize>,
    pub scan_method: crate::scan_ui::ScanMethod,
    /// AI vision choice shown in the Cut Checkpoints tab (offline / local / online).
    pub checkpoint_vision: crate::scan_ui::VisionMode,
    /// Pose the figure was scanned in: Auto works it out, the other two force the pass.
    pub pose_mode: crate::anatomy::PoseMode,
    pub scan_status: Option<String>,
    pub fine_rot: [f32; 3],
    pub target_mm: f32,
    pub use_inches: bool,
    pub section_on: bool,
    pub section_axis: usize,
    pub section_offset: f32,
    pub section_center: Option<V3>,
    pub smooth_shading: bool,
    pub last_dab: Option<V3>,
    /// fast sculpting: per-part vertex adjacency, parts patched in video memory this stroke,
    /// the Grab brush's picked vertices (part, verts, mirrored part + verts), the joint picked for posing
    pub sculpt_cache: std::collections::HashMap<usize, crate::sculpt::Cache>,
    pub sculpt_pinned: Vec<usize>,
    pub grab_pick: Option<(usize, Vec<(u32, f32)>, Option<(usize, Vec<(u32, f32)>)>, V3)>,
    pub pose_joint: Option<usize>,
    pub pose_view: bool,
    /// sculpt brush falloff, screen-size radius (px) option, head excluded from mirrored strokes,
    /// the manifold re-check running in the background
    pub sculpt_falloff: crate::sculpt::Falloff,
    pub sculpt_px_mode: bool,
    pub sculpt_px: f32,
    pub sym_skip_head: bool,
    pub manifold_job: Option<std::sync::mpsc::Receiver<ManifoldReport>>,
    /// head / collar / neck scan (and the shape it was made for), manual neck plane
    pub neck_scan: Option<crate::neck_scan::NeckScan>,
    pub neck_scan_key: u64,
    pub neck_override: Option<f32>,
    /// head / collar / neck separation: 0 clean seam, 1 head + neck peg, 2 three pieces;
    /// hair on the collar: 0 preserve & relief-fit, 1 undercut seat, 2 hard seam clip
    pub sep_mode: u8,
    pub hair_fit: u8,
    /// optional body symmetry (head excluded): on/off, 0 = left from right, 1 = right from left,
    /// midline offset (mm), and the job running it
    pub body_sym: bool,
    pub body_sym_mode: u8,
    pub body_sym_offset: f32,
    pub sym_job: Option<std::sync::mpsc::Receiver<Result<Model, String>>>,
    /// the figure as it was before Body Symmetry (each pass starts from it; unticking restores it)
    pub sym_backup: Option<Model>,
    pub pose_step: f32,
    pub pose_drag: Option<Vec<(crate::sculpt::Limb, Vec<usize>, bool)>>,
    pub remesh_preserve: bool,
    /// Voxel size for smoothing limbs in Blender before joints are cut (0 = off).
    pub joint_prep_mm: f32,
    pub swing_preview_all: bool,
    /// Let Blender swing each joint through its range and relieve anything that binds.
    pub rom_relief: bool,
    /// The user's saved joint templates ("My Templates").
    pub templates: Vec<crate::templates::TemplateManifest>,
    pub template_thumbs: HashMap<String, egui::TextureHandle>,
    pub tpl_draft: Option<crate::template_ui::TemplateDraft>,
    /// Template used by the manual 'Build … here' button (None = the built-in joint type).
    pub joint_template: Option<String>,
    pub joint_template_exact: bool,
    pub demo_stage: u8,
    /// Selected joint or cut plane in the Cut / Add Joints views.
    pub sel_item: Option<crate::xform::SelItem>,
    pub gizmo_mode: crate::xform::Mode,
    pub gizmo_space: crate::xform::Space,
    /// Gizmo handle being dragged (camera orbit is off while this is set).
    pub xdrag: Option<crate::xform::Handle>,
    /// Pending extra cut planes (non-destructive until Apply Cuts / Apply Joints).
    pub manual_cuts: Vec<crate::xform::CutPlane>,
    /// Stylus-friendly Manual Surface Draw Cutting Tool.
    pub draw: crate::draw_cut::DrawCut,
    /// Body & outfit preset for the offline Anatomical Auto-Splitter.
    pub outfit: crate::anatomy::OutfitPreset,
    /// The auto-splitter's preview (rings, pivots, classes) before anything is cut.
    pub autoseg: Option<crate::anatomy::AutoSeg>,
    pub show_autoseg: bool,
    /// Garment-preserving pockets waiting for the joint build: (child part name, depth mm, keep on child).
    pub pending_garments: Vec<(String, f32, bool)>,
    /// Optional local vision helper running (ONNX / MediaPipe pose model or local Ollama).
    pub vision_task: Option<crate::vision::VisionTask>,
    /// --draw-demo --curved --apply: apply the drawn line once Blender is connected.
    pub draw_demo_pending: bool,
    /// The running Blender job's own progress line, and when it was last read.
    pub blender_step: Option<String>,
    pub step_tick: u64,
    /// Live Mesh Containment per joint: (state fingerprint, result).
    pub contain_cache: HashMap<usize, (u64, crate::anatomy::Containment)>,
    /// Joint architecture for the character (Classic pinned or Hero Hack modular).
    pub arch: crate::anatomy::Architecture,
    /// Strict anatomical stops or heroic / custom ranges.
    pub restraint: crate::anatomy::RestraintMode,
    /// Design Learner window.
    pub learn: crate::template_ui::LearnState,
    /// Movement limits, stops and kneecaps of the last joint build, for the assembly sheet.
    pub sheet_ranges: Vec<String>,
    /// Delete key, right-click menus, mouse toolbar, joint / cut-plane undo.
    pub mouse: crate::mouse_ui::MouseState,
    /// The five-step workflow: presets, canon, cut-line plan, clearances, AI assistant, export checks.
    pub steps: crate::steps_ui::StepsState,
    /// Left (step tools) and right (Scene) panels are visible (View menu toggles them for a full-width 3D view).
    pub show_left: bool,
    pub show_right: bool,
    /// The little "About ActionCraft" window (Help menu).
    pub about_open: bool,
    /// `--auto-cut-demo`: run the big Auto Cut once Blender has finished its startup check,
    /// so the scripted picture also shows the finished status message.
    pub auto_cut_demo_pending: bool,
    /// Step 4's two tabs: the friendly Joint Map, or the existing Adjust & Build tools.
    pub joint_panel: crate::body_map::JointPanel,
    /// The Joint Map has already discovered its joints for the current model (so deleting every
    /// joint does not immediately add one back).
    pub map_seeded: bool,
    /// Small front picture of the body for the Joint Map, and the key (model shape) it was drawn from.
    pub body_map_tex: Option<egui::TextureHandle>,
    pub body_map_key: u64,
    /// Mapping of the body picture: (left x mm, top y mm, mm per pixel).
    pub body_map_map: (f32, f32, f32),
    /// Joint currently being dragged on the body picture.
    pub body_map_drag: Option<usize>,
    /// Cut Checkpoints (Step 2): Front & Side orthographic snapshots of the imported model.
    pub checkpoints_front: Option<egui::TextureHandle>,
    pub checkpoints_side: Option<egui::TextureHandle>,
    pub checkpoints_key: u64,
    pub checkpoints_side_key: u64,
    pub checkpoints_front_map: (f32, f32, f32),
    pub checkpoints_side_map: (f32, f32, f32),
    /// Checkpoint being dragged on a snapshot.
    pub checkpoints_drag: Option<usize>,
    /// Left <-> right symmetry lock for moving checkpoints.
    pub checkpoints_symmetry: bool,
    /// Millimetres per screen pixel on the picture being edited (for the snap limit in pixels).
    pub pin_mm_per_px: f32,
    /// Zoom level on the Front & Side snapshot canvases (1.0 = fit the whole figure).
    pub checkpoint_zoom: f32,
    /// View centre of the snapshot canvases in image space (0..1), shared by Front & Side.
    pub checkpoint_center: (f32, f32),
    /// A pan (empty-space drag) is in progress on the snapshot canvases.
    pub checkpoint_panning: bool,
    /// The separate body-part windows and the Combine & Export window (limbs_ui.rs).
    pub limbs: crate::limbs_ui::LimbState,
    /// The window's egui context, so background results can ask for a repaint the moment they land.
    pub egui_ctx: egui::Context,
    /// The move / rotate / scale gizmo on the part selected in the classic 3D view, and whether the
    /// current drag already has its Undo step.
    pub part_gizmo: crate::gizmo3d::Gizmo,
    pub part_gizmo_undo: bool,
}

/// Model given with `--open <file>`, imported on the first frame.
pub static STARTUP_OPEN: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// `--cut-after-open`: once the `--open` model has loaded and been scanned, click Auto Cut
/// (a repeatable timing check for big meshes).
pub static CUT_AFTER_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Log how long a step took (to stderr), so slow steps on big meshes are easy to spot.
pub fn time_log(what: &str, t: Instant) {
    let ms = t.elapsed().as_millis();
    if ms >= 50 {
        eprintln!("ActionCraft timing: {what} took {ms} ms");
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        crate::ui::setup_style(&cc.egui_ctx);
        #[cfg(feature = "wgpu")]
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            crate::gpu_view::init(rs);
        }
        let config = Config::load();
        let (vtx, vrx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = vtx.send(crate::brain::detect_system());
        });
        let mut app = Self {
            model: None,
            history: History::default(),
            cam: Camera::default(),
            shading: Shading::Solid,
            explode: 0.0,
            tab: Tab::Pics,
            selected: None,
            material: config.material.unwrap_or(Material::Resin),
            resin: PrintSettings::resin(),
            filament: PrintSettings::filament(),
            tough_flex_blend: false,
            config,
            blender_path: None,
            bridge: None,
            blender_state: BlenderState::NotFound,
            manifold: None,
            blender_note: None,
            log: Vec::new(),
            photos: [None, None, None, None],
            generator: Generator::Brain,
            vram: None,
            sys: None,
            sys_rx: Some(vrx),
            brain_open: false,
            manual: Default::default(),
            part_thick: Default::default(),
            solo: None,
            place_mode: false,
            oneoff_open: false,
            remesh_before: None,
            loading: None,
            scan_job: None,
            cut_job: None,
            cam_goal: None,
            pin_grab: None,
            pin_target: None,
            orbit_spin: (0.0, 0.0),
            ckpt_3d: true,
            joint_job: None,
            joint_preview: false,
            joint_labels: false,
            joint_report: Vec::new(),
            stance: None,
            shell_job: None,
            collide_job: None,
            collide_dirty: None,
            contain_job: None,
            shared_model: None,
            fit_jobs: Vec::new(),
            refs: Default::default(),
            gpu: Default::default(),
            pins_built: Vec::new(),
            clam: Default::default(),
            sheet: Default::default(),
            sheet_exit_after_save: false,
            brain_task: None,
            brain_agent: "hunyuan2mini",
            voxel_mm: 0.35,
            fix_on_import: false,
            brush_on: false,
            brush: Brush::Smooth,
            radius: 6.0,
            strength: 0.5,
            invert: false,
            symmetry: true,
            stroke: false,
            brush_hover: None,
            cut_preset: 0,
            cut_point: [0.0, 111.0, 0.0],
            cut_normal: [0.0, 1.0, 0.0],
            cut_reach: 12.0,
            joint_kind: JointKind::Peg,
            joint_d: 5.0,
            joint_len: 6.0,
            fit: Fit::Smooth,
            override_on: false,
            override_mm: 0.20,
            joint_kinds: HashMap::new(),
            wall_mm: 2.0,
            drain_mm: 2.5,
            collisions: Vec::new(),
            calib_from: 0.10,
            calib_to: 0.50,
            shot: screenshot.map(|path| Shot { path, frames: 0, requested: false, started: Instant::now() }),
            startup_check_pending: false,
            suggestions: Vec::new(),
            sugg_sel: None,
            scan_method: crate::scan_ui::ScanMethod::Auto,
            checkpoint_vision: crate::scan_ui::VisionMode::OfflineOnly,
            pose_mode: crate::anatomy::PoseMode::Auto,
            scan_status: None,
            fine_rot: [0.0; 3],
            target_mm: 140.0,
            use_inches: false,
            section_on: false,
            section_axis: 0,
            section_offset: 0.0,
            section_center: None,
            smooth_shading: true,
            last_dab: None,
            sculpt_cache: Default::default(),
            sculpt_pinned: Vec::new(),
            grab_pick: None,
            pose_joint: None,
            pose_view: false,
            sculpt_falloff: Default::default(),
            sculpt_px_mode: false,
            sculpt_px: 60.0,
            sym_skip_head: true,
            manifold_job: None,
            neck_scan: None,
            neck_scan_key: 0,
            neck_override: None,
            // the head comes off under the chin by default (a clean seam): the neck and collar stay on
            // the torso and nothing round the collar is cut unless "Head + neck peg" is chosen
            sep_mode: 0,
            hair_fit: 0,
            body_sym: false,
            body_sym_mode: 0,
            body_sym_offset: 0.0,
            sym_job: None,
            sym_backup: None,
            pose_step: 5.0,
            pose_drag: None,
            remesh_preserve: true,
            joint_prep_mm: 0.0,
            swing_preview_all: false,
            rom_relief: true,
            templates: crate::templates::list(),
            template_thumbs: HashMap::new(),
            tpl_draft: None,
            joint_template: None,
            joint_template_exact: false,
            demo_stage: 0,
            sel_item: None,
            gizmo_mode: crate::xform::Mode::Move,
            gizmo_space: crate::xform::Space::World,
            xdrag: None,
            manual_cuts: Vec::new(),
            draw: Default::default(),
            outfit: Default::default(),
            autoseg: None,
            show_autoseg: true,
            pending_garments: Vec::new(),
            vision_task: None,
            draw_demo_pending: false,
            blender_step: None,
            step_tick: 0,
            contain_cache: HashMap::new(),
            arch: Default::default(),
            restraint: Default::default(),
            learn: Default::default(),
            sheet_ranges: Vec::new(),
            mouse: Default::default(),
            steps: Default::default(),
            show_left: true,
            show_right: true,
            about_open: false,
            auto_cut_demo_pending: false,
            joint_panel: crate::body_map::JointPanel::Map,
            map_seeded: false,
            body_map_tex: None,
            body_map_key: 0,
            body_map_map: (0.0, 0.0, 1.0),
            body_map_drag: None,
            checkpoints_front: None,
            checkpoints_side: None,
            checkpoints_key: 0,
            checkpoints_side_key: 0,
            checkpoints_front_map: (0.0, 0.0, 1.0),
            checkpoints_side_map: (0.0, 0.0, 1.0),
            checkpoints_drag: None,
            checkpoints_symmetry: true,
            pin_mm_per_px: 0.25,
            checkpoint_zoom: 1.0,
            checkpoint_center: (0.5, 0.5),
            checkpoint_panning: false,
            limbs: Default::default(),
            egui_ctx: cc.egui_ctx.clone(),
            part_gizmo: Default::default(),
            part_gizmo_undo: false,
        };
        app.outfit = app.config.outfit;
        app.config.toolbar.normalize();
        app.brain_open = std::env::args().any(|a| a == "--ai-brain");
        app.learn.open = std::env::args().any(|a| a == "--learn");
        // --manual [section number] [search words]: open the User Manual at start
        {
            let args: Vec<String> = std::env::args().collect();
            if let Some(i) = args.iter().position(|a| a == "--manual") {
                app.manual.open = true;
                if let Some(n) = args.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                    app.manual.section = n;
                    if let Some(q) = args.get(i + 2).filter(|s| !s.starts_with("--")) {
                        app.manual.query = q.clone();
                    }
                }
            }
        }
        if let Some(a) = app.config.brain_agent.clone().and_then(|id| crate::brain::agent(&id)) {
            app.brain_agent = a.id;
        }
        app.load_model(mesh::test_figure(), "Test Figure ready (140 mm / 5.5 in, 16 parts)");
        // --tab <1-5>: start on that step; --seam-joints: joints on every seam of the (separated) figure;
        // --auto-split: load the one-piece Test Figure and show the auto-split planes (add --separate to cut)
        {
            let args: Vec<String> = std::env::args().collect();
            if let Some(n) = args.iter().position(|a| a == "--tab").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<usize>().ok()) {
                // --tab 1-5: the five guided steps
                if let Some((_, _, pages)) = crate::steps_ui::STEPS.get(n.saturating_sub(1)) {
                    app.tab = pages[0].0;
                }
            }
            if let Some(m) = args.iter().position(|a| a == "--torso-split").and_then(|i| args.get(i + 1)) {
                app.steps.torso_split = match m.to_ascii_lowercase().as_str() {
                    "diaphragm" | "ab-crunch" | "abcrunch" => crate::canon::TorsoSplit::Diaphragm,
                    "beltline" | "pelvis" | "pelvic" => crate::canon::TorsoSplit::Beltline,
                    _ => crate::canon::TorsoSplit::Locked,
                };
            }
            if args.iter().any(|a| a == "--auto-split") {
                let mut fig = mesh::test_figure();
                let mut one = Part::new("Figure", [200, 180, 160]);
                for p in &fig.parts {
                    one.append(p);
                }
                fig.parts = vec![one];
                fig.name = "Test Figure, one piece (140 mm)".into();
                app.load_model(fig, "One-piece Test Figure");
                app.auto_split_planes();
                if args.iter().any(|a| a == "--separate") {
                    app.separate_now();
                }
            }
            if let Some(e) = args.iter().position(|a| a == "--explode").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<f32>().ok()) {
                app.explode = e;
            }
            if let Some(path) = args.iter().position(|a| a == "--sheet").and_then(|i| args.get(i + 1)) {
                app.sheet.open = true;
                app.sheet.save_to = Some(std::path::PathBuf::from(path));
                app.sheet_exit_after_save = true;
            }
            if args.iter().any(|a| a == "--refs") {
                app.refs.open = true;
            }
            if args.iter().any(|a| a == "--seam-joints") {
                app.suggest_seam_joints();
                if let Some(i) = app.suggestions.iter().position(|s| s.name() == "Elbow L") {
                    app.select_item(Some(crate::xform::SelItem::Joint(i)));
                }
            }
        }
        app.connect_blender(None);
        if std::env::args().any(|a| a == "--scan") {
            app.start_scan();
        }
        let args: Vec<String> = std::env::args().collect();
        // `--open <file>` (any supported format) is picked up on the first frame and loaded in the
        // background like a normal import, see STARTUP_OPEN
        if args.iter().any(|a| a == "--auto-joints") {
            // real pipeline check: one-piece figure -> anatomy scan -> Apply All -> Blender joints
            let mut fig = mesh::test_figure();
            let mut one = Part::new("Figure", [200, 180, 160]);
            for p in &fig.parts {
                one.append(p);
            }
            fig.parts = vec![one];
            fig.name = "Test Figure, one piece (140 mm)".into();
            app.load_model(fig, "One-piece Test Figure");
            app.scan_method = crate::scan_ui::ScanMethod::BuiltIn;
            app.start_scan();
            app.apply_suggestions(true);
            app.tab = Tab::Joints;
            if let Some(i) = args.iter().position(|a| a == "--explode") {
                app.explode = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0.5);
            }
        }
        if args.iter().any(|a| a == "--template-demo") {
            app.start_template_demo(args.iter().any(|a| a == "--keep-window"));
        }
        if args.iter().any(|a| a == "--xform-demo") {
            app.xform_demo(args.iter().any(|a| a == "--rotate"));
        }
        if args.iter().any(|a| a == "--joint-demo") {
            // manual placement check: scan, nudge the left elbow off-centre, snap it back, show gizmo + swing arc
            let mut fig = mesh::test_figure();
            let mut one = Part::new("Figure", [200, 180, 160]);
            for p in &fig.parts {
                one.append(p);
            }
            fig.parts = vec![one];
            fig.name = "Test Figure, one piece (140 mm)".into();
            app.load_model(fig, "One-piece Test Figure");
            app.scan_method = crate::scan_ui::ScanMethod::BuiltIn;
            app.start_scan();
            app.tab = Tab::Joints;
            app.joint_panel = crate::body_map::JointPanel::Adjust;
            if let Some(i) = app.suggestions.iter().position(|s| s.name() == "Elbow L") {
                app.suggestions[i].point[0] += 1.8;
                app.suggestions[i].point[2] -= 1.2;
                app.sugg_sel = Some(i);
                let c = app.settings().hinge;
                app.snap_selected(i, c);
                let p = app.suggestions[i].point;
                app.cam.target = p;
                app.cam.distance = 70.0;
                app.cam.yaw = 70.0;
                app.cam.pitch = 10.0;
            }
        }
        // --autosplit-demo [armored|stylized]: one-piece Test Figure, offline auto-detect preview on Step 3
        if let Some(i) = args.iter().position(|a| a == "--autosplit-demo") {
            let mut fig = mesh::test_figure();
            let mut one = Part::new("Figure", [200, 180, 160]);
            for p in &fig.parts {
                one.append(p);
            }
            fig.parts = vec![one];
            fig.name = "Test Figure, one piece (140 mm)".into();
            app.load_model(fig, "One-piece Test Figure");
            app.outfit = match args.get(i + 1).map(|s| s.as_str()) {
                Some("armored") => crate::anatomy::OutfitPreset::Armored,
                Some("stylized") => crate::anatomy::OutfitPreset::Stylized,
                _ => crate::anatomy::OutfitPreset::Standard,
            };
            app.tab = Tab::Cut;
            app.auto_split_planes();
        }
        // --auto-cut-demo [armored|stylized|split]: the big friendly Auto Cut in one click, from a
        // one-piece Test Figure (default) or from the already-split 16-part sample ("split")
        if let Some(i) = args.iter().position(|a| a == "--auto-cut-demo") {
            let mode = args.get(i + 1).map(|s| s.as_str());
            app.outfit = match mode {
                Some("armored") => crate::anatomy::OutfitPreset::Armored,
                Some("stylized") => crate::anatomy::OutfitPreset::Stylized,
                _ => crate::anatomy::OutfitPreset::Standard,
            };
            app.tab = Tab::Cut;
            if mode != Some("split") {
                app.load_one_piece_test_figure();
            }
            app.auto_cut_demo_pending = true;
        }
        // --auto-cut-undo-check: scripted check that one Undo brings back the exact figure from
        // before Auto Cut and Redo applies the cut again.
        if args.iter().any(|a| a == "--auto-cut-undo-check") {
            app.tab = Tab::Cut;
            app.load_one_piece_test_figure();
            let before = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let before_tris = app.model.as_ref().map(|m| m.tri_count()).unwrap_or(0);
            app.auto_cut_now();
            let after = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let watertight = app.model.as_ref().map(|m| m.manifold_report().is_watertight()).unwrap_or(false);
            app.do_undo();
            let undo_parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let undo_tris = app.model.as_ref().map(|m| m.tri_count()).unwrap_or(0);
            app.do_redo();
            let redo_parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            eprintln!(
                "Auto Cut undo check: before {before} part(s)/{before_tris} tris, after {after} parts (watertight {watertight}), undo {undo_parts} part(s)/{undo_tris} tris, redo {redo_parts} parts"
            );
        }
        // --body-map-demo [edited]: open the new Step 4 Joint Map on the Test Figure (all 15 seam
        // joints). "edited" shows the same verify / type-change / move / delete states the
        // controls produce, for a quick visual check of the panel.
        if let Some(i) = args.iter().position(|a| a == "--body-map-demo") {
            app.tab = Tab::Joints;
            app.joint_panel = crate::body_map::JointPanel::Map;
            app.load_model(mesh::test_figure(), "Test Figure ready — Joint Map");
            if args.get(i + 1).map(|s| s.as_str()) == Some("edited") {
                app.ensure_body_map_joints();
                if app.suggestions.len() >= 8 {
                    // change a type, untick two, move one, delete one
                    app.suggestions[0].kind = JointKind::Ball;
                    app.suggestions[0].rom = app.suggestions[0].default_rom();
                    app.suggestions[1].verified = false;
                    app.suggestions[1].enabled = false;
                    app.suggestions[2].kind = JointKind::Hinge;
                    app.suggestions[2].rom = app.suggestions[2].default_rom();
                    app.suggestions[3].verified = false;
                    app.suggestions[3].enabled = false;
                    app.suggestions[4].point[0] += 2.5;
                    app.suggestions[4].verified = false;
                    app.suggestions[4].enabled = false;
                    app.sugg_sel = Some(4);
                    app.sel_item = Some(crate::xform::SelItem::Joint(4));
                    let p = app.suggestions.iter().position(|s| s.name() == "Wrist R").unwrap_or(6);
                    app.delete_item(crate::xform::SelItem::Joint(p));
                }
            }
        }
        // --limb-demo [map|cut]: a single limb (Forearm L) uploaded on its own, scaled to 140 mm.
        if let Some(i) = args.iter().position(|a| a == "--limb-demo") {
            let fig = mesh::test_figure();
            let mut limb = fig.parts.iter().find(|p| p.name == "Forearm L").cloned().unwrap_or_else(|| Part::new("Forearm L", [200, 180, 160]));
            limb.name = "Forearm L".into();
            limb.parent = None;
            limb.visible = true;
            let mut one = Model { name: "Forearm L (single limb, 140 mm)".into(), parts: vec![limb] };
            one.normalize_height(FIGURE_HEIGHT_MM);
            app.load_model(one, "Single limb ready — work on it by itself");
            app.tab = if args.get(i + 1).map(|s| s.as_str()) == Some("cut") { Tab::Cut } else { Tab::Joints };
            app.joint_panel = crate::body_map::JointPanel::Map;
        }
        // --limb-auto-cut-check: Auto Cut on a lone limb splits it in two watertight halves; Undo restores it.
        if args.iter().any(|a| a == "--limb-auto-cut-check") {
            let fig = mesh::test_figure();
            let limb = fig.parts.iter().find(|p| p.name == "Forearm L").unwrap().clone();
            let mut one = Model { name: "Forearm L (single limb, 140 mm)".into(), parts: vec![limb] };
            one.normalize_height(FIGURE_HEIGHT_MM);
            app.load_model(one, "Single limb");
            app.tab = Tab::Cut;
            app.auto_cut_now();
            let parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let watertight = app.model.as_ref().map(|m| m.manifold_report().is_watertight()).unwrap_or(false);
            let names: Vec<String> = app.model.as_ref().map(|m| m.parts.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
            app.tab = Tab::Joints;
            app.ensure_body_map_joints();
            let joints = app.suggestions.len();
            app.do_undo();
            let undo_parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            eprintln!("Limb Auto Cut check: after {parts} part(s) ({names:?}, watertight {watertight}), Joint Map {joints} joint(s); undo {undo_parts} part(s)");
        }
        // --body-map-check: scripted Joint Map check (discover, change type, move, delete, Complete).
        if args.iter().any(|a| a == "--body-map-check") {
            // Run without a background Blender job so the scripted check finishes quickly.
            app.bridge = None;
            app.blender_state = BlenderState::NotFound;
            app.startup_check_pending = false;
            app.tab = Tab::Joints;
            app.load_model(mesh::test_figure(), "Joint Map check");
            app.ensure_body_map_joints();
            let found = app.suggestions.len();
            if !app.suggestions.is_empty() {
                app.suggestions[0].kind = JointKind::Ball;
                app.suggestions[0].verified = false;
                let n = app.suggestions[0].name();
                app.good(format!("{} → {} (tick it again to verify)", n, JointKind::Ball.label()));
            }
            if app.suggestions.len() > 1 {
                app.suggestions[1].point[0] += 0.5;
                app.suggestions[1].verified = false;
            }
            if app.suggestions.len() > 2 {
                app.delete_item(crate::xform::SelItem::Joint(2));
            }
            let remaining = app.suggestions.len();
            let unchecked = app.suggestions.iter().filter(|s| !s.verified).count();
            for s in &mut app.suggestions {
                s.verified = true;
                s.enabled = true;
            }
            app.complete_body_map();
            let parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let watertight = app.model.as_ref().map(|m| m.manifold_report().is_watertight()).unwrap_or(false);
            let cleared = app.suggestions.is_empty();
            eprintln!("Joint Map check: discovered {found}, after delete {remaining} ({unchecked} needing re-verify), Complete -> suggestions cleared {cleared}, model {parts} parts (watertight {watertight}), tab {:?}", app.tab);
            // 2) standalone limb: one joint discovered, Complete cuts + joints it by itself
            let fig = mesh::test_figure();
            let mut limb = fig.parts.iter().find(|p| p.name == "Forearm L").unwrap().clone();
            limb.parent = None;
            let mut one = Model { name: "Forearm L (single limb, 140 mm)".into(), parts: vec![limb] };
            one.normalize_height(FIGURE_HEIGHT_MM);
            app.load_model(one, "Single limb Joint Map check");
            app.tab = Tab::Joints;
            app.ensure_body_map_joints();
            let lone = app.suggestions.len();
            let lone_name = app.suggestions.first().map(|s| s.name()).unwrap_or_default();
            app.complete_body_map();
            let lone_parts = app.model.as_ref().map(|m| m.parts.len()).unwrap_or(0);
            let lone_watertight = app.model.as_ref().map(|m| m.manifold_report().is_watertight()).unwrap_or(false);
            eprintln!("Joint Map solo check: discovered {lone} ({lone_name}), Complete -> {lone_parts} parts (watertight {lone_watertight}), tab {:?}", app.tab);
        }
        if args.iter().any(|a| a == "--draw-demo") {
            app.draw_demo(args.iter().any(|a| a == "--apply"), args.iter().any(|a| a == "--curved"));
        }
        if args.iter().any(|a| a == "--sculpt-demo") {
            app.sculpt_demo(args.iter().any(|a| a == "--remesh"));
        }
        if args.iter().any(|a| a == "--delete-demo") {
            app.delete_demo();
        }
        if args.iter().any(|a| a == "--toolbar-demo") {
            app.toolbar_demo();
        }
        if args.iter().any(|a| a == "--customize-toolbar") {
            app.mouse.toolbar.customize = true;
        }
        if args.iter().any(|a| a == "--section") {
            app.tab = Tab::Joints;
            app.joint_panel = crate::body_map::JointPanel::Adjust;
            app.section_on = true;
            app.section_axis = 1;
        }
        app
    }

    /// One-line description of the active print profile for the Step 1 panel (the Resin / Filament
    /// switch itself lives in the top bar; the numbers are fine-tuned in Step 5).
    pub fn profile_summary(&self) -> String {
        let s = self.settings();
        match self.material {
            Material::Resin => format!(
                "Resin profile · gaps {:.2}–{:.2} mm · swivel {:.2} mm · hinge {:.2} mm · {:.1} mm pin holes · walls ≥ {:.1} mm{}",
                s.clearance_min,
                s.clearance_max,
                s.swivel,
                s.hinge,
                s.pin_hole,
                s.min_wall,
                if self.tough_flex_blend { " · ~80/20 tough + flexible blend" } else { "" }
            ),
            Material::Filament => format!(
                "Filament profile · gaps {:.2}–{:.2} mm · swivel {:.2} mm · hinge {:.2} mm · minimum walls {:.1}–2.0 mm{}",
                s.clearance_min,
                s.clearance_max,
                s.swivel,
                s.hinge,
                s.min_wall.min(1.6),
                if self.tough_flex_blend { " · ~80/20 tough + flexible blend" } else { "" }
            ),
        }
    }

    pub fn settings(&self) -> &PrintSettings {
        match self.material {
            Material::Resin => &self.resin,
            Material::Filament => &self.filament,
        }
    }

    pub fn info(&mut self, s: impl Into<String>) {
        self.log.push((Color32::from_gray(200), s.into()));
    }
    pub fn good(&mut self, s: impl Into<String>) {
        self.log.push((OK, s.into()));
    }
    pub fn warn(&mut self, s: impl Into<String>) {
        self.log.push((WARN, s.into()));
    }

    pub fn save_config(&mut self) {
        self.config.material = Some(self.material);
        self.config.blender_path = self.blender_path.as_ref().map(|p| p.to_string_lossy().to_string());
        self.config.save();
    }

    // ------------------------------------------------------------ blender

    pub fn connect_blender(&mut self, chosen: Option<PathBuf>) {
        let found = chosen.filter(|p| p.is_file()).or_else(|| blender::detect(self.config.blender_path.as_deref()));
        self.bridge = None;
        match found {
            None => {
                self.blender_path = None;
                self.blender_state = BlenderState::NotFound;
                self.warn("Blender not found. Click 'Find Blender…' in the top bar to pick it. Built-in tools still work.");
            }
            Some(path) => match Bridge::start(path.clone()) {
                Ok(mut bridge) => {
                    self.info(format!("Starting Blender in the background: {}", path.display()));
                    bridge.submit(Job { op: "ping".into(), input: None, output: None, params: json!({}) }, "ping");
                    self.bridge = Some(bridge);
                    self.blender_path = Some(path);
                    self.blender_state = BlenderState::Starting;
                    self.save_config();
                    self.startup_check_pending = true;
                    self.send_model_job("check", json!({"normalize": true, "height_mm": FIGURE_HEIGHT_MM}), "startup-check");
                }
                Err(e) => self.blender_state = BlenderState::Failed(e.to_string()),
            },
        }
    }

    pub fn blender_ready(&self) -> bool {
        self.bridge.is_some() && !matches!(self.blender_state, BlenderState::Failed(_) | BlenderState::NotFound)
    }

    /// Write the current model to OBJ and hand it to the Blender worker.
    pub fn send_model_job(&mut self, op: &str, params: serde_json::Value, tag: &str) {
        let Some(model) = &self.model else { return };
        let Some(bridge) = self.bridge.as_mut() else {
            self.warn("This step needs Blender. Use 'Find Blender…' in the top bar.");
            return;
        };
        let input = bridge.temp("in.obj");
        let output = bridge.temp("out.obj");
        if let Err(e) = mesh::save_obj(model, &input, false) {
            self.warn(format!("Could not write temp mesh: {e}"));
            return;
        }
        bridge.submit(Job { op: op.into(), input: Some(input.to_string_lossy().into()), output: Some(output.to_string_lossy().into()), params }, tag);
    }

    pub fn poll_blender(&mut self) {
        let mut results: Vec<JobResult> = Vec::new();
        if let Some(b) = self.bridge.as_mut() {
            while let Ok(r) = b.rx.try_recv() {
                b.busy = b.busy.saturating_sub(1);
                if !b.running.is_empty() {
                    b.running.remove(0);
                }
                results.push(r);
            }
        }
        for r in results {
            self.handle_result(r);
        }
    }

    fn handle_result(&mut self, r: JobResult) {
        if r.tag == "ping" {
            if r.ok {
                let v = r.report.get("version").and_then(|v| v.as_str()).unwrap_or("?").to_string();
                self.blender_state = BlenderState::Connected(v.clone());
                self.good(format!("Connected to Blender {v} in the background ({:.1} s)", r.seconds));
            } else {
                self.blender_state = BlenderState::Failed(r.message.clone());
                self.warn(format!("Blender did not answer: {}", r.message));
            }
            return;
        }
        if r.tag == "startup-check" {
            self.startup_check_pending = false;
            // only applies while the sample figure is still the loaded model
            if self.model.as_ref().map(|m| !m.name.starts_with("Test Figure (140")).unwrap_or(true) {
                return;
            }
        }
        if r.tag == "template_import" || r.tag == "template_save" {
            self.template_result(&r);
            self.template_demo_step(&r);
            return;
        }
        if !r.ok {
            self.warn(r.message);
            return;
        }
        let note = r.report.get("manifold").map(|m| {
            let open = m.get("open_edges").and_then(|v| v.as_u64()).unwrap_or(0);
            let nm = m.get("non_manifold_edges").and_then(|v| v.as_u64()).unwrap_or(0);
            if open == 0 && nm == 0 {
                "Blender check: watertight, ready to print".to_string()
            } else {
                format!("Blender check: {open} open edges, {nm} non-manifold edges")
            }
        });
        if r.tag == "autosplit" {
            self.autosplit_blender_result(&r);
            return;
        }
        if r.tag == "anatomy" {
            self.anatomy_blender_result(&r);
            return;
        }
        if r.tag == "joints" {
            // rods to cut / printed pins, for the assembly sheet
            if let Some(p) = r.report.get("pins").and_then(|v| v.as_array()) {
                self.pins_built = p.clone();
            }
        }
        if r.tag == "gpu" {
            self.gpu.cycles = Some(r.message.trim_start_matches("Cycles devices: ").to_string());
            return;
        }
        if r.tag == "export" {
            self.good(format!("{} ({:.1} s)", r.message, r.seconds));
            return;
        }
        let Some(out) = r.output.clone() else {
            self.good(r.message);
            return;
        };
        match mesh::load_obj(&out) {
            Ok(mut new_model) => {
                if r.tag == "import" {
                    for p in &mut new_model.parts {
                        p.name = p.name.replace('_', " ");
                    }
                    self.push_undo();
                    self.load_model(new_model, &format!("Imported through Blender: {}", r.message));
                    self.after_import_checkpoints();
                } else if (r.tag == "startup-check" || r.tag == "check") && self.model.as_ref().map(|m| m.parts.len()) != Some(new_model.parts.len()) {
                    // the model changed (loaded, split…) while Blender was checking the old one: keep the
                    // current model and only report the check
                    self.good(format!("Blender check (of the earlier model): {}", r.message));
                } else {
                    if r.tag != "startup-check" {
                        self.push_undo();
                    }
                    let merged = merge_back(self.model.as_ref(), new_model);
                    // a joint from Blender only counts if some part really changed shape
                    let joint_tag = r.tag == "joint" || r.tag == "joints";
                    let changed = self.model.as_ref().map(|old| merged.parts.len() != old.parts.len() || merged.parts.iter().any(|p| old.parts.iter().find(|q| q.name == p.name).map(|q| crate::limbs::shape_changed(q, p)).unwrap_or(true))).unwrap_or(true);
                    if joint_tag && !changed {
                        self.warn(format!("Blender reported the joint, but no part changed shape - nothing was added ({})", r.message));
                        self.blender_note = note;
                        return;
                    }
                    self.model = Some(merged);
                    self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                    #[cfg(feature = "wgpu")]
                    crate::gpu_view::invalidate();
                    self.egui_ctx.request_repaint();
                    let mut msg = if r.tag == "startup-check" { format!("Test Figure checked by Blender: {}", r.message) } else { format!("{} ({:.1} s)", r.message, r.seconds) };
                    if r.tag == "remesh" {
                        if let (Some(before), Some(m)) = (self.remesh_before.take(), self.model.as_ref()) {
                            msg += &format!(" · Triangles: before {before} → after {}", m.tri_count());
                        }
                    }
                    self.good(msg);
                }
                self.blender_note = note;
            }
            Err(e) => self.warn(format!("Could not read Blender's result: {e}")),
        }
    }

    // ------------------------------------------------------------ model actions

    pub fn load_model(&mut self, model: Model, msg: &str) {
        let report = model.manifold_report();
        self.load_model_checked(model, report, msg);
    }

    /// `load_model` with the manifold check already done (on a background thread for big files).
    pub fn load_model_checked(&mut self, model: Model, report: ManifoldReport, msg: &str) {
        // a scan of the previous model is no longer wanted
        self.scan_job = None;
        let (lo, hi) = model.bounds();
        self.cam = Camera::default();
        self.cam.frame(lo, hi);
        self.manifold = Some(report);
        self.blender_note = None;
        self.selected = None;
        self.collisions.clear();
        self.model = Some(model);
        // A fresh model gets fresh joints discovered for its Joint Map.
        self.map_seeded = false;
        self.good(msg.to_string());
    }

    pub fn frame_model(&mut self) {
        if let Some(m) = &self.model {
            let (lo, hi) = m.bounds();
            self.cam.frame(lo, hi);
        }
    }

    /// Scripted check of the sculpt tools (used with --sculpt-demo): adds detail, makes symmetric
    /// strokes with each brush, undoes and redoes the last one, and optionally remeshes in Blender.
    pub fn sculpt_demo(&mut self, remesh: bool) {
        self.tab = Tab::Sculpt;
        let Some(mut m) = self.model.clone() else { return };
        m.name = "Test Figure – sculpt check".into();
        for p in m.parts.iter_mut().filter(|p| p.name == "Torso" || p.name == "Head") {
            p.smooth_subdivide();
            p.smooth_subdivide();
        }
        self.model = Some(m);
        let idx = |m: &Model, n: &str| m.parts.iter().position(|p| p.name == n).unwrap();
        let strokes: [(&str, Brush, V3, f32, bool); 4] = [
            ("Torso", Brush::PushPull, [6.0, 98.0, 9.5], 5.0, false), // chest (mirrored to the other side)
            ("Torso", Brush::Crease, [5.0, 88.0, 10.0], 3.0, false),   // ab line
            ("Head", Brush::Flatten, [0.0, 131.0, 9.8], 4.0, false),   // face plane
            ("Head", Brush::PushPull, [3.5, 133.0, 8.5], 2.5, true),   // eye sockets (dig in)
        ];
        let before = self.model.as_ref().unwrap().clone();
        for (part, brush, at, r, inv) in strokes {
            self.push_undo();
            let m = self.model.as_mut().unwrap();
            let pi = idx(m, part);
            for k in 0..10 {
                let p = [at[0], at[1] - k as f32 * 0.5, at[2]];
                mesh::sculpt_dab(m, pi, p, brush, r, 0.6, inv, true);
            }
        }
        let after = self.model.as_ref().unwrap().clone();
        let moved = before.parts.iter().zip(&after.parts).map(|(a, b)| a.positions.iter().zip(&b.positions).filter(|(p, q)| length(sub(**p, **q)) > 1e-4).count()).sum::<usize>();
        self.do_undo();
        let undone = self.model.as_ref().unwrap().parts.iter().zip(&after.parts).any(|(a, b)| a.positions != b.positions);
        self.do_redo();
        let redone = self.model.as_ref().unwrap().parts.iter().zip(&after.parts).all(|(a, b)| a.positions == b.positions);
        self.manifold = self.model.as_ref().map(|m| m.manifold_report());
        self.good(format!(
            "Sculpt check: 4 symmetric strokes moved {moved} points; undo {}; redo {}; history {} steps",
            if undone { "OK" } else { "FAILED" },
            if redone { "OK" } else { "FAILED" },
            self.history.undo.len()
        ));
        let (lo, hi) = self.model.as_ref().unwrap().bounds();
        self.cam.target = [0.0, 108.0, 0.0];
        self.cam.distance = 120.0;
        self.cam.yaw = 20.0;
        self.cam.pitch = 8.0;
        let _ = (lo, hi);
        if remesh {
            self.voxel_mm = 0.3;
            self.send_model_job("remesh", json!({"voxel_mm": 0.3, "parts": ["Head", "Torso"], "preserve": true}), "remesh");
            self.info("Blender is remeshing the sculpted head and torso…");
        }
    }

    pub fn push_undo(&mut self) {
        if let Some(m) = &self.model {
            self.history.push(m);
            self.note_model_undo();
        }
    }

    pub fn do_undo(&mut self) {
        // joint / cut-plane edits (deletes, duplicates, mirrors) share the same Undo, newest first
        if self.undo_edit_if_newer() {
            return;
        }
        let Some(cur) = self.model.take() else { return };
        match self.history.undo(cur.clone()) {
            Some(prev) => {
                self.model = Some(prev);
                self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                self.selected = None;
                self.info(format!("Undo ({} left)", self.history.undo.len()));
            }
            None => self.model = Some(cur),
        }
    }

    pub fn do_redo(&mut self) {
        if self.redo_edit_if_newer() {
            return;
        }
        let Some(cur) = self.model.take() else { return };
        match self.history.redo(cur.clone()) {
            Some(next) => {
                self.model = Some(next);
                self.manifold = self.model.as_ref().map(|m| m.manifold_report());
                self.selected = None;
                self.info(format!("Redo ({} more)", self.history.redo.len()));
            }
            None => self.model = Some(cur),
        }
    }

    pub fn import_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("3D models", &["stl", "obj", "glb", "gltf", "3mf", "blend", "ply", "fbx"])
            .set_title("Import a 3D model")
            .pick_file();
        if let Some(path) = picked {
            self.import_path(&path);
        }
    }

    pub fn import_path(&mut self, path: &Path) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        // STL, OBJ, GLB/GLTF and 3MF open natively in Rust at full resolution; Blender is only needed
        // for .blend (and other formats it reads), or when 'Fix holes on import' is on
        if self.blender_ready() && (!crate::formats::is_native(&ext) || self.fix_on_import) {
            let fix = self.fix_on_import;
            let bridge = self.bridge.as_mut().unwrap();
            let out = bridge.temp("import.obj");
            bridge.submit(
                Job {
                    op: "import".into(),
                    input: Some(path.to_string_lossy().into()),
                    output: Some(out.to_string_lossy().into()),
                    params: json!({"normalize": true, "height_mm": FIGURE_HEIGHT_MM, "fix": fix}),
                },
                "import",
            );
            self.info(format!("Blender is converting {} and scaling it to 140 mm…", path.display()));
            return;
        }
        // load in the background (big files take a while) so the window stays live and the status bar
        // shows the loading; every triangle is kept, nothing is simplified
        let p = path.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let _ = &ext;
            let t = Instant::now();
            // read, scale to the 140 mm figure height and check for holes, all off the window's thread
            let res = crate::formats::load_any(&p).map(|mut m| {
                time_log("reading the file (background)", t);
                let s = m.normalize_height(FIGURE_HEIGHT_MM);
                let t = Instant::now();
                let report = m.manifold_report();
                time_log("manifold check (background)", t);
                (m, s, report)
            });
            let _ = tx.send(res);
        });
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.loading = Some((name, std::time::Instant::now(), path.to_path_buf(), rx));
        let _ = ext;
    }

    /// Pick up a model that finished loading in the background.
    pub fn poll_loading(&mut self) {
        let Some((_, _, path, rx)) = &self.loading else { return };
        let Ok(res) = rx.try_recv() else { return };
        let path = path.clone();
        self.loading = None;
        match res {
            Ok((m, s, report)) => {
                let t = Instant::now();
                self.push_undo();
                time_log("undo snapshot", t);
                let tris = m.tri_count();
                let t = Instant::now();
                self.load_model_checked(m, report, &format!("Imported {} at full quality ({tris} triangles, scaled ×{s:.3} to 140 mm, without Blender)", path.display()));
                time_log("showing the model", t);
                let t = Instant::now();
                self.after_import_checkpoints();
                time_log("starting the anatomy scan", t);
            }
            Err(e) => self.warn(e),
        }
    }

    pub fn clearance(&self) -> f32 {
        if self.override_on {
            return self.override_mm;
        }
        let s = self.settings();
        match self.fit {
            Fit::Tight => s.clearance_min,
            Fit::Smooth => {
                if self.joint_kind.is_hinge() {
                    s.hinge
                } else {
                    s.swivel
                }
            }
            Fit::Loose => s.clearance_max,
        }
    }

    /// Joints are the links between each part and its parent: (parent, child, point, direction).
    pub fn joint_list(&self) -> Vec<(usize, usize, V3, V3)> {
        let Some(m) = &self.model else { return Vec::new() };
        m.parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let parent = p.parent.filter(|&q| q < m.parts.len())?;
                Some((parent, i, p.pivot, normalize(sub(p.centroid(), p.pivot))))
            })
            .collect()
    }

    pub fn do_cut(&mut self) {
        let Some(mut model) = self.model.clone() else { return };
        let custom = self.cut_preset == CUT_PRESETS.len() - 1;
        let preset_name = CUT_PRESETS[self.cut_preset].name;
        let mut planes = vec![(self.cut_point, self.cut_normal)];
        if CUT_PRESETS[self.cut_preset].paired && !custom {
            planes.push(([-self.cut_point[0], self.cut_point[1], self.cut_point[2]], [-self.cut_normal[0], self.cut_normal[1], self.cut_normal[2]]));
        }
        // da Vinci guard: block flat across-the-shoulder / improper waist cuts before they happen
        let (lo, hi) = model.bounds();
        let cx = (lo[0] + hi[0]) * 0.5;
        let (canon_preset, torso_mode) = (self.steps.canon, self.steps.effective_torso_split());
        let mut guard_notes = Vec::new();
        for (pt, n) in planes.iter_mut() {
            let mut c = crate::xform::CutPlane {
                name: preset_name.to_string(),
                point: *pt,
                normal: normalize(*n),
                hinge_deg: 0.0,
                reach: self.cut_reach,
                enabled: true,
                auto: false,
                role: crate::xform::CutRole::General,
            };
            let notes = crate::canon::guard_manual_cuts(std::slice::from_mut(&mut c), lo, hi, canon_preset, torso_mode, cx);
            if !c.enabled {
                self.warn(format!(
                    "da Vinci guard blocked this cut: {}. Enable the Diaphragm / Ab Crunch or Pelvic / Beltline split in the da Vinci Anatomy Guide first, or keep the torso locked.",
                    notes.join("; ")
                ));
                return;
            }
            *pt = c.point;
            *n = c.normal;
            guard_notes.extend(notes);
        }
        let mut made = 0;
        for (pt, n) in planes {
            let targets: Vec<usize> = match self.selected {
                Some(s) if s < model.parts.len() => vec![s],
                _ => (0..model.parts.len()).collect(),
            };
            let mut best: Option<(usize, f32)> = None;
            for &ti in &targets {
                let part = &model.parts[ti];
                if !part.visible {
                    continue;
                }
                let (lo, hi) = part.bounds();
                let pad = self.cut_reach * 0.5;
                if (0..3).all(|k| pt[k] >= lo[k] - pad && pt[k] <= hi[k] + pad) {
                    let d = length(sub(part.centroid(), pt));
                    if best.map(|b| d < b.1).unwrap_or(true) {
                        best = Some((ti, d));
                    }
                }
            }
            if let Some((ti, _)) = best {
                if cut_into(&mut model, ti, pt, n, self.cut_reach).is_some() {
                    made += 1;
                }
            }
        }
        if made == 0 {
            self.warn("The cut plane does not pass through a part. Move it or pick a part in the list.");
            return;
        }
        self.push_undo();
        self.manifold = Some(model.manifold_report());
        self.model = Some(model);
        self.selected = None;
        let mut msg = format!("Cut made: {made} new part(s); cut faces are capped so every part stays closed");
        if !guard_notes.is_empty() {
            msg += &format!(" · da Vinci guard: {}", guard_notes.join("; "));
        }
        self.good(msg);
    }

    pub fn build_joint(&mut self, joint: (usize, usize, V3, V3)) {
        if !self.blender_ready() {
            // no Blender: build this joint in ActionCraft itself
            #[cfg(feature = "manifold")]
            {
                let Some(model) = &self.model else { return };
                let st = self.settings().clone();
                let fs = crate::scan_ui::fig_scale(model);
                match crate::anatomy::seam_joint(model, joint.1, st.min_wall, st.swivel, fs) {
                    Some(s) => self.start_native_joints(vec![s]),
                    None => self.warn("This part isn't on a seam ActionCraft recognises — cut the figure with the red CUT button first."),
                }
                return;
            }
            #[cfg(not(feature = "manifold"))]
            {
                self.warn("Building joints cuts sockets with Blender. Connect Blender first ('Find Blender…').");
                return;
            }
        }
        let Some(model) = &self.model else { return };
        let (a, b, point, normal) = joint;
        let child_name = model.parts[b].name.clone();
        let params = json!({
            "kind": self.joint_kind.bridge_name(),
            "part_a": model.parts[a].name.replace(' ', "_"),
            "part_b": model.parts[b].name.replace(' ', "_"),
            "point": blender::to_blender(point),
            "normal": blender::to_blender(normal),
            "diameter_mm": self.joint_d,
            "length_mm": self.joint_len,
            "clearance_mm": self.clearance(),
            "pin_mm": self.settings().pin_hole,
            "min_wall_mm": self.settings().min_wall,
            "auto_size": true,
            "hollow_bore": true,
            "prep_voxel_mm": self.joint_prep_mm,
        });
        let mut params = params;
        let mut label = self.joint_kind.label().to_string();
        let mut kind = self.joint_kind;
        if let Some(t) = self.joint_template.as_ref().and_then(|id| self.templates.iter().find(|t| &t.id == id)) {
            params["kind"] = json!("custom");
            params["template"] = t.bridge_json(if self.joint_template_exact { "exact" } else { "auto" });
            label = format!("custom '{}'", t.name);
            kind = t.behaves_like();
        }
        self.joint_kinds.insert(child_name, kind);
        self.send_model_job("joint", params, "joint");
        self.info(format!("Blender is building a {label} joint…"));
    }

    /// Mark parts that overlap other (non-neighbouring) parts in the current pose.
    /// Which posed parts bump into each other. Small figures are checked right away; big ones in
    /// the background a moment after the last slider move, so posing never stalls the window.
    pub fn check_collisions(&mut self) {
        let Some(model) = &self.model else {
            self.collisions.clear();
            return;
        };
        if model.tri_count() < crate::scan_ui::BACKGROUND_SCAN_TRIS {
            let (xfs, vis, parents) = pose_inputs(model);
            self.collisions = compute_collisions(model, &xfs, &vis, &parents);
            return;
        }
        self.collide_dirty = Some(Instant::now());
    }

    /// Start / pick up the background collision check.
    pub fn poll_collisions(&mut self) {
        if let Some(rx) = &self.collide_job {
            match rx.try_recv() {
                Ok(hits) => {
                    self.collide_job = None;
                    // a newer pose is waiting: keep showing the old result until it's checked
                    self.collisions = hits;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.collide_job = None,
            }
        }
        let Some(t) = self.collide_dirty else { return };
        if t.elapsed().as_millis() < 120 {
            return;
        }
        let Some(model) = self.shared_model() else { return };
        self.collide_dirty = None;
        let (xfs, vis, parents) = pose_inputs(self.model.as_ref().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t = Instant::now();
            let hits = compute_collisions(&model, &xfs, &vis, &parents);
            time_log("pose collision check (background, all cores)", t);
            let _ = tx.send(hits);
        });
        self.collide_job = Some(rx);
    }

    /// A shared copy of the model's geometry for background checks, made again only when the
    /// geometry changes (posing and showing/hiding parts don't change it).
    pub fn shared_model(&mut self) -> Option<std::sync::Arc<Model>> {
        let model = self.model.as_ref()?;
        let key = crate::checkpoints::model_fingerprint(model);
        if let Some((k, m)) = &self.shared_model {
            if *k == key {
                return Some(m.clone());
            }
        }
        let m = std::sync::Arc::new(model.clone());
        self.shared_model = Some((key, m.clone()));
        Some(m)
    }

    pub fn save_project(&mut self) {
        let Some(model) = &self.model else { return };
        let Some(path) = rfd::FileDialog::new().add_filter("ActionCraft project", &["acraft"]).set_file_name("figure.acraft").save_file() else { return };
        let pf = ProjectFile {
            format: "ActionCraft project".into(),
            version: 1,
            material: self.material,
            resin: self.resin.clone(),
            filament: self.filament.clone(),
            tough_flex_blend: self.tough_flex_blend,
            joints: self.joint_kinds.clone(),
            model: model.clone(),
            templates: self
                .templates
                .iter()
                .filter(|t| self.joint_template.as_deref() == Some(t.id.as_str()) || self.suggestions.iter().any(|s| s.template.as_deref() == Some(t.id.as_str())))
                .cloned()
                .collect(),
            joint_template: self.joint_template.clone(),
        };
        match serde_json::to_string(&pf).map_err(|e| e.to_string()).and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string())) {
            Ok(()) => self.good(format!("Project saved: {}", path.display())),
            Err(e) => self.warn(format!("Could not save project: {e}")),
        }
    }

    pub fn load_project(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("ActionCraft project", &["acraft"]).pick_file() else { return };
        let res: Result<ProjectFile, String> = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()));
        match res {
            Ok(pf) => {
                self.material = pf.material;
                self.resin = pf.resin;
                self.filament = pf.filament;
                self.tough_flex_blend = pf.tough_flex_blend;
                self.joint_kinds = pf.joints;
                let missing: Vec<String> = pf.templates.iter().filter(|t| !t.dir().join("male.obj").exists()).map(|t| t.name.clone()).collect();
                if !missing.is_empty() {
                    self.warn(format!("This project uses joint templates that aren't in your library: {}", missing.join(", ")));
                }
                self.joint_template = pf.joint_template.filter(|id| self.templates.iter().any(|t| &t.id == id));
                self.push_undo();
                self.load_model(pf.model, &format!("Project opened: {}", path.display()));
            }
            Err(e) => self.warn(format!("Could not open project: {e}")),
        }
    }

    /// Report on a finished export: what went in, what the file holds when read back (100% expected).
    fn export_report(&mut self, parts: &[&Part], file: &std::path::Path) -> String {
        // head guard: the head that goes out must still hold every vertex of the scanned head above the seam
        let guard = parts.iter().find(|p| p.name == "Head").and_then(|h| crate::neck_scan::head_guard(h)).map(|(kept, total)| {
            let line = if kept == total { format!(" · head guard: all {total} head vertices unchanged") } else { format!(" · HEAD GUARD WARNING: {} of {total} head vertices changed", total - kept) };
            eprintln!("ActionCraft export{line}");
            line
        });
        let report = self.export_report_inner(parts, file);
        format!("{report}{}", guard.unwrap_or_default())
    }

    fn export_report_inner(&mut self, parts: &[&Part], file: &std::path::Path) -> String {
        match crate::formats::verify_written(parts, file) {
            Ok((v, tin, tout)) if tout == tin => {
                eprintln!("ActionCraft export {}: {v} vertices, {tin} triangles in; {tout} triangles in the file (100%)", file.display());
                format!("{v} vertices / {tin} triangles in → {tout} triangles in the file (100%, full resolution)")
            }
            Ok((_, tin, tout)) => {
                eprintln!("ActionCraft export {}: {tin} triangles in, {tout} in the file", file.display());
                format!("WARNING: {tin} triangles went in but the file holds {tout}")
            }
            Err(e) => format!("(couldn't read it back to check: {e})"),
        }
    }

    pub fn export_stl(&mut self, per_part: bool) {
        let Some(model) = self.model.clone() else { return };
        let tag = match self.material {
            Material::Resin => "resin",
            Material::Filament => "filament",
        };
        let base = model.name.split('(').next().unwrap_or("figure").trim().replace([' ', ','], "_");
        if per_part {
            let Some(dir) = rfd::FileDialog::new().set_title("Choose a folder for the part STLs").pick_folder() else { return };
            let (mut n, mut tin, mut tout) = (0, 0, 0);
            // numbered in anatomical order (01_Head.stl, 02_Torso_Front.stl, 03_Upper_Arm_L.stl …)
            let shown: Vec<&Part> = model.parts.iter().filter(|p| p.visible).collect();
            let names: Vec<String> = shown.iter().map(|p| p.name.clone()).collect();
            let numbered = crate::steps_ui::numbered_names(&names);
            for (k, p) in shown.iter().enumerate() {
                let p = *p;
                let file = if self.steps.numbered {
                    dir.join(numbered.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or_else(|| format!("{k:02}_part.stl")))
                } else {
                    dir.join(format!("{base}_{}_{tag}.stl", p.name.replace(' ', "_").replace(['(', ')', '/'], "")))
                };
                if mesh::save_stl(&[p], &file).is_ok() {
                    n += 1;
                    if let Ok((_, a, b)) = crate::formats::verify_written(&[p], &file) {
                        tin += a;
                        tout += b;
                    }
                }
            }
            eprintln!("ActionCraft export {}: {tin} triangles in, {tout} in the files", dir.display());
            self.good(format!("Saved {n} part STLs (mm, Z up) to {} · {tin} triangles in → {tout} in the files{}", dir.display(), if tin == tout { " (100%, full resolution)" } else { " — MISMATCH" }));
        } else {
            let Some(file) = rfd::FileDialog::new().add_filter("STL", &["stl"]).set_file_name(format!("{base}_{tag}.stl")).save_file() else { return };
            let parts: Vec<&Part> = model.parts.iter().filter(|p| p.visible).collect();
            match mesh::save_stl(&parts, &file) {
                Ok(()) => {
                    let r = self.export_report(&parts, &file);
                    self.good(format!("Saved {} · {r}", file.display()));
                }
                Err(e) => self.warn(e),
            }
        }
    }

    pub fn export_obj(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter("OBJ", &["obj"]).set_file_name("figure.obj").save_file() else { return };
        let Some(m) = self.model.clone() else { return };
        match mesh::save_obj(&m, &f, true) {
            Ok(()) => {
                let parts: Vec<&Part> = m.parts.iter().filter(|p| p.visible).collect();
                let r = self.export_report(&parts, &f);
                self.good(format!("Saved {} · {r}", f.display()))
            }
            Err(e) => self.warn(e),
        }
    }

    /// .glb / .3mf, written natively at full resolution (no Blender needed).
    pub fn export_native(&mut self, format: &str) {
        let Some(f) = rfd::FileDialog::new().add_filter(format, &[format]).set_file_name(format!("figure.{format}")).save_file() else { return };
        let Some(m) = self.model.clone() else { return };
        let parts: Vec<&Part> = m.parts.iter().filter(|p| p.visible).collect();
        let res = if format == "3mf" { crate::formats::save_3mf(&parts, &f) } else { crate::formats::save_glb(&parts, &f) };
        match res {
            Ok(()) => {
                let r = self.export_report(&parts, &f);
                self.good(format!("Saved {} · {r}", f.display()))
            }
            Err(e) => self.warn(e),
        }
    }

    pub fn export_via_blender(&mut self, format: &str) {
        if !self.blender_ready() {
            self.warn(format!(".{format} export needs Blender. Use 'Find Blender…' in the top bar."));
            return;
        }
        let Some(file) = rfd::FileDialog::new().add_filter(format, &[format]).set_file_name(format!("figure.{format}")).save_file() else { return };
        let Some(model) = &self.model else { return };
        let bridge = self.bridge.as_mut().unwrap();
        let input = bridge.temp("export.obj");
        let _ = mesh::save_obj(model, &input, true);
        bridge.submit(
            Job { op: "export".into(), input: Some(input.to_string_lossy().into()), output: Some(file.to_string_lossy().into()), params: json!({"format": format}) },
            "export",
        );
        self.info(format!("Blender is saving {}…", file.display()));
    }
}

// ---------------------------------------------------------------- helpers

/// Cut part `ti`; the side the normal points to becomes a new child part.
/// A bounded (box) cut on part `ti`, see `engine::boolean::box_cut`; returns the new part's index.
#[cfg(feature = "manifold")]
pub fn box_cut_into(model: &mut Model, ti: usize, pin: V3, boxes: &[crate::engine::boolean::BoxSpec]) -> Option<usize> {
    shapes_cut_into(model, ti, pin, boxes, &[], false)
}

/// `box_cut_into` with cylinders in the cutter too (the neck plug under the head box).
#[cfg(feature = "manifold")]
pub fn shapes_cut_into(model: &mut Model, ti: usize, pin: V3, boxes: &[crate::engine::boolean::BoxSpec], cyls: &[crate::engine::boolean::CylSpec], keep_whole_inside: bool) -> Option<usize> {
    let part = model.parts[ti].clone();
    let n = boxes.first()?.n;
    let tt = Instant::now();
    let (mut body, mut child) = crate::engine::boolean::shapes_cut(&part, pin, boxes, cyls, keep_whole_inside)?;
    time_log("  box cut", tt);
    let base_name = part.name.clone();
    body.name = base_name.clone();
    body.color = part.color;
    body.pivot = part.pivot;
    body.parent = part.parent;
    body.pose = part.pose;
    body.visible = true;
    let n_existing = model.parts.iter().filter(|p| p.name.starts_with(&base_name)).count();
    child.name = format!("{base_name} {}", n_existing + 1);
    let tint = |c: u8| c.saturating_add(30);
    child.color = [tint(part.color[0]), tint(part.color[1]), part.color[2]];
    child.pivot = pin;
    child.parent = Some(ti);
    let child_i = model.parts.len();
    // parts hanging off the old part that now sit inside the cut-off piece move to it
    let (clo, chi) = child.bounds();
    for p in model.parts.iter_mut() {
        if p.parent == Some(ti) && dot(sub(p.pivot, pin), n) > 0.0 && (0..3).all(|k| p.pivot[k] >= clo[k] - 1.0 && p.pivot[k] <= chi[k] + 1.0) {
            p.parent = Some(child_i);
        }
    }
    model.parts[ti] = body;
    model.parts.push(child);
    Some(child_i)
}

/// An exact cut along a cut plane you placed by hand: the limb side of the plane comes off as a new
/// part, as `shapes_cut_into` does (names, colours, pivot and the parts hanging off it).
#[cfg(feature = "manifold")]
pub fn plane_take_into(model: &mut Model, ti: usize, pt: V3, n: V3) -> Option<usize> {
    let part = model.parts[ti].clone();
    let (mut body, mut child) = crate::limbs::plane_take(&part, pt, n)?;
    let base_name = part.name.clone();
    body.name = base_name.clone();
    body.color = part.color;
    body.pivot = part.pivot;
    body.parent = part.parent;
    body.pose = part.pose;
    body.visible = true;
    let n_existing = model.parts.iter().filter(|p| p.name.starts_with(&base_name)).count();
    child.name = format!("{base_name} {}", n_existing + 1);
    let tint = |c: u8| c.saturating_add(30);
    child.color = [tint(part.color[0]), tint(part.color[1]), part.color[2]];
    child.pivot = pt;
    child.parent = Some(ti);
    let child_i = model.parts.len();
    for p in model.parts.iter_mut() {
        if p.parent == Some(ti) && dot(sub(p.pivot, pt), n) > 0.0 {
            p.parent = Some(child_i);
        }
    }
    model.parts[ti] = body;
    model.parts.push(child);
    Some(child_i)
}

/// The curved Silurian hip cut on part `ti` (the classic Auto Cut / red CUT button): the leg comes
/// off with a rounded top round the hip joint, booked like the other cuts.
#[cfg(feature = "manifold")]
#[allow(clippy::too_many_arguments)]
pub fn curved_hip_into(model: &mut Model, ti: usize, side: f32, cx: f32, crotch: f32, fit: crate::limbs::HipFit, lo: V3, hi: V3) -> Option<usize> {
    let hip = fit.centre;
    let part = model.parts[ti].clone();
    let (mut body, mut child) = crate::limbs::curved_hip_cut(&part, side, cx, crotch, fit, lo, hi)?;
    let base_name = part.name.clone();
    body.name = base_name.clone();
    body.color = part.color;
    body.pivot = part.pivot;
    body.parent = part.parent;
    body.pose = part.pose;
    body.visible = true;
    let n_existing = model.parts.iter().filter(|p| p.name.starts_with(&base_name)).count();
    child.name = format!("{base_name} {}", n_existing + 1);
    let tint = |c: u8| c.saturating_add(30);
    child.color = [tint(part.color[0]), tint(part.color[1]), part.color[2]];
    child.pivot = hip;
    child.parent = Some(ti);
    let child_i = model.parts.len();
    model.parts[ti] = body;
    model.parts.push(child);
    Some(child_i)
}

pub fn cut_into(model: &mut Model, ti: usize, pt: V3, n: V3, reach: f32) -> Option<usize> {
    cut_into_mode(model, ti, pt, n, reach, false)
}

/// `cut_into`, and with `limb_only` only the one piece whose surface is nearest the cut point goes
/// with the cut (an arm cut straight across next to the chest takes the arm, never the chest).
pub fn cut_into_mode(model: &mut Model, ti: usize, pt: V3, n: V3, reach: f32, limb_only: bool) -> Option<usize> {
    let part = model.parts[ti].clone();
    let tt = Instant::now();
    let Some((lower, upper)) = crate::engine::boolean::plane_cut(&part, pt, n) else { return None };
    time_log("  cut_into: plane_cut", tt);
    let tt = Instant::now();
    // Pieces on the limb side that are far from the plane centre stay with the body.
    let mut child = Part::new(&part.name, part.color);
    let mut body = lower;
    let (mut near, mut far): (Vec<Part>, Vec<Part>) = (Vec::new(), Vec::new());
    if limb_only {
        use rayon::prelude::*;
        let mut comps = components(&upper);
        let best = comps
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.positions.par_iter().map(|p| length(sub(*p, pt))).reduce(|| f32::MAX, f32::min)))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|b| b.0);
        if let Some(b) = best {
            near.push(comps.remove(b));
        }
        far = comps;
    } else {
        for c in components(&upper) {
            let (lo, hi) = c.bounds();
            let dist = (0..3).map(|k| (lo[k] - pt[k]).max(pt[k] - hi[k]).max(0.0)).fold(0.0f32, f32::max);
            if dist <= reach {
                near.push(c);
            } else {
                far.push(c);
            }
        }
    }
    // a separate shell pushed into a piece that goes with the limb (a thigh tube sunk into the pelvis
    // of a figure built from overlapping shapes) goes with it too; far pieces that don't touch it (the
    // other arm) stay with the body
    // (or just touching it: a hand shape resting against the end of the forearm)
    let pushed_in = |a: &Part, b: &Part| {
        let (alo, ahi) = a.bounds();
        let (blo, bhi) = b.bounds();
        let touch = 0.5f32;
        if !(0..3).all(|k| alo[k] <= bhi[k] + touch && blo[k] <= ahi[k] + touch) {
            return false;
        }
        // up to 400 sample points each way, tested on all CPU cores
        use rayon::prelude::*;
        let samples = |x: &Part| x.positions.iter().step_by(1 + x.positions.len() / 400).copied().collect::<Vec<V3>>();
        let inside = samples(a).par_iter().any(|p| point_inside(&b.positions, &b.tris, *p))
            || samples(b).par_iter().any(|p| point_inside(&a.positions, &a.tris, *p));
        if inside {
            return true;
        }
        // touching: a vertex of one within 0.5 mm of a vertex of the other (only near the overlap box)
        let near_b: Vec<V3> = b.positions.iter().copied().filter(|p| (0..3).all(|k| p[k] >= alo[k] - touch && p[k] <= ahi[k] + touch)).collect();
        a.positions
            .iter()
            .filter(|p| (0..3).all(|k| p[k] >= blo[k] - touch && p[k] <= bhi[k] + touch))
            .take(2000)
            .any(|p| near_b.iter().take(20000).any(|q| length(sub(*p, *q)) <= touch))
    };
    time_log("  cut_into: components", tt);
    let tt = Instant::now();
    if !limb_only {
        while let Some(j) = far.iter().position(|f| near.iter().any(|n| pushed_in(f, n))) {
            near.push(far.remove(j));
        }
    }
    time_log("  cut_into: pushed_in", tt);
    for c in near {
        child.append(&c);
    }
    for c in far {
        body.append(&c);
    }
    if child.tris.is_empty() {
        return None;
    }
    let base_name = part.name.clone();
    body.name = base_name.clone();
    body.color = part.color;
    body.pivot = part.pivot;
    body.parent = part.parent;
    body.pose = part.pose;
    body.visible = true;
    let n_existing = model.parts.iter().filter(|p| p.name.starts_with(&base_name)).count();
    child.name = format!("{base_name} {}", n_existing + 1);
    let tint = |c: u8| c.saturating_add(30);
    child.color = [tint(part.color[0]), tint(part.color[1]), part.color[2]];
    child.pivot = pt;
    child.parent = Some(ti);
    let child_i = model.parts.len();
    for p in model.parts.iter_mut() {
        if p.parent == Some(ti) && dot(sub(p.pivot, pt), n) > 0.0 {
            p.parent = Some(child_i);
        }
    }
    let tt = Instant::now();
    body.weld(1e-4);
    time_log("  cut_into: body weld", tt);
    let tt = Instant::now();
    body.remove_twin_faces();
    time_log("  cut_into: twin faces", tt);
    model.parts[ti] = body;
    model.parts.push(child);
    Some(child_i)
}

/// The pose of every part (world transforms), which parts are shown, and the joint tree.
pub fn pose_inputs(model: &Model) -> (Vec<Xf>, Vec<bool>, Vec<Option<usize>>) {
    (render::part_transforms(model, 0.0), model.parts.iter().map(|p| p.visible).collect(), model.parts.iter().map(|p| p.parent).collect())
}

/// Parts that bump into each other in a pose, checked on all CPU cores (the same test as before:
/// up to 250 points of each part tested for being inside each other nearby part).
pub fn compute_collisions(model: &Model, xfs: &[Xf], vis: &[bool], parents: &[Option<usize>]) -> Vec<usize> {
    use rayon::prelude::*;
    let n = model.parts.len().min(xfs.len()).min(vis.len()).min(parents.len());
    let world: Vec<Vec<V3>> = (0..n).into_par_iter().map(|i| model.parts[i].positions.par_iter().map(|v| xfs[i].apply(*v)).collect()).collect();
    let boxes: Vec<(V3, V3)> = world
        .par_iter()
        .map(|pts| {
            pts.par_iter().fold(|| ([f32::MAX; 3], [f32::MIN; 3]), |(mut lo, mut hi), p| {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
                (lo, hi)
            }).reduce(|| ([f32::MAX; 3], [f32::MIN; 3]), |a, b| ([a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])], [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])]))
        })
        .collect();
    let mut pairs = Vec::new();
    for i in 0..n {
        for j in 0..n {
            if i == j || !vis[i] || !vis[j] {
                continue;
            }
            if parents[i] == Some(j) || parents[j] == Some(i) || (parents[i].is_some() && parents[i] == parents[j]) {
                continue;
            }
            let (alo, ahi) = boxes[i];
            let (blo, bhi) = boxes[j];
            if (0..3).any(|k| ahi[k] < blo[k] || bhi[k] < alo[k]) {
                continue;
            }
            pairs.push((i, j));
        }
    }
    let mut hits: Vec<usize> = pairs
        .par_iter()
        .filter(|&&(i, j)| {
            let step = (world[i].len() / 250).max(1);
            // each test point is nudged 0.3 mm into its own part, so two parts that only touch on a
            // shared cut face don't count as bumping; a real overlap still does
            let (lo, hi) = boxes[i];
            let c = scale(add(lo, hi), 0.5);
            let samples: Vec<V3> = world[i]
                .iter()
                .step_by(step)
                .map(|p| {
                    let d = sub(c, *p);
                    let l = length(d);
                    if l > 1e-4 { add(*p, scale(d, 0.3 / l)) } else { *p }
                })
                .collect();
            // two or more points inside: a single point on a shared, touching face isn't a bump
            samples.par_iter().filter(|p| point_inside(&world[j], &model.parts[j].tris, **p)).count() >= 2
        })
        .flat_map_iter(|&(i, j)| [i, j])
        .collect();
    hits.sort();
    hits.dedup();
    hits
}

pub fn components(part: &Part) -> Vec<Part> {
    let n = part.positions.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for t in &part.tris {
        let a = find(&mut parent, t[0] as usize);
        for &v in &t[1..] {
            let b = find(&mut parent, v as usize);
            if a != b {
                parent[b] = a;
            }
        }
    }
    // every vertex belongs to exactly one group, so one flat array holds its index in that group
    let mut local = vec![u32::MAX; n];
    let mut groups: HashMap<usize, Part> = HashMap::new();
    for t in &part.tris {
        let root = find(&mut parent, t[0] as usize);
        let g = groups.entry(root).or_insert_with(|| Part::new(&part.name, part.color));
        let mut nt = [0u32; 3];
        for k in 0..3 {
            let v = t[k] as usize;
            if local[v] == u32::MAX {
                g.positions.push(part.positions[v]);
                local[v] = (g.positions.len() - 1) as u32;
            }
            nt[k] = local[v];
        }
        g.tris.push(nt);
    }
    groups.into_values().collect()
}

pub fn point_inside(pos: &[V3], tris: &[[u32; 3]], p: V3) -> bool {
    let dir = [1.0, 0.0, 0.0];
    let mut count = 0;
    for t in tris {
        let a = pos[t[0] as usize];
        let b = pos[t[1] as usize];
        let c = pos[t[2] as usize];
        if a[0].max(b[0]).max(c[0]) < p[0] {
            continue;
        }
        let e1 = sub(b, a);
        let e2 = sub(c, a);
        let pv = cross(dir, e2);
        let det = dot(e1, pv);
        if det.abs() < 1e-9 {
            continue;
        }
        let inv = 1.0 / det;
        let tv = sub(p, a);
        let u = dot(tv, pv) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let qv = cross(tv, e1);
        let v = dot(dir, qv) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if dot(e2, qv) * inv > 0.0 {
            count += 1;
        }
    }
    count % 2 == 1
}

/// Carry names, colours, pivots and the pose hierarchy over to a mesh that came back from Blender.
pub fn merge_back(old: Option<&Model>, mut new: Model) -> Model {
    let Some(old) = old else { return new };
    let old_by_key: HashMap<String, usize> = old.parts.iter().enumerate().map(|(i, p)| (p.name.replace(' ', "_"), i)).collect();
    // keep the original part order (Blender sorts objects by name)
    let rank = |p: &Part| {
        let k = p.name.split('.').next().unwrap_or(&p.name).to_string();
        old_by_key.get(&k).copied().unwrap_or(usize::MAX)
    };
    new.parts.sort_by_key(|p| rank(p));
    let mut new_index_of_old: HashMap<usize, usize> = HashMap::new();
    // parts Blender made from an old part ("Torso_Front", "Torso_Back", "Forearm_L_Knuckle", "… Pin 1")
    let mut derived: Vec<(usize, usize, String)> = Vec::new();
    for (ni, p) in new.parts.iter_mut().enumerate() {
        let k = p.name.split('.').next().unwrap_or(&p.name).to_string();
        if let Some(&oi) = old_by_key.get(&k) {
            let o = &old.parts[oi];
            p.name = o.name.clone();
            p.color = o.color;
            p.pivot = o.pivot;
            p.pose = o.pose;
            p.visible = o.visible;
            new_index_of_old.insert(oi, ni);
        } else {
            // the longest old name it starts with
            let base = old_by_key.iter().filter(|(key, _)| k.starts_with(&format!("{key}_"))).max_by_key(|(key, _)| key.len()).map(|(key, &oi)| (key.len(), oi));
            if let Some((len, oi)) = base {
                let o = &old.parts[oi];
                let suffix = k[len + 1..].to_string();
                p.color = if suffix.starts_with("Front") { [o.color[0].saturating_add(28), o.color[1].saturating_add(28), o.color[2].saturating_add(28)] } else { o.color };
                p.pivot = o.pivot;
                p.pose = o.pose;
                p.visible = o.visible;
                derived.push((ni, oi, suffix));
            }
            p.name = p.name.replace('_', " ");
        }
    }
    // a clamshell's back shell takes the original part's place (its limbs now hang from it)
    for (ni, oi, suffix) in &derived {
        if suffix.starts_with("Back") && !new_index_of_old.contains_key(oi) {
            new_index_of_old.insert(*oi, *ni);
        }
    }
    for (&oi, &ni) in &new_index_of_old {
        new.parts[ni].parent = old.parts[oi].parent.and_then(|op| new_index_of_old.get(&op).copied());
    }
    // the front shell, pins, knuckles and inserts hang from the part they came from
    for (ni, oi, _) in &derived {
        if let Some(&base) = new_index_of_old.get(oi) {
            if base != *ni {
                new.parts[*ni].parent = Some(base);
            }
        }
    }
    new.name = old.name.clone();
    new
}

pub fn inverse_apply(x: &Xf, p: V3) -> V3 {
    let d = sub(p, x.t);
    [dot(x.cols[0], d), dot(x.cols[1], d), dot(x.cols[2], d)]
}
