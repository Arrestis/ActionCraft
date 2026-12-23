## What's new in v{{VERSION}}

### In-process native engine (0.19.0)
- **Cuts and checks no longer wait for Blender to start:** plane cuts (torso clamshells, limb cuts), watertight checks and wall-margin scans now run inside the app, on all CPU cores, in milliseconds — no cold boot and no temporary files between clicks.
- **Engine & GPU badge in the status bar** shows what is running (native in-process + BVH + rayon) and which graphics adapter draws the window.
- **Optional faster backends:** `cargo build --features parry3d` swaps the built-in spatial index for parry3d's BVH; `--features manifold` adds in-process watertight CSG through the Manifold kernel (needs CMake + a C++17 compiler); `--features wgpu` renders the window with Vulkan / Metal / DirectX 12 instead of OpenGL.
- **Blender is now a clearly optional fallback / export helper:** scanning, previewing and cutting no longer depend on it; it is kept for legacy imports and final scene export.

### Joint Map and single-part workflow (0.16.0)
- **A separate Joint Map tab in Step 4:** a small front picture of the body sits in the left panel with a checkbox at every discovered joint.
- **Per-joint type, verify, move and delete:** every joint has a **Type** dropdown (all six built-in joints plus My Templates). Tick a box on the picture or in the list to verify it. Drag a box on the picture (or use the nudge arrows / **Move** for the 3D handles) to move a joint. **🗑** deletes it (Undo brings it back). Changing a type or moving a joint clears its tick until it is checked again.
- **One big Complete button:** **✅ Complete — Build N Joints** sits right under the picture. It builds every ticked joint, skips the unticked ones, and takes you to Step 5.
- **Work on a limb alone:** a single imported body part opens a Step 3 card with **✂ Cut this part in half** and **⚙ Add a joint to this part**. Auto Cut on a lone limb cuts it into two watertight halves, and Step 4 shows that part by itself with its own joint, cut and Complete buttons. A selected part in a bigger figure can also be cut on its own.
- **Everything from 0.15.0 is included:** the big **Auto Cut Body Parts** button, one-step Undo, preview cuts, the calmer Cut panel, and the movable icon toolbar and menus from 0.14.0.

### Big, friendly Auto Cut (0.15.0)
- **The obvious next step in Step 3:** **3. Cut** now opens with a bright, full-width **✨ Auto Cut Body Parts** button. One click finds the joints, separates the figure into named body parts, fills every cut face and keeps each part watertight, then shows how many parts are ready and points to **Next: Add Joints ▶**.
- **One clean undo:** Auto Cut works on a whole figure or one that is already split, and **Ctrl+Z** brings back the exact figure from before the click.
- **Preview still available:** **👀 Preview cuts first** shows editable colour-coded rings, pivots and cut planes with a **✂ Cut N Parts Now** button. **👤 Try a one-piece Test Figure** loads the 140 mm sample solid for a quick try.
- **Calmer panel:** hand drawing, one-off cut presets, custom cut planes, scanner, da Vinci Anatomy Guide and AI assistant moved under **🛠 More cut tools**.
- Includes the movable icon toolbar, menus and tidier panels from 0.14.0.

### A calmer window with movable icons (0.14.0)
- **One slim icon toolbar in the 3D view:** the three rows of text buttons are replaced by a floating bar of clear painted icons — Solid, Wireframe, X-Ray, Frame All, Front / Side / Back / Top, Orbit, Pan, Move / Rotate / Scale, Draw Cut Line, Add Cut, Add Ball, Ghost (see-through joints), Symmetry, Frame Selected, Undo, Redo and Delete — with the Explode slider at its right end. Hover any icon for a plain-language tooltip; Undo, Redo and Delete grey out when there is nothing to act on.
- **Move the icons like in Photoshop:** drag any icon onto another spot to move it there. Drag the dotted grip on the left to move the whole toolbar anywhere in the 3D view (double-click the grip to dock it back at the top-left). Right-click an icon to hide it. **View › Customize Toolbar…** (or right-click the grip or an icon) shows every icon: click one to show or hide it, drag to move it, and **Reset to Default** puts everything back. Your arrangement is saved and restored the next time you open ActionCraft.
- **Menus instead of button rows:** the top bar now holds the ActionCraft name, the **Resin / Filament** switch and four menus — **File** (Import, Samples: Test Figure, Limb Block, Tolerance Strip; Open / Save project; Quit), **View** (Frame All / Selected, Camera, Shading, Explode, Step panel / Scene panel switches, Customize Toolbar, Reset Toolbar), **Tools** (AI Brain, References, Design Learner) and **Help** (User Manual, About ActionCraft) — plus the Blender status at the right. Click the Blender status for **Find Blender…**, **Use bundled Blender** and **Reconnect**.
- **Tidier panels:** the Scene panel has an **Import** button and a **+ New** menu for the Test Figure, Limb Block and Tolerance Strip, and **Resize & Orient** starts folded away so every part is visible; the duplicate view styles and Explode slider are gone from it. Step 1 shows a one-line print-profile summary instead of a second material switch, and the da Vinci Anatomy Guide in Steps 3 and 4 starts folded away. **View › Step panel / Scene panel** hides either side panel for a full-width 3D view.

