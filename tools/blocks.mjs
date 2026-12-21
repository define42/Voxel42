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
