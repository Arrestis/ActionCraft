# JointSmith 1.12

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
| Neck | Drop into the collar (head and neck in one piece), snap swivel, snap ball, rod swivel |
| Waist | Ball plug, snap swivel, snap ball, rod swivel |
| Shoulders | Slotted ball and disc, ball and socket, snap swivel |
| Biceps, thighs | Ball plug (bicep), ridge peg, snap swivel, twist lock, rod swivel |
| Elbows, knees | Snap pin hinge, snap swivel |
| Wrists | Ball plug, twist lock, snap swivel, rod swivel, rocker hinge, snap ball |
| Hips | Solid hip pegs, T-joint (swings and spreads, like later Character Options figures), T-bar (swings only, like the standard ones), ball and socket, barbell ball |
| Boot tops | Ball plug, twist lock, snap swivel, rocker hinge, snap ball, rod swivel |

Any joint can also be switched off.

**Printed snaps.** Joints lock without metal rods or glue wherever the limb is thick enough. Each snap is sized so the plastic stretches no more than a set limit: 8% for a hard and flexible resin mix, 3.5% for hard resin, 4% for filament. These limits are estimates, so print a test arm first. Where a limb is too thin, a metal rod is used and the report says so. You can also switch the whole figure to metal rods and glued rings.

**Hand-made joint style.** The starting joints copy a set of hand-made figure parts: a thick block with a cut-away ball for wrists, biceps, ankles and waist, a thick peg with a low ring for thighs, solid pegs on the pelvis for hips, and a slotted ball and disc for shoulders. Where a limb is too thin, a twist lock, a snap or a metal rod is used and the report says so.

**Knees and elbows.** Two round cheeks with a round tongue between them, all the same size and as big as the limb allows, with each half cupped to fit the other. The joint closes to a fine line when straight and stays full and smooth when it bends. The printed pin has a flush head.

**Wrists and ankles.** The cut follows the real slope of the cuff. The hand narrows into a round plug that goes up inside it, and a bare wrist is cut the same way. The sock or ankle carries on down inside the shoe to a rounded end, with the ball joint hidden in the shoe. Limbs too thin for this get a slimmer snap or a metal rod, and the report says so.

**Hips and armpits.** The crotch piece holds only what lies on the middle line of the sculpt, with a rounded end, so no slice of thigh hangs from it. There is 0.35 mm of space above the thighs (0.5 mm in filament), and the hip card has a box to change it. Under the arms, whatever was part of the shirt is taken off the sleeve in a smooth taper, and the edges on both sides are blended.

**Neck.** With a collar, the neck gets a clean cut inside it. Only the head and neck turn. The collar, shirt and bare chest stay on the torso.

**Clean finished parts.** Give it parts that already have joints. It closes holes, removes loose specks and makes huge files smaller, without changing the joints (the surface moves by about 0.01 mm at most). It can also match up two body halves and add locator pins.

**Soft clothing.** Add a kilt, belt, sporran, coat or bag as its own STL, or have a kilt made to measure. The pieces can be joined into one. The body is cleared out of them, and they save as `Soft-` files for flexible resin or TPU.

**Animals.** Gorillas and four-legged animals are recognised when you load them, or pick the body yourself. Shoulders and hips use a side swivel that swings forward and back. Four-legged animals also get hocks and a tail joint.

**Clearance.** Each joint's gap is calculated from its type, the material and your printer's accuracy, and you can set your own. The build then reports the range after printing, the measured gap, the thinnest wall and any wobble. Rod holes use the fits measured in ActionCraft's 97 imported part files.

**Torso.** Two halves, hollow or solid, that snap together and hold the shoulders and waist between them, or one piece.

## Known limits

- Filament needs thicker limbs than resin, so wrists and ankles on a 5.5 inch figure usually get a metal rod.
- A snap ball needs a limb about 8 mm thick, so most 5.5 inch wrists are too thin for one.
- Leg joints switch off when a robe or coat joins the legs.
- Animal legs swing forward and back only, not sideways. Legs thinner than about 4 mm stay solid.
- An animal in a running pose, or with a tail touching its legs, may need its dots placed by hand or stay solid there.
- Not yet test-printed.

## For developers

`index.html`, `ui.js`, `engine.js`, `worker.js`, `types.js`, `pictures.js`, `library.js`, `files.js` and `guide.js` are the source. `build-offline.mjs` packs them into `JointSmith.html`.
Uses [Manifold](https://github.com/elalish/manifold) (Apache-2.0) and [three.js](https://threejs.org) (MIT).

The desktop app is in `desktop/`: `cd desktop`, `npm install`, `npm start`. Pushing a `jointsmith-v…` tag builds, tests and releases it.
