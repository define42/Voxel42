// A sundial in a sky garden, then three isolated shadow receivers.
// Run against make run with the same Playwright installation as tools/pbr.mjs.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { garden } from "./blocks.mjs";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const rgbm = process.argv.includes("--rgbm");
assert.ok(!(webgpu && rgbm), "Use --rgbm with WebGL 2 only");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 840 } });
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
    body: '<body style="margin:0"><canvas width="1440" height="840"></canvas>',
  }));
  await page.goto(origin + "/");
  const { backend, lighting } = await page.evaluate(async ({ webgpu, garden }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();

    // The thin upper and lower slopes frame the slate and brick wheel.
    const { grass, slate, cedar, amber, crystal, brick, red, sand, flower, longGrass, form, turn } = garden;
    const blocks = [];
    for (let x = -12; x <= 12; x++) {
      const d = Math.abs(x), inward = x < 0 ? 4 : 12;
      for (let z = -10; z <= 12; z++) {
        const path = d <= 2 || z <= -3;
        for (let y = 15; y <= 27; y++) {
          let b = 0;
          if (y === 15) {
            b = path ? slate : grass;
            if (d === 2 || z === -3) b = cedar + turn[z === -3 ? 3 : 16];
            if (d < 2 && Math.abs(z - 4) + d === 1) b = sand;
            if (d === 0 && z === 4) b = brick;
          }
          if (y === 16 && !path) {
            if ((7 * x + 3 * z) % 4 === 0) b = flower;
            else if ((x + z) % 3) b = longGrass;
          }

          // Crystal lanterns between the flower beds, with sloped caps.
          if ((z === 5 || z === -1) && d === 4) {
            if (y === 16) b = brick;
            if (y === 17) b = cedar;
            if (y === 18) b = crystal;
            if (y === 19) b = slate + form.lowRamp + turn[inward];
          }
          // Broad canopies frame the wheel, with a folded rim at each corner.
          const dx = d - 9, dz = z - 2;
          const radius = Math.max(Math.abs(dx), Math.abs(dz));
          if (!radius && y >= 16 && y <= 22) b = cedar;
          if (radius <= 3 && y >= 20 && y <= 23) {
            const high = 23 - Math.max(radius - 1, 0);
            const leaf = x < 0 ? red : amber;
            const face = dx > 0 ? inward : 16 - inward;
            const corner = Math.abs(dx) === Math.abs(dz);
            let dir = radius === Math.abs(dx) ? face : dz < 0 ? 8 : 0;
            if (corner) dir = face === 4 ? (dz < 0 ? 4 : 0) : (dz < 0 ? 8 : 12);
            if (radius === 3 && y === 20) b = leaf + (corner ? form.lowOuter : form.lowRamp) + turn[dir + 2];
            else if (radius > 0 && y < high) b = leaf;
            if (y === high) b = radius > 1 ? leaf + (corner ? form.outer : form.ramp) + turn[dir] : leaf;
          }
          // Three broad steps lead to the wheel at the end of the garden.
          if (d <= 6 && y >= 16 && y <= 18 && z >= -8) {
            const edge = 15 - y - Math.min(2, Math.max(0, d - 2));
            if (z <= edge) b = z === edge ? slate + form.ramp : slate;
            if (d === 3 && z <= edge + 1) b = z === edge + 1 ? brick + form.ramp : brick;
            if (d === 6 && z === edge - 1) b = brick;
          }
          if (z === -5 || z === -6) {
            const level = Math.abs(y - 22);
            const rim = Math.max(d, level);
            const bevel = d + level;
            if (rim <= 5 && bevel <= 7 && (rim >= 4 || bevel >= 6)) {
              b = rim === 5 || bevel === 7 ? slate : brick;
              if (bevel === 7 && level < 5 && y > 22) b = slate + form.ramp + turn[inward];
              if (!d || !level) b = crystal;
            }
          }
          blocks.push(x, y, z, b);
        }
      }
    }

    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, blocks.map(BigInt), 42, false, 2);
    const draw = () => game.frame(0, 0, 0, false, false);
    function view(z, yaw, pitch) {
      if (!game.visit(0n, BigInt(z))) throw Error("Missing observation point");
      const [, , , currentYaw, currentPitch] = game.pose();
      game.look(yaw - currentYaw, currentPitch - pitch);
      for (let i = 0; i < 60; i++) {
        draw();
        if (!game.stats()[3]) return;
      }
      throw Error("Terrain did not finish loading");
    }
    game.set_sun(0, 16);
    view(11, 0, 0.057);
    window.effects = (bloom, shadows, exposure) => { game.set_effects(bloom, shadows, exposure); draw(); };
    window.sun = (azimuth, elevation) => { game.set_sun(azimuth, elevation); draw(); };
    window.resize = (w, h) => {
      canvas.width = w;
      canvas.height = h;
      game.resize(w, h);
      draw();
    };
    window.towers = () => {
      const pad = [], remove = [];
      // Three pillars stand 6, 14 and 23 blocks down the observation lane.
      for (let z = 13; z <= 41; z++) {
        for (let x = -8; x <= 8; x++) {
          pad.push(x, 15, z, slate);
        }
      }
      pad.push(0, 16, 14, slate, 0, 17, 14, slate);
      for (const center of [20, 28, 37]) {
        for (let z = center - 2; z <= center + 2; z++) {
          for (let y = 16; y <= 19; y++) {
            pad.push(0, y, z, brick);
            remove.push(0, y, z, 0);
          }
        }
      }
      game.apply_batch(pad.map(BigInt));
      game.set_effects(false, true, 1);
      game.set_sun(90, 38);
      view(14, Math.PI, -0.35);
      if (game.block()[1] !== 18n) throw Error("Wrong observer height");
      window.removeTowers = () => { game.apply_batch(remove.map(BigInt)); draw(); };
    };
    return { backend: game.backend(), lighting: game.lighting_info() };
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  if (rgbm) assert.match(lighting, /HDR RGBM/);
  const suffix = webgpu ? "-webgpu" : rgbm ? "-rgbm" : "";
  // Sample the browser output after post-processing and presentation.
  async function sample(name, patches, width = 1440, height = 840) {
    const png = await page.screenshot({
      clip: { x: 0, y: 0, width, height },
      path: name ? "dist/sunlight/" + name + suffix + ".png" : undefined,
    });
    return page.evaluate(async ({ src, patches }) => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0);
      return patches.map(([x, y, w, h]) => {
        const { data } = ctx.getImageData(x, y, w, h);
        let sum = 0;
        for (let i = 0; i < data.length; i += 4) sum += data[i] + data[i + 1] + data[i + 2];
        return Math.round(sum / (3 * w * h));
      });
    }, { src: "data:image/png;base64," + png.toString("base64"), patches });
  }

  // The halo patch lies on the cedar post, below the emitting crystal.
  // Exposure should also affect the slate path away from any bright source.
  const gardenPatches = [[241, 414, 64, 6], [670, 700, 100, 40]];
  const lit = await sample("dial", gardenPatches);
  await page.evaluate(() => window.effects(false, true, 1));
  const noBloom = await sample("no-bloom", gardenPatches);
  await page.evaluate(() => window.effects(false, true, 0.5));
  const dim = await sample("dim", gardenPatches);
  await page.evaluate(() => { window.effects(true, true, 1); window.resize(961, 561); });
  const resized = await sample("resized", [[161, 277, 42, 4], [447, 467, 67, 27]], 961, 561);

  // The camera looks south. At 38° elevation, each four-block tower
  // throws a five-block shadow to the right (eastern sun) or left (western).
  // Sample the floor on both sides at distances spanning the three cascades.
  const receivers = [[181, 361, 16], [87, 240, 8], [73, 199, 4]].flatMap(([dx, y, h]) =>
    [-1, 1].map(side => [480 + side * dx - 4, y - h / 2, 8, h]));
  const floor = name => sample(name, receivers, 961, 561);
  await page.evaluate(() => window.towers());
  const east = await floor("east");
  await page.evaluate(() => window.sun(-90, 38));
  const west = await floor("west");
  await page.evaluate(() => window.effects(false, false, 1));
  const disabled = await floor("no-shadows");
  // Leave the light and camera fixed while mining to check map invalidation.
  await page.evaluate(() => window.effects(false, true, 1));
  assert.deepEqual(await floor(), west, "Re-enabling shadows changed the light");
  await page.evaluate(() => window.removeTowers());
  const removed = await floor("removed");
  console.log(backend, lighting, { lit, noBloom, dim, resized, east, west, disabled, removed });
  assert.deepEqual(errors, []);
  assert.ok(lit[0] > noBloom[0] + 4, "No bloom on the post below the crystal");
  assert.ok(noBloom[1] > dim[1] + 20, "Exposure did not affect the path");
  assert.ok(lit.every((n, i) => Math.abs(n - resized[i]) < 12), "Resize changed the garden");
  for (const [i, range] of ["near", "middle", "far"].entries()) {
    const l = 2 * i, r = l + 1;
    assert.ok(east[l] > west[l] + 10 && west[r] > east[r] + 10, range + " shadows did not move");
    assert.ok(disabled[l] > west[l] + 10, range + " shadows could not be disabled");
    assert.ok(Math.abs(removed[l] - disabled[l]) < 5, range + " shadow remained after mining");
  }
} finally {
  await browser.close();
}
