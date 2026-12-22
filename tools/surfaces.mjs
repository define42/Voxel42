// Run against make run. Sample real, adjoining top faces on opposite sides
// of both a chunk edge and the 256-block pattern wrap at world X = 0.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { solids as materials } from "./blocks.mjs";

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
  const capture = async clip => "data:image/png;base64," + (await page.screenshot({ clip })).toString("base64");
  const changedPixels = (before, after) => page.evaluate(async images => {
    const [a, b] = await Promise.all(images.map(window.pixels));
    const changedChannel = i => Math.abs(a.data[i] - b.data[i]) > 4;
    let changed = 0;
    for (let i = 0; i < a.data.length; i += 4) {
      if (changedChannel(i) || changedChannel(i + 1) || changedChannel(i + 2)) changed++;
    }
    return changed;
  }, [before, after]);
  const top = () => capture({ x: 0, y: 0, width: 320, height: 160 });
  const still = {};
  for (const [name, id] of Object.entries(materials)) {
    await page.evaluate(id => window.show(id), id);
    const src = await top();
    if (["grass", "dryGrass", "slate", "crystal"].includes(name)) still[name] = src;
    const result = await page.evaluate(async ({ src, name }) => {
      const { data, width } = await window.pixels(src);
      const cells = name === "cedar" ? 48 : 16;
      const inside = [], edges = [], seam = [], nearby = [];
      // Project X = 0 from eye X = 0.5. Pitch stops just short of vertical,
      // so the pixels per block change slightly from row to row.
      const pitch = 1.54, focal = 320 / Math.tan(34 * Math.PI / 180);
      const scaleAt = y => (focal * Math.sin(pitch) - (320 - y - 0.5) * Math.cos(pitch)) / 1.62;
      for (let y = 16; y < 152; y++) {
        const scale = scaleAt(y);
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
      if (name === "brick") {
        // The middle of two successive courses projects to rows 82 and
        // 153. Joints alternate between X = -1/8 and X = +1/8, so the
        // red channel should be lower on opposite sides in those rows.
        const clay = (x, y) => {
          const column = Math.floor(320 + (x - 0.5) * scaleAt(y));
          const red = [];
          for (let j = y - 6; j <= y + 6; j++) red.push(data[(j * width + column) * 4]);
          return mean(red);
        };
        if (clay(0.125, 82) - clay(-0.125, 82) < 12 || clay(-0.125, 153) - clay(0.125, 153) < 12) {
          throw Error("Brick mortar no longer staggers across X = 0");
        }
      }
      return { inside: mean(inside), edges: mean(edges), seam: mean(seam), nearby: mean(nearby) };
    }, { src, name });
    const { inside, edges, seam, nearby } = result;
    console.log(name, ...[inside, edges, seam, nearby].map(x => x.toFixed(2)));
    // The old shader averages under 0.05 inside cells. Allow natural
    // variation near the wrap, but reject an isolated hard line there.
    assert.ok(inside > 0.25 && inside > 0.45 * edges, name + " still changes mostly at grid edges");
    // Each cactus has a separate radial cap, even when planted side by side.
    if (name !== "cactus") {
      assert.ok(seam < 2 * nearby + 0.75, name + " has a visible seam at X = 0");
    }
  }

  // Keep the sun and camera fixed. Both kinds of bare turf should move
  // against still slate. The crystal's two-radians-per-second pulse is equal
  // at 0 and π/2 s, so its highlights must move even with emission matched.
  await page.evaluate(() => {
    game.resize(48, 48);
    for (let i = 0; i < 16; i++) game.frame(Math.PI / 32, 0, 0, false, false);
    game.resize(640, 640);
  });
  const changes = {};
  for (const [name, before] of Object.entries(still)) {
    await page.evaluate(id => window.show(id), materials[name]);
    changes[name] = await changedPixels(before, await top());
  }
  console.log("Moving pixels on top faces", changes);
  assert.ok(changes.crystal > 10, "Crystal glints are static");
  assert.ok(changes.slate < 64, "Slate moved during the turf wind check");
  for (const name of ["grass", "dryGrass"]) {
    assert.ok(changes[name] > changes.slate + 64, name + " blades are static");
  }

  // Look north across the river at a row of south-facing blocks. At both
  // azimuths the sun is behind the row. Slate controls for changes in haze.
  const row = ["red", "amber", "slate", "slate", "broadleaf", "acacia", "needles"];
  await page.evaluate(ids => {
    game.look(0, game.pose()[4]);
    game.set_volumetrics(false);
    window.placeRow = (y, z, material) => {
      game.apply_batch(ids.flatMap((id, i) => [i - 3, y, z, material ?? id]).map(BigInt));
      game.frame(0, 0, 0, false, false);
      return game.stats()[2];
    };
    window.placeRow(7, 4);
  }, row.map(name => materials[name]));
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
  // triangles should come from details on the near row, never the distant one.
  const extra = await page.evaluate(({ slate, moss, cactus, grass, dryGrass }) => {
    if (game.stats()[3]) throw Error("Terrain still streaming during triangle comparison");
    function count(y, z) {
      const leaves = window.placeRow(y, z);
      const strands = window.placeRow(y, z, moss);
      const spines = window.placeRow(y, z, cactus);
      const meadow = window.placeRow(y, z, grass);
      const straw = window.placeRow(y, z, dryGrass);
      const base = window.placeRow(y, z, slate);
      return {
        leaves: leaves - base, strands: strands - base, spines: spines - base,
        meadow: meadow - base, straw: straw - base,
      };
    }
    return { near: count(7, 4), far: count(18, -15) };
  }, materials);
  console.log("Additional triangles", extra);
  for (const name of Object.keys(extra.near)) {
    assert.ok(extra.near[name] > 0, "No nearby " + name);
    assert.equal(extra.far[name], 0, "Distant blocks still submit " + name);
  }

  // Face the tree at the crossing. Replacing the trunk with sawn timber
  // changes its finish even though both have ID 3 and zero grain offsets.
  const log = await page.evaluate(() => {
    game.visit(5n, 10n);
    game.look(Math.PI / 2 - game.pose()[3], game.pose()[4]);
    game.set_sun(249, 25);
    game.frame(0, 0, 0, false, false);
    return [game.target_info()[0], ...game.propose(-1, 0, 0, 0)];
  });
  assert.deepEqual(log, [3, 10n, 7n, 10n, 0n]);
  const trunk = () => capture({ x: 282, y: 296, width: 76, height: 68 });
  const bark = await trunk();
  const textures = enabled => page.evaluate(on => {
    game.set_fancy_textures(on);
    game.frame(0, 0, 0, false, false);
  }, enabled);
  await textures(false);
  const simpleBark = await trunk();
  assert.ok(await changedPixels(bark, simpleBark) > 1000, "Bark did not switch to pixel art");
  await textures(true);
  assert.equal(await trunk(), bark, "Restoring fancy textures changed the original bark");
  await page.evaluate(() => {
    game.apply_batch([10n, 7n, 10n, 3n]);
    game.frame(0, 0, 0, false, false);
  });
  const timber = await trunk();
  await textures(false);
  assert.equal(await trunk(), simpleBark, "Bark and timber should share the wood side tile");
  await textures(true);
  const changed = await changedPixels(bark, timber);
  console.log("Replacing bark with timber changed", changed, "pixels");
  assert.ok(changed > 1000, "An identical saved timber edit did not replace the bark");
  await page.evaluate(() => {
    game.apply(10n, 7n, 10n, 0);
    game.apply(10n, 7n, 10n, 3);
    game.frame(0, 0, 0, false, false);
  });
  assert.ok(timber === await trunk(), "Placing timber in a mined trunk restored bark");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
