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
- That's it for software: **Blender** (the free 3D program ActionCraft uses quietly in the background for cutting, joints, hollowing and saving) **comes inside the ActionCraft download**. You never have to open Blender yourself.
- A resin or filament (FDM) 3D printer, if you want to print the figure.

### Install ActionCraft

1. Download the file for your computer from the project's **Releases** page on GitHub. It's a big download (about 400 MB) because Blender is included.
   - **Windows:** the `.msi` or `-setup.exe` file installs it. The `-portable.zip` file runs without installing: unzip it and double-click `ActionCraft.exe`. Most PCs want **x64**. Pick **arm64** for Snapdragon / ARM laptops. (**x86** is for old 32-bit Windows; Blender doesn't run there, so install your own Blender if you can.)
   - **macOS:** open the `.dmg` and drag ActionCraft into **Applications**. The **universal** file works on every Mac (it carries Blender for both Apple Silicon and Intel). The first time, right-click the app and choose **Open**, then **Open** again. This is needed because the app isn't signed by Apple.
   - **Linux:** the `.AppImage` runs on any distribution. Make it runnable (`chmod +x ActionCraft-*.AppImage`), then double-click it. The `.deb` (Ubuntu, Debian, Mint) and the `.tar.gz` also include Blender. The `.rpm` (Fedora, openSUSE), the Arch `PKGBUILD` and the ARM64 packages use your system's Blender (`sudo dnf install blender`, `sudo apt install blender`).
2. Start ActionCraft.

### Connect Blender

ActionCraft starts its built-in Blender by itself. Look at the top-right corner of the window; the coloured **Blender** button there is also the Blender menu — click it for **📂 Find Blender…**, **↺ Use bundled Blender** and **🔄 Reconnect**:

- **✔ Blender Ready** (green): you're ready.
- Already have a different Blender you'd rather use? Click the Blender button, choose **📂 Find Blender…** and pick its program. ActionCraft remembers it. **↺ Use bundled Blender** switches back.
- **⚠ Blender not found** (red, only on packages without Blender): install Blender from [blender.org](https://www.blender.org/download/), then click the Blender button, choose **📂 Find Blender…** and pick it:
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

> **Tip:** Not sure your printer is accurate? Click **+ New** at the top of the Scene panel (right side) and choose **📏 Tolerance Strip** (it is also under **File › Samples**). Print it: it's a row of pegs and rings with slightly different gaps. Use the one that turns smoothly to set your gap in **5. Relief, Pose & Export › Print profile**.

### Find your way around

- **Top bar:** the **Resin / Filament** switch, four menus (**File**, **View**, **Tools**, **Help**), the **Blender** status button, and **?** for this manual. **File** holds Import, the one-click samples (Test Figure, Limb Block, Tolerance Strip) and projects; **Tools** opens the AI Brain, References and the Design Learner.
- **Step buttons** (second row): the five steps, from left to right.
- **Left panel:** the tools for the step you're on.
- **Middle:** the 3D view. Drag to turn the model, right-drag to move it, scroll to zoom, and press **F** to fit the model in the view.
- **3D toolbar (floating icons at the top-left of the 3D view):** one icon per command — view style (Solid, Wireframe, X-Ray), Frame All, Front / Side / Back / Top, Orbit / Pan, Move / Rotate / Scale, Draw Cut Line, Add Cut, Add Ball, Ghost (see-through joints), Symmetry, Frame Selected, Undo, Redo, Delete — with the **Explode** slider at its right end. Hold the pointer over any icon to see what it does. **Move the icons like in Photoshop:** drag an icon onto another spot to move it there; drag the dotted grip on the left to move the whole toolbar (double-click the grip to dock it back); right-click an icon to hide it. **View › Customize Toolbar…** shows every icon so you can click to show or hide it, drag to move it, or **Reset to Default**. Your arrangement is remembered.
- **Right panel (Scene):** **Import**, **+ New** (Test Figure, Limb Block, Tolerance Strip), the list of parts, and the fold-out **Resize & Orient**. The view styles and Explode are on the 3D toolbar (and in the **View** menu), and **View** can also hide either side panel for a wider 3D view.
- **Bottom bar:** the latest message, plus the model's size and triangle count.
- **Undo / Redo:** Ctrl+Z / Ctrl+Y (Cmd on a Mac).

> **Tip:** Want to try things first? Click **+ New** in the Scene panel and choose **👤 Test Figure** (or **File › Samples › 👤 Test Figure**). It loads a ready-made 140 mm mannequin to practise on.

## Step 1 — Turning Pictures into a 3D Figure

Click **📷 1. Pics to 3D**. You have three ways to get a 3D figure.

### A. Make one from your pictures with the AI Brain (free, offline)

1. Under **1 · Reference pictures**, click each box (**Front**, **Side**, **Back**, **Head detail**) and choose a picture. You only need the front; more views give better results.
   - Use a plain background and a straight-on view.
   - The whole character should be in the picture, standing up, arms slightly away from the body.
2. Click **Tools › 💡 AI Brain**. It checks your computer (graphics card, memory, disk space) and shows which free AI agents will run well on it.
3. If it asks for **Python 3.11** or **Git**, click their **Install** buttons first.
4. Pick an agent marked **Runs well here** and click its download button. Agents are big (several GB), so you can choose where they're stored. You only download each one once.
   - **If the download stops** (the internet drops, you cancel, or ActionCraft or the computer closes), nothing is lost. A dropped or stuck connection is retried by itself. Otherwise the agent shows **⏸ Download unfinished**: click **⟳ Resume download** and it carries on where it stopped, skipping the steps already done and keeping the part-downloaded files. The line under the step shows how much has arrived and how fast.
5. Click **Make 3D model from pictures**. When it's done, the model appears in the view, scaled to 140 mm.

> **Note:** AI agents work best with an NVIDIA graphics card. Without one, pick a "light" agent; it runs more slowly on the processor. If an agent is bigger than your graphics card, open **Graphics memory and RAM** in the AI Brain window and choose **Share graphics card + RAM**: the parts it isn't using wait in RAM, so bigger models run (more slowly). **Auto** does this by itself when needed. Models are always made at full quality, never simplified.

> **Tip:** The bar at the bottom of the window shows what ActionCraft is doing (loading, building joints, the AI making a model…), how long it has taken, and a progress bar.

### B. Use an online generator

Online services such as **Meshy**, **Tripo AI** or **Rodin AI** can also make a 3D model from your pictures on their own websites. Download the result as `.glb`, `.obj` or `.stl`, then bring it in with option C. (Sending pictures to these services straight from ActionCraft is planned but not built yet.)

### C. Import a model you already have

Click **📥 Import** in the Scene panel (or **File › Import model…**), or drag a file onto the window. ActionCraft opens:

- **.stl**, **.obj**, **.glb**, **.gltf** and **.3mf** files directly in ActionCraft itself, at full resolution. These don't need Blender. A multi-part **.3mf**, **.glb** or **.gltf** kit arrives as separate parts.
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

- Head, Neck and Torso. The pelvis stays part of the continuous torso clamshell unless you explicitly turn on a **Pelvic / Beltline** split (which makes a Pelvis part) or a **Diaphragm / Ab Crunch** split (which makes an Abdomen part) in the **da Vinci Anatomy Guide**.
- Left and right Upper Arms, Forearms, Hands, Thighs, Shins and Feet.

Each part is a closed, printable solid. Joints then go *between* these parts, so each joint can be centred inside its own part and sized from it.

### Split the figure automatically: the big Auto Cut button

The joint finder and cutter are built into ActionCraft. They work completely offline: there is nothing to download, and they never stall when you have no internet.

1. Click **3. Cut**.
2. Under **✨ Auto Cut**, pick the **Body & outfit preset** that suits your figure if the default Standard one isn't right (see below).
3. Leave **Torso policy** on **🔒 Lock Torso** for a continuous front/back clamshell (the default), or open **🛠 More cut tools › 📐 da Vinci Anatomy Guide** and explicitly pick **Diaphragm / Ab Crunch (63–65%)** or **Pelvic / Beltline (58–60%)**. The da Vinci guide also guards the waist and shoulders and shows target heights for the selected cut.
4. Click the big blue **✨ Auto Cut Body Parts** button. ActionCraft:
   - joins the current figure into one body, so Auto Cut works the same on a fresh one-piece scan and on a figure that is already split,
   - stands the figure upright and turns it to face the front if it was lying down or facing away,
   - finds the line down the middle that splits left from right (the symmetry plane),
   - follows each limb out to the head, hands and feet,
   - looks for the narrow spots along each limb and checks them against normal body proportions,
   - centres each joint inside the limb, and sorts it into a **Hinge**, **Ball-and-Socket**, **Swivel Peg** or **Clamshell Cavity**,
   - cuts along every plane, fills in each cut face, gives each new piece its body-part name and checks that every part is watertight.
5. That's it! The status bar reports how many body parts are ready, the **Body Parts Tree** lists them, and **Next: Add Joints ▶** takes you to Step 4. Made a mistake? Press **Ctrl+Z** (Undo) to bring back the exact figure from before the click.

### Preview and adjust the cuts first (optional)

Want to see the cuts before making them? Use the smaller button right under Auto Cut.

1. Click **👀 Preview cuts first**. ActionCraft finds every joint and shows colour-coded rings, cut planes and pivots; nothing is cut yet. If the figure was already split, the preview works on a joined copy, and Undo takes you back to the split figure.
2. Look at the preview. Every joint shows a coloured ring where the cut goes and a dot with a short line for its pivot. Green circles mark the head, hands and feet it found. The da Vinci overlay draws every landmark line and the target band / actual height of the selected cut.
3. Change anything you like. Click a plane to move or tilt it (see "Select and move" in Step 4), switch one off, add your own with **➕ Add cut plane**, or click **Mirror L to R** to copy the left side's planes onto the right. The shoulder planes are vertical / angled axillary-to-acromion arm-socket cuts; a flat horizontal cut across the shoulders is blocked.
4. Click **✂ Cut N Parts Now**. Each plane cuts the figure, the cut faces are filled in, and each new piece gets its body-part name.

If Blender is connected, it double-checks the joints with its own solver: it traces each limb across the surface and measures the cross-sections with rays. Where both agree, the joint moves to the point halfway between their two answers.

Open **Landmarks** to see where each joint landed, compared with the body-proportion window for it:

| Joint | Where it goes |
|---|---|
| Neck pivot | Where the neck meets the top of the chest, about 85–87% of the figure's height. Collars and hoods stay on the torso. |
| Shoulder | Where the arm meets the torso inside the armpit crease, about 81–83% of the height. The cut is a vertical / angled axillary-to-acromion arm-socket plane, never a flat slice across the deltoids. Shoulder armour and lapels aren't cut. |
| Elbow hinge | Where the upper-arm bone ends: about 56% of the way from this figure's shoulder to its wrist. |
| Wrist swivel peg | Just above this figure's own wrist joint, on the narrowing over the wrist bones. Sleeve cuffs stay on the forearm. |
| Diaphragm / Ab Crunch | Lower ribcage under the pectorals, about 63–65% of the height — only when you explicitly enable this split. |
| Pelvic / Beltline | Iliac crest / beltline, about 58–60% of the height — only when you explicitly enable this split; otherwise the torso stays whole. |
| Hip / pelvis | The hip crease, about 50–53% of the height. |
| Knee hinge | The narrowing at the knee, about 27–29% of the height. |
| Ankle | The narrowing just above the heel, about 5–7% of the height. Boot tops stay on the lower leg. |

### Joints follow the figure's own bones

Every figure is built differently: long arms, big hands, short cartoon forearms. So ActionCraft doesn't use a fixed percentage for the wrist. It works out each arm's wrist from what's under the flesh, using three clues measured on *that* figure:

1. **Forearm bone ratio:** the forearm bones are about 0.78 times as long as the upper-arm bone, measured from this figure's own shoulder-to-elbow length.
2. **Hand length:** the hand is about a quarter of the reach from shoulder to fingertip, measured to this figure's own fingertip.
3. **Shape:** the wrist is the narrow, round spot just before the forearm flattens and widens into the palm.

When the palm shows clearly, the shape clue counts most. A clue that disagrees strongly with the other two is left out. The notes under the preview show what each clue found, for example *Wrist L: found at 74% of the arm from forearm bone ratio 72%, hand length 75%, forearm-to-palm shape 74%*. The elbow then sits where the upper-arm bone ends.

The full bone table (upper arm, forearm, hand, thigh, shin, ankle height and foot length, as shares of the figure's height) is under **Skeleton knowledge** in the auto-splitter.

### Body & outfit presets

- **Standard / Form-Fitting Anatomy:** everyday clothes and bare figures. The narrow spots in the mesh and normal body proportions count equally.
- **Armored / Bulky Outfits & Robes:** armour, space suits, long coats, robes and kilts that hide the natural creases. It:
  - relies more on body proportions,
  - looks for armour and clothing edges: shoulder plates, gauntlet cuffs, elbow and knee plates, boot tops, belts, and skirt or robe hems,
  - keeps each of those edges whole with a **recessed pocket** instead of cutting through it,
  - suggests the torso and pelvis as front/back **clamshell** shells (they're ticked for you in the clamshell step).
  
  If the legs are hidden under a robe, the joints are placed from body proportions alone. Check them before you cut.
- **Stylized / Creature Proportions:** cartoon, chibi and creature figures. Normal human proportions matter less here; the narrow spots in the mesh, and the places where limbs branch off the body, decide.

> **Tip:** The info line under the preview tells you roughly how many "heads" tall the figure is. The proportions are tuned for figures 7.5 to 8 heads tall. If yours is much shorter or chunkier and the joints land in odd places, try **Stylized**.

### The five steps

1. **Pics to 3D:** add reference pictures, optionally use a picture-to-3D generator, import the model (it's scaled to 5.5 in / 140 mm), pick a **material preset** (Resin ABS-Like or Filament PLA/PETG), a **pose / outfit preset** (Neutral / Arms Down, A-Pose / T-Pose, Armored / Bulky) and an **anatomy canon**.
2. **Sculpt & Fix:** scale and stand the figure upright, smooth or reshape it with the brushes, then remesh or repair holes with Blender if needed.
3. **Cut:** click the big **✨ Auto Cut Body Parts** button to find the joints and separate the figure into body parts in one click. Or click **👀 Preview cuts first** to see the plan before cutting: drag a cut line or joint in the view, tilt it, untick it to mute it, add new ones (**+ Cut**, **+ Ball**), mirror left ↔ right or delete it. Nothing touches the mesh until you click **✂ Cut N Parts Now**. Hand tools, presets, scanner, da Vinci guide and AI live under **🛠 More cut tools**.
4. **Add Joints:** place or customise joints on the separated parts, then build them.
5. **Test & Export:** test the pose, check the print profile and Blender's build progress (watch the progress bar, or click **Cancel**), then export. Exporting shows a **pre-flight checklist** first, then writes numbered STLs (01_Head.stl …). The *Check Clearances* page (second button under step 5) runs the wall check: click **Run the clearance check** for green (wall OK), amber (too close) or red (through the skin) rings, use **Auto-Fix Containment** to move and shrink joints until they fit, and slide **X-Ray / Ghost Mesh** to see the sockets and pins inside.

### da Vinci Engine & Anatomy Info System (offline)

ActionCraft has a built-in proportion and joint-axis engine grounded in Leonardo da Vinci's *Vitruvian Man* / 8-head canon and *Gray's Anatomy* skeletal landmarks. It always works offline. The landmark table (percentage of standing height, floor 0% to head top 100%) is:

| Landmark | Height |
|---|---|
| Head Top | 100% |
| Chin / Neck Pivot (Atlanto-occipital) | 86–87.5% |
| Shoulder Pivot (Glenohumeral, medial/inferior to acromion) | 81–83% |
| Lower Ribcage / Diaphragm Cut | 63–65% |
| Elbow Hinge Axis | 62–64% |
| Pelvic / Waist Split (Iliac Crest / Beltline) | 58–60% |
| Hip Ball Center (Acetabular / Greater Trochanter) | 50–52% |
| Wrist Joint Axis | 47–49% |
| Knee Hinge Axis (Tibiofemoral) | 27–29% |
| Ankle Rocker Axis (Talocrural) | 5–6.5% |

Choose **Classical Adult (7.5–8 Heads)**, **Heroic Action Figure (~7.5–8 Heads, broader shoulders)** or **Stylized / Bulky Outfit**. Without any AI, the scanner measures the mesh and then pulls any joint that landed outside its anatomical band towards it.

**Inside both the Cut and Add Joints tabs**, the collapsible **📐 da Vinci Anatomy Guide** shows the selected cut or joint's **target % height**, **actual % height**, **delta in mm** and **anatomical placement note**, live while you drag. Use **📐 Snap to da Vinci Ratio** on the selected item (or the small 📐 button on each cut line / joint) to snap it to the middle of its window, **🪄 Apply da Vinci Guide to All** to snap every guided item, and **🔒 Lock Torso / Fix Waist & Shoulder Cuts** to flag and repair bad cuts:

- **No cuts across the shoulders:** a flat horizontal torso cut in the deltoid / acromion band (78–85% of height) is blocked. Shoulder cuts are anchored strictly as vertical / angled axillary-to-acromion arm-socket planes inside the pectoral / armpit crease, keeping the upper chest and trapezius intact.
- **No improper waist cut:** the torso front/back clamshell stays continuous unless you explicitly enable the **Diaphragm / Ab Crunch** split (63–65%, under the pectorals / floating ribs) or the **Pelvic / Beltline** split (58–60%). Any invalid flat waist cut is flagged and turned off while locked, or snapped to the valid boundary you enabled.
- **Synchronised 2D overlay lines:** tick **Show da Vinci overlay lines in the 3D view** to draw the landmark lines, the selected target band, the actual cut / joint line and its mm delta over the model — and over your full-resolution reference pictures in the Reference Viewer (tick **📐 da Vinci guide lines** there). Reference photos, local AI config, private logs and test STLs stay ignored by Git.

### Optional AI assistant

In Step 3 (Cut), open **AI Assistant Mode**. **Offline Only** (the default) never uses the network. **Local AI** uses a vision model on your computer (for example Ollama at `http://localhost:11434/v1`); **Online AI** uses an OpenAI-compatible service with your API key. Click **Test AI Connection**, then **Find joints with AI**. The AI's joints are suggestions you can edit, hand-placed joints are never moved, and **Revert to Offline Classical Auto-Detect** switches back at any time.

### Mouse controls and the Delete key

Everything can be done with the mouse alone:

- **3D view:** right-drag turns the view, middle-drag (or Shift + right-drag) slides it, and the scroll wheel zooms. A left-drag on empty space turns or slides the view; choose which with the **Orbit** (circular arrow) and **Pan** (hand) icons in the 3D toolbar. Left-click a part or a joint to select it and drag its handles to move it.
- **Right-click** a part or a joint (in the 3D view, the Parts list or the joint list) for **Select, Frame, Rename, Duplicate, Mirror, Reset Transform, Hide, Isolate** and **Delete** (joints: Snap to Part Center, Mirror Left ↔ Right, Reset cut plane, Duplicate, Turn on/off, Delete). Right-click a learned-library item, a template or a reference picture for **Open**, **Rename** and **Delete**.
- The 3D toolbar also has **Frame Selected** (brackets with a dot), **Undo**, **Redo** and **Delete** (trash can) icons.

Press **Delete** (or **Backspace** on a Mac) to remove what you selected last. Parts, joints and cut planes go straight away, and **Undo** brings them back. Learned-library items, templates and reference pictures are files on your computer, so ActionCraft asks first. The key does nothing while you're typing in a box (a name, a search or a number).

### Arms hanging down by the sides

Many figures are sculpted standing at rest, arms hanging straight down, with sleeves brushing the jacket or hands near the thighs. Leave the pose on **Auto** (or choose **Arms Down by Side**): ActionCraft follows each arm from the hand up to the armpit, even where it touches the body.

- The **shoulder cut** is a straight up-and-down cut along the inside edge of the arm, from the top of the shoulder down to the armpit, the way a store-bought action figure's arm comes off.
- The shoulder disc sits inside the shoulder. If it needs more room it moves a little inwards and down, but the cut stays on the arm's edge.
- Arm joints are never pulled into the chest or hips, and the wrist sits just under the cuff, at the arm's own depth.

### Optional local vision helper

You don't need this. If you already have a pose model on this PC (a MediaPipe `.task` file or a MoveNet-style `.onnx` file, run by your own Python) or a local Ollama vision model, open **Landmark scanner & local helper → Optional local vision helper**, choose it, and click **Refine joints with the helper**. ActionCraft renders a front picture of the model, asks the helper where the joints are, and nudges its offline result towards the answer. Nothing is downloaded, and the picture never leaves your computer: only a local Ollama address (localhost) is accepted.

### Draw your own cut lines (Manual Surface Draw Tool)

For a cut the auto-splitter doesn't make, or one in an exact spot, draw it yourself:

1. Click **✏ Draw Cut Line / Lasso**. The button is in the second toolbar row over the 3D view, next to Move / Rotate / Scale, and also in the Cut step's panel.
2. Choose what the line should do:
   - **✂ Through-Cut:** draw across an arm, leg or the neck. The line goes straight through the part, in the direction you're looking, and slices it off.
   - **◎ Recessed Pocket:** draw a loop round a collar, cuff, boot top or skirt hem. The part is split there, and the clothing edge stays whole on the body side, with a recessed well the limb plugs into. Set how deep with **Pocket depth**.
   - **◈ Clamshell Seam:** draw a line down the side of the torso or pelvis to split it into a front and a back half.
3. Drag across the model with the mouse, a pen or your finger. The camera doesn't move while you draw. Hold **Alt** and drag if you need to turn the view.
4. The line is smoothed into an even curve that sits on the surface. **Stroke Smoothness** controls how much the wobbles are smoothed out. **Node spacing** (0.5–2.0 mm) sets how far apart its points are.
5. To fix the line, drag any of its points along the surface.
6. Tick **Mirror X** to make the same cut on the other arm or leg automatically.
7. Press **Enter** (or **✔ Apply**) to cut. Press **Esc** to clear the line, and **Ctrl+Z** to step back. When the line has nothing left to undo, Ctrl+Z goes back to undoing changes to the model as usual.

Flat lines and seams are cut straight away, and every piece is closed and printable. Curved through-cuts, recessed wells and clamshell registration pins are made by Blender. Without Blender, a curved line is cut along the flat surface that fits it best, and the pocket's well is added when the joints are built.

### The Body Parts Tree

The tree under the buttons lists every part, under the part it hangs from (the Hand under the Forearm, the Forearm under the Upper Arm, and so on):

- **👁** shows or hides a part.
- **◎ (solo)** shows that part alone. Click it again (or **Show all**) to bring the rest back.
- The number on the right is the part's **measured thickness** in mm: the narrowest width across its middle.
- The **Explode** slider pulls the parts apart so you can see every seam.

Click **Next: Place Joints ▶** when you're happy.

## Step 4 — Placing & Customizing Joints

### The Joint Map tab: tick, choose the type, move or delete, then Complete

Step 4 opens on the **🗺 Joint Map** tab. Next to it is **🛠 Adjust & Build**, which holds all the 3D placement tools described below.

- **Small body picture:** a front picture of your figure appears at the top of the left panel, with a **checkbox at every discovered joint**. On the Test Figure that is all 15 seams (neck, shoulders, elbows, wrists, hips, knees and ankles).
- **Check (verify) a joint:** click a box on the picture, or the checkbox beside its name in the **Discovered joints** list. A ticked box is coloured and ticked; an unticked box is grey. Use **✓ Verify all** or **◻ Untick all** for a quick pass.
- **Choose the joint type:** every joint has its own **Type** dropdown, with all six built-in Character Options-style joints and any of your own **My Templates** (★). Changing the type clears that joint's tick so you can check it again.
- **Move a joint:** drag its box on the picture, or select the joint and use the **← → ↑ ↓** nudge buttons (0.5 mm each). **✥ Move** selects the joint and opens the 3D handles. A moved joint clears its tick — tick it again when it is where you want it.
- **Delete a joint:** click **🗑** on its row. **Ctrl+Z** brings it back.
- **Complete:** the big green **✅ Complete — Build N Joints** button sits right under the picture. It builds every ticked joint and skips the unticked ones, then takes you to Step 5. A joint with no tick is never built by accident.

> **Working on one limb or body part on its own?** You don't need the rest of the figure. Import the part, then in Step 3 use **🧍 Working on one body part? → ✂ Cut this part in half** to split it across its narrow middle into two closed, watertight halves. **✨ Auto Cut Body Parts** does the same thing on a lone limb. **⚙ Add a joint to this part** opens the Joint Map with one joint ready to check (or use **➕ Add joint to this part** inside Step 4). A selected part in a bigger figure can also be cut alone with **✂ Cut this part only**. Everything else — type dropdown, verify, drag to move, nudge, delete and the big Complete button — works the same way.

### Drop joints on the seams

Open **🛠 Adjust & Build**, then either:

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

### Joints stay inside the figure (mesh containment)

No joint is allowed to poke out through the outside of the figure. This covers shoulder discs, sockets, hinge cheeks, ball cups and pin bosses. Each one must stay at least the minimum wall away from the outer surface: **1.5 mm** for resin, **2.0 mm** for filament. It also has to stay inside through the joint's whole swing, which is 0°–180° for shoulders.

- ActionCraft checks this when it finds joints, when you suggest joints on the seams, when you place one, and again just before building.
- If a joint is too close to the surface, ActionCraft fixes it for you. A shoulder first moves **inwards** (towards the middle of the body) and slightly **down**, into the thicker chest and armpit. If it still doesn't fit, it moves to the nearest spot with enough room. Any joint can then be made **smaller and shallower** until it fits.
- The joint editor shows a live badge: **✔ Mesh Containment OK · wall margin 2.31 mm**, or a red warning with a **Fit inside mesh** button.
- In the 3D view, a joint that gets too close to the surface turns **red**, with a red ring round it. When you let go after dragging, scaling or mirroring it, it's pulled back inside automatically.
- To put a joint exactly where you want it, even through the wall, tick **Allow outer-wall breakthrough (override)**. ActionCraft still shows the warning, but leaves the joint alone.
- After building, Blender measures the finished walls round every joint and lists any that came out thinner than the minimum.

### Mirror left and right

Set up one side, then click **⇋ Mirror Left ↔ Right**. The position, angle, size, depth and movement range are copied to the matching joint on the other side.

### Lock your changes

Joints you place or move by hand are locked automatically (🔒), so suggesting joints again won't move them. Click the lock to unlock.

### Learn from 3D models (Design Learner)

Click **Tools › 🎓 Design Learner**. Choose what to learn, then click **📂 Import & Learn from 3D Model…** and pick a `.stl`, `.obj`, `.glb`, `.gltf` or `.3mf` file. ActionCraft reads it at full resolution and studies it on your PC. It doesn't need Blender, Python, AI or the internet.

1. **Learn Joint Mechanism:** a joint on its own, or the cut-off end of a limb: a clevis hinge, a ball and socket, a disc hinge, a kneecap lug or a swivel peg. ActionCraft measures the moving piece, any pin holes (it recognises a 1.5 mm rod hole), a ball's size, and the gap between the piece and its socket. It saves the result as a **Custom Joint Template** in **My Templates**, which sizes itself to each limb.
2. **Learn Limb & Split Pattern:** a figure that has already been cut up, as one multi-part file or one file with several pieces. ActionCraft finds every cut: two flat faces meeting on the same plane. It remembers each cut's height, side and angle relative to the figure, and any joint pocket in the cut face, as a **Character Split & Articulation Profile**.
3. **Learn Body / Torso Shell Architecture:** a torso or pelvis shell. ActionCraft works out whether it's a front/back clamshell, how many registration pins it has, where the neck, shoulder and hip sockets are and how big, and the thinnest wall around them.
4. **Learn Head & Neck Socket Style:** a sculpted head. ActionCraft measures the neck socket's width and depth, how high up the head it pivots, and the room under the head for a collar.

Everything you teach it appears in the **Learned Library**, with a picture and its measurements:

- **Apply Learned Style to Current Figure** puts the learned joint on every joint of that kind, places the learned cuts on your figure, sets the clamshell and socket sizes, or sets the neck socket.
- **View** opens the learned model in the 3D view.
- **Rename** and **Delete** manage the list.

The library is kept on your PC (in your ActionCraft settings folder, under `learned_models`), never inside a project you share.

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

Click **Tools › 📚 References** to open the **Joint & Shell Reference Viewer**: your own assembly sheets, breakdowns and finished figures, shown at full resolution next to the 3D view.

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

### Joint Architecture: Classic or Hero Hack

At the top of **4. Add Joints**, choose how the whole figure goes together. You can also change it for a single limb in that joint's settings (**Architecture**).

- **Classic Character Options (Pinned Clevis + Clamshell):** pinned elbow and knee hinges (a 1.5 mm craft rod or printed pins), disc-and-peg shoulders, and a front/back torso clamshell that you glue shut.
- **Hero Hack (HoH Modular Ball-Socket & Swivel):** a modular pop-and-swap figure.
  - Deep ball-socket wells at the neck, shoulders, ab crunch and hips. Their mouths have a chamfered **entry lip** (0.25 mm for resin, 0.375 mm for filament), so the balls pop in firmly without glue.
  - Mushroom swivel pegs at the biceps, thighs, wrists and ankles.
  - Snap-in hinge-pegs at the elbows and knees.
  - Limbs and hands can be swapped after printing. The mesh-containment check still keeps every well inside the figure.

### Kneecaps

In a **knee** joint's settings, choose a **Kneecap Style**:

- **None:** a plain knee.
- **Sculpted Floating Kneecap:** the kneecap is cut from the front of the knee, keeping its sculpted shape, and becomes its own part. It sits on a small lug that rides on the knee's pin (the 1.5 mm rod or a printed pin). The thigh and shin get matching pockets, so when the knee bends (up to about 115°) the kneecap covers the gap instead of showing a hollow hinge.
- **Double-Jointed Clevis Kneecap:** an upper and a lower hinge either side of an armoured kneecap block, for deep kneeling (up to about 125°). Standing straight, it looks smooth.

Under a long robe, kilt or coat, a floating kneecap is switched off automatically, because nobody would see it. Tick **Build it anyway** to keep it.

### Movement limits and hard stops

Choose **Strict Anatomical Stops** or **Heroic / Custom Range** under **Movement** (Step 4). Every joint gets ranges like a real body:

| Joint | Strict range |
|---|---|
| Knee | 0–5° backwards, 110° forwards (115° with a floating kneecap, 125° double-jointed) |
| Elbow | 0–5° backwards, 130° forwards |
| Neck | 25° down, 20° up, ±15° tilt, ±65° turn |
| Shoulder | 95° out to the side, 45° back, 165° forwards and up |
| Bicep / thigh swivel | turns all the way round |
| Hip | 20° back, 95° forwards, 45° split |
| Ankle | 20° down, 35° up, ±15° side rocker |

With **Physical hard stop at the limits** ticked (the default), building the joints makes the stops *real*. Blender looks at each limit:

- If the parts already meet just past the limit, that contact is the stop.
- If not, it adds a small stop shelf on the part the limb fits into, made only of the space the limb would swing into past the limit. The shelf stays inside the figure and leaves the normal range free.

You can change any joint's angles by hand, or click **Anatomical** / **Heroic** to reset them. The movement limits are listed on the Tab 5 assembly sheet.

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
- **STL (one file)**, **OBJ**, **.glb**, **.3mf** and **.blend** save the whole figure in one file. STL, OBJ, GLB and 3MF are written by ActionCraft itself.

Every export is always the **full-resolution** mesh. The lighter copy the 3D view may draw for very heavy sculpts is never saved. After saving, ActionCraft reads the file back and shows the count, for example *766,976 triangles in → 766,976 triangles in the file (100%, full resolution)*, so you can see that nothing was reduced.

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

### Auto-split put a joint in the wrong place

- Pick the preset that matches the figure: **Armored** for armour and robes, **Stylized** for cartoon or creature figures.
- Click the plane and move it, or draw the cut yourself with **✏ Draw Cut Line / Lasso**.
- Figures made of separate overlapping pieces (a head pushed onto a neck) work best with Blender connected: its solver joins the pieces up when it follows each limb.

### Pins (1.5 mm)

- **Craft rod:** cut **1.5 mm** brass, steel or plastic rod to the length on the assembly sheet with side cutters (a hair short is better than long). Push it through all three layers, then fill the small recess at each end with UV resin and cure it, so the rod can't slide out.
- **Rod too tight in the hole:** raise **Printed hole** to 1.65 or 1.75 mm and build again. **Too loose:** lower it to 1.55 mm.
- **Printed pins:** print the pin pack, then push each pin in. If one is stiff, roll it between two files or a little sandpaper.

### Messages you might see

- **"Blender not found":** click the Blender status in the top bar and choose **📂 Find Blender…** (see Getting Started).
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
