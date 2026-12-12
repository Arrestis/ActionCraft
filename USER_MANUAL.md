# ActionCraft User Manual

ActionCraft turns pictures of a character into a **5.5-inch (140 mm) action figure** that you can 3D print and pose. It cuts the figure into parts, adds joints like the ones in store-bought figures, makes sure every limb can bend without catching, and saves files ready for your printer.

You don't need to know 3D modelling. This guide walks you through every step in plain words.

> **Tip:** You can read this manual inside ActionCraft at any time. Click the **?** button in the top-right corner of the window, or press **F1**. It works offline.

<!-- diagram: steps -->
```
 [1. Pics to 3D] > [2. Sculpt & Scale] > [3. Separate Parts] > [4. Place Joints] > [5. Relief, Pose & Export]
```

## Getting Started

### What you need

- A Windows 10/11, macOS or Linux computer.
- That's it for software: **Blender** (the free 3D program ActionCraft uses quietly in the background for cutting, joints, hollowing and saving) **comes inside the ActionCraft download**. You never have to open Blender yourself.
- A resin or filament (FDM) 3D printer, if you want to print the figure.

### Install ActionCraft

1. Download the file for your computer from the project's **Releases** page on GitHub. It's a big download (about 400 MB) because Blender is included.
   - **Windows:** the `.msi` or `-setup.exe` file installs it. The `-portable.zip` file runs without installing: unzip it and double-click `ActionCraft.exe`. Most PCs want **x64**. Pick **arm64** for Snapdragon / ARM laptops. (**x86** is for old 32-bit Windows; Blender doesn't run there, so install your own Blender if you can.)
   - **macOS:** open the `.dmg` and drag ActionCraft into **Applications**. The **universal** file works on every Mac (it carries Blender for both Apple Silicon and Intel). The first time, right-click the app and choose **Open**, then **Open** again. This is needed because the app isn't signed by Apple.
   - **Linux:** the `.AppImage` runs on any distribution. Make it runnable (`chmod +x ActionCraft-*.AppImage`), then double-click it. The `.deb` (Ubuntu, Debian, Mint) and the `.tar.gz` also include Blender. The `.rpm` (Fedora, openSUSE), the Arch `PKGBUILD` and the ARM64 packages use your system's Blender (`sudo dnf install blender`, `sudo apt install blender`).
2. Start ActionCraft.

### Connect Blender

ActionCraft starts its built-in Blender by itself. Look at the top-right corner of the window:

- **✔ Blender 4.x connected** (green): you're ready.
- Already have a different Blender you'd rather use? Click **📂 Find Blender…** and pick its program. ActionCraft remembers it. **↺ Use bundled Blender** switches back.
- **⚠ Blender not found** (red, only on packages without Blender): install Blender from [blender.org](https://www.blender.org/download/), then click **📂 Find Blender…** and pick it:
  - **Windows:** usually `C:\Program Files\Blender Foundation\Blender 4.x\blender.exe`
  - **macOS:** `Applications › Blender.app`
  - **Linux:** usually `/usr/bin/blender`, or wherever you unpacked it

Without Blender you can still look at models, sculpt, cut and pose, but building joints, hollowing and some file types need it.

### Your graphics card

AI agents run much faster on an NVIDIA graphics card. In **📷 1. Pics to 3D**, open **🖥 GPU diagnostics**. It shows every graphics chip ActionCraft finds, including the NVIDIA card in gaming laptops that also have built-in graphics. Click **📋 Copy GPU Diagnostics** to paste the details into a help request.

> **Tip:** On a Windows laptop, open **Settings › System › Display › Graphics**, add ActionCraft and choose **High performance (NVIDIA)** to run ActionCraft itself on the NVIDIA card.

### Choose Resin or Filament

At the top of the window, next to **Print with:**, click **💧 Resin** or **🔥 Filament**. This sets the size of the small gaps between moving parts (the *clearance*) and how thick the walls must be:

| | Resin printers | Filament (FDM) printers |
|---|---|---|
| Gap between moving parts | 0.15 – 0.30 mm | 0.25 – 0.45 mm |
| Thinnest wall | 1.5 mm | 2.0 mm |
| Pin holes | 1.5 mm | 1.5 mm |

You can switch at any time. Joints built afterwards use the new sizes.

<!-- diagram: joint-fit -->
```
      wall (1.5 mm resin / 2.0 mm filament)
       |
   ####|#########
   #   v        #      peg sits inside the socket
   #  +------+  #  <-- gap all round: 0.15-0.30 mm resin,
   #  | peg  |  #                     0.25-0.45 mm filament
   #  +------+  #
   ##############
```

> **Tip:** Not sure your printer is accurate? Click **📏 Tolerance Strip** in the Scene panel (right side) and print it. It's a row of pegs and rings with slightly different gaps. Use the one that turns smoothly to set your gap in **5. Relief, Pose & Export › Print profile**.

### Find your way around

- **Top bar:** the material choice, **💡 AI Brain**, Blender status, and **?** for this manual.
- **Step buttons** (second row): the five steps, from left to right.
- **Left panel:** the tools for the step you're on.
- **Middle:** the 3D view. Drag to turn the model, right-drag to move it, scroll to zoom, and press **F** to fit the model in the view.
- **Right panel (Scene):** Import, the Test Figure, Resize & Orient, the list of parts, and view styles (Solid, Wireframe, X-Ray).
- **Bottom bar:** the latest message, plus the model's size and triangle count.
- **Undo / Redo:** Ctrl+Z / Ctrl+Y (Cmd on a Mac).

> **Tip:** Want to try things first? Click **👤 Test Figure** in the Scene panel. It loads a ready-made 140 mm mannequin to practise on.

## Step 1 — Turning Pictures into a 3D Figure

Click **📷 1. Pics to 3D**. You have three ways to get a 3D figure.

### A. Make one from your pictures with the AI Brain (free, offline)

1. Under **1 · Reference pictures**, click each box (**Front**, **Side**, **Back**, **Head detail**) and choose a picture. You only need the front; more views give better results.
   - Use a plain background and a straight-on view.
   - The whole character should be in the picture, standing up, arms slightly away from the body.
2. Click **💡 AI Brain** in the top bar. It checks your computer (graphics card, memory, disk space) and shows which free AI agents will run well on it.
3. If it asks for **Python 3.11** or **Git**, click their **Install** buttons first.
4. Pick an agent marked **Runs well here** and click its download button. Agents are big (several GB), so you can choose where they're stored. You only download each one once.
   - **If the download stops** (the internet drops, you cancel, or ActionCraft or the computer closes), nothing is lost. A dropped or stuck connection is retried by itself. Otherwise the agent shows **⏸ Download unfinished**: click **⟳ Resume download** and it carries on where it stopped, skipping the steps already done and keeping the part-downloaded files. The line under the step shows how much has arrived and how fast.
5. Click **Make 3D model from pictures**. When it's done, the model appears in the view, scaled to 140 mm.

> **Note:** AI agents work best with an NVIDIA graphics card. Without one, pick a "light" agent; it runs more slowly on the processor. If an agent is bigger than your graphics card, open **Graphics memory and RAM** in the AI Brain window and choose **Share graphics card + RAM**: the parts it isn't using wait in RAM, so bigger models run (more slowly). **Auto** does this by itself when needed. Models are always made at full quality, never simplified.

> **Tip:** The bar at the bottom of the window shows what ActionCraft is doing (loading, building joints, the AI making a model…), how long it has taken, and a progress bar.

### B. Use an online generator

Online services such as **Meshy**, **Tripo AI** or **Rodin AI** can also make a 3D model from your pictures on their own websites. Download the result as `.glb`, `.obj` or `.stl`, then bring it in with option C. (Sending pictures to these services straight from ActionCraft is planned but not built yet.)

### C. Import a model you already have

Click **📥 Import…** in the Scene panel, or drag a file onto the window. ActionCraft opens:

- **.stl**, **.obj** and **.glb** files directly.
- **.blend**, **.ply** and **.fbx** files through Blender.

Every import is scaled to 140 mm tall and checked for holes, and nothing else is changed: every point and face of your model is kept exactly as it is (no thinning out or smoothing). If a messy AI model needs cleaning, tick **Fix holes and loose bits when importing** before importing, or click **Make watertight (Blender remesh)** afterwards. The remesh shows the triangle count **Before / After** so you can see what changes.

## Step 2 — Sculpting & Scaling

### Make it 5.5 inches tall and stand it up

Click **✏ 2. Sculpt & Scale**. The scale and stand-up tools are at the top (the same tools are in **📐 Resize & Orient** in the Scene panel).

1. If the figure is lying down or facing the wrong way, use the **Rotate X / Y / Z** buttons (**±90°**, **180°**) until it stands upright and faces you. For small corrections, type an angle and click **Apply**.
2. Click **⬇ Auto-align to ground & centre**. The feet are placed flat on the ground and the figure is centred.
3. Click **5.5" (140 mm)** to set the standard action-figure height. **6"** and **3.75"** buttons are there too, or type any height in **mm** or **in** and click **Resize**.

The line under the buttons shows the exact size, for example "Height 5.50 in".

<!-- diagram: upright -->
```
        O
       /|\       height: 140 mm (5.5 in)
       / \
  ======================  ground (feet flat)
```

### Smooth rough spots and fix details

Click **✏ 2. Sculpt & Scale**. Pick a brush, then drag over the model:

- **Smooth:** evens out bumps and AI noise. This is the one you'll use most.
- **Push / Pull (Inflate):** builds up areas. Tick **Invert** to dig in instead.
- **Flatten / Trim:** makes flat surfaces, such as armour plates or the soles of boots.
- **Crease / Sharpen:** sharpens edges and folds.

**Radius** sets the brush size and **Strength** sets how strong it is. Leave **X-axis symmetry** on to sculpt both sides at once. Alt+drag turns the view while a brush is active.

If the model is too rough to sculpt nicely, click **➕ Add detail** first. To close holes, use **Fix manifold / close holes**. **Remesh** rebuilds the surface evenly; leave **Preserve sculpt detail** ticked.

> **Tip:** Made a mistake? Press **Ctrl+Z**. You can undo many steps.

## Step 3 — Separating the Body Parts

Before any joint goes in, the figure is split into separate body parts:

- Head, Neck, Torso and Pelvis.
- Left and right Upper Arms, Forearms, Hands, Thighs, Shins and Feet.

Each part is a closed, printable solid. Joints then go *between* these parts, so each joint can be centred inside its own part and sized from it.

### Split the figure automatically

1. Click **✂ 3. Separate Parts**.
2. Click **🔍 Auto-split into body parts**. A named cut plane appears at the neck, under the skull, at the waist, shoulders, elbows, wrists, hips, knees and ankles. Nothing is cut yet.
3. Check the planes in the 3D view. Click one to move or tilt it (see "Select and move" in Step 4), switch one off, or add your own with **➕ Add cut plane**.
4. Click **✂ Separate Parts**. Every plane cuts the figure, and each new piece gets its body-part name.

> **Tip:** Want a different scanner (Blender or an AI scanner from the AI Brain)? Open **Landmark scanner**, pick one and click **Find landmarks with this scanner** before Auto-split.

### The Body Parts Tree

The tree under the buttons lists every part, under the part it hangs from (the Hand under the Forearm, the Forearm under the Upper Arm, and so on):

- **👁** shows or hides a part.
- **◎ (solo)** shows that part alone. Click it again (or **Show all**) to bring the rest back.
- The number on the right is the part's **measured thickness** in mm: the narrowest width across its middle.
- The **Explode** slider pulls the parts apart so you can see every seam.

Click **Next: Place Joints ▶** when you're happy.

## Step 4 — Placing & Customizing Joints

### Drop joints on the seams

Click **🔩 4. Place Joints**, then either:

- **🔩 Suggest joints at every seam:** a joint on every seam at once, the right type for each body area.
- Or turn on **➕ Click a part to place a joint**, then click a body part (or the seam between two parts) in the 3D view. A joint appears on the nearest seam.

Each new joint is automatically:

- **Centred** inside the part's own cross-section. On a seam it uses the narrower of the two parts, so an ankle sits on the shin's centre line, not in the middle of the foot. It never uses the whole figure's outline.
- **Sized** to 50–60% of the part's width, within the usual sizes for 5.5-inch figures, always leaving at least 1.5 mm (resin) or 2.0 mm (filament) of wall.
- **Inserted 1/5 (20%) deep:** the peg or ball goes into the mating part by one fifth of that part's thickness along the joint.

Typical sizes for a 5.5-inch figure:

| Joint | Size |
|---|---|
| Wrists, ankles | 3.0 – 4.5 mm |
| Elbows, knees | 4.5 – 6.5 mm (1.5 mm pin) |
| Biceps, thighs | 4.0 – 6.0 mm |
| Shoulders, neck | 5.5 – 8.0 mm |
| Hips | 6.5 – 9.0 mm |

> **Note:** If a part is very thin, the joint is made smaller so the walls stay strong, and the message lists it under "Thin spots". Thicken that spot in Step 2, or accept the smaller joint.

### Select and move joints and cuts

- **Click a joint dot or a cut plane** in the 3D view to select it. It gets a white outline and a label. Press **Esc** to deselect.
- Joints are drawn see-through (X-ray), so you can see the joint sitting inside the solid part.
- A handle (gizmo) appears. The camera stays still while you drag it. Choose what it does:
  - **Move (W):** drag the red, green or blue arrows to slide along one direction, or drag the centre dot to move freely.
  - **Rotate (E):** drag a ring to tilt or turn.
  - **Scale (R):** drag to change the joint's size (or how far a cut reaches).
- Press **L** to switch between **World** (straight up / across) and **Local** (along the limb) directions.

<!-- diagram: gizmo -->
```
          Y (green, up)
          ^
          |
          o----> X (red, across)      W = Move (arrows)
         /                            E = Rotate (rings)
        v Z (blue, towards you)       R = Scale (size)
```

### Exact adjustments

Open **🎯 Precision Transform** in the left panel when something is selected:

- **Placement:** type exact positions (**X / Y / Z** in mm, 0.05 mm steps). Click the **±0.1** and **±0.5 mm** buttons to nudge, or use the arrow keys: **0.1 mm** per press, **Shift** for 0.5 mm, **Ctrl** for 0.05 mm, and **Page Up / Page Down** to move along Z.
- **Orientation:** **Pitch / Yaw / Roll** in 0.5° steps, with **0°, 15°, 45°, 90°** snap buttons.

In the joint's own settings below the list:

- **Joint thickness:** **Auto** follows the part (use the **Joint Scale Multiplier**, 0.5× – 1.5×), or **Exact** lets you type the **Diameter**.
- **Insertion depth:** in mm (±0.1 mm buttons) and as **% of part thickness**. Click **1/5** to go back to the 20% rule.
- **🎯 Snap to Part Center:** slices the part at the joint, moves the joint to the exact middle and re-sizes it. It then tells you the part's width, the joint size, the wall left and the depth.
- **↕ Align to Limb Axis:** points the joint along the part's own long axis.
- **Movement limits:** **Bend min / max** and **Twist** (or side swing / spread). See Step 5.

### Mirror left and right

Set up one side, then click **⇋ Mirror Left ↔ Right**. The position, angle, size, depth and movement range are copied to the matching joint on the other side.

### Lock your changes

Joints you place or move by hand are locked automatically (🔒), so suggesting joints again won't move them. Click the lock to unlock.

### Use your own joint shapes (My Templates)

Click **📥 Import Custom Joint Template…** and pick your joint parts (.stl, .obj, .glb or .blend): the male part, and optionally the socket/cutter and an insert.

1. Set the pivot and the hinge direction with **Set Pivot Center**, **Align Hinge Axis** and **Flip Insertion Axis**.
2. Choose **Auto-fit to limb** or **Exact 1:1**, then click **💾 Save to My Templates**.
3. Your template now appears in every joint's type list under **My Templates** (marked ★).

### Keep collars, cuffs and robes whole

A straight cut through a collar, a sleeve cuff, a robe hem or a boot top would slice the outfit apart. In a joint's settings, tick **👕 Keep the outfit rim whole**:

- **Rim depth:** how far past the seam the outfit reaches.
- **Limb plug Ø:** the thickness of the neck, wrist or leg that goes inside (set automatically).
- **Rim stays on:** the body side (collars, cuffs, robes) or the limb side (boot tops).

When the joints are built, the rim stays whole on its shell with a well inside it, and the limb plugs into that well with the normal gap.

### Reference pictures beside your work

Click **📚 References** in the top bar to open the **Joint & Shell Reference Viewer**: your own assembly sheets, breakdowns and finished figures, shown at full resolution next to the 3D view.

- **➕ Add pictures…** copies pictures into your references folder.
- Use **Fit**, **100%** or the zoom slider, and drag to look around.

The pictures stay on your computer.

### Build the joints

Everything above is a quick preview. Nothing is cut until you click **🛠 Build Joints & Relief Cuts**. Blender then works in the background (the top bar shows a spinner; a full figure takes several minutes):

1. It makes each joint's hardware: a smooth peg, ball, disc or hinge on one part, and a matching socket or pocket with the right gap on the other. Each sits centred inside the parts at the depth you set.
2. Where two parts overlap at a seam, it trims them so they only meet at the joint.
3. It swings every joint through its movement limits and carves relief wherever parts would bind (Step 5).
4. It checks that every part is closed and printable, then takes you to Step 5.

Pins and inserts come out as separate small parts.

> **Tip:** **Advanced: build one joint by hand** at the bottom of Step 4 still offers the classic single-joint builder.

## Step 5 — Relief Cuts, Posing & Exporting

### Set how far each joint moves

In a joint's settings:

- **Bend min / max:** how far it bends, for example an elbow from −150° to +5°.
- **Twist** (shoulders, wrists, waist), **Side swing** (neck) or **Spread** (hips): the second way it moves.

The **orange arc** in the view shows the bend and the **cyan arc** shows the twist or swing. Tick **Show all swing arcs** to see every joint at once.

<!-- diagram: rom -->
```
        \   |   /       orange arc = bend range (min to max)
         \  |  /        cyan ring  = twist / swing range
          \ | /
     ------( o )------  joint
```

### Clear the range of motion (no binding)

Leave **Clear range of motion (anti-bind relief)** ticked before **Build Joints & Relief Cuts** in Step 4. Blender then swings every limb through its whole range. Wherever a limb would scrape the part it fits into, or loose armour beside the joint, a little material is shaved away (leaving the normal gap), so the limb moves freely. The message at the end tells you if every joint swings freely.

### Test the pose

Click **✔ 5. Relief, Pose & Export**, then click a limb in the view. Move the **Bend**, **Twist** and **Side** sliders to pose it. Parts that would bump into each other turn **red**. **Reset this joint** or **Reset whole pose** puts everything back.

### Hollow parts for resin printing

Resin figures are cheaper and less likely to crack when big parts are hollow. Under **Hollow for resin**:

1. Set the **Wall** (1.5–2.0 mm is good) and the **Drain hole** size (2–3 mm).
2. Select a part, or select nothing to do all the big ones.
3. Click **Hollow parts**.

The drain hole lets liquid resin run out. Put it somewhere hidden, like the bottom of the torso.

<!-- diagram: hollow -->
```
   +--------------+
   | +----------+ |   wall: 1.5-2.0 mm
   | |  hollow  | |
   | +---+  +---+ |
   +-----+  +-----+   drain hole: 2-3 mm (resin runs out)
```

### Export ready-to-print files

Under **Export**:

- **💾 STL for Resin, one file per part** (or Filament): pick a folder and every part is saved as its own `.stl`, in millimetres. This is the best choice for printing.
- **STL (one file)**, **OBJ**, **.blend** and **.glb** save the whole figure in one file.

Click **💾 Save project…** to keep your work (pictures, joints, settings) and **📂 Open project…** to carry on later.

### Front and back clamshell shells

Many collector figures have a torso (and pelvis) made of a **front** and a **back** shell that close around the shoulder discs, the neck post and the hip T-bar. To do the same, build the joints first, then under **Clamshell shells**:

1. Tick the parts to split (usually **Torso** and **Pelvis**).
2. Choose how many **registration pins** (2–4, normally 3), their size (1.5 mm wide, 2.2 mm tall) and, if you like, move the **Seam** forwards or backwards.
3. Click **🐚 Split into front & back shells**.

The joint sockets inside become cavities in both halves, so the pegs are sandwiched when you close the shells. The pins sit on the back shell with pointed tips. They're placed unevenly, so the front only fits one way round, and their sockets in the front shell are slightly larger: +0.15 mm around and +0.25 mm deeper for resin (+0.25 / +0.35 mm for filament). A small ring around each socket holds a drop of glue.

### Craft rods or printed pins

Hinges (elbows, knees, shoulders, wrists, ankles) need a pin. Under **Pins & craft rods** choose:

- **Craft Rod (1.5 mm)**, the classic kit way: ActionCraft prints the holes at **1.60 mm** (resin shrinks a little; use the 1.55 / 1.65 / 1.75 buttons to suit your printer) and makes a shallow **seal-cap recess** (0.40 mm) on both outer sides. After building, the message tells you exactly how long to cut each rod: the joint's width, minus the two recesses, minus 0.15 mm.
- **3D Printed Pins:** ActionCraft makes smooth pins a little thinner than the hole, with rounded ends. **💾 Export printable pin pack** puts them all on one build plate (standing up for resin, lying down for filament).

You can also switch a single joint in its settings in Step 4.

<!-- diagram: pin -->
```
   [cap]===|=====|=====|===[cap]   rod through all three layers,
           | cheek | tongue | cheek |  sealed with UV resin in the caps
```

### Assembly sheet

Click **🗺 Assembly sheet** to see an exploded picture of your figure:

- A big number for each step (left and right parts share one).
- Coloured areas for each step, and arrows showing where each part goes.
- Red **+** marks at the pins.
- A step list with the exact rod lengths (or printed-pin sizes) and the clamshell notes.

Choose **Exploded** or **Assembled**, smooth shading, a blue or white background and the viewing angle, then **💾 Save .png** or **.jpg** to print it or share it with your kit.

## Quick Troubleshooting & Printing Tips

### Joints too loose or too tight

- **Too tight / won't turn:** use a bigger gap. In **5. Relief, Pose & Export › Print profile**, raise the **Swivel gap** (pegs, balls) or **Hinge gap** (elbows, knees) by 0.05 mm. It always stays inside your material's range. Then build the joints again.
- **Too loose / floppy:** lower that gap by 0.05 mm.
- **Still loose after printing:** brush a thin coat of clear nail polish or floor polish on the peg and let it dry. This is an old toy-maker's trick.
- Print the **📏 Tolerance Strip** once to find the gap your printer likes best.

### Pins (1.5 mm)

- **Craft rod:** cut **1.5 mm** brass, steel or plastic rod to the length on the assembly sheet with side cutters (a hair short is better than long). Push it through all three layers, then fill the small recess at each end with UV resin and cure it, so the rod can't slide out.
- **Rod too tight in the hole:** raise **Printed hole** to 1.65 or 1.75 mm and build again. **Too loose:** lower it to 1.55 mm.
- **Printed pins:** print the pin pack, then push each pin in. If one is stiff, roll it between two files or a little sandpaper.

### Messages you might see

- **"Blender not found":** click **📂 Find Blender…** (see Getting Started).
- **"The model doesn't look upright":** use **Resize & Orient** to stand it up facing you, then scan again.
- **"thin limb … joint shrunk":** the limb is thin there. Make it thicker in Step 2, or accept a smaller joint.
- **"… still touch at the extremes":** that joint can't reach its full range without scraping. Reduce its **Bend** range a little, or move the joint slightly.
- **Open edges / not watertight:** click **Fix manifold / close holes** in Step 2, then try again.

### Printing tips

- **Resin:**
  - Tilt parts about 30–45° on the build plate and put supports on hidden sides.
  - Keep supports off sockets, pegs and balls: a support mark there makes the joint stiff.
  - Wash and fully cure parts before you push joints together.
- **Filament (FDM):**
  - Use a 0.4 mm nozzle (0.2 mm if you can) and a layer height of 0.12 mm or less for small joints.
  - Print pegs standing upright so their round sides are smooth.
  - Use supports only where the slicer says they're needed.
- **Slicer:** import the STL files in **millimetres**. Don't rescale them; ActionCraft has already made them the right size.
- **Assembling:** if a joint is stiff at first, work it back and forth gently. A little heat from a hair-dryer softens resin and filament so balls snap in without cracking.

---

ActionCraft is free and open-source software under the GPL-3.0 licence. Found a problem or have an idea? Open an issue on the project's GitHub page.
