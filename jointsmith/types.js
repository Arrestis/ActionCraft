// The joints you can choose, and where each one fits.
export const TYPES = {
  collar: { name: 'Captive swivel', does: 'Turns', how: 'A flanged peg turns inside a split collar, so it cannot pull out. Glue the collar into its socket.' },
  rodpin: { name: 'Rod swivel', does: 'Turns', how: 'A short metal rod is glued into one part and turns in the other. Best for thin limbs.' },
  ball: { name: 'Captive ball', does: 'Turns and tilts', how: 'A ball on a stem sits in a round seat. A split collar, glued in behind it, stops it pulling out.' },
  hinge: { name: 'Rod hinge', does: 'Bends one way', how: 'A tongue sits in a slot with a metal rod through both, the same idea as the 3D Printing Doctor Who figures.' },
  rocker: { name: 'Rocker hinge', does: 'Tips both ways', how: 'A rod hinge cut to tip forward and back.' },
  disc: { name: 'Disc and peg', does: 'Swings and lifts', how: 'The arm hinges on a flat link, and the peg on the other end of the link swivels in the body.' },
  barbell: { name: 'Barbell ball', does: 'Swings and spreads', how: 'A bar glued through the crotch has a ball at each end. Each ball swivels inside a thigh, held by a split collar.' },
  tdisc: { name: 'T-joint', does: 'Swings and spreads', how: 'Like the later Character Options figures, which also move a little to the side. A peg swivels in the crotch to swing the leg, and a rod hinge inside the thigh lets it out sideways.' },
  tbar: { name: 'T-bar', does: 'Swings only', how: 'Like the standard Character Options T-bar. Both legs turn on one hidden bar, and the thigh swivel below gives the rotation. The simplest hip, with the smallest gaps.' },
  none: { name: 'No joint', does: 'Stays solid', how: 'The sculpt is not cut here.' },
};
export const KINDS = {
  neck: { name: 'Neck', types: ['collar', 'ball', 'rodpin', 'none'] },
  shoulder: { name: 'Shoulder', pair: true, types: ['disc', 'ball', 'collar', 'none'] },
  bicep: { name: 'Bicep', pair: true, types: ['collar', 'rodpin', 'none'] },
  elbow: { name: 'Elbow', pair: true, types: ['hinge', 'collar', 'none'] },
  wrist: { name: 'Wrist', pair: true, types: ['rodpin', 'collar', 'rocker', 'ball', 'none'] },
  waist: { name: 'Waist', types: ['collar', 'ball', 'rodpin', 'none'] },
  hip: { name: 'Hip', pair: true, together: true, types: ['tdisc', 'ball', 'barbell', 'tbar', 'none'] },
  thigh: { name: 'Thigh', pair: true, types: ['collar', 'rodpin', 'none'] },
  knee: { name: 'Knee', pair: true, types: ['hinge', 'collar', 'none'] },
  ankle: { name: 'Boot top', pair: true, types: ['collar', 'rocker', 'ball', 'rodpin', 'none'] },
};
/** Some types look and read differently at the shoulder and hip. */
const SPECIAL = {
  'shoulder-ball': { name: 'Ball and socket', does: 'Swings and lifts', how: 'A ball stud is glued into the chest. The ball swivels in a socket inside the arm, held by a split collar.' },
  'hip-ball': { name: 'Ball and socket', does: 'Swings and spreads', how: 'Each leg has its own ball stud, glued into the body like the shoulder ball. The ball swivels in a socket inside the thigh, held by a split collar.' },
};
export const typeInfo = (id, type) => SPECIAL[`${kindOf(id)}-${type}`] || TYPES[type];
export const JOINT_IDS = Object.entries(KINDS).flatMap(([k, v]) => v.pair ? [k + 'L', k + 'R'] : [k]);
export const kindOf = id => KINDS[id] ? id : id.slice(0, -1);
export const jointName = id => { const k = KINDS[kindOf(id)]; return k.name + (k.pair ? (id.endsWith('L') ? ' left' : ' right') : ''); };
