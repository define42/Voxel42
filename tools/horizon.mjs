// Compare the distant terrain against the same camera with only full-detail chunks.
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
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="54"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ webgpu, garden }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    // A lookout above the crossing, spanning the seam between columns -1 and 0.
    const deck = [];
    for (let x = -4; x <= 3; x++) {
      for (let z = 14; z <= 17; z++) {
        deck.push(x, 16, z, garden.cedar + (z === 14 ? garden.form.halfSlab : 0));
      }
    }
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, deck.map(BigInt), 42, false, 4);
    game.set_time_of_day(300);
    game.preview_weather("clear");
    game.set_effects(false, true, 1);
    game.set_reflections(false);
    const draw = () => game.frame(0, 0, 0, false, false);
    const resize = (width, height) => {
      if (canvas.width === width) return;
      canvas.width = width;
      canvas.height = height;
      game.resize(width, height);
    };
    window.observe = (x, radius) => {
      resize(96, 54);
      game.set_distance(radius);
      if (!game.visit(BigInt(x), 16n) || game.block()[1] !== 17n) throw Error("Missing lookout");
      game.look(-game.pose()[3], game.pose()[4] + 0.22);
      for (let i = 0; i < 100 && game.stats()[3]; i++) draw();
      if (game.stats()[3]) throw Error("Unfinished terrain");
    };
    window.render = ({ horizon, fog = true, occlusion = true, width = 1280 }) => {
      if (horizon !== undefined) game.set_horizon(horizon);
      game.set_fog(fog);
      game.set_occlusion(occlusion);
      resize(width, width * 9 / 16);
      draw();
      return [...game.stats()];
    };
    window.observe(0, 4);
    return game.backend();
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  async function shot(name, options) {
    const stats = await page.evaluate(options => window.render(options), options);
    assert.equal(stats[3], 0);
    const width = options.width ?? 1280;
    const png = await page.screenshot({
      clip: { x: 0, y: 0, width, height: width * 9 / 16 },
      path: "dist/horizon/" + name + (webgpu ? "-gpu" : "-gl") + ".png",
    });
    console.log(backend, name, { horizonTriangles: stats[8], rejected: stats[9] });
    return { stats, src: "data:image/png;base64," + png.toString("base64") };
  }
  async function compare(a, b) {
    return page.evaluate(async sources => {
      const [first, second] = await Promise.all(sources.map(async src => {
        const image = new Image();
        image.src = src;
        await image.decode();
        const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
        ctx.drawImage(image, 0, 0);
        return ctx.getImageData(0, 0, image.width, image.height);
      }));
      const { width, height } = first;
      // Sample the cedar floor, distant ridges and a strip of sky above both.
      function changed(left, top, right, bottom) {
        let hits = 0, samples = 0;
        for (let y = Math.floor(top * height); y < bottom * height; y++) {
          for (let x = Math.floor(left * width); x < right * width; x++) {
            const i = 4 * (y * width + x);
            const delta = k => Math.abs(first.data[i + k] - second.data[i + k]);
            if (Math.max(delta(0), delta(1), delta(2)) > 6) hits++;
            samples++;
          }
        }
        return hits / samples;
      }
      return {
        near: changed(0.35, 0.92, 0.65, 1),
        far: changed(0.05, 0.29, 0.95, 0.63),
        sky: changed(0.05, 0, 0.95, 0.1),
        // These rays clear the near valley but cross ground within 256 blocks.
        valley: changed(0.45, 0.42, 0.55, 0.46),
      };
    }, [a.src, b.src]);
  }
  const on = await shot("lookout", {});
  const off = await shot("near-only", { horizon: 0 });
  assert.ok(on.stats[8] > 0, "Default horizon is empty");
  assert.equal(off.stats[8], 0);
  const [short, medium, long] = await page.evaluate(() =>
    [256, 512, 1024].map(horizon => window.render({ horizon, width: 96 })[8]));
  assert.equal(medium, on.stats[8], "Default horizon differs from 512 blocks");
  assert.ok(short > 0 && short < medium && medium < long, "Horizon settings did not add outer rings");
  const diff = await compare(off, on);
  console.log(backend, "changed fractions", diff);
  assert.ok(diff.far > 0.08, "No visible distant terrain");
  assert.ok(diff.near < 0.001 && diff.sky < 0.001, "Horizon overwrote foreground or sky");

  // Cross a chunk boundary, then expand the near radius. Removing haze makes
  // any gap in the distant valley visible as an unchanged patch of sky.
  for (const [x, radius, horizon] of [[0, 2, 256], [-1, 2, 512], [-1, 3, 1024]]) {
    await page.evaluate(([x, radius]) => window.observe(x, radius), [x, radius]);
    const view = { width: 640, fog: false };
    const before = await shot("valley-off-" + horizon, { ...view, horizon: 0 });
    const after = await shot("valley-" + horizon, { ...view, horizon });
    const delta = await compare(before, after);
    console.log(backend, { x, radius, horizon, ...delta });
    assert.ok(after.stats[8] > 0 && delta.valley > 0.98, "Gap in distant terrain at " + horizon);
    assert.ok(delta.near < 0.001, "Distant terrain covered the lookout");
  }
  const uncull = await page.evaluate(() => window.render({ width: 96, occlusion: false }));
  assert.equal(uncull[9], 0);
  const islands = await page.evaluate(async webgpu => {
    const { start } = await import("./pkg/voxel42.js");
    const canvas = document.createElement("canvas");
    canvas.width = 96;
    canvas.height = 54;
    document.body.append(canvas);
    const game = await start(canvas, !webgpu, [], undefined, false, 2);
    game.set_horizon(512);
    game.frame(0, 0, 0, false, false);
    return game.stats()[8];
  }, webgpu);
  assert.equal(islands, 0, "Seeded terrain appeared on Ember Isles");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
