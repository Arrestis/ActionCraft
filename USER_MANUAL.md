# ActionCraft User Manual

ActionCraft turns pictures of a character into a **5.5-inch (140 mm) action figure** that you can 3D print and pose. It cuts the figure into parts, adds joints like the ones in store-bought figures, makes sure every limb can bend without catching, and saves files ready for your printer.

You don't need to know 3D modelling. This guide walks you through every step in plain words.

> **Tip:** You can read this manual inside ActionCraft at any time. Click the **?** button in the top-right corner of the window, or press **F1**. It works offline.

<!-- diagram: steps -->
```
 [1. Pics to 3D] > [2. Sculpt & Fix] > [3. Cut] > [4. Add Joints] > [5. Test & Export]
```

## Getting Started

### What you need

- A Windows 10/11, macOS or Linux computer.
- **Blender**, a free 3D program, version 4.2 or newer, from [blender.org](https://www.blender.org/download/). ActionCraft uses it quietly in the background for the heavy jobs (cutting, joints, hollowing, saving). You never have to open Blender yourself.
- A resin or filament (FDM) 3D printer, if you want to print the figure.

### Install ActionCraft

1. Download the file for your computer from the project's **Releases** page on GitHub.
   - **Windows:** the `.msi` or `-setup.exe` file installs it. The `-portable.zip` file runs without installing: unzip it and double-click `actioncraft.exe`. Most PCs want **x64**. Pick **arm64** for Snapdragon / ARM laptops and **x86** for old 32-bit Windows.
   - **macOS:** open the `.dmg` and drag ActionCraft into **Applications**. The **universal** file works on every Mac. The first time, right-click the app and choose **Open**, then **Open** again. This is needed because the app isn't signed by Apple.
   - **Linux:** the `.AppImage` runs on any distribution. Make it runnable (`chmod +x ActionCraft-*.AppImage`), then double-click it. You can also use the `.deb` (Ubuntu, Debian, Mint), the `.rpm` (Fedora, openSUSE), the `.tar.gz`, or the Arch `PKGBUILD`.
2. Install Blender from blender.org if you haven't already.
3. Start ActionCraft.

### Connect Blender

ActionCraft looks for Blender by itself when it starts. Look at the top-right corner of the window:

- **✔ Blender 4.x connected** (green): you're ready.
- **⚠ Blender not found** (red): click **📂 Find Blender…** and pick the Blender program:
  - **Windows:** usually `C:\Program Files\Blender Foundation\Blender 4.x\blender.exe`
  - **macOS:** `Applications › Blender.app`
  - **Linux:** usually `/usr/bin/blender`, or wherever you unpacked it

ActionCraft remembers your choice. Without Blender you can still look at models, sculpt, cut and pose, but building joints, hollowing and some file types need it.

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

> **Tip:** Not sure your printer is accurate? Click **📏 Tolerance Strip** in the Scene panel (right side) and print it. It's a row of pegs and rings with slightly different gaps. Use the one that turns smoothly to set your gap in **5. Test & Export › Print profile**.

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
5. Click **Make 3D model from pictures**. When it's done, the model appears in the view, scaled to 140 mm.

> **Note:** AI agents work best with an NVIDIA graphics card. Without one, pick a "light" agent. It runs more slowly on the processor.

### B. Use an online generator

Online services such as **Meshy**, **Tripo AI** or **Rodin AI** can also make a 3D model from your pictures on their own websites. Download the result as `.glb`, `.obj` or `.stl`, then bring it in with option C. (Sending pictures to these services straight from ActionCraft is planned but not built yet.)

### C. Import a model you already have

Click **📥 Import…** in the Scene panel, or drag a file onto the window. ActionCraft opens:

- **.stl**, **.obj** and **.glb** files directly.
- **.blend**, **.ply** and **.fbx** files through Blender.

Every import is scaled to 140 mm tall and checked for holes. Leave **Fix holes and loose bits when importing** ticked to clean up messy AI models automatically. If a model still has holes, click **Make watertight (Blender remesh)**.

## Step 2 — Resizing, Standing Upright & Fixing Details

### Make it 5.5 inches tall and stand it up

Open **📐 Resize & Orient** in the Scene panel.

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

Click **✏ 2. Sculpt & Fix**. Pick a brush, then drag over the model:

- **Smooth:** evens out bumps and AI noise. This is the one you'll use most.
- **Push / Pull (Inflate):** builds up areas. Tick **Invert** to dig in instead.
- **Flatten / Trim:** makes flat surfaces, such as armour plates or the soles of boots.
- **Crease / Sharpen:** sharpens edges and folds.

**Radius** sets the brush size and **Strength** sets how strong it is. Leave **X-axis symmetry** on to sculpt both sides at once. Alt+drag turns the view while a brush is active.

If the model is too rough to sculpt nicely, click **➕ Add detail** first. To close holes, use **Fix manifold / close holes**. **Remesh** rebuilds the surface evenly; leave **Preserve sculpt detail** ticked.

> **Tip:** Made a mistake? Press **Ctrl+Z**. You can undo many steps.

## Step 3 & 4 — Placing Cuts & Moving Joints

ActionCraft cuts the figure into parts and adds a joint at each cut: neck, shoulders, biceps, elbows, wrists, waist, hips, thighs, knees and ankles.

### Let ActionCraft suggest everything

1. Click **🔩 4. Add Joints** (or **✂ 3. Cut**).
2. Click **🔍 Scan Anatomy & Suggest Joints**. Coloured dots appear on the figure, one per joint, each with a suggested cut.
3. Each joint is sized to the limb it sits in: about half of the limb's width, within the usual sizes for 5.5-inch figures, and always leaving enough wall around it.

Nothing is cut yet. The dots and cut planes are a preview you can change freely.

### Select and move joints and cuts

- **Click a joint dot or a cut plane** in the 3D view to select it. It gets a white outline and a label. Press **Esc** to deselect.
- A handle (gizmo) appears. Choose what it does:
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

- Type exact positions (**X / Y / Z** in mm) and angles (**Pitch / Yaw / Roll**). The snap buttons give **0°, 15°, 45°, 90°**.
- Click the **±0.1** and **±0.5 mm** buttons to nudge.
- Or use the arrow keys: **0.1 mm** per press. Hold **Shift** for 0.5 mm, hold **Ctrl** for 0.05 mm, and use **Page Up / Page Down** to move along Z.

### Center a joint inside the limb

Click **🎯 Center in Limb** in the joint's settings. ActionCraft slices the limb at the joint and moves the joint to the exact middle. It then re-sizes the joint and tells you how wide the limb is and how much wall is left around the socket.

### Joint size

- **Auto** (normal): the size follows the limb. Use the **Joint Scale Multiplier** (0.5× – 1.5×) to make it a bit bigger or smaller.
- **Exact:** type the **Diameter** you want. **Depth** sets how deep the peg or ball sits.

Typical sizes for a 5.5-inch figure:

| Joint | Size |
|---|---|
| Wrists, ankles | 3.0 – 4.5 mm |
| Elbows, knees | 4.5 – 6.5 mm (1.5 mm pin) |
| Biceps, thighs | 4.0 – 6.0 mm |
| Shoulders, neck | 5.5 – 8.0 mm |
| Hips | 6.5 – 9.0 mm |

> **Note:** If a limb is very thin, the joint is made smaller so the walls stay strong. The scan lists these under "Thin spots". Thicken that spot in Step 2 or accept the smaller joint.

### Mirror left and right

Set up one side, then click **⇋ Mirror Left ↔ Right**. The position, angle, size, movement range and cut are copied to the matching joint on the other side.

### Keep the cut with the joint (or not)

**Linked Cut-and-Joint Sync** is on by default, so the cut follows the joint when you move it. Turn it off to place the cut and the joint separately; a dashed line shows the gap between them.

### Lock your changes

Joints you move by hand are locked automatically (🔒), so scanning again won't move them. Click the lock to unlock.

### Use your own joint shapes (My Templates)

Click **📥 Import Custom Joint Template…** and pick your joint parts (.stl, .obj, .glb or .blend): the male part, and optionally the socket/cutter and an insert.

1. Set the pivot and the hinge direction with **Set Pivot Center**, **Align Hinge Axis** and **Flip Insertion Axis**.
2. Choose **Auto-fit to limb** or **Exact 1:1**, then click **💾 Save to My Templates**.
3. Your template now appears in every joint's type list under **My Templates** (marked ★).

### Apply

- **✂ Apply Cuts only:** cuts the figure into parts, with no joints yet.
- **✅ Apply Joints (cuts + joints):** cuts the figure and builds every joint in Blender. This can take several minutes for a full figure; the top bar shows a spinner while it works.

ActionCraft builds each joint inside the limb: a peg, ball, disc or hinge on one side, and a matching socket with the right gap on the other. Pins and inserts come out as separate small parts. Every part is checked to make sure it's closed and printable.

## Step 5 — Testing Movement, Hollowing & Exporting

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

Leave **Clear range of motion (anti-bind relief)** ticked before **Apply Joints**. Blender then swings every limb through its whole range. Wherever a limb would scrape the part it fits into, or loose armour beside the joint, a little material is shaved away (leaving the normal gap), so the limb moves freely. The message at the end tells you if every joint swings freely.

### Test the pose

Click **✔ 5. Test & Export**, then click a limb in the view. Move the **Bend**, **Twist** and **Side** sliders to pose it. Parts that would bump into each other turn **red**. **Reset this joint** or **Reset whole pose** puts everything back.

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

## Quick Troubleshooting & Printing Tips

### Joints too loose or too tight

- **Too tight / won't turn:** choose a bigger gap. In **4. Add Joints › Fit**, pick **Smooth** or **Loose**, or tick **Set the gap by hand** and add 0.05 mm. Then apply the joints again.
- **Too loose / floppy:** pick **Tight / friction**, or lower the gap by 0.05 mm.
- **Still loose after printing:** brush a thin coat of clear nail polish or floor polish on the peg and let it dry. This is an old toy-maker's trick.
- Print the **📏 Tolerance Strip** once to find the gap your printer likes best.

### Pins (1.5 mm)

Elbow and knee hinges use **1.5 mm pins**:

- Use the printed pins ActionCraft makes (parts named "Pin").
- Or cut **1.5 mm brass or steel rod** to length with side cutters, and file the ends smooth.
- Push the pin through all three layers of the hinge. A drop of glue on one end only keeps it in place.

<!-- diagram: pin -->
```
   ===|=====|=====|===   1.5 mm pin through all three layers
      | cheek | tongue | cheek |
```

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
