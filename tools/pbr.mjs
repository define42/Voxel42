// Run against make run. Measure the sun's reflection on a single tile of
// the terrace, then observe the same tile from a right angle.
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

    const { grass, slate, cedar, crystal, brick, flower, longGrass, form, turn } = garden;
    const beam = cedar + turn[3], rail = cedar + turn[16];
    // Each lantern stands on a plinth of four slate ramps and four outer corners.
    const ramp = slate + form.ramp, outer = slate + form.outer;
    const plinth = [
      [outer + turn[4], ramp + turn[8], outer + turn[8]],
      [ramp + turn[4],  brick,          ramp + turn[12]],
      [outer,           ramp,           outer + turn[12]],
    ];
    const blocks = [];
    // The colonnade is open to the north. Keep the two observation paths
    // level and unobstructed, including the air above the measurement tile.
    for (let x = -8; x <= 11; x++) {
      const d = Math.abs(x);
      for (let z = -7; z <= 11; z++) {
        const path = Math.abs(z) <= 1;
        if (d > 7 && !path) continue;
        const planted = d >= 3 && !path;
        for (let y = 5; y <= 15; y++) {
          let b = 0;
          if (y === 5) b = d <= 1 || path ? slate : d === 2 ? rail : grass;
          if (y === 6 && planted) {
            if ((d + z) % 3 === 0) b = flower;
            else if ((7 * d + z) % 4) b = longGrass;
          }
          const dx = x < 0 ? x + 4 : x - 4, dz = z - 4;
          if (y === 6 && Math.abs(dx) <= 1 && Math.abs(dz) <= 1) b = plinth[dz + 1][dx + 1];
          if (d === 4 && dz === 0) {
            if (y === 7) b = cedar;
            if (y === 8) b = crystal;
            if (y === 9) b = slate + form.lowRamp;
          }
          // Gabled cedar entrance framing the sun.
          if (z === -6) {
            const span = Math.abs(x - 1), inward = x < 1 ? 4 : 12;
            if (span === 4 && y >= 6 && y <= 11) b = y === 6 || y === 11 ? brick : cedar;
            if (span === 3 && y === 11) b = cedar + form.highRamp + turn[x > 1 ? 6 : 14];
            if (span <= 5 && y === 12) b = span === 0 ? crystal : beam;
            if (span <= 5 && y === 13) b = span === 5 ? slate + form.lowRamp + turn[inward] : slate;
            if (span <= 2 && y === 14) b = span === 0 ? brick : brick + (span === 2 ? form.lowRamp : form.highRamp) + turn[inward];
          }
          if (d === 6 && !path && y === 6) b = brick;
          if (d === 6 && !path && y === 7) b = rail;
          blocks.push(x, y, z, b);
        }
      }
    }
    const game = await start(document.querySelector("canvas"), !webgpu, blocks.map(BigInt), 42, false, 2);
    // Align the sun with the original north-facing terrace.
    game.set_sun(4.94, 9.2);
    const draw = () => game.frame(0, 0, 0, false, false);
    function view(x, z, yaw, pitch) {
      if (!game.visit(x, z) || game.block()[1] !== 6n) throw Error("Missing observation point");
      const [, , , currentYaw, currentPitch] = game.pose();
      game.look(yaw - currentYaw, currentPitch - pitch);
      for (let i = 0; i < 60; i++) {
        draw();
        if (!game.stats()[3]) return;
      }
      throw Error("Terrain did not finish loading");
    }
    view(0n, 10n, 0.04, -0.076);
    // Look down the path towards the reflected sun or across it from the east.
    const yaw = Math.atan2(1, 10), pitch = -Math.atan2(1.62, Math.hypot(1, 10));
    window.observe = east => east
      ? view(11n, 1n, yaw - Math.PI / 2, pitch)
      : view(0n, 10n, yaw, pitch);
    const materials = { slate, grass, crystal };
    window.replacePatch = name => { game.apply(1n, 5n, 0n, materials[name]); draw(); };
    return game.backend();
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  const suffix = webgpu ? "-webgpu" : "";
  await page.screenshot({ path: "dist/pbr-art/hero" + suffix + ".png" });

  // Both rays hit (1.5, 6, 0.5) from equal distances outside selection range.
  // At this angle the tile is only ~9 pixels high. Stay clear of its borders.
  async function sample(material) {
    await page.evaluate(b => window.replacePatch(b), material);
    const png = await page.screenshot({ clip: { x: 709, y: 418, width: 22, height: 4 } });
    return page.evaluate(async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const { width, height } = image;
      const ctx = new OffscreenCanvas(width, height).getContext("2d");
      ctx.drawImage(image, 0, 0);
      const bytes = ctx.getImageData(0, 0, width, height).data;
      let total = 0;
      for (let i = 0; i < bytes.length; i += 4) total += bytes[i] + bytes[i + 1] + bytes[i + 2];
      return Math.round(total / (width * height * 3));
    }, "data:image/png;base64," + png.toString("base64"));
  }

  async function observe(east) {
    await page.evaluate(side => window.observe(side), east);
    return {
      slate: await sample("slate"),
      grass: await sample("grass"),
      crystal: await sample("crystal"),
    };
  }
  const front = await observe(false);
  const east = await observe(true);
  console.log(backend, { front, east });
  assert.deepEqual(errors, []);
  // Sunward haze brightens every surface a little. Require a stronger change
  // on the slate than on matte turf, and a highlight even on emissive crystal.
  const slate = front.slate - east.slate;
  const grass = front.grass - east.grass;
  assert.ok(slate > 20, "No grazing highlight on slate");
  assert.ok(slate > grass + 12, "Slate and grass no longer have distinct finishes");
  assert.ok(front.crystal - east.crystal > 12, "Crystal lost its sun reflection");
} finally {
  await browser.close();
}
