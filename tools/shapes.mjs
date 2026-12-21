// Render the actual packed pieces without editing an IndexedDB or SQLite world.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright";
import { packed, shape as s, solids as m } from "./blocks.mjs";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const gpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (gpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
const output = "dist/shapes/" + (gpu ? "gpu-" : "gl-");
await mkdir("dist/shapes", { recursive: true });

function court() {
  const cells = [];
  const put = (x, y, z, id, shape = 0, orientation = 0) =>
    cells.push(x, 16 + y, z, packed(id, { shape, orientation }));
  // A gallery over the valley. The four central ramp segments have a
  // common base. The slopes flanking the roof occupy two vertical layers.
  for (let z = -11; z <= 12; z++) {
    for (let x = -13; x <= 13; x++) {
      put(x, 0, z, Math.abs(x) > 5 || z > 7 ? m.grass : m.slate);
      if (Math.abs(x) <= 5 && z >= -6 && z <= 0) put(x, 1, z, m.sandstone);
    }
  }
  for (const [x, z, h, leaf] of [[-8, -2, 6, m.amber], [7, -4, 7, m.broadleaf],
    [-6, -8, 8, m.broadleaf], [8, 2, 5, m.red]]) {
    for (let y = 1; y < h; y++) put(x, y, z, m.cedar);
    for (let i = -2; i <= 2; i++) {
      for (let j = -2; j <= 2; j++) {
        if (i * i + j * j > 5) continue;
        const top = h + Number(i * i + j * j < 3);
        if (i || j) put(x + i, h - 1, z + j, leaf, s.dome, 2);
        if (top > h) put(x + i, h, z + j, leaf);
        put(x + i, top, z + j, leaf, s.dome);
      }
    }
  }
  for (let x = -1; x <= 1; x++) {
    for (let z = 1; z <= 4; z++) put(x, 1, z, m.brick, s.quarterRamp4 - 3 * (z - 1));
  }
  for (const sign of [-1, 1]) {
    const facing = sign < 0 ? 4 : 12;
    for (let i = 0; i < 3; i++) put(sign * 2, 1, 3 - i, m.sandstone, s.quarterSlab + i);
    for (let z = -5; z <= 0; z++) {
      put(sign * 4, 2, z, m.brick, s.steepLowRamp, facing);
      put(sign * 4, 3, z, m.brick, s.steepHighRamp, facing);
    }
    put(sign * 3, 1, 2, m.sandstone, s.halfSlab);
    put(sign * 4, 1, 2, m.sandstone, s.roundRamp, 16 - facing);
    put(sign * 5, 1, 2, m.sandstone, s.roundRamp, facing);
    put(sign * 3, 1, 4, m.brick, s.dome);
  }
  for (const z of [-5, -1]) {
    for (let x = -3; x <= 3; x++) {
      const column = x % 2 !== 0;
      if (column) {
        put(x, 2, z, m.brick);
        put(x, 3, z, m.cedar);
      }
      put(x, 4, z, m.sandstone, column ? s.cube : s.channel, column ? 0 : 6);
      put(x, 5, z, column ? m.brick : m.sandstone, column ? s.dome : s.barrel, 4);
    }
  }
  for (let z = -4; z <= -2; z++) {
    for (let x = -3; x <= 3; x++) {
      put(x, 4, z, m.sandstone, s.vault, 2);
      put(x, 5, z, m.brick, s.barrel, 4);
    }
  }
  for (const x of [-2, 2]) put(x, 2, -3, m.crystal, s.dome);
  put(3, 3, 9, m.slate);
  return cells;
}

try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error") errors.push(e.text()); });
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html", body: '<body style="margin:0"><canvas width="96" height="64"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ gpu, cells, codes }) => {
    const { default: init, start, shape_preview } = await import("./pkg/voxel42.js");
    await init();
    const grids = new Set(codes.map(code => {
      const samples = shape_preview(code);
      if (samples.length !== 81 || !samples.every(h => h >= 0 && h <= 1)) throw Error("Bad preview " + code);
      return samples.join();
    }));
    if (grids.size !== 48 || shape_preview(48).length) throw Error("Shape registry mismatch");
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !gpu, cells.map(BigInt), 42, false, 2);
    window.game = game;
    if (!game.visit(3n, 9n)) throw Error("Gallery unavailable");
    game.preview_weather("clear");
    game.set_time_of_day(143);
    game.look(-0.3 - game.pose()[3], game.pose()[4] + 0.29);
    for (let i = 0; i < 70 && game.stats()[3]; i++) game.frame(0,0,0,false,false);
    canvas.width = innerWidth;
    canvas.height = innerHeight;
    game.resize(innerWidth, innerHeight);
    game.frame(0,0,0,false,false);
    return game.backend();
  }, { gpu, cells: court(), codes: Object.values(s) });
  assert.equal(backend, gpu ? "WebGPU" : "WebGL 2");
  await page.screenshot({path: output + "court.jpg", quality: 94});
  // A dense chunk must survive an index-buffer boundary, even when each
  // dome has 128 surface triangles before the side and bottom faces.
  const dense = [];
  for (let i = 0; i < 512; i++) {
    dense.push(i % 16, 24 + (i >> 8), -1 - ((i >> 4) % 16), packed(m.brick, {shape: s.dome}));
  }
  const [before, triangles] = await page.evaluate(cells => {
    const canvas = document.querySelector("canvas");
    canvas.width = 96;
    canvas.height = 64;
    game.resize(canvas.width, canvas.height);
    game.look(0, game.pose()[4] - 0.2);
    game.frame(0,0,0,false,false);
    const before = game.stats()[2];
    game.apply_batch(cells.map(BigInt));
    for (let i = 0; i < 2; i++) game.frame(0,0,0,false,false);
    return [before, game.stats()[2]];
  }, dense);
  // The shared index buffer covers 11 quads per voxel per draw.
  assert.ok(triangles - before > 11 * 16 ** 3 * 2, "Dense chunk did not exceed one draw");
  assert.deepEqual(errors, []);
  console.log(backend, "48 distinct previews, gallery and dense chunk passed.", triangles, "triangles");
} finally {
  await browser.close();
}
