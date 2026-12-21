// Run against make run. Use --webgpu or --rgbm to exercise the other graphics paths.
import assert from "node:assert/strict";
import { chromium } from "playwright";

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
  const { backend, lighting } = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const slate = 2, blocks = [];
    // A flat deck above the trees and a wall 16.5 blocks north of the eye.
    for (let x = -14; x <= 14; x++) {
      for (let z = -5; z <= 14; z++) blocks.push(x, 15, z, slate);
      for (let y = 16; y <= 26; y++) blocks.push(x, y, -5, slate);
    }
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, blocks.map(BigInt), 42, false, 2);
    if (!game.visit(0n, 12n)) throw Error("Missing observation point");
    game.set_reflections(false);
    game.set_effects(false, false, 1);
    const resize = (width, height) => {
      if (canvas.width === width) return;
      canvas.width = width;
      canvas.height = height;
      game.resize(width, height);
    };
    const draw = (dt = 0) => game.frame(dt, 0, 0, false, false);
    const look = (yaw, pitch) => game.look(yaw - game.pose()[3], game.pose()[4] - pitch);
    for (let i = 0; i < 60 && game.stats()[3]; i++) draw();
    if (game.stats()[3] || game.block()[1] !== 16n) throw Error("Deck did not load");
    window.sky = phase => {
      look(Math.PI / 2, 0.32);
      game.set_time_of_day(phase);
      resize(768, 512);
      draw();
    };
    window.walk = x => {
      if (!game.visit(x, 12n) || game.block()[1] !== 16n) throw Error("Missing observation point");
      draw();
    };
    window.drift = () => {
      // Advance the animation without moving the observer or the sun.
      resize(96, 64);
      for (let i = 0; i < 32; i++) draw(0.1);
      resize(768, 512);
      draw();
      return game.time_of_day();
    };
    window.aperture = (side, height = 0) => {
      look(0, 0);
      game.set_sun(0, 17);
      game.set_effects(false, true, 1);
      const edits = height ? blocks.map((v, i) => i % 4 === 1 ? v + height : v) : [];
      for (let x = -4; x <= 4; x++) {
        for (let y = 19; y <= 24; y++) edits.push(x, y + height, -5, x * side > 0 ? 0 : slate);
      }
      game.apply_batch(edits.map(BigInt));
      if (height && (!game.visit(0n, 12n) || game.block()[1] !== BigInt(height + 16))) {
        throw Error("Missing high observation point");
      }
      draw();
    };
    window.screenWall = visible => {
      const screen = [];
      for (let x = -1; x <= 1; x++) {
        for (let y = 16; y <= 18; y++) screen.push(x, y, 11, visible ? slate : 0);
      }
      game.apply_batch(screen.map(BigInt));
      draw();
    };
    window.seal = () => {
      const room = [];
      for (let x = -5; x <= 5; x++) {
        for (let z = -4; z <= 14; z++) {
          room.push(x, 21, z, slate);
          if (Math.abs(x) === 5 || z === 14 || z === -4) {
            for (let y = 16; y < 21; y++) room.push(x, y, z, slate);
          }
        }
      }
      game.apply_batch(room.map(BigInt));
      draw();
      return game.stats()[4];
    };
    window.beams = (on, shadows = true) => {
      game.set_volumetrics(on);
      game.set_effects(false, shadows, 1);
      draw();
    };
    return { backend: game.backend(), lighting: game.lighting_info() };
  }, webgpu);
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  if (rgbm) assert.match(lighting, /HDR RGBM/);

  async function shot(name) {
    const path = "dist/atmosphere/tests/" + name + (webgpu ? "-gpu" : rgbm ? "-rgbm" : "-gl") + ".png";
    const png = await page.screenshot({ path, timeout: 60000 });
    return page.evaluate(async ({ src, name }) => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0);
      const pixels = (...rect) => ctx.getImageData(...rect).data;
      const mean = data => [0, 1, 2].map(channel => {
        let sum = 0;
        for (let i = channel; i < data.length; i += 4) sum += data[i];
        return Math.round(sum * 4 / data.length);
      });
      const sky = pixels(48, 36, 672, 230);
      if (name === "noon") window.noon = sky;
      let moved = 0;
      if (name === "clouds" || name === "parallax") {
        for (let i = 0; i < sky.length; i += 4) {
          if (Math.abs(sky[i] - window.noon[i]) > 8) moved++;
        }
      }
      return {
        sky: mean(sky), horizon: mean(pixels(450, 299, 90, 40)), moved,
        // Both patches are on the same shaded row underneath the openings.
        wall: [310, 438].map(x => mean(pixels(x, 236, 20, 20))[0]),
      };
    }, { src: "data:image/png;base64," + png.toString("base64"), name });
  }

  await page.evaluate(() => sky(30));
  const dawn = await shot("dawn");
  await page.evaluate(() => sky(300));
  const noon = await shot("noon");
  // Crossing X=0 also crosses the cloud field's wrapped coordinate origin.
  await page.evaluate(() => walk(-8n));
  const parallax = await shot("parallax");
  await page.evaluate(() => walk(0n));
  assert.equal(await page.evaluate(() => drift()), 300);
  const clouds = await shot("clouds");
  await page.evaluate(() => sky(900));
  const night = await shot("night");
  console.log(backend, { dawn: dawn.horizon, noon: noon.sky, parallax: parallax.moved, moved: clouds.moved, night: night.sky });
  assert.ok(dawn.horizon[0] > dawn.horizon[2] + 15, "Dawn horizon lost its warm tint");
  assert.ok(noon.sky[2] > noon.sky[0] + 15 && noon.sky[2] > night.sky[2] + 80, "Missing blue daylight");
  assert.ok(clouds.moved > 500, "Clouds did not move with the sun fixed");
  assert.ok(parallax.moved > 500, "Clouds followed the camera");

  // Swap the opening across the central pillar. Bloom and reflections are off.
  // The wall itself faces away from the sun, so only the air should brighten.
  await page.evaluate(() => aperture(1));
  const right = (await shot("right")).wall;
  await page.evaluate(() => beams(true, false));
  const noShadows = (await shot("no-shadows")).wall;
  await page.evaluate(() => beams(false));
  const off = (await shot("off")).wall;
  await page.evaluate(() => aperture(-1));
  const swapped = (await shot("swapped")).wall;
  await page.evaluate(() => beams(true));
  const left = (await shot("left")).wall;
  // Block the view half a block from the eye. Shafts behind this screen
  // should not leak onto its face, even when the opening changes sides.
  await page.evaluate(() => screenWall(true));
  const near = (await shot("near")).wall;
  await page.evaluate(() => aperture(1));
  const covered = (await shot("covered")).wall;
  await page.evaluate(() => screenWall(false));
  assert.equal(await page.evaluate(() => seal()), 0, "Room has a skylight");
  const sealed = (await shot("sealed")).wall;
  await page.evaluate(() => beams(false));
  const dark = (await shot("dark")).wall;
  // Move the entire deck up 256 blocks so the surface texture phase repeats.
  // Both the haze and the beam contribution should diminish with altitude.
  await page.evaluate(() => aperture(1, 256));
  const highOff = (await shot("high-off")).wall;
  await page.evaluate(() => beams(true));
  const high = (await shot("high")).wall;
  console.log(backend, { right, noShadows, off, swapped, left, near, covered, sealed, dark, highOff, high });
  assert.ok(off.every((r, i) => Math.abs(r - noShadows[i]) <= 1), "Shaft remained with shadows off");
  assert.ok(off.every((r, i) => Math.abs(r - swapped[i]) <= 1), "Wall changed without volumetrics");
  assert.ok(right[1] > left[1] + 15 && left[0] > right[0] + 15, "Light shafts did not follow the opening");
  assert.ok(near.every((r, i) => Math.abs(r - covered[i]) <= 4), "Shaft visible through an opaque screen");
  assert.ok(sealed.every((r, i) => r < 45 && Math.abs(r - dark[i]) <= 1), "Sunlight escaped into a sealed room");
  assert.ok(highOff[1] + 5 < off[1], "Haze did not thin with altitude");
  const highGain = high[1] - highOff[1];
  assert.ok(highGain > 3 && highGain + 5 < right[1] - off[1], "Shaft did not weaken with altitude");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
