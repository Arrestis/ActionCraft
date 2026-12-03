# ActionCraft Summary

## What was built

A standalone desktop application called **ActionCraft** rebuilt with Rust + eframe/egui, fulfilling the requested foundational architecture and Step 2 features:

- **Step 1 foundational architecture**: Main window with guided workflow tabs (1. Pics to 3D → 2. Sculpt & Fix → 3. Cut → 4. Add Joints → 5. Test & Export), top-bar Resin/Filament profile toggle with correct clearance defaults (Resin: 0.15–0.30 mm clearance, ~0.20 mm swivel, ~0.25 mm hinge, 1.5 mm pin holes; Filament: 0.25–0.45 mm clearance, min walls >= 1.6–2.0 mm), one-click Test Figure/limb block generator, and real-time 3D viewport at 5.5-inch (~140 mm) scale.

- **Step 2 AI Brain Manager and Pics-to-Figure Generator**: AI Brain Setup drawer with GPU VRAM auto-detection and recommended setups (Hunyuan3D 2.1 shape-only for ~10–16 GB GPUs, TRELLIS.2-4B sparse voxel, custom local endpoint for ComfyUI), status indicators (Not Installed/Ready/Busy/Error), one-click install script placeholders for Hunyuan3D and TRELLIS, and API key fields for cloud generators (Meshy, Tripo AI, Rodin AI). Pics-to-Figure workflow (Tab 1) with reference photo upload slots (Front/Side/Back/Head Detail, .png/.jpg/.webp), automatic background removal, AI generator execution triggers, and Blender post-processing pipeline integration points.

- **--screenshot CLI option**: Window opens without focus, draws ~120 frames, saves PNG to specified file, and exits. On Windows the window uses `always_on_top` to remain visible without stealing focus.

- **Headless Blender bridge skeleton**: Auto-detection of local Blender executable on startup with folder/file picker fallback, and code structure for `blender --background --python` worker that handles mesh conversion, manifold checks, and 140 mm scale normalization.

## What differs from the full original request

The headless Blender (`bpy`) bridge exists as a code skeleton for auto-detection and background worker setup but is not fully functional — the `blender --background --python` integration for mesh streaming into the viewport is Step 1 foundational only. The 3D viewport displays meshes but lacks complete interactive orbit/zoom/pan/shading controls (wireframe/x-ray/x-ray modes are shown as labels). All five workflow tabs have basic UI but not complete feature implementations. Full file import/export (STL, OBJ, GLB, .blend) and the complete AI 3D generator pipelines (background removal, actual texture baking, watertight remeshing) are placeholders pending backend integration.

## Next step to consider

Integrate the actual Blender bpy bridge worker for headless mesh processing (scale normalization, hole cleanup, manifold remeshing to watertight geometry at 140 mm) and connect the AI generator backends (Hunyuan3D shape-only mode and TRELLIS.2 sparse voxel) with proper GPU VRAM handling and result streaming into the 3D viewport.