// A closed wall can hide complete meshes. Mining a window must immediately
// expose the crystal on the other side, even when the camera doesn't move.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { solids } from "./blocks.mjs";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 480, height: 270 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="54"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async ({ webgpu, solids }) => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const blocks = [8, 16, 4, solids.slate, 8, 18, -13, solids.crystal];
    for (let x = 0; x < 16; x++) {
      for (let y = 16; y < 32; y++) blocks.push(x, y, 1, solids.brick);
    }
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, blocks.map(BigInt), 42, false, 2);
    if (!game.visit(8n, 4n) || game.block()[1] !== 17n) throw Error("Missing observation point");
    game.set_time_of_day(300);
    game.preview_weather("clear");
    game.set_effects(false, false, 1);
    game.set_reflections(false);
    game.look(-game.pose()[3], game.pose()[4]);
    const draw = () => game.frame(0, 0, 0, false, false);
    for (let i = 0; i < 80 && game.stats()[3]; i++) draw();
    if (game.stats()[3]) throw Error("Unfinished terrain");
    canvas.width = 480;
    canvas.height = 270;
    game.resize(canvas.width, canvas.height);
    window.observe = enabled => {
      game.set_occlusion(enabled);
      draw();
      return [...game.stats()];
    };
    window.windowBlock = open => game.apply_batch([8, 18, 1, open ? 0 : solids.brick].map(BigInt));
    return game.backend();
  }, { webgpu, solids });
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  async function check(name) {
    const before = await page.evaluate(() => window.observe(false));
    const reference = await page.screenshot();
    const after = await page.evaluate(() => window.observe(true));
    const image = await page.screenshot({path: "dist/occlusion/" + name + (webgpu ? "-gpu" : "-gl") + ".png"});
    console.log(backend, name, { before: before[2], after: after[2], culled: after[9] });
    assert.equal(before[9], 0);
    assert.ok(image.equals(reference), "Culling changed the rendered frame for " + name);
    return { image, before, after };
  }
  const closed = await check("closed");
  assert.ok(closed.after[9] > 0 && closed.after[2] < closed.before[2], "No hidden batches were removed");
  await page.evaluate(() => window.windowBlock(true));
  const open = await check("open");
  assert.ok(!open.image.equals(closed.image), "Opening the window had no effect");
  assert.ok(open.after[9] < closed.after[9], "Stale occluder after mining the window");
  await page.evaluate(() => window.windowBlock(false));
  const restored = await check("restored");
  assert.ok(restored.image.equals(closed.image), "Restoring the wall changed the scene");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
