// Compare a small frame against a 4x4 supersampled reference. Keep time,
// camera and geometry fixed and disable texture effects that change with LOD.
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
  const page = await browser.newPage({ viewport: { width: 960, height: 640 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="64"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ webgpu, garden }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    // A row of diagonal silhouettes against clear sky, above the terrain.
    const { slate, form, turn } = garden;
    const blocks = [0, 60, 6, slate];
    for (let x = -6; x <= 6; x++) {
      const ramp = slate + form.ramp + turn[x % 2 ? 4 : 12];
      blocks.push(x, 64, 0, ramp, x, 63, 0, slate, x, 62, 0, ramp + turn[2]);
    }
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, blocks.map(BigInt), 42, false, 2);
    game.set_time_of_day(300);
    game.preview_weather("clear");
    game.set_clouds(false);
    game.set_fog(false);
    game.set_effects(false,false,1);
    game.set_reflections(false);
    game.set_fancy_textures(false);
    if (!game.visit(0n, 6n)) throw Error("Missing observation point");
    game.look(0.13 - game.pose()[3], game.pose()[4] - 0.47);
    const draw = () => game.frame(0,0,0,false,false);
    for (let i=0; i<60 && game.stats()[3]; i++) draw();
    if (game.stats()[3]) throw Error("Unfinished terrain");
    window.render = (scale, aa) => {
      canvas.width = 240 * scale;
      canvas.height = 160 * scale;
      game.resize(canvas.width, canvas.height);
      game.set_antialias(aa);
      draw();
    };
    return game.backend();
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  async function shot(name, scale, aa) {
    await page.evaluate(([scale, aa]) => window.render(scale, aa), [scale, aa]);
    const image = await page.screenshot({
      clip: { x: 0, y: 0, width: 240 * scale, height: 160 * scale },
      path: "dist/antialias/" + name + (webgpu ? "-gpu" : "-gl") + ".png",
    });
    return "data:image/png;base64," + image.toString("base64");
  }
  const frames = [await shot("off", 1, false), await shot("on", 1, true), await shot("reference", 4, false)];
  const result = await page.evaluate(async frames => {
    const [off, on, ref] = await Promise.all(frames.map(async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
      ctx.drawImage(image, 0, 0);
      return ctx.getImageData(0, 0, image.width, image.height).data;
    }));
    const linear = Array.from({length: 256}, (_, i) => {
      const c = i / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    let raw = 0, filtered = 0, changed = 0;
    for (let i = 0; i < off.length; i++) {
      if (i % 4 === 3) continue;
      const x = Math.floor(i / 4) % 240, y = Math.floor(i / 960);
      let mean = 0;
      for (let v = 0; v < 4; v++) for (let u = 0; u < 4; u++) {
        mean += linear[ref[4 * ((4*y + v)*960 + 4*x + u) + i%4]] / 16;
      }
      raw += (linear[off[i]] - mean) ** 2;
      filtered += (linear[on[i]] - mean) ** 2;
      if (on[i] !== off[i]) changed++;
    }
    return { raw, filtered, fractionChanged: changed / (240 * 160 * 3) };
  }, frames);
  console.log(backend, result);
  assert.deepEqual(errors, []);
  assert.ok(result.filtered < result.raw * 0.95, "Edge filter did not reduce error against supersampling");
  assert.ok(result.fractionChanged < 0.15, "Filter changed too many non-edge samples");
} finally {
  await browser.close();
}
