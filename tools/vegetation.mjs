// Exercise planting through the game controls and save each stage in a
// disposable browser profile. Fast-forward browser time, leaving the server out.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { packed, plants } from "./blocks.mjs";

const origin = process.argv[2] || "http://localhost:8080";
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 1080, height: 680 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const now = new Date("2026-01-01T00:00:00Z");
  await page.clock.install({ time: now });
  await page.clock.pauseAt(new Date(now.getTime() + 1000));
  const tick = (ms = 60) => page.clock.fastForward(ms);
  const press = async key => { await page.keyboard.press(key); await tick(); };
  const saved = () => page.evaluate(async () => {
    const { openSave } = await import("./save.js");
    return Array.from((await openSave(42)).edits);
  });
  async function load(location = "") {
    await page.goto(origin + "/?seed=42&distance=2" + location + (webgpu ? "" : "&backend=webgl"));
    await page.waitForSelector("#hud");
    assert.equal(await page.getAttribute("body", "data-backend"), webgpu ? "WebGPU" : "WebGL 2");
    // Aim down at the turf two blocks north.
    await page.mouse.move(370, 150);
    await page.mouse.down();
    await page.mouse.move(370, 317);
    await page.mouse.up();
    await tick();
  }
  const shot = label => page.screenshot({
    path: "dist/garden/" + label + (webgpu ? "-webgpu" : "") + ".png"
  });
  const plant = page.locator("#plant-target");
  await load();
  await shot("start");
  await press("b");
  for (const [i, name] of ["Wildflower", "Mushroom", "Berry bush", "Wheat", "Long grass"].entries()) {
    const id = Object.values(plants)[i];
    const row = stage => [0n, 6n, 8n, BigInt(packed(id, { state: stage }))];
    await press("7890-"[i]);
    assert.equal(await page.textContent("#material"), name);
    await press("e");
    assert.deepEqual(await saved(), row(0));
    assert.equal(await plant.isVisible(), true);
    assert.equal(await plant.locator("span").textContent(), name);
    if (i === 0) {
      // Removing an immature plant earns nothing. A second planting starts fresh.
      await press("q");
      assert.deepEqual(await saved(), [0n, 6n, 8n, 0n]);
      assert.equal(await page.locator("#slots .plant b").first().textContent(), "");
      await press("e");
    }
    await tick(15000);
    assert.deepEqual(await saved(), row(1));
    if (i === 3) {
      await load();
      assert.equal(await plant.locator("span").textContent(), name);
      assert.deepEqual(await saved(), row(1));
      await press("0");
    }
    await tick(15000);
    assert.deepEqual(await saved(), row(2));
    await tick(15000);
    assert.deepEqual(await saved(), row(3));
    assert.equal(await plant.locator("b").textContent(), "Harvest");
    await shot("mature-" + id);
    await press("q");
    assert.deepEqual(await saved(), [0n, 6n, 8n, 0n]);
    assert.equal(await page.locator("#slots .plant b").nth(i).textContent(), "1");
    assert.equal(await plant.isVisible(), false);
    await tick(50000);
    assert.deepEqual(await saved(), [0n, 6n, 8n, 0n]);
  }
  // The same ray crosses two adjacent wild clumps on seed 42. The first
  // harvest must expose the second, even after reloading the saved air.
  const field = "&x=-5&z=-3";
  await load(field);
  assert.equal(await plant.locator("span").textContent(), "Long grass");
  await press("q");
  const garden = [0n, 6n, 8n, 0n];
  const cut = z => [-5n, 6n, z, 0n];
  // IndexedDB orders the decimal coordinate strings before the garden at X 0.
  assert.deepEqual(await saved(), [...cut(-4n), ...garden]);
  await load(field);
  assert.equal(await plant.locator("span").textContent(), "Long grass");
  await press("q");
  assert.deepEqual(await saved(), [...cut(-4n), ...cut(-5n), ...garden]);
  await load(field);
  assert.equal(await plant.isVisible(), false);
  await press("F3");
  assert.match(await page.textContent("#stats"), /ID 1 · State 0/);
  assert.deepEqual(errors, []);
  console.log("Planting, growth, reload and independent harvest passed on", webgpu ? "WebGPU" : "WebGL 2");
} finally {
  await browser.close();
}
