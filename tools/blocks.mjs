// Reference values independent of the WASM decoder, for save and wire tests.
export const solids = {
  grass: 1, slate: 2, cedar: 3, amber: 4, crystal: 5, brick: 6, soil: 7, red: 8, moss: 9,
  sand: 10, snow: 11, dryGrass: 12, mud: 13, needles: 14, broadleaf: 15, cactus: 16,
  acacia: 17, sandstone: 18,
};
export const plants = { flower: 19, mushroom: 20, bush: 21, wheat: 22, longGrass: 23 };
export const water = 24;
export const shape = {
  cube: 0, ramp: 1, inner: 2, outer: 3, lowRamp: 4, lowInner: 5, lowOuter: 6,
  highRamp: 7, highInner: 8, highOuter: 9,
  quarterRamp1: 10, quarterInner1: 11, quarterOuter1: 12,
  quarterRamp2: 13, quarterInner2: 14, quarterOuter2: 15,
  quarterRamp3: 16, quarterInner3: 17, quarterOuter3: 18,
  quarterRamp4: 19, quarterInner4: 20, quarterOuter4: 21,
  steepLowRamp: 22, steepLowInner: 23, steepLowOuter: 24,
  steepHighRamp: 25, steepHighInner: 26, steepHighOuter: 27,
  quarterSlab: 28, halfSlab: 29, threeQuarterSlab: 30,
  roundRamp: 31, roundInner: 32, roundOuter: 33,
  coveRamp: 34, coveInner: 35, coveOuter: 36,
  barrel: 37, dome: 38, roundCorner: 39,
  sCurveRamp: 40, sCurveInner: 41, sCurveOuter: 42,
  channel: 43, bowl: 44, wave: 45, saddle: 46, vault: 47,
};

export function packed(id, { shape = 0, orientation = 0, state = 0 } = {}) {
  return (id | (state << 16) | (orientation << 21) | (shape << 26)) >>> 0;
}

// Playwright can pass data but not functions to page.evaluate. Supply the
// independent fields as unsigned values that the scene builders can add.
export const garden = {
  ...solids,
  flower: packed(plants.flower, { state: 3 }),
  longGrass: packed(plants.longGrass, { state: 3 }),
  turn: Array.from({ length: 24 }, (_, orientation) => packed(0, { orientation })),
  form: Object.fromEntries(Object.entries(shape).map(([name, shape]) => [name, packed(0, { shape })])),
};
