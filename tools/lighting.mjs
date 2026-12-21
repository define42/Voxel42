// Run against make run. Use the real WASM renderer and a still camera so
// the only difference between frames is the light reaching the same floor.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { garden } from "./blocks.mjs";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 840 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="1440" height="840"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ webgpu, garden }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();

    // A vaulted cedar hall straddles the X=0 chunk seam at the normal spawn.
    const { slate, cedar, brick, moss, grass, amber, flower, longGrass, form, turn } = garden;
    const beam = cedar + turn[3], rail = cedar + turn[16];
    const blocks = [];
    for (let x = -6; x <= 10; x++) {
      const d = Math.abs(x - 2);
      for (let z = -4; z <= 12; z++) {
        const wall = d === 8 || z === -4 || z === 12;
        for (let y = 5; y <= 13; y++) {
          let b = wall || y === 5 || y === 13 ? slate : 0;
          if (wall && (y === 6 || y === 11)) b = brick;
          if (y === 5 && (d === 4 || z === 7)) b = z === 7 ? beam : rail;
          // Two shallow ramps lead to the crystal plinth at (2,8,2).
          if (y === 6 && d + Math.abs(z - 2) <= 2) b = slate;
          if (y === 7 && d === 0 && z === 2) b = cedar;
          if (y === 6 && d === 0 && z === 4) b = slate + form.lowRamp;
          if (y === 6 && d === 0 && z === 3) b = slate + form.highRamp;
          if (y === 6 && d === 0 && z === 2) b = brick;
          // Buttresses, trusses with sloped undersides and planted recesses.
          if ((z === -1 || z === 5) && y >= 6) {
            if (d === 5) b = y === 6 || y === 11 ? brick : cedar;
            if (y === 12 && d <= 5) b = beam;
            if (y === 11 && (d === 4 || d === 3)) {
              b = cedar + (d === 4 ? form.highRamp : form.lowRamp) + turn[x > 2 ? 6 : 14];
            }
          }
          if (z === -3 && d <= 4 && y >= 6) {
            if (d === 3 || y === 6) b = cedar;
            if (y === 11) b = beam;
            if (d + Math.abs(y - 9) === 2) b = amber;
            if (d + Math.abs(y - 9) < 2) b = moss;
          }
          if (d === 5 && z >= 0 && z <= 4) {
            if (y === 6) b = grass;
            if (y === 7) b = z % 2 ? flower : longGrass;
          }
          blocks.push(x, y, z, b);
        }
      }
    }
    const game = await start(document.querySelector("canvas"), !webgpu, blocks.map(BigInt), 42, false, 2);
    game.look(0, -0.15);
    const draw = () => game.frame(0, 0, 0, false, false);
    // Drop through a hatch and close it behind us.
    function enter() {
      game.apply(2n, 13n, 10n, 0);
      if (!game.visit(2n, 10n)) throw Error("Missing observation point");
      game.apply(2n, 13n, 10n, slate);
      draw();
    }
    window.revisit = () => {
      if (!game.visit(256n, 10n)) throw Error("Failed to stream out the hall");
      enter();
    };
    window.crystal = value => { game.apply(2n, 8n, 2n, value); draw(); };
    window.roof = (value, sides = false) => {
      const edits = [];
      for (const x of sides ? [-3, 7] : [-2, -1, 0, 1, 2, 3]) {
        for (let z = 2; z <= 4; z++) edits.push(x, 13, z, value);
      }
      game.apply_batch(edits.map(BigInt));
      draw();
    };
    enter();
    return game.backend();
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  // The floor patch lies west of X=0. The crystal is in the next chunk
  // and outside this patch, so only propagated light can change its color.
  // Compare mean RGB, allowing for small differences between GPU backends.
  async function shot(name) {
    const png = await page.screenshot(name ? {
      path: "dist/lighting/" + name + (webgpu ? "-webgpu" : "") + ".png",
    } : {});
    return page.evaluate(async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      function mean(x, y, w, h) {
        const ctx = new OffscreenCanvas(w, h).getContext("2d");
        ctx.drawImage(image, -x, -y);
        const bytes = ctx.getImageData(0, 0, w, h).data;
        const sum = [0, 0, 0];
        for (let i = 0; i < bytes.length; i += 4) {
          for (let j = 0; j < 3; j++) sum[j] += bytes[i + j];
        }
        return sum.map(n => Math.round(n / (w * h)));
      }
      return { floor: mean(440, 540, 30, 10), flower: mean(255, 393, 40, 26) };
    }, "data:image/png;base64," + png.toString("base64"));
  }
  function same(a, b, message) {
    for (const key of ["floor", "flower"]) {
      assert.ok(a[key].every((n, i) => Math.abs(n - b[key][i]) <= 2), message + " on " + key);
    }
  }

  const dark = await shot("dark");
  await page.evaluate(() => window.crystal(5));
  const lit = await shot("crystal");
  await page.evaluate(() => window.revisit());
  same(lit, await shot(), "Streaming the hall back in changed its lighting");
  await page.evaluate(() => window.crystal(0));
  same(dark, await shot(), "Removing the sun crystal left stale light");
  await page.evaluate(() => window.roof(0));
  const sky = await shot("skylight");
  await page.evaluate(() => window.roof(2));
  same(dark, await shot(), "Resealing the roof left stale skylight");
  // Daylight above the flower beds mixes with the light from the plinth.
  await page.evaluate(() => { window.roof(0, true); window.crystal(5); });
  const hall = await shot("hall");

  console.log(backend, { dark, lit, sky, hall });
  assert.ok(Math.max(...dark.floor) < 60, "Sealed room is too bright");
  const [r, g, b] = lit.floor.map((n, i) => n - dark.floor[i]);
  assert.ok(g > 15 && b > 15, "Crystal did not light adjacent chunk");
  assert.ok(g > r + 10, "Expected turquoise crystal light");
  assert.ok(sky.floor.every((n, i) => n > dark.floor[i] + 40), "Skylight did not illuminate the floor");
  assert.ok(hall.flower[0] > lit.flower[0] + 20, "Daylight did not reach the flower bed");
  // The island at (28,8,35) ends at Z=47. Building outward creates a new
  // column without a streaming event. The emitter itself must appear too.
  const counts = await page.evaluate(async ({ webgpu, garden }) => {
    const { start } = await import("./pkg/voxel42.js");
    const game = await start(document.createElement("canvas"), !webgpu, [], undefined, false, 4);
    const meshes = () => {
      game.frame(0, 0, 0, false, false);
      return game.stats()[0];
    };
    const before = meshes();
    game.apply(28n, 8n, 48n, garden.crystal);
    const placed = meshes();
    game.apply(28n, 8n, 48n, 0);
    const removed = meshes();
    game.free();
    return [before, placed, removed];
  }, { webgpu, garden });
  assert.deepEqual(counts, [counts[0], counts[0] + 1, counts[0]]);
  assert.deepEqual(errors, []);
  console.log("Lighting passed on", backend);
} finally {
  await browser.close();
}