### Reliability and AI Brain (from 0.13.1, included in this release)
- **Reliable release build:** fixed the release source checkout by tracking the optional AI vision helper (`src/brain/openai.rs`) that an overly broad ignore rule had left out. All Windows, macOS and Linux builds now compile from a clean clone.
- **GPU acceleration and full memory access:** the AI Brain's **Graphics memory and RAM** setting defaults to Auto (NVIDIA graphics card, sharing with system RAM when needed); choose **Share graphics card + RAM** for full access to both. GPU diagnostics in Step 1 report the window renderer, graphics adapters and Blender Cycles devices.

## Downloads — pick the file for your computer

| Computer | File |
|---|---|
| Windows 10/11, most PCs (64-bit) | `ActionCraft-v{{VERSION}}-windows-x64.zip` |
| Windows 10/11, 32-bit | `ActionCraft-v{{VERSION}}-windows-x86.zip` |
| Windows 11 on ARM (Snapdragon) | `ActionCraft-v{{VERSION}}-windows-arm64.zip` |
| Mac with Apple Silicon (M1 and newer) | `ActionCraft-v{{VERSION}}-macos-arm64.tar.gz` |
| Mac with an Intel processor | `ActionCraft-v{{VERSION}}-macos-x64.tar.gz` |
| Any Mac (Intel or Apple Silicon) | `ActionCraft-v{{VERSION}}-macos-universal.tar.gz` (one file, both kinds of Mac) |
| Ubuntu, Debian, Mint, Pop!_OS, Zorin | `ActionCraft-v{{VERSION}}-linux-x64.deb` (ARM: `-linux-arm64.deb`) — `sudo apt install ./ActionCraft-…deb` |
| Fedora, RHEL, openSUSE | `ActionCraft-v{{VERSION}}-linux-x64.rpm` (ARM: `-linux-arm64.rpm`) — `sudo dnf install ./ActionCraft-…rpm` |
| Any Linux, nothing to install | `ActionCraft-v{{VERSION}}-linux-x64.AppImage` (ARM: `-linux-arm64.AppImage`) — `chmod +x` and run |
| Any Linux, just the program | `ActionCraft-v{{VERSION}}-linux-x64.tar.gz` / `-linux-arm64.tar.gz` |

The `.zip` / `.tar.gz` archives hold only the program, its licence and the manuals, and use the Blender you already have (ActionCraft finds it, or click **Find Blender…**). The Linux x64 `.deb` and `.AppImage` include Blender 4.5 LTS. Linux builds need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later).

**Installers with Blender included** (when they built for this release): Windows `.msi` / `-setup.exe` / `-portable.zip`, macOS `.dmg` (incl. `universal`), and an Arch `PKGBUILD`.

**Checking a download:** every file has a matching `.sha256`, and `SHA256SUMS.txt` lists them all
(`sha256sum -c SHA256SUMS.txt --ignore-missing` on Linux, `shasum -a 256 -c` on macOS, `Get-FileHash` on Windows).

**First launch on a Mac:** the app isn't notarised — right-click it → **Open** once, or run `xattr -dr com.apple.quarantine actioncraft`.

New here? The plain-language **[User Manual](https://github.com/{{REPO}}/blob/{{TAG}}/USER_MANUAL.md)** walks through every step. It's also inside the app: click **?** (or press F1).
