// Compare the same observation deck through a whole day. Run against make run.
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
  const page = await browser.newPage({ viewport: { width: 1120, height: 700 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="1120" height="700"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ webgpu, garden }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const { slate, cedar, crystal, brick, grass, flower, longGrass, form, turn } = garden;
    const blocks = [];
    // Face east so the sunrise is framed by the crystal lamps.
    for (let z = -6; z <= 6; z++) {
      for (let x = -11; x <= 10; x++) {
        const d = Math.abs(z);
        blocks.push(x, 15, z, d === 2 ? brick : d < 4 ? slate : grass);
        if (d >= 4) blocks.push(x, 16, z, x % 3 ? longGrass : flower);
        if (d === 3 && [-4, 2, 8].includes(x)) {
          blocks.push(x, 16, z, cedar, x, 17, z, crystal, x, 18, z, slate + form.lowRamp + turn[4]);
        }
      }
    }
    const game = await start(document.querySelector("canvas"), !webgpu, blocks.map(BigInt), 42, false, 2);
    if (!game.visit(-10n, 0n)) throw Error("Missing observation point");
    game.look(Math.PI / 2, game.pose()[4]);
    window.game = game;
    for (let i = 0; i < 60 && game.stats()[3]; i++) game.frame(0, 0, 0, false, false);
    if (game.stats()[3]) throw Error("Terrain did not finish loading");
    return game.backend();
  }, { webgpu, garden });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");

  async function shot(name, phase, time) {
    const info = await page.evaluate(phase => {
      game.set_time_of_day(phase);
      game.frame(0, 0, 0, false, false);
      return { phase: game.time_of_day(), text: game.lighting_info() };
    }, phase);
    assert.equal(info.phase, phase);
    assert.ok(info.text.includes("Time " + time), info.text);
    const png = await page.screenshot({
      path: "dist/daylight/" + name + (webgpu ? "-webgpu" : "") + ".png",
    });
    return page.evaluate(async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      const ctx = new OffscreenCanvas(image.width, image.height).getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0);
      function mean(x, y, w, h) {
        const { data } = ctx.getImageData(x, y, w, h);
        let total = 0;
        for (let i = 0; i < data.length; i += 4) total += data[i] + data[i + 1] + data[i + 2];
        return Math.round(total / (3 * w * h));
      }
      return {
        sky: mean(410, 40, 300, 100),
        deck: mean(500, 610, 120, 40),
        crystal: mean(260, 340, 36, 36),
        nearby: mean(341, 510, 40, 20),
      };
    }, "data:image/png;base64," + png.toString("base64"));
  }

  const dawn = await shot("dawn", 0, "06:00");
  const noon = await shot("noon", 300, "12:00");
  const dusk = await shot("dusk", 600, "18:00");
  const night = await shot("night", 900, "00:00");
  await page.evaluate(() => { game.apply(-4n, 17n, -3n, 0); });
  const removed = await shot("removed", 900, "00:00");
  console.log(backend, { dawn, noon, dusk, night, removed });
  assert.ok(noon.sky > night.sky + 80 && noon.deck > night.deck + 40, "Missing nightfall");
  assert.ok(night.crystal > 130 && night.crystal > night.deck + 60, "Crystal went dark at night");
  assert.ok(night.nearby > removed.nearby + 10, "Crystal did not light the deck at night");
  const [fixed, before, after] = await page.evaluate(() => {
    game.frame(0.1, 0, 0, false, false);
    const fixed = game.time_of_day();
    game.follow_sun();
    const before = game.time_of_day();
    game.frame(0.1, 0, 0, false, false);
    return [fixed, before, game.time_of_day()];
  });
  assert.equal(fixed, 900);
  assert.ok(Math.abs((after - before + 1200) % 1200 - 0.1) < 0.001, "Clock did not resume");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
