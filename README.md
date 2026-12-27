# ActionCraft

**Turn reference pictures into articulated, print-ready 5.5-inch (~140 mm) action figures for resin and filament 3D printing.**

ActionCraft is a free, open-source desktop app (GPL-3.0). It is a standalone program, **not** a Blender add-on. Cuts, manifold checks and wall-margin scans run in-process inside ActionCraft itself (Rust, on all CPU cores). It can also use a copy of [Blender](https://www.blender.org/) you already have as an optional fallback / export helper, running it quietly in the background.

![ActionCraft screenshot](docs/screenshot.png)

> 📖 **New to ActionCraft? Read the [User Manual](USER_MANUAL.md).** It's a plain-language, step-by-step guide covering installing, connecting Blender, choosing Resin or Filament, every workflow step, troubleshooting and printing tips. The same manual is built into the app: click **?** in the top-right corner (or press **F1**) to read it offline, with search and diagrams.

**Quick install:**
- **Windows:** download the `.msi`, `-setup.exe` or portable `.zip`.
- **macOS:** download the `.dmg`. The first time, right-click the app and choose **Open** (Gatekeeper).
- **Linux:** download the `.AppImage`, `.deb`, `.rpm` or `.tar.gz`.

All downloads are on the [Releases page](https://github.com/Arrestis/ActionCraft/releases), and full details are [below](#2-install-actioncraft). **Blender comes inside the download** (4.5 LTS, in its own `blender` folder with its GPL licence). ActionCraft runs it headless in the background ([details](#running-blender-headless)); pick another Blender any time from the Blender status menu in the top bar (**Find Blender…**).

### What's new in 0.32.0 — whole arms, whole legs, clean hips
- **Arms come off whole, with their hands and no leg.**
  - On a one-piece figure, **2. Split Body Parts** no longer lets the shoulder cut run on down into the thigh.
  - Below the armpit it finds the empty gap between the hanging arm and the body (thigh, waist and chest), height by height, and frees the arm there.
  - A hand that only just touches its wrist still goes with the arm. Feet that splay out stay with the legs.
- **The torso keeps its chest sides.** Only the shoulder above the real armpit goes with the arm.
- **No bits of leg left in the hips.** The curved Silurian hip cut is now wide enough for the whole thigh and starts at the leg's inner face, so the pelvis keeps only the crotch between the legs.
- New check without a window: `--test-split <model> [--png out.png]` runs step 2 on a file and lists the five parts.

### What's new in 0.31.0 — Silurian curved hips in the auto split
- **The hips are found and cut the Silurian way.**
  - On a one-piece figure, **2. Split Body Parts** finds the crotch (the lowest point where the mid-line still crosses the body) and each **hip joint centre**. The centre's height is held inside the canon's hip-ball band of 48–53 %, and its side position comes from the cross-section of the leg next to the mid-line (an arm hanging alongside is ignored).
  - Each leg then comes off along a **curved cut**: a sphere around the hip joint, rising from the crotch up and around the hip, plus everything below the crotch on that side.
  - The thigh gets a **rounded top** that sits in a matching curved pocket in the pelvis. The other leg is never touched, and both parts are watertight.
- **Room for the leg joints.** The hip seam remembers the hip centre, so on a leg's page the **Silurian Hip** is placed right there, inside the rounded top, and builds with its Boolean and clearances.
- **The classic Cut page's red CUT button** uses the same curved Silurian hip by default. A checkbox brings back the older straight briefs-line cut. A hip plane you set by hand is still cut exactly as you set it.
- The older non-library joint cards are now labelled **Classic**, so the Silurian defaults stand out.

### What's new in 0.30.1 — the red CUT button follows your cut plane
- **Fixed: an angled cut plane was ignored by the red CUT button.** The button used its own automatic rules for limbs: the briefs-line wedge for hips, the slice down the side of the chest for shoulders, and straight across the limb otherwise. So a cut plane you had moved or turned with the gizmo (the projected cut line in the view) was replaced by a straight cut.
  - Any cut plane you place, move or rotate by hand, or whose linked joint you turn, is now marked as yours.
  - The red CUT button then cuts **exactly along that plane, at its angle**. The limb side comes off, and stray bits on the far side of the body stay on the body.
  - Body cuts (waist, diaphragm) follow a hand-set plane too.
  - The head's protected seam is unchanged.

### What's new in 0.30.0 — smaller insert pins, cut angles that hold
- **Smaller insert pin, same joint.** In **Movement clearance**, the **Insert pin Ø** slider runs from 0.60 to 1.50 mm, with 1.5 / 1.2 / 1.0 / 0.8 presets and the resulting hole size shown.
  - It shrinks only the pin and its hole; the joint itself (tongue, disc, clevis, ball) keeps its size.
  - This also works for the library's Silurian joints: their pin is reduced to your size and the hole is your size plus the pin clearance. The library's note says "insert pin reduced to Ø… mm by you; the joint keeps its size".
- **The cut angle holds.** An angle you set with the tilt sliders or the gizmo's rotate rings is no longer thrown away:
  - Clicking the part to move the cut keeps the angle.
  - So does picking another cut spot, or making the next cut.
  - **Hold the cut angle** is on by default; untick it to return to square cuts, or use **Reset tilt / turn / shift**.
  - The panel shows **Cut angle: N° from square — this is the angle Apply Cut uses**.
  - **Apply Cut** also works with **Enter**, and cuts exactly where the red plane is.

### What's new in 0.29.0 — a full move / rotate / scale gizmo for everything
One 3D gizmo now moves, rotates and resizes every object and joint:
- **Tools:**
  - **W Move:** three axis arrows, plus the centre ring that slides it on the screen plane.
  - **E Rotate:** three rings.
  - **R Scale:** the centre box resizes all of it, an axis box resizes one direction.
- **Options:** **L** toggles local or world axes, **Shift** gives fine 0.1× moves, and **Ctrl** snaps rotation to 15°. The same tools sit in a small picker in the view's top-right corner.
- Drags are anchored at pointer-down and measured on a fixed line, plane or ring, so nothing jumps to the cursor. The gizmo takes the pointer, so the camera never fights it. While dragging, only transforms change; no Boolean runs.
- **Where it works:**
  - **Joints** (step 4, B. Add Joints): move, turn in any direction, and resize. The turn carries into the real cut: the joint frame, its split plane, its hardware and sockets, and the Silurian library's hinge direction all follow it. A size you set by hand is kept; the 0.8 mm wall guard then only warns, and Apply refuses a cutter that would break through the skin.
  - **Cut planes** (step 4, A. Separate Limb Segments): move them anywhere and rotate them freely with the rings. The tilt sliders still work too.
  - **Segments and hardware** (step 4, new **C. Move / Rotate / Scale Parts**): click a segment, then move, rotate or scale it, per axis or all at once. Each drag is one Undo step.
  - **Assembly parts** (step 5, Neutral stance): click a part and transform it. Its own part page gets the same change, and the fit check reruns.
  - **The classic views:** the part selected in the Scene list or the view gets the gizmo too, with Ctrl+Z to undo.

### What's new in 0.28.0 — Silurian hip, scalable joints, rotatable cuts
- **The hip is the Silurian hip.** On a leg's **B. Add Joints**, the **Silurian Hip — Collared Disc-and-Peg** card is picked for you. It is built by the joint library's Silurian builder: a collared peg swivels in the pelvis socket cut into the core, and its disc is pinned in a side clevis cut into the thigh. The hub prints as its own piece, and every cut is a Manifold Boolean with clearance.
  - **⚡ Create all Silurian joints** builds the preferred Silurian joint at every spot of the part that has none yet (on a leg: hip, knee block, ankle peg), one after another, on your own cuts where you made them.
  - When the library can't fit a design, it says so and builds its own fallback (for example a plain friction peg where a flanged snap peg is too deep for the piece).
- **Joints scale.** Every placed joint has a **Joint size** slider (30–200 %) with − / + buttons, or use **Ctrl + mouse wheel** over the 3D view. The ghost and its label follow live.
  - The library's Silurian joints honour the size too: every core size starts that much bigger or smaller, and the library's 0.8 mm wall guard still shrinks it if a wall would get too thin.
  - Clearances are never scaled; they're about the printer.
- **Cuts rotate.** The cut plane can be tilted with two sliders (±75°), or by dragging the **orange and purple knobs** on the red cut ring (Shift = fine). Dragging the ring itself still moves the cut along the limb.
  - The joint added on that cut follows its tilt.

### What's new in 0.27.0 — a simple six-step flow, all in one window, with the library's Silurian joints
No separate windows any more. The whole job is six big steps across the top:
1. **Import / Generate** — import a full figure, make the Test Figure, or generate one from pictures, then **Next: Split the Body Parts**.
2. **Split Body Parts** — one click cuts and caps the figure into five watertight parts: the core (torso, head and hips; the head is never cut), each arm with its hand, and each leg with its foot. Each part gets a preview card.
3. **Choose a Part** — five big cards, each with a live 3D preview you can turn, its status (*Not started / In progress / ✔ Complete*), segments, cuts, joints and triangles. Click one to work on it. A big green **Next: Combine & Test** button waits at the bottom.
4. **Work on Part** — the chosen part fills the window.
   - **Cut into segments:** drag the red cut ring along the limb (Shift = fine), or click where it goes.
   - **Add joints:** pick a joint card, then drag the ghost or its X / Y / Z arrows into place.
   - Every joint is a Manifold **Boolean with clearance sliders** (radial, cheek, pin, relief), checked for real change and watertightness.
   - **✔ Complete** returns you to the part cards to pick the next limb.
5. **Combine & Test** — click parts in or out of the Assembly, each with its latest cuts and joints. The tests:
   - A **joint clearance** list showing every joint's Boolean and its clearances.
   - A **movement test** that swings each jointed segment forwards and back in 15° steps and measures overlap with a Boolean intersection.
   - The library's **test stances**, with a collision check. Anything that binds is drawn red.
6. **Export** — every part as its own STL, the whole model as one STL, or an OBJ that keeps the parts. Every file is checked watertight while it's written in the background. The print checks and assembly sheet are one click away.

**Joints from the library, Silurian first.** Wherever the joint library has a Silurian design, that is now the default card and is built by the library's own Silurian builder:
- Knee-Block elbow and 3-Stage Knee Block
- Disc-and-Peg hip hub
- Trapped Collar neck and Collared Waist swivels
- Flanged wrist, ankle and bicep pegs
- Slotted Ball and Disc-and-Peg shoulders (as alternatives)

The radial slider scales the library's own print clearances. Each library joint must report success, change the pieces' volume and stay watertight, and it may not move the head above the chin. The shoulder default stays the **Silurian Integrated Shoulder Ball**: fused onto the arm, socket cut into the torso. A joint placed on a spot you already cut goes between those two segments, with no extra slice.

### What's new in 0.26.0 — anti-freeze engine, one part window at a time, click-to-assemble, Silurian integrated arm joints
- **No more freezes.**
  - Every heavy step runs on a background worker: the figure split, segment cuts, the torso clamshell, joint Booleans, watertight checks, the assembly fit check, and STL export (including its folder dialog).
  - While a job runs, the part window shows a spinner, the elapsed time and a **Cancel** button; a cancelled job's result is dropped.
  - A **15 s timeout guard** turns a malformed or very dense mesh into a red message instead of a hang. Parts over 150k triangles get a warning before you cut.
  - Zero-area triangles are repaired before the Manifold kernel sees them.
  - The main window no longer redraws in an endless loop. It repaints when you interact, ticks quickly only while a background job runs, and slowly otherwise.
  - Watertight status is checked once per change, not every frame. Card pictures and BVH trees are made once and cached.
- **One part window at a time.**
  - Parts are edited in **one secondary native window**, re-used for every part and for the Assembly. Switching doesn't create or destroy OS windows or GPU surfaces, and switches take effect at the start of the next frame.
  - Picking another part (from the **Edit part** bar under the steps, or the Part Windows page) closes the open one. Its mesh, cuts, joints, undo stack and hover tree are all kept.
  - The window can be maximised or made full screen. Closing it with × only hides it.
  - There are no locks anywhere in the window code.
- **Click-to-assemble.**
  - The **🔗 Assembly ▾** menu, and the Assembly window's own **Part Menu**, list Core / Left Arm / Right Arm / Left Leg / Right Leg. Each part appears in the Assembly as you click it (click again to remove it), exactly as its window holds it, cuts and joints included.
  - A background fit check reports each limb's shoulder or hip: ball centred in its socket and clear, or the overlap in mm³, with the limb drawn red.
  - **Reset / Clear Assembly** and **Export All STLs** are in the same menu.
  - Splitting a figure made of overlapping shapes now removes the limbs' overlap from the core, so assembled parts don't collide. The head is never touched.
- **Silurian integrated arm joints.**
  - The default shoulder is the **Silurian Integrated Shoulder Ball**. The slotted ball and centre pin are Boolean-unioned onto the upper arm, and the matching socket (ball + 2 × 0.15 mm) is cut into the torso. If the torso is split front / back, the socket is cut into **every torso piece it reaches**.
  - The socket gets a 0.2 mm relief groove at its equator for a snap fit, and the 0.8 mm wall guard is kept.
  - Shoulder and hip joints are placed at the real contact patch between the limb and the body.
  - The Silurian elbow cuts its U-clevis (45° relief) into the upper arm. Its pinned disc and swivel peg, which the forearm seats on, are named after the joint and kept with the upper arm.
  - Wrist swivels and mini balls stay fused to the hand.

### What's new in 0.25.0 — separate body-part windows: Split → Work → Combine
ActionCraft now runs as a strict, visible **3-step pipeline**:
1. **Import & Split Figure** — load a full figure STL / OBJ, then click **Split Figure into Body Parts**. The figure is cut and capped into **5 independent, watertight parts**, and a separate window opens for each one:
   - Core (torso + head + hips; the head is read-only and never sliced)
   - Left Arm and Right Arm (each with its hand)
   - Left Leg and Right Leg (each with its foot)
2. **Body-Part Windows** — every part has its own movable, resizable `egui` window showing **only that part**. Each window keeps its own mesh, cuts, joints, undo stack, hover BVH and GPU view. Each view resets depth inside its own rectangle, so a window's figure is never hidden behind the main view. Use **Tile windows** to lay them out side by side. Every window has two steps:
   - **A. Separate Limb Segments.** Cut an arm into Upper Arm / Forearm / Hand (elbow, wrist, optional bicep), a leg into Thigh / Shin / Foot (knee, ankle), or the core at the neck below the chin and at the waist / pelvis (plus Torso_Front / Torso_Back). **Apply Cut** replaces the window's mesh at once and shows the new triangle count and segment list.
   - **B. Add Joints.** The large 140 × 140 joint cards, smooth 4×4-only dragging with the pointer held by the joint, and clearance sliders (radial, axial cheek, centre pin, relief bevel). **Apply Joint Boolean** runs the Manifold union / subtraction and replaces the window's mesh. A joint on a spot you already cut goes **between those two segments** (no second slice). The result is accepted only if it is non-empty, watertight and its volume changed; otherwise a **red message** appears and nothing changes. Shoulder and hip sockets are cut into the Core window's piece. Undo restores both windows.
3. **Combine & Export** — a window showing the core. **[ + ] Attach** each limb one at a time; it brings that window's actual cut and jointed mesh, already in its socket position. **Detach** brings that window back to the front. **Export All STLs** saves every part from every window, plus every separate hub, knee block and pin, and checks each is watertight.

The older tools are still there as extra pages of each step: Sculpt & Fix, Cut Points, Classic Cut, Joint Map, Test & Export and Check Clearances. The main view and Test & Export always show the current meshes from all the windows.

### What's new in 0.24.0 — limb-first pages, Large Visual Joint Picker, smooth placement
- **Fixed: "joint created" with nothing in the view.** A joint now counts only when every result is non-empty and watertight, and the parts' measured volume really changed (the socket removes material, the hardware adds it). Re-meshing alone doesn't count. If a Boolean misses or fails, a red badge names the joint and the part and **nothing is changed**. This applies to the new pages, the built-in joint builder and Blender's joint results. After every commit the GPU buffers and normals are rebuilt and the view repaints at once. The Scene list has an eye toggle and a triangle count on every part and on every separate hardware item (shown in gold, named `HW …`).
- **4. Cut Whole Limbs (Stage 1).** One click makes **5 closed, watertight assemblies**: `Core_Assembly` (torso + head + hips), `Left_Arm` and `Right_Arm` (with their hands), and `Left_Leg` and `Right_Leg` (with their feet).
  - A one-piece figure is cut only at the shoulder sockets and just below the hip sockets. Pieces that merely touch, such as a hand resting on the forearm, stay with their limb.
  - A figure already cut into named parts is grouped by name instead.
  - The head is never cut or changed (Head Protection Lock).
  - The old cutter is still there as *Classic Cut*.
- **5. Part Pages (Stage 2).** Each assembly gets its own page: *Torso / Head / Hips*, *Left Arm*, *Right Arm*, *Left Leg* and *Right Leg*. Each page has an isolated 3D view, and the classic *Joint Map* is still there.
  - The **Large Visual Joint Picker** shows big cards. Each card has a cached preview picture (hardware solid, cutter outline), a badge (Default / Silurian / Ball-Slot), a one-line summary and a **Ready to Place** mark. The cards are:
    - Neck: Trapped Collar Swivel, Internal Ball-and-Socket.
    - Shoulder: Slotted Ball w/ nested disc + centre pin, Standalone Disc-and-Peg Hub, Double-Peg Ball.
    - Bicep: Cut Swivel.
    - Elbow: Silurian Swivel-Hinge, Single Hinge.
    - Wrist: Cut Swivel, Mini Ball, Hinge-and-Swivel.
    - Waist: Collared Waist Swivel + T-Bar.
    - Hip: Side-Slotted Thigh Clevis + Collared Hip Peg.
    - Knee: 3-Stage Knee Block with optional pin caps.
    - Ankle: Cut Swivel, Ankle Pivot.
  - **Placement:** click the part (it snaps to the middle of the limb's cross-section), use **Auto-place**, or type exact values. Then drag the ghost (camera-facing plane) or an X / Y / Z arrow. Pitch / yaw / roll and size are sliders, and **Auto-Size from Mesh** is on by default.
  - **Clearance sliders** with a live cutter preview: radial (0.05–0.40 mm), axial cheek (0.05–0.35 mm), centre pin (0.04–0.25 mm, pin 1.50 / 1.20 / 1.00 mm), relief bevel (30–65°) and disc setback (0.05–0.15 mm). The **0.8 mm wall guard** warns, or shrinks the joint.
  - **Apply Boolean Cut** splits the part with a capped, watertight cut, fuses the hardware, cuts the socket or clevis (circular ceiling, rear relief bevel, pin bore) and verifies the result. It then commits to the view. **Undo Last Cut** is next to it.
  - The Right pages have **Mirror Joints from Left ↔ Right** (Body Symmetry, head excluded).
  - The Torso page adds the clamshell split (`Torso_Front` / `Torso_Back`) and the Model Scanner. Each page has Direct Sculpting on that part only.
- **Smooth placement.**
  - While you drag, only the joint's 4×4 transform changes: no Boolean, no slicing and no tree rebuild. The ghost geometry is cached and is rebuilt only when a slider or the card changes.
  - Each drag is anchored at pointer-down with a grab offset on a fixed plane or axis, so the joint never jumps to the cursor or flips between the front and back of the mesh.
  - Small movements under 0.05 mm are ignored, an optional ease-in smooths the motion, and **Shift** gives fine 0.1× moves.
  - Hover and click ray casts use a cached BVH, built once per page or commit and queried at most once per frame.
  - The joint takes the pointer while you hover or drag it, so the camera never fights it. The app only redraws continuously while something is moving.
- **6. Combine with Torso (Stage 3).** **[ + ] Attach** or **Detach** each limb one at a time. Each limb shows a fit readout for its shoulder or hip socket, and an **Edit on its page** button. **Export All STLs** writes every part and every separate hub, knee block and pin as its own STL and checks each one is watertight.

### What's new in 0.23.1 — hotfix: head protection, neck inside the collar, Body Symmetry
- **🔒 The head is read-only.** The head seam is measured on the mesh at the underside of the chin and of the hair or skull, and the cut goes 0.8 mm below the lowest of them. It never goes through the jaw, the chin or hanging hair. Any separate hair, ear or crest piece lying wholly above the seam stays with the head. Where the head and the collar overlap, only the collar or torso is changed. A **head guard** checks that every head vertex above the seam is unchanged, both after the cut and again on export, and reports the count.
- **Neck inside the collar.** The collar's real opening is measured at its top and halfway down. The neck peg and the neck joint (trapped collar or double-peg ball) are centred in that opening, not on the cut point. Their size is clamped to *opening − 2 × 0.15 mm* while keeping a ≥ 0.8 mm collar wall, shrinking in 0.1 mm steps. A containment check confirms no peg point stands outside the collar. The torso pocket gets the 0.15 mm running gap.
- **Body Symmetry is back in view.** It now sits at the top of Step 2 under *Pipeline / Model Processing* and on the Cut Points page:
  - **Enable Body Symmetry (Exclude Head)**, off by default.
  - Three modes: *Mirror Left ← Right*, *Mirror Right ← Left* and the new *Average / Blend*.
  - A **Midline Offset (mm)** slider and a **Head Excluded (Locked)** badge.
  - Ticking the box applies symmetry straight away, before the cut points are re-measured and before anything is cut. Unticking puts the figure back.
- Only ticked cut points are cut. Scanned spots start unticked, Auto Cut follows your ticks, and by default the head comes off under the chin.
- Long joint builds no longer hang on dense or open meshes: range-of-motion relief has a time limit and closes open parts first. Closing ActionCraft also stops its background Blender job.

### What's new in 0.23.0 — Character Options 5" "Silurian" joint preset
- **🦎 Silurian preset** (Joint Map → *Silurian preset*, on by default), built with Manifold booleans:
  - **Silurian three-stage knee block** (knees, elbows): a Ø6.0 × 3.0 mm hinge tongue fused to the shin, seated in a slotted U-clevis in the thigh. The clevis is a Ø6.2 × 3.2 mm pocket with a true cylindrical ceiling on the pivot (0.1 mm all round). A Ø1.6 mm pin channel takes a 1.5 mm dowel, and a 45–60° rear relief bevel lets the knee fold past 90°. The fold angle is measured and reported. Knee pin caps are optional.
  - **Disc-and-peg swivel-hinge hub** (shoulders, hips): a separate hub part. Its disc rides in a clevis slot with a pin hole, and a collared, chamfered peg (Ø3.1 × 6 mm, 0.11 mm; hips Ø2.8 mm, 0.15 mm, 0.5 mm root fillet) swivels in the body.
  - **Double-peg ball** (neck, waist): a separate Ø4.9 mm ball with opposing Ø2.8 mm posts and root fillets. One side swivels; the other has a flared bore so it can tilt.
  - **Flanged ankle peg** (ankles / sock tops): a Ø2.2 × 4.5 mm split peg with a 45° chamfered tip and a retaining flange, snapping into a grooved socket with 0.10 mm clearance.
  - Every size is a slider. Seams too small for the full size are scaled down evenly, and the report says so. Every part is checked to be watertight with no overlap.
- **Print tip** on Export and in the preset: print pins flat, or use 1.5 mm steel dowels / brass rod, and mix 10–20% flexible resin into ABS-like resin.
- **Cut Points:** a live 3D view next to the front picture rotates freely all the way round. Pins glide smoothly (hold Shift for fine moves), and the anatomy scan is denser.
- **Joint pictures** in the joint selectors. Mirror fix for left/right pin pairs, and a neck-and-head plug cut that keeps the collar.

### What's new in 0.20.0 — Manifold CSG engine enabled and released
- **🧩 The in-process Manifold CSG engine is now enabled and released:** the CI and Release pipelines build with `--features manifold`, so the shipped binaries compile in the Manifold kernel (manifold3d, C++17) for watertight CSG booleans — ball sockets, range-of-motion relief and pin channels — alongside the native in-process cutter. The engine badge shows **Manifold CSG + BVH + rayon**.
- **🔧 Building from source stays easy:** the plain `cargo build` still uses the native in-process engine so it compiles everywhere with no C++ toolchain. Add `--features manifold` (needs CMake + a C++17 compiler, already on every GitHub-hosted runner) to match the released build.
- Includes everything from 0.19.0 below.

### What's new in 0.19.0 — Native in-process engine
- **⚡ Cuts and checks no longer wait for Blender to start:** plane cuts (torso clamshells, limb cuts), watertight checks and wall-margin scans now run inside ActionCraft, on all CPU cores, in milliseconds — no cold boot and no temporary files between clicks.
- **🖥 Engine & GPU badge** in the status bar shows what is running (native in-process + BVH + rayon) and which graphics adapter draws the window.
- **🧩 Optional faster backends:** `--features parry3d` swaps the built-in spatial index for parry3d's BVH; `--features manifold` adds in-process watertight CSG through the Manifold kernel (needs CMake + a C++17 compiler); `--features wgpu` renders the window with Vulkan / Metal / DirectX 12 instead of OpenGL.
- **🔌 Blender is now a clearly optional fallback / export helper:** scanning, previewing and cutting no longer depend on it; it is kept for legacy imports and final scene export.
- Includes everything from 0.18.0 below.

### What's new in 0.18.0 — Checkpoints as the "bible" + GPU acceleration
- **🔎 Scan options live inside Cut Checkpoints:** the Step 2 tab now shows **Proportion preset** (Classical Adult / Heroic Action Figure / Stylized-Bulky), **Pose / garment mode** (Neutral / A-Pose / T-Pose / Armored), **Material preset** (Resin ABS-Like ≥ 1.5 mm / Filament PLA-PETG ≥ 2.0 mm) and an **AI vision** toggle (Offline Only / Local AI / Online AI) right beside the Front & Side snapshots, with a **↻ Re-Scan Model** button that re-runs the scanner using those choices.
- **🔒 Checkpoints are the single source of truth:** the Cut tab now carries a **"Locked to N approved checkpoint(s)"** badge and an **← Edit Checkpoints** button. Only ticked checkpoints are cut — one plane and one joint anchor each, at the stored coordinate and orientation — and the Blender bridge prints the exact checkpoint IDs it executes (nothing is silently re-added).
- **🖥 GPU acceleration:** Blender now auto-enables the fastest available compute backend (OPTIX → CUDA → HIP → ONEAPI → METAL, CPU fallback) at startup, and the Settings GPU panel shows a live **GPU adapter badge**.
- Includes everything from 0.17.0 below.

### What's new in 0.17.0 — Cut Checkpoints
- **📍 New Step 2 · Cut Checkpoints:** the moment you import an STL, OBJ or GLB, ActionCraft renders clean **Front & Side orthographic snapshots** of the 140 mm figure and runs the offline anatomy scanner (da Vinci 8-head canon + Gray's Anatomy landmarks + arms-down solver) to find the cut points.
- **Approve on the picture:** every detected checkpoint (Neck, Shoulder L/R, Elbow L/R, Wrist L/R, Diaphragm, Waist, Hip L/R, Knee L/R, Ankle L/R) appears as a **tick box on the Front and Side snapshots** with synchronized height lines. Tick to approve, drag a pin to move it (with an **L ↔ R symmetry lock**), or untick to keep it as a muted guide.
- **Move, delete, add:** drag pins, use the synced checklist, **🗑** delete, **➕ Add** any checkpoint, **📐 Snap to da Vinci ratio**, **↺ Reset to auto-scan**, and **Ctrl+Z** to undo. Amber/red **mis-cut guards** flag anything crossing the deltoid/acromion zone, with a one-click **🛠 Fix waist & shoulder cuts**.
- **Hands off to Cut:** **Next → Apply to Cut Options** locks your approved checkpoints and sends them straight to Step 4 · Cut as the authoritative guide (muted points stay as dashed guides).
- Includes everything from 0.16.0 below.

### What's new in 0.16.0 — Joint Map & single-part workflow
- **🗺 Joint Map tab in Step 4:** the left panel now has two tabs, **Joint Map** and **Adjust & Build**. Joint Map shows a small front picture of your body with a **checkbox at every discovered joint**. Click a box to verify it, or use the row checkbox; **✓ Verify all** / **◻ Untick all** help with a quick pass.
- **Joint type for every joint:** each discovered joint has its own **Type** dropdown with all six built-in Character Options-style joints plus your **My Templates** (★). Changing the type clears that joint's tick until you check it again.
- **Verify, move or delete, then Complete:** drag a checkbox on the body picture to move that joint (or nudge it with ← → ↑ ↓ and use **✥ Move** for the full 3D handles). **🗑** deletes a joint (Undo brings it back). A big green **✅ Complete — Build N Joints** button sits right under the picture, builds every ticked joint and skips the unticked ones. Unticked or moved joints ask for a fresh tick, so nothing is built by accident.
- **Work on one body part by itself:** import a single limb or other body part and use Step 3's **🧍 Working on one body part?** card — **✂ Cut this part in half** splits it across its narrow middle into two closed, watertight halves, and **⚙ Add a joint to this part** opens the Joint Map with a joint ready to check. **✨ Auto Cut** on a lone limb does the same cut; a selected part can also be cut on its own with **✂ Cut this part only**. Step 4 no longer needs a whole figure: it shows the part alone with its own joint, cut and Complete buttons.
- **Everything from 0.15.0 is still here:** the big **✨ Auto Cut Body Parts** button in Step 3, one-step Undo, editable preview cuts and the calmer **🛠 More cut tools** fold-out.

### What's new in 0.15.0 — Big, friendly Auto Cut
- **One big Auto Cut button at the top of the Cut step:** **3. Cut** now opens with a bright **✨ Auto Cut Body Parts** button, so the next action is obvious. One click stands the figure upright, finds the neck, shoulders, elbows, wrists, hips, knees and ankles, slices the body into named parts, fills every cut face and keeps every piece watertight. The status bar confirms how many parts are ready and points to Step 4.
- **Works from any starting point:** Auto Cut joins the current figure into one body first, so it works the same on a fresh one-piece scan and on a figure that is already split. **Undo (Ctrl+Z)** brings back the exact figure from before the click.
- **Preview when you want it:** **👀 Preview cuts first** still shows the editable colour-coded rings, pivots and cut planes, and offers **✂ Cut N Parts Now** when you are happy. **👤 Try a one-piece Test Figure** loads the 140 mm sample as one solid piece for a quick try.
- **A calmer Cut panel:** hand drawing, one-off cut presets, custom cut planes, the scanner, the da Vinci Anatomy Guide and the AI assistant now live under **🛠 More cut tools**, folded away until needed.
- **Readable Body Parts Tree at the top level:** the tree, its thickness readouts and the Explode slider sit right below the Auto Cut card, with a big **Next: Add Joints ▶** button once the figure is separated.
- Includes everything from 0.14.0 below (movable icon toolbar, menus, tidier panels).

### What's new in 0.14.0 — A calmer window with movable icons
- **One slim icon toolbar in the 3D view:** the three rows of text buttons are replaced by a floating bar of clear painted icons — Solid, Wireframe, X-Ray, Frame All, Front / Side / Back / Top, Orbit, Pan, Move / Rotate / Scale, Draw Cut Line, Add Cut, Add Ball, Ghost (see-through joints), Symmetry, Frame Selected, Undo, Redo and Delete — with the Explode slider at its right end. Hover any icon for a plain-language tooltip; Undo, Redo and Delete grey out when there is nothing to act on.
- **Move the icons like in Photoshop:** drag any icon onto another spot to move it there. Drag the dotted grip on the left to move the whole toolbar anywhere in the 3D view (double-click the grip to dock it back at the top-left). Right-click an icon to hide it. **View › Customize Toolbar…** (or right-click the grip or an icon) shows every icon: click one to show or hide it, drag to move it, and **Reset to Default** puts everything back. The arrangement is saved in your settings and restored the next time you open ActionCraft.
- **Menus instead of button rows:** the top bar now holds the ActionCraft name, the **Resin / Filament** switch and four menus — **File** (Import, Samples: Test Figure, Limb Block, Tolerance Strip; Open / Save project; Quit), **View** (Frame All / Selected, Camera, Shading, Explode, Step panel / Scene panel switches, Customize Toolbar, Reset Toolbar), **Tools** (AI Brain, References, Design Learner) and **Help** (User Manual, About ActionCraft) — plus the Blender status at the right. Click the Blender status for **Find Blender…**, **Use bundled Blender** and **Reconnect**.
- **Tidier panels:** the Scene panel has an **Import** button and a **+ New** menu for the Test Figure, Limb Block and Tolerance Strip, and **Resize & Orient** starts folded away so every part is visible; the duplicate view styles and Explode slider are gone from it. Step 1 shows a one-line print-profile summary instead of a second material switch, and the da Vinci Anatomy Guide in Steps 3 and 4 starts folded away. **View › Step panel / Scene panel** hides either side panel for a full-width 3D view.
- Includes everything from 0.13.1 below (reliable release builds, AI Brain GPU memory access).

### What's new in 0.13.1 — Reliable release build
- **Release builds fixed:** the optional AI vision helper source (`src/brain/openai.rs`) is now included in the published repository instead of being caught by the `brain/` ignore rule. Fresh checkouts now compile cleanly on Windows, macOS and Linux.
- **GPU acceleration and full memory access:** the AI Brain's **Graphics memory and RAM** setting defaults to Auto, which uses the NVIDIA graphics card when the model fits and shares the card with system RAM when it does not; **Share graphics card + RAM** gives larger models full access to both. GPU diagnostics in Step 1 report the card, window renderer and Blender Cycles devices.

### What's new in 0.13.0 — da Vinci Engine & Anatomy Info System
- **Built-in da Vinci Engine (always offline):** a proportion and joint-axis table grounded in Leonardo da Vinci's *Vitruvian Man* / 8-head canon and *Gray's Anatomy* skeletal landmarks: head top 100%, chin / neck pivot 86–87.5%, shoulder pivot 81–83%, lower ribcage / diaphragm cut 63–65%, elbow hinge 62–64%, pelvic / beltline split 58–60%, hip ball 50–52%, wrist 47–49%, knee hinge 27–29%, ankle rocker 5–6.5%. Select **Classical Adult (7.5–8 Heads)**, **Heroic Action Figure (~7.5–8 Heads, broader shoulders)** or **Stylized / Bulky Outfit**.
- **Live da Vinci Anatomy Guide inside both Cut and Joint tabs:** a collapsible panel shows the selected cut line or joint's **target % height**, **actual % height**, **delta in mm** and **anatomical placement note**, updating live while you drag. Includes **📐 Snap to da Vinci Ratio** per cut line / joint, **🪄 Apply da Vinci Guide to All**, and a full 10-landmark table. **📐 da Vinci overlay lines** are drawn in the 3D viewport and synchronised with your full-resolution reference photos in the Reference Viewer.
- **Torso waist and across-the-shoulder mis-cuts fixed:** flat horizontal torso cuts are **blocked** in the deltoid / acromion band (78–85% of height); shoulder cuts are anchored strictly as vertical / angled **axillary-to-acromion arm-socket planes** positioned medially inside the pectoral / armpit crease, keeping the upper chest and trapezius intact. The torso front/back clamshell stays **continuous** unless you explicitly enable the **Diaphragm / Ab Crunch** split (63–65%, under the pectorals / floating ribs) or the **Pelvic / Beltline** split (58–60%). The one-click **🔒 Lock Torso / Fix Waist & Shoulder Cuts** guard flags and snaps invalid flat waist / shoulder cuts back to valid anatomical boundaries (or turns them off while locked).
- **Blender bridge guard:** the headless auto-splitter uses the same da Vinci windows, emits the Waist / Diaphragm joint only when its split is enabled, keeps the torso continuous when locked, and tags every shoulder pivot with a vertical / angled arm-socket plane. The cut-plane guard is also available as the bridge's `davinci` operation.
- **Private-by-default repository:** `.gitignore` keeps reference photos, local AI config, private logs, build output and test STLs out of Git, so releases stay clean.

### What's new in 0.12.0
- **Guided 5-step workflow:** 1. Pics to 3D (reference pictures, generator, import, material preset *Resin ABS-Like* / *Filament PLA/PETG*, pose / outfit preset, anatomy canon) → 2. Sculpt & Fix → 3. Cut → 4. Add Joints → 5. Test & Export (with *Check Clearances* as its second page). Each step shows only what it needs, and the Test Figure, Limb Block and Tolerance Strip buttons are always one click away in the Scene panel.
- **Classical anatomy canon (offline, no AI):** a built-in landmark table from da Vinci's 8-head canon and *Gray's Anatomy* joint axes, with *Classical Adult*, *Heroic Action Figure* and *Stylized / Bulky* presets. The scanner's joints are blended towards it; height lines and a see-through front reference photo can be shown behind the model. The landmark windows and torso / shoulder guard are now handled by the da Vinci Engine above.
- **Non-destructive cut-line plan:** a Cut Lines list with Auto / AI / Manual tags, mute (eye) toggles, *Clear All Auto-Placed Lines*, *Remove Unlinked Lines*, *Delete Both / Keep Joint (Unlinked)* for linked cuts, *Reset to auto-detect*, and a left/right **symmetry lock** (on by default). Every drag, mute, delete and swap is one Undo step.
- **Check Clearances:** X-Ray / Ghost Mesh slider (0–100%), green / amber / red wall rings with a live mm readout, a full-swing check and one-click **Auto-Fix Containment**.
- **Ball joints:** *+ Ball* places a ball-and-socket (or a **barbell / double ball**, a separate printed bar with cups in both parts) where you click, or on the selected cut line. Sockets use 0.20–0.30 mm (resin) / 0.30–0.45 mm (filament) with a chamfered flex lip and swept movement relief.
- **Optional AI vision assistant:** *Offline Only* (default), *Local AI* (Ollama, LM Studio, llama-server) or *Online AI* (any OpenAI-compatible endpoint). Front and side pictures go as base64 PNG data URLs; the strict JSON answer is clamped, its heights blended in, the joints fitted inside the figure, and any joint the AI would make worse stays at the offline spot. **Test AI Connection** reports models, Ollama version and a test chat with timings. Settings and keys stay in `ai_config.local.json` in ActionCraft's settings folder.
- **Build & Export:** Cancel button and real progress for Blender jobs, *Preview This Joint*, a **pre-flight checklist** (watertight, walls, pin channels) and numbered STLs (`01_Head.stl`, `02_Torso_Front.stl`, `03_Upper_Arm_L.stl` …). The top bar shows **Blender Ready** once the bundled Blender has started.

### What's new in 0.10.2
- **Blue icon and highlights:** the icon's background is a deep blue that sets off the silver figure, and the active step, selected buttons and tools, headings and the selected part use a brighter shade of the same blue (the window stays dark).
- Builds also work while ActionCraft is left open from the same build folder.

### What's new in 0.10.0
- **Arms-down anatomy detection:** figures standing with their arms hanging by their sides (touching or nearly touching sleeves, jackets, kilts or thighs) are now read correctly in **Auto** pose mode, not only when *Arms Down by Side* is chosen. The shoulder cut runs straight down the inside edge of the arm, from the top of the shoulder to the armpit, and arm joints are never pulled into the chest or hips.
- **Interior shoulder containment:** the shoulder disc may move inwards for room while its cut stays on the arm seam; every joint keeps its 1.5 mm (resin) / 2.0 mm (filament) wall through its whole swing.
- **Wrist and hand placement:** the wrist sits just under the cuff (about 48% of the height) at the arm's own depth, and the hand end points are traced along the forearm.
- **Faster Blender scan:** Blender's cross-section scan reads the mesh once (about 11 s instead of 10 minutes on a 5-million-triangle figure), with identical results.
- **`--test-anatomy` check** with an optional headless Blender cross-check (see [Command-line options](#command-line-options)).
- Builds no longer fail when ActionCraft is left open: the running program file is moved aside first.
- **Delete key:** Delete (Backspace on macOS) removes the selected part, joint or cut plane at once (Undo brings it back), or a learned-library item, template or reference picture after a short confirmation. It never fires while you're typing in a box.
- **Everything by mouse:** right-click menus on parts and joints (in the 3D view and the lists), library items, templates and reference pictures (Open, Rename, Duplicate, Reset Transform, Mirror, Hide / Isolate, Delete); right-drag orbits, middle-drag or Shift+right-drag pans, scroll zooms; a **Mouse** toolbar row with Orbit / Pan, Frame Selected, Undo, Redo and Delete.
- **New app icon** on Windows (.exe, installers), macOS (.app / .dmg, `icon.icns`) and Linux (hicolor icons, `Icon=actioncraft`), from `assets/icon.png`.
- **Universal macOS build** (Intel + Apple Silicon in one file, checked with `lipo`) and a more reliable release pipeline.
- From 0.9.0: optional kneecaps, the Hero Hack (HoH) joint preset, anatomical movement stops and the 3D model **Design Learner** ([User Manual](USER_MANUAL.md)).

## The five steps

| Step | What you do |
|------|-------------|
| **1. Pics to 3D** | Add Front / Side / Back / Head reference pictures. Pick an AI generator (Hunyuan3D 2.1, TRELLIS.2, a ComfyUI endpoint, or Meshy / Tripo / Rodin in the cloud), then import the generated model. Every import is cleaned up and scaled to 140 mm. |
| **2. Sculpt & Scale** | **5.5" (140 mm) scale button**, rotate / stand flat on the ground, then Smooth, Push/Pull (Inflate), Flatten/Trim and Crease/Sharpen brushes in the 3D view (radius, strength, invert, X-axis symmetry, 40-step undo/redo). *Add detail* subdivides; Blender *Remesh* and *Fix manifold / close holes*; round-trip through .obj / .stl / .blend. |
| **3. Cut** | **Big friendly Auto Cut:** click **✨ Auto Cut Body Parts** at the top of the step to find the joints and split the figure into watertight body parts in one click: Head, Neck, Torso, L/R Upper Arm, Forearm, Hand, Thigh, Shin and Foot — plus a Pelvis or Abdomen only when you explicitly enable the Beltline or Diaphragm split. Prefer to look first? **👀 Preview cuts first** shows editable colour-coded rings, pivots and cut planes, then **✂ Cut N Parts Now**. A **Body Parts Tree** shows each part under its parent, with a visibility eye, solo, its measured thickness (mm) and an Explode slider. Hand drawing, one-off presets, the scanner, the **da Vinci Anatomy Guide** and the AI assistant live under **🛠 More cut tools**. |
| **4. Place Joints** | **Pivot-anchored:** suggest a joint on every seam, or click a part to drop one. Each joint is centred in its own part's cross-section (never the whole figure), sized to **50–60% of the part's width** within the 5.5" caps and minimum wall, and inserted **1/5 (20%) of the host part's thickness**. Unlocked W/E/R gizmos (Local/World L), X-ray overlays, and exact inputs: diameter, depth (mm and %), X/Y/Z (0.05 mm, ±0.1 nudges), Pitch/Yaw/Roll (0.5°), **Snap to Part Center**, **Align to Limb Axis**, **Mirror Left ↔ Right**, bend and twist limits. Six built-in joint assemblies plus your own templates. |
| **5. Relief, Pose & Export** | **Build Joints & Relief Cuts** sends the parts and joint transforms to Blender: 64-segment hardware and gap-offset sockets at the set depth, seams trimmed, every joint swept through its bend/twist limits with anti-bind relief, then every part re-checked. Pose with sliders (collisions shown red), hollow for resin with drain holes, and export STL (one file per part or one file), OBJ, .blend and .glb. |

### Joint engine (Blender)
Every joint is centred on the measured cut face: its centroid, normal and the limb width on each side. It is sized to **55–70% of the limb width**, shrunk where needed to keep **≥ 1.5 mm (resin) / ≥ 2.0 mm (filament)** of wall. The male part is unioned into the parent, and a clearance-offset cutter (resin 0.15–0.30 mm, filament 0.25–0.45 mm) with a **0.4 mm 45° entry funnel** is subtracted from the mating part.

1. **Mushroom swivel peg + undercut socket** (biceps, thighs, boots, waist): narrow shaft, flared head with a 45° entry chamfer and a 45° retention taper; the socket has a snap lip and an undercut groove for 360° swivel.
2. **Flex-petal ball socket** (neck/head, torso rocker): ball peg with a hollow centre bore; the cup has 4–6 relief slots and, where there's room, a flex gap so it spreads over the ball without splitting.
3. **Disc-and-peg swivel hinge** (shoulders, disc wrists): U-slot and pin hole in the limb, a separate disc-and-peg insert, and a swivel socket in the torso or hand, plus a printable pin.
4. **Single-pin clevis-and-disc hinge** (rocker ankles, simple elbows/knees): a deep U-pocket in the upper limb (cheeks ≥ 1.5 mm), a rounded tongue on the lower limb with 0.20–0.25 mm side clearance, and a 1.5 mm pin through all three layers (1.6 mm clearance in the tongue).
5. **Double-pin knuckle hinge** (deep-bend elbows and knees): pockets in both limbs plus a separate double-disc knuckle with two pin holes and two pins, for bends past 135°.
6. **Barbell pelvis** (hips): hollowed pelvis core, leg cut-outs, and an internal double-ball barbell that both thighs snap onto through slotted cups with a spread slot.

**High-poly standard:** every round part and cutter (pegs, shafts, balls, cups, sockets, discs, pins and pin holes) uses **64 segments around** and **32 rings** on balls, cups and mushroom heads. Every chamfer, step and lip is rounded with a small multi-segment fillet (0.15 mm, 4 segments), so carved cavities and holes come out round rather than faceted. Nothing is decimated. Results are smooth-shaded. An optional *Smooth limbs first* setting voxel-remeshes coarse limbs (and projects them back onto their sculpted shape) before the cuts.

Booleans use Blender's **Manifold** solver. Afterwards every part is triangulated, zero-area faces and loose bits are removed, normals are fixed, and each part is checked for watertightness and self-intersections. A part that isn't closed gets one more Manifold pass. The result is then **saved, reopened and checked again**, and any piece still open there is repaired, so the report describes the file you'll print. The full 19-joint test figure comes out watertight with no self-intersections.

**Explode view** follows the anatomy: each limb piece slides out along its own joint axis, and inserts, knuckles and pins stay halfway between the two parts they join, so pegs line up with their sockets.

### Custom joint templates ("My Templates")
- **Import Custom Joint Template** (in *4. Add Joints*) accepts `.stl`, `.obj`, `.glb` or `.blend`:
  - **Single mesh:** upload just the male part. Blender makes the matching socket cutter by growing it outward along its normals by the active profile clearance (Resin 0.15–0.30 mm, Filament 0.25–0.45 mm) and adding a smooth 0.4 mm 45° entry funnel. The cutter is rebuilt at the final size whenever the template is applied, so the clearance is always exact.
  - **Paired:** upload a male part, a female socket / negative cutter and an optional centre insert / pin, or one `.blend` with objects named `Male`, `Cutter`, `Insert`. Their exact alignment and built-in tolerances are kept.
- **Setup preview:** drag the white pivot dot (it sits on the cut plane), the yellow insertion / swivel axis and the cyan hinge axis. Quick buttons: *Set Pivot Center*, *Pivot to base*, *Flip Insertion Axis*, *Align Hinge Axis*, axis presets and number fields. Set the name, how it moves (swivel / hinge / ball, with a range for hinges and balls) and the default sizing.
- **Library:** templates are saved to `%APPDATA%/ActionCraft/templates/joints/<name>/` (on Linux/macOS, the matching config folder). Each holds `male.obj`, `cutter.obj`, optional `insert.obj` and `template.blend` (all in template space: pivot at the origin, +Z = insertion, +X = hinge), plus `manifest.json` and an auto-rendered `thumb.png`.
- **Sizing:** *Auto-fit* scales the template to 55–70% of the limb's local width while keeping the minimum wall (≥ 1.5 mm resin, ≥ 2.0 mm filament). *Exact 1:1 mm* keeps its real dimensions and pin holes, and warns if the wall gets too thin.
- **Use:** templates appear under **My Templates** in the Add Joints tab and the joint-type picker (★). They work with the move/tilt handles, automatic cutting, Blender union and subtraction, the range-of-motion check and swing arcs. `.acraft` projects record which templates they use.

### Selecting and transforming joints and cut planes (Cut / Add Joints)
- **Click to select** any joint dot or cut plane in the 3D view. The selection gets a white outline and a label, and **Esc** deselects. Camera orbit is switched off while you drag a gizmo handle, so the view never fights your drag.
- **Gizmo:** **Move (W)** arrows, **Rotate (E)** rings and **Scale (R)** handles (scale = joint size, or how far a cut plane reaches), in **World or Local space (L)**. Local follows the joint's own hinge / side / direction axes, so you can slide or tilt along an angled limb. Hold **Ctrl** while moving to snap to a 0.05 mm grid.
- **X-ray ghosts:** joints and cut planes are depth-tested against the model. Parts hidden inside a limb show as hollow halo markers and dashed rims, so a pivot buried in the arm, or a slice through a part, stays visible.
- **Precision Transform panel:** position X / Y / Z in mm (0.05 mm drag step), **±0.1 / ±0.5 mm** nudge buttons, arrow keys to nudge (0.1 mm; Shift 0.5 mm; Ctrl 0.05 mm; PageUp/PageDown for Z), rotation **Pitch / Yaw / Roll** (0.5° step) with **0° / 15° / 45° / 90°** snap buttons, and size.
- **Linked Cut-and-Joint Sync:** on, the cut plane follows the joint pivot (moving the cut moves the pivot too). Off, place the cut and the socket independently; a dashed line shows the offset.
- **Mirror Left ↔ Right** copies position, angle, size, range of motion and cut placement to the matching joint (or cut plane) on the other side.
- **Non-destructive:** all of this only edits the preview list of joints and the *pending cut planes*. Nothing is cut and Blender isn't run until you click **Apply Cuts** or **Apply Joints**.

### Joint sizes and placement for 5.5-inch figures
- **Sized from the limb, not the figure:** each joint is measured across the limb's own cross-section, perpendicular to the limb. It aims for about 57% of that width (always inside 50-65%), keeping walls of at least 1.5 mm (Resin) or 2.0 mm (Filament). Joints never get as fat as the limb.
- **5.5-inch caps** (scaled to your figure's height when it isn't 140 mm):

  | Joint | Size range |
  |---|---|
  | Wrists / Ankles | 3.0 – 4.5 mm |
  | Elbows / Knees | 4.5 – 6.5 mm, with a 1.5 mm pin |
  | Bicep / Thigh swivels | 4.0 – 6.0 mm |
  | Shoulders / Neck | 5.5 – 8.0 mm |
  | Pelvis / Hips | 6.5 – 9.0 mm |

  If a limb is too thin for the smallest size, the joint shrinks to keep the walls and the scan lists it under *Thin spots*.
- **Your controls:** the **Joint Scale Multiplier** (0.5–1.5×) scales the automatic size. Switch Size to **Exact** for a fixed **Diameter**, and use the **Depth** slider to set how deep the peg or ball sits. Hand-set sizes, depths and positions survive a re-scan.
- **Where each joint goes (like store-bought figures):**
  - Neck: a ball sitting at the base of the skull.
  - Shoulders: a disc-and-peg swivel hinge recessed inside the deltoid cap.
  - Biceps and thighs: a flat, level swivel cut just below the shoulder or hip.
  - Elbows and knees: pin hinges on the bend line, with relief cut at the back.
  - Hips: a T-bar / barbell sitting in a hollowed pelvis.
  - Wrists and ankles: a disc-and-peg or a rocker hinge.

### Manual joint placement and range of motion
- **Move joints by hand:** select any suggested joint, or add one with *Add joint at selected part*. In the 3D view, drag the red/green/blue arrows to move it along X/Y/Z, the centre dot to move it freely, the yellow handle to tilt its direction and the cyan handle to spin the hinge (pin) axis. Everything also has number boxes and angle sliders.
- **🎯 Center in Limb** slices the limb with the joint plane and finds the outline of its cross-section. It moves the pivot to the outline's centre (the limb's centre line), re-sizes the joint and reports the local limb width and the wall left around the socket.
- **Lock:** hand-placed joints are locked automatically (or use the lock button). A new anatomy scan or a change of print profile leaves locked joints exactly where you put them.
- **Cut from the joint:** each joint's cut is worked out from its own pivot and direction, so you don't need to cut first. *Cut plane shift* gives a manual override, and *Cut & build just this joint* applies a single joint.
- **Applying cuts and joints:** *Apply Joints* sends every finished or hand-adjusted joint to Blender, running in the background.
  - The cut plane comes from the joint's pivot and direction, unless you moved it yourself.
  - Blender slices the figure into closed (watertight) parts and recesses the hardware inside the limb. The pegs, balls, discs and pins are smooth 64-segment shapes.
  - Every socket, cup and clevis pocket is opened by the tolerance gap for your material: 0.15–0.30 mm for Resin, 0.25–0.45 mm for Filament. A profile value outside that range is pulled back into it.
- **Range of motion:** each joint has **Min / Max** limits for how it moves:
  - Elbows, knees and ankles: **bend**.
  - Shoulders and wrists: bend plus **twist** on their peg.
  - Neck ball: bend plus **side swing**.
  - Waist: **twist**.
  - Hips: kick plus **spread**.
  - Biceps, thighs and boots: round swivels turn freely, so their twist check is off unless you set one.

  Bends show as an orange arc in the view, and twist / swing / spread as a cyan arc (*Show all swing arcs* for every joint).
- **Anti-bind relief:** with *Clear range of motion* on, Blender swings each joint through all of its ranges in 10° steps. It looks for binding against the part the limb fits into, that part's own parent, and any loose part near the joint (armour, belts, accessories).
  - Wherever the limb would cut in, Blender carves rounded relief in 2.5° steps. The cutter is the limb end grown by the joint's clearance, so a running gap is left.
  - It repeats until the whole range is free (up to three passes). If a hinge still binds, it opens the clevis pocket in 0.05 mm steps, never past the material's largest gap.
  - Every cut is checked for closed geometry and redone or skipped if it would remove too much. Before the parts come back to the viewport, each one is checked, saved, re-opened and re-checked.
  - On the 19-joint test figure, all 14 moving joints swing freely through their full ranges and every part is watertight. A loose knee armour plate in the swing path got its own relief.

### Full quality, live status and bigger AI models
- **Imports keep the original quality**: every vertex and face, with no decimation, welding or remesh unless you ask. Built-in STL/OBJ loading runs in the background.
- **Status bar** at the bottom: a spinner, what's running (loading, Blender jobs, AI Brain steps), elapsed time and a progress bar.
- **AI Brain memory modes**:
  - **Auto**, **Graphics card only**, **Share graphics card + RAM** (CPU offload, so models bigger than the card run, more slowly), **Spread over all NVIDIA cards**, and **Processor + RAM only**.
  - Auto shares straight away when an agent needs more VRAM than the card has, and retries with RAM sharing after a CUDA out-of-memory error.
  - Agents that fit only by sharing are marked "Runs by sharing graphics card + RAM".
  - Agents always run at full quality (no mesh simplification; 512 octree / 2048 textures).

### Collector-kit construction (shells, rods, assembly sheets)
Built to the same patterns as printed 5.5" collector figure kits:
- **Front / back clamshell torso and pelvis** (Step 5):
  - The shells split on a plane facing the front, and the joint sockets stay inside as cavities, so shoulder discs, the neck post and hip T-bars are sandwiched when the shells close.
  - 2–4 (default 3) **registration pins** (1.50 mm × 2.20 mm, 45° bullet tip) sit on the back seam. They're placed asymmetrically in solid areas clear of the cavities, so the shells close only one way.
  - The front shell gets chamfered sockets (+0.15 mm radial / +0.25 mm axial for resin, +0.25 / +0.35 mm for filament) and optional glue relief rings.
- **Garment-preserving recesses** (per joint): a collar, cuff, robe hem or boot-top rim past the seam stays whole on its shell. The limb keeps a core plug of the set diameter, with a matching well and the running gap.
- **Pins: 1.5 mm craft rod or 3D-printed pins** (globally and per joint):
  - Rod settings: printed hole diameter (1.60 mm default for resin, 1.45–2.20 mm, presets 1.55 / 1.60 / 1.65 / 1.75), seal-cap counterbores (0.40 mm deep per outer side; diameter adjustable).
  - Blender measures each joint's true outer width, giving the rod cut length = width − 2 × seal depth − 0.15 mm.
  - Printed pins are 64-segment chamfered barrels sized to the material's clearance. **Export printable pin pack** lays them all on one STL plate (upright for resin, flat for filament).
- **Assembly sheet** (PNG / JPG): numbered steps (left / right share a number) on colour-blocked zones, arrows, red **+** pin marks, and a step list with exact rod lengths or printed-pin sizes and clamshell notes. Exploded / assembled, shading and background toggles.
- **Joint & Shell Reference Viewer** (📚 References): your own reference sheets at native resolution (only limited by the GPU's largest texture), sRGB with mipmapped filtering, zoom and pan, beside the 3D view. Pictures stay in your local references folder.
- **Zero-decimation imports:** STL / OBJ / GLB / glTF / FBX / .blend load with every vertex and face (only exactly identical STL corners are shared). Fixing and remeshing are opt-in, with a **Before / After triangle count**.
- **GPU diagnostics for hybrid laptops:** NVIDIA driver (nvidia-smi / NVML, also its default install folders), all display adapters (Windows WMI/DXGI, lspci, system_profiler), Vulkan devices, the OpenGL renderer drawing the window, PyTorch CUDA in each AI agent, and Blender Cycles devices. Includes **Copy GPU Diagnostics** and Windows *Graphics settings › High performance* guidance.

### Always available
- **Real-time 3D viewport:** orbit, zoom and pan; Solid, Wireframe and X-Ray views; show or hide each part; explode view; a 140 mm scale bar.
- **📐 Resize & Orient:** Rotate X/Y/Z buttons (±90°, 180°) and fine rotation, *Auto-align to ground & centre* (lowest point on Z = 0), height presets for **5.5" (140 mm)**, **6" (152 mm)** and **3.75" (95 mm)** or any size in mm or inches (aspect ratio locked), a live **W × D × H** ruler, and *Apply transforms in Blender* (`transform_apply`).
- **🧠 Offline Anatomical & Geometric Auto-Segmentation Engine** (Step 3, behind the big **✨ Auto Cut Body Parts** button): 100% built in, with no model download. It's a multi-pass solver: canonical orientation and bilateral symmetry, tracing to the five limb extremities, then fusion of surface-anatomy landmarks with cross-section pinches (neck pivot 85–87% of height, shoulder 81–83%, elbow 52% and wrist peg 88% of the shoulder–wrist span, waist 60–62%, hip 50–53%, knee 27–29%, ankle 5–7%). Each joint is snapped to the limb's centre and classified as Hinge, Ball-and-Socket, Swivel Peg or Clamshell Cavity. **Auto Cut** joins the body, finds the cuts and separates it in one click; **👀 Preview cuts first** still shows colour-coded rings and pivots before anything is cut. Three **Body & outfit presets**:
  - **Standard / Form-Fitting**
  - **Armored / Bulky Outfits & Robes:** finds armour rims (pauldrons, gauntlet cuffs, greaves, hems), adds garment-preserving recessed pockets, and suggests clamshell torso and pelvis cavities. It falls back to canonical proportions when a robe hides the legs.
  - **Stylized / Creature**

  Blender runs a second solver (`autosplit`): geodesic Dijkstra limb tracing with bridging between shells, and BVH ray-cast cross-section profiling. Its joints are averaged in where the two agree. An **optional local vision helper** can also refine the joints: a local ONNX / MediaPipe pose model, or a local Ollama endpoint (localhost only). It's off by default and never downloads anything.
- **✏ Manual Surface Draw Tool** (viewport toolbar, next to Move / Rotate / Scale): draw cut lines or lassos on the mesh with a mouse, pen or touch, with orbit off while drawing. Live smoothing (Laplacian + Chaikin + Catmull-Rom) and **Node spacing** of 0.5–2.0 mm give clean nodes snapped to the surface. A **Stroke Smoothness** slider and draggable control nodes let you refine the line. Three modes:
  - **Through-Cut**, with **Mirror X**
  - **Garment-Preserving Recessed Pocket**
  - **Clamshell Seam**

  **Enter** applies, **Esc** clears, **Ctrl+Z** undoes. Flat lines are cut locally into watertight parts; curved ribbons, wells and pinned clamshells are done in Blender (`draw_cut` / `clamshell`).
- **🔍 Anatomy Scanner & joint suggestions** (in *Cut* and *Add Joints*): finds the neck, shoulders, biceps, elbows, wrists, waist, hips, upper thighs, knees, boots and ankles, then suggests Character Options–style articulation:
  - Biceps / thighs / boots / waist → **Mushroom Swivel Pegs**
  - Neck / head → **Flex-Petal Ball Socket**
  - Shoulders / wrists → **Disc-and-Peg Swivel Hinges**
  - Elbows / knees → **Double-Pin Knuckle Hinges**; ankles → **Single-Pin Clevis Hinge**
  - Hips / pelvis → **Barbell Pelvis**
  - Colour-coded ghost cut planes and markers appear in the 3D view. Drag a marker to move it, switch spots on or off, change a joint type, then click **Apply All Suggested Cuts & Joints**. ActionCraft makes the cuts, and Blender builds every joint in one batch.
  - Scanners: the offline engine (instant, always available), the Blender cross-section scanner, and the optional local vision helper. Since v0.8.0 no anatomy scanner needs a download: the old UniRig / Instance-Rig downloads were removed.
- **💡 AI Brain:** checks your graphics card, Python and Git, recommends free offline picture-to-3D agents (TripoSR, Hunyuan3D-2 mini / multi-view / 2.1, Stable Fast 3D, TRELLIS), and downloads, installs, runs or removes them in one click.
- **One-click samples:** the **Test Figure** (16-part 140 mm mannequin), a **Limb Block** (peg and socket at your current gap) and a **Tolerance Calibration Strip** (pegs and rings stepping through gaps in 0.05 mm steps).
- **Resin / Filament toggle** in the top bar:
  - **Resin:** gaps 0.15–0.30 mm, ~0.20 mm swivel, 0.25 mm hinge, 1.5 mm pin holes, optional ~80/20 tough-flexible resin blend preset.
  - **Filament:** gaps 0.25–0.45 mm, minimum walls ≥ 1.6–2.0 mm.
- Import **.stl, .obj, .glb/.gltf, .blend** (plus .ply and .fbx through Blender). Drag-and-drop works too.

## Getting started

### 1. Blender (bundled; the background engine)
The release packages include **Blender 4.5 LTS** in their own `blender/` folder (unchanged, with Blender's GPL licence and notices), so there is nothing else to install. The exceptions are Windows x86 and Linux ARM64, which have no Blender builds, and the `.rpm` / Arch packages, which use the distribution's `blender` package. A Blender you pick with **Find Blender…** (or `BLENDER_PATH`) always takes priority; **↺ Use bundled Blender** switches back. Build scripts: `scripts/build.ps1 -BundleBlender` and `BUNDLE_BLENDER=1 scripts/build.sh` (optionally `-BlenderSeries` / `BLENDER_SERIES`, or a local `-BlenderDir` / `BLENDER_DIR` / `BLENDER_APP`).
- Using your own Blender instead: install [Blender](https://www.blender.org/download/) **4.2 or newer** (tested with 4.5 and 5.3). Any install method works: the installer, the Microsoft Store, the Mac App Store or `.dmg`, Steam, Snap, Flatpak, or a distro package.
- ActionCraft looks in the usual install folders, on `PATH`, and in the `BLENDER_PATH` environment variable. If it can't find Blender, click the Blender status in the top bar, choose **Find Blender…** and pick `blender.exe` (Windows), `Blender.app` → `Contents/MacOS/Blender` (macOS) or the `blender` program (Linux). The choice is remembered.
- The built-in tools (viewport, sculpting, cutting, anatomy scan, STL/OBJ import and export) work without Blender. Joints, remeshing, hollowing, `.glb`/`.blend` import and `.blend` export need it.

#### Running Blender headless
ActionCraft never opens Blender's window. Each job runs Blender in background mode with factory settings, so your own Blender preferences and add-ons are never touched:

```
blender --background --factory-startup --python actioncraft_bridge.py -- job.json
```

The bridge script is built into ActionCraft and written to a temporary folder when needed, so there's nothing to install inside Blender. To check that a Blender install works headless (for example on a Linux machine without a desktop session, or over SSH), run:

```bash
blender --background --factory-startup --python-expr "import bpy; print(bpy.app.version_string)"
```

- **Pick a specific Blender:** set `BLENDER_PATH` to the program, e.g. `export BLENDER_PATH=/opt/blender-4.2/blender` (Linux/macOS) or `setx BLENDER_PATH "C:\Program Files\Blender Foundation\Blender 4.2\blender.exe"` (Windows). A Blender picked with **Find Blender…** in the app takes priority over `BLENDER_PATH`.
- **Linux without a package manager:** download the Linux `.tar.xz` from blender.org, unpack it (e.g. to `/opt/blender`) and point `BLENDER_PATH` at `/opt/blender/blender`. Headless runs don't need a display server.
- **macOS:** the program is inside the app bundle: `/Applications/Blender.app/Contents/MacOS/Blender`.
- Jobs run one or two at a time, and each one prints progress lines starting with `[ActionCraft]`. Building every joint with range-of-motion relief on a full figure takes several minutes.

### 2. Install ActionCraft
Download the file for your computer from the [Releases page](https://github.com/Arrestis/ActionCraft/releases):

| System | Download | Notes |
|---|---|---|
| **Windows 10 / 11, 64-bit (most PCs)** | `…-windows-x64.msi` or `…-windows-x64-setup.exe` · `…-windows-x64-portable.zip` | The `.msi` / `-setup.exe` installs with a Start-menu shortcut. The portable `.zip` runs from any folder. |
| **Windows 10 / 11, 32-bit** | `…-windows-x86.msi` / `-setup.exe` / `-portable.zip` | For older 32-bit Windows. |
| **Windows 11 on ARM** (Snapdragon etc.) | `…-windows-arm64.msi` / `-setup.exe` / `-portable.zip` | Native ARM64 build. |
| **macOS, any Mac** | `…-macos-universal.dmg` | One app for Apple Silicon and Intel. `…-macos-apple-silicon.dmg` and `…-macos-intel.dmg` are smaller. |
| **Linux, any distro** | `…-linux-x64.AppImage` / `…-linux-arm64.AppImage` | `chmod +x` it and run. Works on Ubuntu, Debian, Fedora, Arch, openSUSE, Mint, Zorin and others (glibc 2.35+). |
| **Debian / Ubuntu / Mint / Zorin** | `…-linux-x64.deb` / `…-linux-arm64.deb` | `sudo apt install ./ActionCraft-…deb` (pulls in the graphics and window libraries it needs) |
| **Fedora / RHEL / openSUSE** | `…-linux-x64.rpm` / `…-linux-arm64.rpm` | `sudo dnf install ./ActionCraft-…rpm` (or `zypper install`) |
| **Arch / Manjaro** | `PKGBUILD` | `makepkg -si` in a folder with the PKGBUILD (builds from the tagged source). |
| **Any Linux, just the program** | `…-linux-x64.tar.gz` / `…-linux-arm64.tar.gz` | Unpack and run `./actioncraft`. |

**Program-only archives** (small, no Blender inside; ActionCraft uses the Blender you already have): `…-windows-x64.zip`, `…-windows-x86.zip`, `…-windows-arm64.zip`, `…-macos-arm64.tar.gz`, `…-macos-x64.tar.gz`, `…-macos-universal.tar.gz`, `…-linux-x64.tar.gz` and `…-linux-arm64.tar.gz`. Each holds just the program, `LICENSE`, `README.md` and `USER_MANUAL.md` (Linux adds its desktop entry and icon). The Linux x64 `.deb` and `.AppImage` include Blender 4.5 LTS; the `.rpm` and ARM64 packages use your distribution's Blender.

Every file has a matching `.sha256`, and `SHA256SUMS.txt` lists them all (`sha256sum -c SHA256SUMS.txt --ignore-missing`).

**Windows notes:** the builds aren't code-signed yet, so SmartScreen may say *Windows protected your PC*. Click **More info → Run anyway**. The installers put ActionCraft in *Program Files* and add a Start-menu shortcut; uninstall it from *Settings → Apps*.

**macOS Gatekeeper:** the app is ad-hoc signed but not notarised. The first time, **right-click ActionCraft.app → Open → Open** (or go to *System Settings → Privacy & Security → Open Anyway*). If macOS says the app is *damaged*, run `xattr -dr com.apple.quarantine /Applications/ActionCraft.app` once.

**Linux AppImage / FUSE:** AppImages need FUSE 2. On Ubuntu 22.04+ install `libfuse2` (`sudo apt install libfuse2`, or `libfuse2t64` on 24.04+); on Fedora, `fuse-libs`. Without FUSE, run `./ActionCraft-….AppImage --appimage-extract-and-run`. ActionCraft also needs a working OpenGL driver and the desktop's file-chooser service (`xdg-desktop-portal`), which every desktop distro has.

### 3. Build it yourself
You need [Rust](https://rustup.rs/) (stable). On Linux you also need the windowing development packages: `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev libegl1-mesa-dev` (Debian/Ubuntu) or `sudo dnf install gcc libxkbcommon-devel wayland-devel libX11-devel mesa-libGL-devel mesa-libEGL-devel` (Fedora).

```bash
git clone https://github.com/Arrestis/ActionCraft.git
cd ActionCraft
cargo run --release          # build and start
cargo test                   # run the tests
```

To make the installers on your own machine (output goes to `dist/`):

| Platform | Command | Makes | Extra tools |
|---|---|---|---|
| Windows x64 | `pwsh scripts/build.ps1` | `.msi`, `-setup.exe`, `-portable.zip` | [WiX](https://wixtoolset.org/) (`dotnet tool install --global wix`) for `.msi`, [NSIS](https://nsis.sourceforge.io/) for `-setup.exe` |
| Windows x86 / ARM64 | `pwsh scripts/build.ps1 -Target i686-pc-windows-msvc` · `-Target aarch64-pc-windows-msvc` | same | the Visual Studio C++ build tools for that CPU (*MSVC … ARM64 build tools* for ARM64) |
| macOS | `scripts/build.sh aarch64-apple-darwin` · `x86_64-apple-darwin` · `universal-apple-darwin` | `.app` (zipped) + `.dmg` | Xcode command-line tools |
| Linux (x64 or ARM64, built natively) | `scripts/build.sh` | `.AppImage`, `.deb`, `.rpm`, `-portable.tar.gz`, `PKGBUILD` | `cargo install cargo-deb cargo-generate-rpm` (installed automatically if missing). `appimagetool` is downloaded automatically. |

### Releases (GitHub Actions)
- **`.github/workflows/ci.yml`** builds and tests on Windows, macOS and Linux for every pull request and push, and compile-checks Windows x86 / ARM64 and Intel macOS.
- **`.github/workflows/release.yml`** makes the whole release by itself; there is no release script to run. Every build command, Linux system library and packaging step is written out in that one file. To release:
  1. set `version = "1.0.0"` in `Cargo.toml` and commit it (the workflow stops if the tag and this version differ);
  2. `git tag v1.0.0` and `git push origin v1.0.0`.

  The run creates the release (as a draft) if it doesn't exist, builds every target, and **force-uploads** each file with its `.sha256` the moment it is built (`gh release upload --clobber`, with the built-in `GITHUB_TOKEN`, `permissions: contents: write`). It then reads the release back and checks every file is there at this run's size, rebuilds `SHA256SUMS.txt` and publishes. Tags with a dash (`v1.0.0-beta.1`) are published as pre-releases.

  **Re-running is safe:** re-run a failed job, re-run the whole workflow, or move the tag and push it again (`git tag -f v1.0.0 && git push -f origin v1.0.0`): files with the same name are replaced, never duplicated, and the release text is refreshed. **Exception:** this repository has GitHub's *immutable releases* setting on, which locks a release's tag and files the moment it is published. Overwriting then works only while the release is still a draft (e.g. re-running a failed job); for a published version the workflow stops with a clear message, and you release a new version number instead. Start it by hand (Actions → Release → Run workflow) to test everything without publishing: the files are kept as workflow artifacts for 7 days.

  | Files | Rust target | Runner | Format |
  |---|---|---|---|
  | `windows-x64` | `x86_64-pc-windows-msvc` | `windows-latest` | `.zip` |
  | `windows-x86` | `i686-pc-windows-msvc` | `windows-latest` | `.zip` |
  | `windows-arm64` | `aarch64-pc-windows-msvc` | `windows-latest` (cross-compiled) | `.zip` |
  | `macos-x64` | `x86_64-apple-darwin` | `macos-latest` (cross-compiled) | `.tar.gz` |
  | `macos-arm64` | `aarch64-apple-darwin` | `macos-latest` | `.tar.gz` |
  | `macos-universal` | `x86_64-apple-darwin` + `aarch64-apple-darwin` (merged with `lipo -create`, verified with `lipo -info`) | `macos-latest` | `.tar.gz` |
  | `linux-x64` | `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` |
  | `linux-arm64` | `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` |

  The Linux job also installs its own `.deb` on the clean runner and opens the window on a virtual screen, as a check that the package brings every graphics library the program needs (the picture is kept as `linux-*-launch-test`). The same run also tries to make the Windows and macOS installers with Blender inside (`.msi`, `-setup.exe`, `-portable.zip`, `.dmg` incl. Universal) and an Arch `PKGBUILD`; if one of those fails, the release still goes out.

#### Platform limits
- **Windows 10 and 11.** Rust's standard Windows targets (`x86_64`/`i686`/`aarch64-pc-windows-msvc`) need Windows 10 or newer since Rust 1.78; Windows 7/8 would need the experimental `*-win7-windows-msvc` targets, which the release doesn't use.
- **Windows C runtime** is linked statically (`.cargo/config.toml`), so the `.exe` doesn't need the Visual C++ Redistributable.
- **Linux builds are dynamically linked against glibc** and built on Ubuntu 22.04, so they run on glibc 2.35 and newer. The window's OpenGL/EGL, Wayland and X11 libraries are loaded from the system at run time (that is what makes each computer's graphics driver work), so the `.deb` and `.rpm` list them as dependencies and install them if missing.
- **macOS** archives need macOS 10.12+ (Intel) or 11+ (Apple Silicon), Rust's defaults. They are ad-hoc signed, not notarised.
- **Linux file dialogs** go through `xdg-desktop-portal` (rfd's default), not GTK, so no GTK libraries are needed to build or run.


### Command-line options
- `--screenshot <file.png>`: start, draw about 120 frames (and wait for the Blender check), save a picture of the window and exit. Used for automated checks.
- `--scan`: run the anatomy scan on start (handy with `--screenshot`).
- `--ai-brain`: open the AI Brain window on start.
- `--autosplit-demo [armored|stylized]`: one-piece Test Figure with the offline auto-split preview in Step 3.
- `--auto-cut-demo [armored|stylized|split]`: the big friendly Auto Cut in one click, from a one-piece Test Figure (default) or from the already-split sample (`split`); the result is shown in Step 3.
- `--auto-cut-undo-check`: runs Auto Cut on the one-piece Test Figure, undoes it and redoes it, and prints the part and triangle counts (1 part → 15 parts → 1 part → 15 parts).
- `--body-map-demo [edited]`: opens Step 4's Joint Map on the Test Figure with all 15 discovered joints; `edited` shows checked, unticked, re-typed, moved and deleted states side by side.
- `--body-map-check`: scripted Joint Map check: discovers the joints, changes one type, moves one, deletes one, ticks the rest, clicks Complete and prints the part / watertight result; then does the same for a lone limb.
- `--limb-demo [map|cut]`: loads one limb (Forearm L, 140 mm) on its own, either on Step 4's Joint Map (default) or on Step 3's single-part Cut card (`cut`).
- `--limb-auto-cut-check`: runs Auto Cut on a lone limb, prints the two watertight halves and the joint discovered on their seam, then undoes the cut.
- `--draw-demo [--curved] [--apply]`: draws a cut line across the forearm with the Manual Surface Draw Tool (mirrored), and applies it (curved: through Blender).
- `--manual [section] [search words]`: open the User Manual on start (e.g. `--manual 4 "drain hole"`).
- `--test-ai [file] [--mock] [--base URL] [--model ID]`: AI vision end-to-end check: offline scan, connection test, front/side pictures to the model, JSON validation, projection onto the mesh, shoulder/hip wall margins. `--mock` uses a built-in test server; an unreachable server falls back to the offline result. `ACTIONCRAFT_AI_KEY` sets an API key.
- `--delete-demo`: deletes a part and a joint like the Delete key, undoes and redoes them, and reports the result (with `--screenshot`).
- `--toolbar-demo`: moves, hides, shows, saves and resets toolbar icons the way dragging and Customize Toolbar do, reports the result in the status bar, and leaves a rearranged toolbar on screen for the picture (session only, nothing is saved).
- `--customize-toolbar`: start with **Customize Toolbar** open in the 3D view (handy with `--screenshot`).
- `--test-anatomy <file> [--pose auto|arms-down|tpose] [--check-shoulders]`: no window; scans a figure at full resolution, prints the pose, part sizes at 140 mm, landmarks and Auto-Detect joints, cross-checks the arm seams with headless Blender (if found), and with `--check-shoulders` checks every joint's wall through its swing. Exits with an error if anything breaks through.

## How it works

```
ActionCraft (Rust + egui)                      Blender (background)
 ├─ viewport, sculpt brushes, plane cuts  ──►  blender --background --factory-startup
 ├─ samples, STL/OBJ read & write              --python actioncraft_bridge.py -- job.json
 └─ jobs: import / check / remesh /       ◄──  result.json + OBJ (Y-up, mm, one object per part)
          hollow / joints / transform /
          anatomy / skeleton / export
```

- `src/mesh.rs`: mesh data, sample generators, STL/OBJ, manifold check, 140 mm scaling, capped plane cuts, sculpt brushes
- `src/render.rs`: the software 3D viewport (flat shading, wireframe, X-ray, explode, pose)
- `src/toolbar.rs`: the floating, movable icon toolbar of the 3D view (drag to reorder, hide / show, Customize Toolbar, saved layout)
- `src/blender.rs` + `blender/actioncraft_bridge.py`: Blender detection and the background worker
- `src/app.rs`, `src/ui.rs`, `src/tabs.rs`: app state, window layout and the five workflow tabs
- `src/settings.rs`: print profiles, joint types, generator choices, saved settings
- `src/anatomy.rs`, `src/scan_ui.rs`: anatomy scanner, joint suggestions, resize & orient
- `src/body_map.rs`: Step 4's Joint Map (body picture, joint checkboxes, type dropdowns, verify / move / delete, big Complete) and the single-part cut / joint workflow
- `src/brain.rs`, `src/brain_ui.rs`: the AI Brain (offline picture-to-3D agents)
- `src/autoseg.rs`: Offline Anatomical & Geometric Auto-Segmentation Engine (knowledge base, presets, solver)
- `src/draw_cut.rs`: Stylus-Friendly Manual Surface Draw Cutting Tool
- `src/vision.rs`: optional local ONNX / MediaPipe / Ollama vision helper
- `src/manual.rs` + `USER_MANUAL.md`: the built-in User Manual (**?** button / F1), with search and diagrams

Units are millimetres throughout. Exported STLs are Z-up, as slicers expect.

## Status

This is an early version. In the current build:
- Offline agents run through the AI Brain. Cloud generators (Meshy, Tripo, Rodin) and ComfyUI are not wired up yet.
- The picture-to-3D AI agents need Python 3.10 or 3.11 and Git. TRELLIS is a heavy install; Linux works best for it. Finding joints needs none of this.
- The collision check during posing is an estimate, so print the Tolerance Strip once to confirm gaps for your printer and material.

## Credits

The built-in **Captive Ball Peg** and **Knuckle Pin Hinge** joints follow the retaining joint designs of *NunnBreakable Figure Joints 1.1.150 (Retention Fix)*, a GPL-3.0-or-later Blender add-on: the ball/socket capture sizing (`solve_ball_center`, `_capture_target`), the four flex slits, the tilt relief round the stem, the three-knuckle pin hinge and its bend notches. A snap undercut is a geometric feature, not proof of a good material fit, so print one joint first.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
