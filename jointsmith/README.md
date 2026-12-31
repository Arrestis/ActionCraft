# JointSmith 1.7

Turns one static sculpt (STL or OBJ) of a person, gorilla or four-legged animal into a posable figure. A fresh companion to ActionCraft that needs no Blender.

## Get it

- **App for Windows, Mac or Linux:** download it from the [Releases page](https://github.com/Arrestis/ActionCraft/releases).
- **No install:** download [`JointSmith.html`](JointSmith.html) with GitHub's **Download raw file** button and double-click it. It works offline in Chrome, Edge or Firefox.

Choose your sculpt, drag the dots to the joints, build, pose, then save the parts as a zip. The zip includes an illustrated PDF build guide.

Print the test arm and test hip first to tune the fit for your printer.

## Joints

Pick any joint in the list to see its picture, change its type and read its clearance.

| Where | Types |
| --- | --- |
| Neck | Drop into the collar (head and neck in one piece), captive swivel, captive ball, rod swivel |
| Waist | Captive swivel, captive ball, rod swivel |
| Shoulders | Disc and peg, ball and socket, captive swivel |
| Biceps, thighs | Captive swivel, rod swivel |
| Elbows, knees | Rod hinge, captive swivel |
| Wrists | Rod swivel, captive swivel, rocker hinge, captive ball |
| Hips | T-joint (swings and spreads, like later Character Options figures), T-bar (swings only, like the standard ones), ball and socket, barbell ball |
| Boot tops | Captive swivel, rocker hinge, captive ball, rod swivel |

Any joint can also be switched off.

**Animals.** Gorillas and four-legged animals are recognised when you load them, or pick the body yourself. Shoulders and hips use a side swivel that swings forward and back. Four-legged animals also get hocks and a tail joint.

**Clearance.** Each joint's gap is calculated from its type, the material and your printer's accuracy, and you can set your own. The build then reports the range after printing, the measured gap, the thinnest wall and any wobble. Rod holes use the fits measured in ActionCraft's 97 imported part files.

**Torso.** Two pinned halves, hollow or solid, that hold the neck, shoulders and waist between them, or one piece.

## Known limits

- A captive ball needs a limb about 8 mm thick, so most 5.5 inch wrists are too thin for one.
- Leg joints switch off when a robe or coat joins the legs.
- Animal legs swing forward and back only, not sideways. Legs thinner than about 4 mm stay solid.
- An animal in a running pose, or with a tail touching its legs, may need its dots placed by hand or stay solid there.
- Not yet test-printed.

## For developers

`index.html`, `ui.js`, `engine.js`, `worker.js`, `types.js`, `pictures.js`, `library.js`, `files.js` and `guide.js` are the source. `build-offline.mjs` packs them into `JointSmith.html`.
Uses [Manifold](https://github.com/elalish/manifold) (Apache-2.0) and [three.js](https://threejs.org) (MIT).

The desktop app is in `desktop/`: `cd desktop`, `npm install`, `npm start`. Pushing a `jointsmith-v…` tag builds, tests and releases it.
