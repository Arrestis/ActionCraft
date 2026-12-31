# JointSmith 1.2

Turns one static sculpt (STL or OBJ) into a posable 5.5 inch (140 mm) figure. A fresh companion to ActionCraft: no Blender and nothing to install.

## Try it

1. Download [`JointSmith.html`](JointSmith.html) (open it, then use GitHub's **Download raw file** button).
2. Double-click it. It opens in Chrome, Edge or Firefox and works offline.
3. Choose your sculpt, drag the dots to the joints, build, pose, then save the parts as a zip.

Print the test arm first to tune the gap for your printer.

## What it makes

- Rod hinges at the elbows and knees (1.5 mm rod by default).
- Captive swivels at the neck, waist, biceps, thighs and boots, and rod swivels where a limb is thin.
- Shoulders that swing and lift, and hips on one hidden axle.
- An optional torso in front and back halves, solid or hollow, which close round the neck, waist and shoulder pegs. The hollow wall is 6% of the torso width (1.2 to 2.5 mm) unless you set it.
- Rod holes sized from the 97 imported part files in ActionCraft's joint library. Add more `*_joint_presets.json` files in the page.

## Known limits

- Hips swing forward and back, not sideways.
- Leg joints switch off when a robe or coat joins the legs.
- Not yet test-printed. Tested on made-up figures only.

## For developers

`index.html`, `ui.js`, `engine.js`, `worker.js`, `library.js` and `files.js` are the source. `build-offline.mjs` packs them into `JointSmith.html`.
Uses [Manifold](https://github.com/elalish/manifold) (Apache-2.0) and [three.js](https://threejs.org) (MIT).
