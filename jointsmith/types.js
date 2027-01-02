// The joints you can choose, and where each one fits.
export const TYPES = {
  collar: { name: 'Captive swivel', does: 'Turns', how: 'A flanged peg turns inside a split ring, so it cannot pull out. Glue the ring into its socket.' },
  twist: { name: 'Twist lock', does: 'Turns', how: 'A solid peg with two lugs. Put it in with the hand or foot facing backwards, then turn it to the front: the lugs lock behind a lip. Nothing bends, so it is the strongest choice for thin wrists and ankles. At a cuff, the hand is parted inside the edge of the sleeve and a solid block joins it to the peg.' },
  plug: { name: 'Ball plug', does: 'Turns', how: 'A thick round block fits up inside the other part and takes the strain. A short stem and a cut-away ball above it pop through a tight throat, so it turns but stays in. The hand narrows into a round plug that goes up inside the cuff or wrist, and the ankle goes down inside the shoe with the joint hidden there.' },
  ridge: { name: 'Ridge peg', does: 'Turns', how: 'A thick solid peg with a low ring near its root. The ring clicks into a groove just inside the hole. The strongest twist for a thick limb.' },
  axle: { name: 'Solid hip pegs', does: 'Swings only', how: 'The pelvis has a thick solid peg on each side. Each thigh pushes onto its peg until a low ring clicks into a groove. Nothing loose, and nothing to glue.' },
  rodpin: { name: 'Rod swivel', does: 'Turns', how: 'A short metal rod is glued into one part and turns in the other. Best for thin limbs.' },
  ball: { name: 'Captive ball', does: 'Turns and tilts', how: 'A ball on a stem sits in a round seat. A split ring, glued in behind it, stops it pulling out.' },
  hinge: { name: 'Round knuckle on a rod', does: 'Bends one way', how: 'Two round cheeks with a round tongue between them, all the same size, so the joint stays full and smooth when it bends, as on the Character Options figures. A metal rod goes through.' },
  rocker: { name: 'Rocker hinge', does: 'Tips both ways', how: 'A rod hinge cut to tip forward and back.' },
  disc: { name: 'Disc and peg', does: 'Swings and lifts', how: 'The arm hinges on a flat link, and the peg on the other end of the link swivels in the body.' },
  barbell: { name: 'Barbell ball', does: 'Swings and spreads', how: 'A bar glued through the crotch has a ball at each end. Each ball swivels inside a thigh, held by a split ring.' },
  tdisc: { name: 'T-joint', does: 'Swings and spreads', how: 'Like the later Character Options figures, which also move a little to the side. A peg swivels in the crotch to swing the leg, and a rod hinge inside the thigh lets it out sideways.' },
  tbar: { name: 'T-bar', does: 'Swings only', how: 'Like the standard Character Options T-bar. Both legs turn on one hidden bar, and the thigh swivel below gives the rotation. The simplest hip, with the smallest gaps.' },
  tucked: { name: 'Drop into the collar', does: 'Turns, keeps the collar whole', how: 'Head and neck are one piece. The cut follows the gap inside the collar and under the hair, so no line crosses the skin or the shirt. A peg on the bottom of the neck turns in the torso, held by a split ring, or by the two halves of the torso.' },
  swing: { name: 'Side swivel', does: 'Swings forward and back', how: 'The top of the leg is a round disc that turns against the side of the body on a captive peg. Where the body is too narrow for a peg, a metal rod is used.' },
  none: { name: 'No joint', does: 'Stays solid', how: 'The sculpt is not cut here.' },
};
export const KINDS = {
  neck: { name: 'Neck', types: ['collar', 'tucked', 'ball', 'rodpin', 'none'] },
  shoulder: { name: 'Shoulder', pair: true, types: ['disc', 'ball', 'collar', 'none'] },
  bicep: { name: 'Bicep', pair: true, types: ['plug', 'ridge', 'collar', 'twist', 'rodpin', 'none'] },
  elbow: { name: 'Elbow', pair: true, types: ['hinge', 'collar', 'none'] },
  wrist: { name: 'Wrist', pair: true, types: ['plug', 'twist', 'collar', 'rodpin', 'rocker', 'ball', 'none'] },
  waist: { name: 'Waist', types: ['plug', 'collar', 'ball', 'rodpin', 'none'] },
  hip: { name: 'Hip', pair: true, together: true, types: ['axle', 'tdisc', 'ball', 'barbell', 'tbar', 'none'] },
  thigh: { name: 'Thigh', pair: true, types: ['ridge', 'collar', 'twist', 'rodpin', 'none'] },
  knee: { name: 'Knee', pair: true, types: ['hinge', 'collar', 'none'] },
  ankle: { name: 'Boot top', pair: true, types: ['plug', 'twist', 'collar', 'rocker', 'ball', 'rodpin', 'none'] },
};
/** Animals use the same joints with their own names, choices and starting types. 'ape' walks on its knuckles, 'four' stands on four legs. */
const PERSON = Object.fromEntries(Object.entries(KINDS).map(([k, v]) => [k, { name: v.name, types: v.types }]));
KINDS.tail = { name: 'Tail', types: ['collar', 'ball', 'rodpin', 'none'] };
const BODIES = {
  person: {},
  ape: { shoulder: { types: ['swing', 'disc', 'ball', 'none'] }, hip: { types: ['swing', 'none'] }, waist: { name: 'Middle' }, ankle: { name: 'Ankle' } },
  four: { shoulder: { types: ['swing', 'none'] }, hip: { types: ['swing', 'none'] }, bicep: { name: 'Front leg twist', types: ['none', 'collar', 'rodpin'] }, thigh: { name: 'Back leg twist', types: ['none', 'collar', 'rodpin'] }, wrist: { name: 'Front ankle', types: ['rocker', 'rodpin', 'collar', 'none'] }, ankle: { name: 'Hock', types: ['rocker', 'rodpin', 'collar', 'none'] }, waist: { name: 'Middle', types: ['none', 'collar', 'ball', 'rodpin'] } },
};
export let bodyKind = 'person';
export function setBody(kind) { bodyKind = BODIES[kind] ? kind : 'person'; for (const k in PERSON) Object.assign(KINDS[k], PERSON[k], BODIES[bodyKind][k] || {}); KINDS.hip.together = bodyKind === 'person'; }
/** Some types look and read differently at the shoulder and hip. */
const SPECIAL = {
  'shoulder-ball': { name: 'Ball and socket', does: 'Swings and lifts', how: 'A ball stud is glued into the chest. The ball swivels in a socket inside the arm, held by a split ring.' },
  'hip-ball': { name: 'Ball and socket', does: 'Swings and spreads', how: 'Each leg has its own ball stud, glued into the body like the shoulder ball. The ball swivels in a socket inside the thigh, held by a split ring.' },
};
/** The same joints when they are made to snap together. */
const SNAP = {
  collar: { name: 'Snap swivel', how: 'A peg with a slotted, springy head is pushed in until it clicks. The head opens behind a lip, so it turns but cannot pull out. No glue.' },
  ball: { name: 'Snap ball', how: 'A slotted ball is pushed through the narrower mouth of its seat and opens inside. It turns and tilts. No glue.' },
  hinge: { name: 'Round knuckle', how: 'Two round cheeks with a round tongue between them, all the same size, so the joint stays full and smooth when it bends, as on the Character Options figures. A printed pin with a flush head clicks in from the hidden side.' },
  rocker: { name: 'Snap pin rocker', how: 'A pin hinge cut to tip forward and back. The printed pin clicks in.' },
  disc: { name: 'Slotted ball and disc', how: 'The round top of the arm is slotted, and a thick disc fills the slot. A printed pin clicks through both. The disc’s peg turns in the body: it snaps in, or is trapped between the torso halves.' },
  barbell: { name: 'Barbell ball', how: 'A bar slides through the crotch, and each thigh snaps onto the slotted ball at its end. The thighs keep the bar in place, so it needs no glue.' },
  tdisc: { name: 'T-joint', how: 'A peg snaps into the crotch and turns to swing the leg. A printed pin inside the thigh lets the leg out to the side.' },
  tbar: { name: 'T-bar', how: 'Both legs snap onto the springy ends of one hidden bar. The simplest hip, with the smallest gaps.' },
  tucked: { how: 'Head and neck are one piece. Only the neck and head turn: the collar, shirt and bare chest stay on the torso. A round column carries the neck down inside the shirt, and a ball under it is trapped between the torso halves, or a springy peg snaps into a one-piece torso.' },
  swing: { how: 'The top of the leg is a round disc that turns against the side of the body on a snap-in peg. Where the body is too narrow for a peg, a metal rod is used.' },
  'shoulder-ball': { how: 'A stud snaps into the chest, or is trapped between the torso halves. The arm snaps onto its slotted ball.' },
  'hip-ball': { how: 'Each leg has its own stud that snaps into the body. The thigh snaps onto its slotted ball.' },
};
export let fixing = 'snap';
export const setFix = f => { fixing = f === 'rods' ? 'rods' : 'snap'; };
export const typeInfo = (id, type) => { const key = `${kindOf(id)}-${type}`, own = SPECIAL[key]; return { ...(own || TYPES[type]), ...(fixing === 'snap' ? SNAP[own ? key : type] : {}) }; };
export const JOINT_IDS = Object.entries(KINDS).flatMap(([k, v]) => v.pair ? [k + 'L', k + 'R'] : [k]);
export const kindOf = id => KINDS[id] ? id : id.slice(0, -1);
export const jointName = id => { const k = KINDS[kindOf(id)]; return k.name + (k.pair ? (id.endsWith('L') ? ' left' : ' right') : ''); };
