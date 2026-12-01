# ActionCraft

**Turn reference pictures into articulated, print-ready 5.5-inch (~140 mm) action figures for resin and filament 3D printing.**

ActionCraft is a free, open-source desktop app (GPL-3.0). It is a standalone program, **not** a Blender add-on. It does use a copy of [Blender](https://www.blender.org/) that you already have, running it quietly in the background for the heavy mesh work.

![ActionCraft screenshot](docs/screenshot.png)

## The five steps

| Step | What you do |
|------|-------------|
| **1. Pics to 3D** | Add Front / Side / Back / Head reference pictures. Pick an AI generator (Hunyuan3D 2.1, TRELLIS.2, a ComfyUI endpoint, or Meshy / Tripo / Rodin in the cloud), then import the generated model. Every import is cleaned up and scaled to 140 mm. |
| **2. Sculpt & Fix** | Smooth, Push/Pull, Flatten and Crease brushes with radius and strength, X-axis symmetry, undo/redo, "add detail", Blender voxel remesh and *Fix manifold / close holes*. Round-trip through .obj / .stl / .blend. |
| **3. Cut** | Anatomical cut presets (neck, shoulders, biceps, elbows, wrists, waist, hips, thighs, knees, ankles) or a custom plane. Paired limbs are cut on both sides, and cut faces are capped so every part stays solid. |
| **4. Add Joints** | Universal Peg, Clevis Hinge, Swivel-Hinge, T-Bar Hip/Thigh and Ball/Barbell joints. Choose Tight / Smooth / Loose fits that follow the active print profile, or type a gap in mm. Blender adds the peg and cuts a clearance-sized socket. |
| **5. Test & Export** | Pose every joint with sliders, and parts that bump into each other light up red. Resin hollowing with drain holes. Export STL (one file per part or one file), OBJ, .blend and .glb, and save or open `.acraft` projects. |

### Always available
- **Real-time 3D viewport:** orbit, zoom and pan; Solid, Wireframe and X-Ray views; show or hide each part; explode view; a 140 mm scale bar.
- **One-click samples:** the **Test Figure** (16-part 140 mm mannequin), a **Limb Block** (peg and socket at your current gap) and a **Tolerance Calibration Strip** (pegs and rings stepping through gaps in 0.05 mm steps).
- **Resin / Filament toggle** in the top bar:
  - **Resin:** gaps 0.15–0.30 mm, ~0.20 mm swivel, 0.25 mm hinge, 1.5 mm pin holes, optional ~80/20 tough-flexible resin blend preset.
  - **Filament:** gaps 0.25–0.45 mm, minimum walls ≥ 1.6–2.0 mm.
- Import **.stl, .obj, .glb/.gltf, .blend** (plus .ply and .fbx through Blender). Drag-and-drop works too.

## Getting started

1. Install [Blender](https://www.blender.org/download/) 4.2 or newer (tested with 5.3). ActionCraft finds it on its own in the usual install folders, on `PATH`, or through the `BLENDER_PATH` environment variable. If it doesn't, click **Find Blender…** in the top bar.
2. Download a release, or build it yourself:

```bash
git clone https://github.com/Arrestis/ActionCraft.git
cd ActionCraft
cargo run --release
```

Building needs [Rust](https://rustup.rs/) 1.80 or newer. On Linux, also install the usual windowing development packages, for example `libxkbcommon-dev libgtk-3-dev libwayland-dev`.

### Command-line options
- `--screenshot <file.png>`: start, draw about 120 frames (and wait for the Blender check), save a picture of the window and exit. Used for automated checks.

## How it works

```
ActionCraft (Rust + egui)                      Blender (background)
 ├─ viewport, sculpt brushes, plane cuts  ──►  blender --background --factory-startup
 ├─ samples, STL/OBJ read & write              --python actioncraft_bridge.py -- job.json
 └─ jobs: import / check / remesh /       ◄──  result.json + OBJ (Y-up, mm, one object per part)
          hollow / joint / export
```

- `src/mesh.rs`: mesh data, sample generators, STL/OBJ, manifold check, 140 mm scaling, capped plane cuts, sculpt brushes
- `src/render.rs`: the software 3D viewport (flat shading, wireframe, X-ray, explode, pose)
- `src/blender.rs` + `blender/actioncraft_bridge.py`: Blender detection and the background worker
- `src/app.rs`, `src/ui.rs`, `src/tabs.rs`: app state, window layout and the five workflow tabs
- `src/settings.rs`: print profiles, joint types, generator choices, saved settings

Units are millimetres throughout. Exported STLs are Z-up, as slicers expect.

## Status

This is an early version. In the current build:
- Sending pictures straight to the AI generators is **not wired up yet**. Run your generator, then use *Import generated model* (the generator choices, endpoint and account-key fields are already there).
- Background removal for reference pictures is planned.
- The collision check during posing is an estimate, so print the Tolerance Strip once to confirm gaps for your printer and material.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
