// Run against make run. Sample real, adjoining top faces on opposite sides
// of both a chunk edge and the 256-block pattern wrap at world X = 0.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const url = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080");
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 640, height: 640 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(url.href, route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="640" height="640"></canvas>',
  }));
  await page.goto(url.href);
  const backend = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const game = await start(document.querySelector("canvas"), !webgpu, [], 42, false, 2);
    game.set_sun(135, 45);
    game.preview_weather("clear");
    game.set_effects(false, false, 1);
    game.set_reflections(false);
    game.look(0, Math.PI / 2);
    // Stand on the south bank. The selection outline stays on Z = 10.
    window.show = id => {
      game.apply(-1n, 5n, 9n, id);
      game.apply(0n, 5n, 9n, id);
      game.frame(0, 0, 0, false, false);
    };
    return game.backend();
  }, webgpu);
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  console.log(backend, "mean adjacent pixel changes (0–255) inside old cells, at grid edges, across X = 0, near X = 0");
  const materials = { grass: 1, slate: 2, cedar: 3, soil: 7, sand: 10, snow: 107, dryGrass: 108, mud: 109, sandstone: 114 };
  for (const [name, id] of Object.entries(materials)) {
    await page.evaluate(id => window.show(id), id);
    const png = await page.screenshot({ clip: { x: 0, y: 0, width: 320, height: 160 } });
    const result = await page.evaluate(async ({ src, cells }) => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
      ctx.drawImage(image, 0, 0);
      const data = ctx.getImageData(0, 0, image.width, image.height).data;
      const inside = [], edges = [], seam = [], nearby = [];
      // Project X = 0 from eye X = 0.5. Pitch stops just short of vertical,
      // so the pixels per block change slightly from row to row.
      const pitch = 1.54, focal = 320 / Math.tan(34 * Math.PI / 180);
      for (let y = 16; y < 152; y++) {
        const scale = (focal * Math.sin(pitch) - (320 - y - 0.5) * Math.cos(pitch)) / 1.62;
        const boundary = 320 - 0.5 * scale;
        for (let x = 70; x < 280; x++) {
          const i = (y * image.width + x) * 4;
          const step = Math.max(Math.abs(data[i] - data[i + 4]),
            Math.abs(data[i + 1] - data[i + 5]), Math.abs(data[i + 2] - data[i + 6]));
          const offset = x + 1 - boundary;
          if (Math.abs(offset) < 0.5) seam.push(step);
          else if (Math.abs(offset) < 15) nearby.push(step);
          // Keep interior pairs at least one pixel away from any former
          // 1/16-block (cedar 1/48-block) boundary.
          const cell = offset * cells / scale;
          const distance = Math.abs(cell - Math.round(cell)) * scale / cells;
          (distance >= 1.5 ? inside : edges).push(step);
        }
      }
      const mean = values => values.reduce((a, b) => a + b, 0) / values.length;
      return { inside: mean(inside), edges: mean(edges), seam: mean(seam), nearby: mean(nearby) };
    }, { src: "data:image/png;base64," + png.toString("base64"), cells: name === "cedar" ? 48 : 16 });
    const { inside, edges, seam, nearby } = result;
    console.log(name, ...[inside, edges, seam, nearby].map(x => x.toFixed(2)));
    // The old shader averages under 0.05 inside cells. Allow natural
    // variation near the wrap, but reject an isolated hard line there.
    assert.ok(inside > 0.25 && inside > 0.45 * edges, name + " still changes mostly at grid edges");
    assert.ok(seam < 2 * nearby + 0.75, name + " has a visible seam at X = 0");
  }
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
