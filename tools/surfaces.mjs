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
    window.game = game;
    window.pixels = async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d");
      ctx.drawImage(image, 0, 0);
      return ctx.getImageData(0, 0, image.width, image.height);
    };
    return game.backend();
  }, webgpu);
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  console.log(backend, "mean adjacent pixel changes (0–255) inside old cells, at grid edges, across X = 0, near X = 0");
  const materials = {
    grass: 1, slate: 2, cedar: 3, soil: 7, sand: 10, snow: 107, dryGrass: 108, mud: 109, sandstone: 114,
    amber: 4, red: 8, needles: 110, broadleaf: 111, acacia: 113,
  };
  const capture = async clip => "data:image/png;base64," + (await page.screenshot({ clip })).toString("base64");
  for (const [name, id] of Object.entries(materials)) {
    await page.evaluate(id => window.show(id), id);
    const src = await capture({ x: 0, y: 0, width: 320, height: 160 });
    const result = await page.evaluate(async ({ src, cells }) => {
      const { data, width } = await window.pixels(src);
      const inside = [], edges = [], seam = [], nearby = [];
      // Project X = 0 from eye X = 0.5. Pitch stops just short of vertical,
      // so the pixels per block change slightly from row to row.
      const pitch = 1.54, focal = 320 / Math.tan(34 * Math.PI / 180);
      for (let y = 16; y < 152; y++) {
        const scale = (focal * Math.sin(pitch) - (320 - y - 0.5) * Math.cos(pitch)) / 1.62;
        const boundary = 320 - 0.5 * scale;
        for (let x = 70; x < 280; x++) {
          const i = (y * width + x) * 4;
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
    }, { src, cells: name === "cedar" ? 48 : 16 });
    const { inside, edges, seam, nearby } = result;
    console.log(name, ...[inside, edges, seam, nearby].map(x => x.toFixed(2)));
    // The old shader averages under 0.05 inside cells. Allow natural
    // variation near the wrap, but reject an isolated hard line there.
    assert.ok(inside > 0.25 && inside > 0.45 * edges, name + " still changes mostly at grid edges");
    assert.ok(seam < 2 * nearby + 0.75, name + " has a visible seam at X = 0");
  }

  // Look north across the river at a row of south-facing blocks. At both
  // azimuths the sun is behind the row. Slate controls for changes in haze.
  const row = ["red", "amber", "slate", "slate", "broadleaf", "acacia", "needles"];
  await page.evaluate(({ ids, slate }) => {
    game.look(0, game.pose()[4]);
    game.set_volumetrics(false);
    window.placeRow = (y, z, stone = false) => {
      game.apply_batch(ids.flatMap((id, i) => [i - 3, y, z, stone ? slate : id]).map(BigInt));
      game.frame(0, 0, 0, false, false);
      return game.stats()[2];
    };
    window.placeRow(7, 4);
  }, { ids: row.map(name => materials[name]), slate: materials.slate });
  async function wall(azimuth, ticks = 0) {
    await page.evaluate(({ azimuth, ticks }) => {
      game.set_sun(azimuth, 25);
      if (!ticks) game.frame(0, 0, 0, false, false);
      for (let i = 0; i < ticks; i++) game.frame(0.1, 0, 0, false, false);
    }, { azimuth, ticks });
    return capture({ x: 0, y: 310, width: 640, height: 40 });
  }
  const results = await page.evaluate(async images => {
    const [side, back, later] = await Promise.all(images.map(window.pixels));
    const scale = 320 / Math.tan(34 * Math.PI / 180) / 5.5;
    const samples = 40 * back.height * 3;
    // Sample the central 40x40 pixels of each face, skipping the selected
    // block at X = 0. Advance only the wind between the last two captures.
    return [-3, -2, -1, 1, 2, 3].map(x => {
      const start = Math.round(320 + x * scale) - 20;
      let light = 0, motion = 0;
      for (let y = 0; y < back.height; y++) {
        for (let i = start * 4; i < (start + 40) * 4; i++) {
          if (i % 4 === 3) continue;
          const j = y * back.width * 4 + i;
          light += back.data[j] - side.data[j];
          motion += Math.abs(later.data[j] - back.data[j]);
        }
      }
      return { x, light: light / samples, motion: motion / samples };
    });
  }, [await wall(75), await wall(0), await wall(0, 10)]);
  const control = results.find(r => r.x === -1);
  for (const { x, light, motion } of results) {
    const name = row[x + 3];
    console.log(name, "backlight", light.toFixed(2), "wind", motion.toFixed(2));
    if (name === "slate") continue;
    assert.ok(light > control.light + 2, name + " lost its backlight");
    assert.ok(motion > control.motion + 0.5, name + " no longer moves in the wind");
  }
  // Substituting slate leaves the solid faces unchanged. The only extra
  // triangles should come from sprigs on the near row, never the distant one.
  const extra = await page.evaluate(() => {
    if (game.stats()[3]) throw Error("Terrain still streaming during triangle comparison");
    const near = game.stats()[2] - window.placeRow(7, 4, true);
    const far = window.placeRow(18, -15) - window.placeRow(18, -15, true);
    return { near, far };
  });
  console.log("Additional sprig triangles", extra);
  assert.ok(extra.near > 0, "No 3D leaves on nearby blocks");
  assert.equal(extra.far, 0, "Distant leaves still submit 3D sprigs");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
