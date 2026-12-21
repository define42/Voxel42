// Run against make run. Capture the ten unmodified seed 42 destinations.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 800, height: 450 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="64"></canvas>',
  }));
  await page.goto(origin + "/");
  const sites = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, [], 42, false, 3);
    if (!game.backend().includes(webgpu ? "WebGPU" : "WebGL")) throw Error(game.backend());
    const resize = (width, height) => {
      canvas.width = width;
      canvas.height = height;
      game.resize(width, height);
    };
    const draw = () => game.frame(0, 0, 0, false, false);
    window.visit = (x, z) => {
      resize(96, 64);
      if (!game.visit(x, z)) throw Error("Location unavailable");
      const feet = () => Number(game.block()[1]) + game.pose()[1];
      const height = feet();
      if (!game.frame(1 / 60, 0, 0, false, false) || Math.abs(height - feet()) > 1e-5) {
        throw Error("Biome visit did not land directly on the surface");
      }
      game.set_time_of_day(160);
      for (let i = 0; i < 80 && game.stats()[3]; i++) draw();
      if (game.stats()[3]) throw Error("Stream did not finish");
      resize(innerWidth, innerHeight);
      draw();
      return { climate: Array.from(game.climate()), block: Array.from(game.block()), height, triangles: game.stats()[2] };
    };
    return Array.from(game.biome_sites());
  }, webgpu);
  assert.equal(sites.length, 30);
  for (let i = 0; i < sites.length; i += 3) {
    const [id, x, z] = sites.slice(i, i + 3);
    const { climate, block, height, triangles } = await page.evaluate(([x, z]) => window.visit(x, z), [x, z]);
    assert.equal(Number(id), i / 3);
    assert.equal(climate[0], Number(id));
    assert.deepEqual([block[0], block[2]], [x, z]);
    assert.ok(height > climate[3] && climate[3] >= 3);
    assert.ok(triangles > 0);
    for (const index of [1, 2, 4, 5]) assert.ok(climate[index] >= 0 && climate[index] <= 100);
    console.log("Site", Number(id), block.join(), "climate", climate.join(), "triangles", triangles);
    await page.screenshot({ path: "dist/biomes/" + (webgpu ? "gpu-" : "gl-") + id + ".jpg", quality: 92 });
  }
  // Test the user-facing picker in a narrow layout. Locations must be the
  // same ones the renderer visited, with an independent return to spawn.
  await page.unrouteAll();
  await page.setViewportSize({ width: 320, height: 680 });
  const url = origin + "/?distance=2&stats" + (webgpu ? "" : "&backend=webgl");
  await page.goto(url + "&seed=42");
  await page.waitForSelector("#hud");
  await page.keyboard.press("m");
  await page.locator("#worlds").click();
  const buttons = page.locator("#biome-sites button");
  assert.equal(await buttons.count(), 10);
  assert.ok(await buttons.evaluateAll(list => list.every(b => b.scrollWidth <= b.clientWidth)));
  for (let i = 0; i < 10; i++) {
    const label = await buttons.nth(i).locator("small").textContent();
    assert.equal(label, "X " + sites[i * 3 + 1] + "   Z " + sites[i * 3 + 2]);
  }
  await buttons.nth(3).click();
  await page.waitForFunction(() => document.querySelector("#stats").textContent.includes("Desert · Terrain"));
  await page.keyboard.press("r");
  await page.waitForFunction(() => document.querySelector("#stats").textContent.includes("Meadows · Terrain"));
  await page.goto(url + "&world=isles");
  await page.waitForSelector("#hud");
  await page.keyboard.press("m");
  await page.locator("#worlds").click();
  assert.ok(await page.locator("#explore").isHidden());
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
