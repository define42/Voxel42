// Run against make run. Use --webgpu or --rgbm to exercise the other rendering paths.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { packed, water } from "./blocks.mjs";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const rgbm = process.argv.includes("--rgbm");
assert.ok(!(webgpu && rgbm), "Use --rgbm with WebGL 2 only");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 768, height: 512 } });
  // Model a WebGL 2 device without floating-point render targets.
  if (rgbm) await page.addInitScript(() => {
    const gl = WebGL2RenderingContext.prototype;
    const { getExtension, getSupportedExtensions } = gl;
    const missing = ext => /color_buffer_(half_)?float/i.test(ext);
    gl.getExtension = function(ext) {
      return missing(ext) ? null : getExtension.call(this, ext);
    };
    gl.getSupportedExtensions = function() {
      return getSupportedExtensions.call(this)?.filter(ext => !missing(ext)) ?? null;
    };
  });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="64"></canvas>',
  }));
  await page.goto(origin + "/");
  const info = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, [], 42, false, 2);
    game.set_time_of_day(300);
    game.set_effects(false, false, 1);
    game.set_reflections(false);
    const resize = (width, height) => {
      if (canvas.width === width) return;
      canvas.width = width;
      canvas.height = height;
      game.resize(width, height);
    };
    const draw = () => game.frame(0, 0, 0, false, false);
    for (let i = 0; i < 60 && game.stats()[3]; i++) draw();
    if (game.stats()[3]) throw Error("Terrain did not finish loading");
    window.game = game;
    // Keep intermediate movement frames small on software graphics drivers.
    window.ticks = (n, forward = 0, rise = false, dive = false) => {
      resize(96, 64);
      game.swim(rise, dive);
      for (let i = 0; i < n; i++) game.frame(0.1, forward, 0, false, false);
      game.swim(false, false);
    };
    window.still = () => {
      resize(768, 512);
      draw();
      return { level: game.water_level(), feet: Number(game.block()[1]) + game.pose()[1] };
    };
    return { backend: game.backend(), level: game.water_level(), lighting: game.lighting_info() };
  }, webgpu);
  assert.equal(info.backend, webgpu ? "WebGPU" : "WebGL 2");
  if (rgbm) assert.match(info.lighting, /HDR RGBM/);
  assert.equal(info.level, 0);

  async function shot(name) {
    const path = "dist/water/" + name + (webgpu ? "-gpu" : rgbm ? "-rgbm" : "-gl") + ".png";
    const png = await page.screenshot({ path, timeout: 60000 });
    const data = await page.evaluate(async ({ src, name }) => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0);
      const region = (...rect) => ctx.getImageData(...rect).data;
      const mean = pixels => [0, 1, 2].map(channel => {
        let sum = 0;
        for (let i = channel; i < pixels.length; i += 4) sum += pixels[i];
        return Math.round(sum * 4 / pixels.length);
      });
      const floor = region(236, 190, 296, 132);
      const diff = base => {
        if (!base) return;
        let shifted = 0, sum = 0;
        for (let i = 0; i < floor.length; i += 4) {
          const delta = Math.abs(floor[i] - base[i]);
          if (delta > 50) shifted++;
          sum += delta;
        }
        return { shifted, mae: sum * 4 / floor.length };
      };
      if (name === "dry") window.dryPixels = floor;
      if (name === "wet") window.wetPixels = floor;
      return {
        sky: mean(region(300, 50, 180, 90)),
        // Look along the river towards the far edge of the loaded water.
        horizonRed: Math.max(...region(344, 300, 80, 175).filter((_, i) => i % 4 === 0)),
        floor: mean(floor),
        mirror: mean(region(362, 213, 44, 44)),
        sand: mean(region(433, 238, 14, 30)),
        slate: mean(region(488, 238, 14, 30)),
        dry: diff(window.dryPixels),
        wet: diff(window.wetPixels),
      };
    }, { src: "data:image/png;base64," + png.toString("base64"), name });
    assert.ok(data.floor[1] > 25, name + " frame was dark");
    return data;
  }

  // Walk off the bank at spawn. Keep the same view down the river for all three shots.
  const floating = await page.evaluate(() => {
    ticks(14, 1);
    ticks(25);
    game.look(Math.PI / 2 - game.pose()[3], game.pose()[4] - 0.31);
    return still();
  });
  const air = await shot("floating");
  assert.equal(floating.level, 1);
  assert.ok(Math.abs(floating.feet - 2.575) < 0.1);
  const dive = await page.evaluate(() => { ticks(15, 0, false, true); return still(); });
  const underwater = await shot("diving");
  assert.equal(dive.level, 2);
  assert.ok(dive.feet < floating.feet - 2);
  const rise = await page.evaluate(() => { ticks(18, 0, true); return still(); });
  const surface = await shot("surfaced");
  assert.equal(rise.level, 1);
  console.log(info.backend, {
    air: air.sky, underwater: underwater.sky, horizonRed: underwater.horizonRed, surfaced: surface.sky,
  });
  assert.ok(underwater.sky[2] > underwater.sky[0] + 30, "Missing underwater tint");
  assert.ok(underwater.sky[0] + 40 < Math.min(air.sky[0], surface.sky[0]), "Immersion did not change the view");
  assert.ok(underwater.horizonRed < 100, "Sky leaking through the distant river while diving");

  // The striped floor provides high-contrast boundaries to check transmission
  // through moving water at a fixed camera position, light and exposure.
  await page.evaluate(() => {
    const blocks = [];
    const sand = 10, slate = 2;
    for (let x = -5; x <= 5; x++) {
      for (let z = -5; z <= 4; z++) {
        blocks.push(x, 15, z, x % 2 ? sand : slate);
        if (Math.abs(x) === 5 || z === -5 || z === 4) blocks.push(x, 16, z, slate);
      }
    }
    for (let y = 17; y <= 19; y++) blocks.push(0, y, 4, slate);
    game.apply_batch(blocks.map(BigInt));
    if (!game.visit(0n, 4n)) throw Error("Missing observation point");
    game.look(-game.pose()[3], game.pose()[4] + Math.atan2(5.62, 4));
    game.set_water_tool(true);
    still();
  });
  const dry = await shot("dry");
  async function edit(slot, value) {
    const { proposal, changes } = await page.evaluate(slot => {
      const proposal = game.propose(slot, 0, 0, 0);
      if (!proposal) throw Error("Missing target for slot " + slot);
      const [x, y, z, packed] = proposal;
      const changes = game.apply(x, y, z, Number(packed));
      still();
      return { proposal: Array.from(proposal, Number), changes: Array.from(changes, Number) };
    }, slot);
    assert.deepEqual(proposal, [0, 16, 0, value]);
    const cells = new Map();
    for (let i = 0; i < changes.length; i += 4) {
      const [x, y, z, block] = changes.slice(i, i + 4);
      assert.equal(y, 16);
      cells.set(x + "," + z, block);
    }
    assert.equal(cells.size * 4, changes.length, "Duplicate water edit");
    return cells;
  }
  const spring = packed(water, { state: 1 });
  const filled = await edit(11, spring);
  // Flow crosses both chunk seams and stops at the walls or seven steps.
  const expected = new Map();
  for (let x = -4; x <= 4; x++) {
    for (let z = -4; z <= 3; z++) {
      const distance = Math.abs(x) + Math.abs(z);
      if (distance <= 7) expected.set(x + "," + z, packed(water, { state: distance + 1 }));
    }
  }
  assert.deepEqual(filled, expected);
  const dig = await page.evaluate(() => Array.from(game.propose(-1, 0, 0, 0), Number));
  assert.deepEqual(dig, [0, 15, 0, 0], "Dig should reach the bed through water");
  const wet = await shot("wet");
  await page.evaluate(() => { ticks(12); still(); });
  const ripples = await shot("ripples");
  const drained = await edit(-2, 0);
  assert.deepEqual(drained, new Map(Array.from(filled.keys(), key => [key, 0])));
  const restored = await shot("drained");
  console.log(info.backend, {
    cells: filled.size, dry: dry.floor, wet: wet.floor,
    movingPixels: ripples.wet.shifted, restoredError: restored.dry.mae,
  });
  assert.ok(wet.floor[0] + 10 < dry.floor[0], "Missing water attenuation");
  assert.ok(wet.sand[0] > wet.slate[0] + 25, "Floor not visible through water");
  assert.ok(ripples.wet.shifted > 150, "Refraction did not move stripe boundaries");
  assert.ok(restored.dry.mae < 1, "Water remained after scooping");

  // Use a non-reflective bed so that only the water can mirror the lamp.
  // Hold time, camera, ripples and the actual light from the lamp fixed.
  await page.evaluate(water => {
    const blocks = [0, 19, -2, 5];
    for (let x = -4; x <= 4; x++) {
      for (let z = -4; z <= 3; z++) blocks.push(x, 15, z, 10, x, 16, z, water);
    }
    game.apply_batch(blocks.map(BigInt));
    game.set_time_of_day(900);
    game.set_water_tool(false);
    still();
  }, water);
  const off = await shot("mirror-off");
  await page.evaluate(() => { game.set_reflections(true); still(); });
  const on = await shot("mirror-on");
  console.log(info.backend, { reflectionOff: off.mirror, reflectionOn: on.mirror });
  assert.ok(on.mirror[1] > off.mirror[1] + 4, "Missing crystal reflection in water");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
