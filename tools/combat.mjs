// Exercise actual game controls. For --multiplayer use a fresh, empty server
// so the first player spawns on the south bank and all three monsters are alive.
import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright";
import { decodeFrame, MONSTER_STRIDE } from "../web/wire.js";

const origin = process.argv[2] || "http://localhost:8080";
const webgpu = process.argv.includes("--webgpu");
const online = process.argv.includes("--multiplayer");
const touch = process.argv.includes("--touch");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
const errors = [];
const url = new URL(origin);
url.search = "?seed=42&distance=" + (online ? "4&multiplayer" : "2") + (webgpu ? "" : "&backend=webgl");

async function enter(mobile) {
  const page = await browser.newPage({
    viewport: mobile ? { width: 390, height: 844 } : { width: 640, height: 400 },
    hasTouch: mobile, isMobile: mobile, offline: url.protocol === "file:",
  });
  const updates = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("websocket", ws => ws.on("framereceived", f => {
    for (const record of decodeFrame(f.payload).records) {
      if (record.type === "combat") updates.push(record);
      if (record.type === "edit" || record.type === "error") errors.push(record.type);
    }
  }));
  const now = new Date("2026-01-01T00:00:00Z");
  await page.clock.install({ time: now });
  await page.clock.pauseAt(new Date(now.getTime() + 1000));
  await page.goto(url.href);
  await page.waitForSelector("#hud");
  assert.equal(await page.getAttribute("body", "data-backend"), webgpu ? "WebGPU" : "WebGL 2");
  const tick = (ms = 100) => page.clock.fastForward(ms);
  await tick();
  assert.equal(await page.locator("#hearts svg:not(.empty)").count(), 10);
  return { page, tick, updates };
}

try {
  const { page, tick, updates } = await enter(touch);
  const witness = online && await enter(false);
  const shot = label => page.screenshot({
    path: "dist/combat/" + label + (online ? "-room" : "") + (touch ? "-touch" : "") + (webgpu ? "-webgpu" : "") + ".png"
  });
  // Look down and to the right, at the Mireling on the near bank.
  await page.mouse.move(70, 165);
  await page.mouse.down();
  await page.mouse.move(273, 235);
  await page.mouse.up();
  for (let i = 0; i < 10; i++) {
    await tick();
    if (await page.locator("#enemy").isVisible()) break;
  }
  assert.equal(await page.textContent("#enemy strong"), "Mireling");
  assert.equal(await page.textContent("#enemy span"), "3 / 3");
  assert.equal(await page.locator("#crosshair.hostile").count(), 1);
  await shot("aim");
  if (touch) {
    assert.equal(await page.textContent("#mine"), "Attack");
    const rect = await page.locator("#mine").boundingBox();
    await page.touchscreen.tap(rect.x + 10, rect.y + 10);
  } else if (webgpu) {
    // The first click captures the mouse. Subsequent clicks strike.
    await page.mouse.click(273, 235);
    await page.waitForFunction(() => document.pointerLockElement === document.getElementById("world"));
    await page.mouse.down();
    await page.mouse.up();
    await page.evaluate(() => document.exitPointerLock());
    await page.waitForFunction(() => !document.pointerLockElement);
  } else {
    await page.keyboard.press("q");
  }
  if (online) await sleep(180);
  await tick();
  assert.equal(await page.textContent("#enemy span"), "2 / 3");
  await page.keyboard.down("x");
  for (let i = 0; i < 20; i++) {
    if (online) await sleep(160);
    await tick(200);
    if (await page.textContent("#kills") === "1") break;
  }
  await page.keyboard.up("x");
  assert.equal(await page.textContent("#kills"), "1");
  assert.equal(await page.locator("#enemy").isVisible(), false);
  assert.match(await page.textContent("#message"), /Mireling defeated/);
  if (online) await sleep(700);
  await tick(700);
  await shot("fallen");
  if (online) {
    const first = updates[0];
    // The local view includes distant homes as well as the starter trio.
    const frog = first.ids.find((_, i) => first.blocks[i * 3] === 2n && first.blocks[i * 3 + 2] === 7n);
    assert.ok(frog);
    assert.ok(first.ids.some((_, i) => Math.abs(Number(first.blocks[3*i])) > 32));
    for (const records of [updates, witness.updates]) {
      assert.ok(records[0].ids.includes(frog));
      const last = records.at(-1);
      const index = last.ids.indexOf(frog);
      assert.ok(index >= 0);
      assert.equal(last.poses[index * MONSTER_STRIDE + 5], 0);
      assert.equal(last.poses[index * MONSTER_STRIDE + 8], first.poses[first.ids.indexOf(frog) * MONSTER_STRIDE + 8]);
    }
    assert.equal(witness.updates.at(-1).kills, 0);
  } else if (url.protocol !== "file:") {
    const sizes = await page.evaluate(async () => {
      const save = await (await import("./save.js")).openSave(42);
      return [save.edits.length, save.respawns.length];
    });
    assert.deepEqual(sizes, [0, 12]);
  }
  // Turn north and approach the Riftwing to the west. Stay in its reach
  // without fighting back, then verify both health and location after death.
  await page.keyboard.press("r");
  for (const [key, steps] of [["a", 7], ["w", 6]]) {
    await page.keyboard.down(key);
    for (let i = 0; i < steps; i++) await tick();
    await page.keyboard.up(key);
  }
  let damaged = false;
  for (let i = 0; i < 80; i++) {
    if (online) await sleep(220);
    await tick(250);
    if (await page.locator("#hearts .empty").count()) damaged = true;
    if (await page.locator("#revival").isVisible()) break;
  }
  assert.ok(damaged);
  assert.ok(await page.locator("#revival").isVisible(), "Expected an automatic respawn");
  assert.equal(await page.getAttribute("#hearts", "aria-valuenow"), "10");
  assert.equal(await page.textContent("#kills"), "1");
  await shot("respawn");
  await page.keyboard.press("F3");
  await tick(600);
  assert.match(await page.textContent("#stats"), /XYZ  0\.5  6\.0  10\.5/);
  if (online) {
    assert.equal(updates.at(-1).deaths, 1);
    assert.ok(witness.updates.every(r => r.hearts === 10 && r.deaths === 0));
  } else {
    // Reload on the same origin. A five-minute deadline must outlive
    // the old WASM instance, including when started from a local file.
    await page.reload();
    await page.waitForSelector("#hud");
    await tick();
    await page.mouse.move(70, 165);
    await page.mouse.down();
    await page.mouse.move(273, 235);
    await page.mouse.up();
    await tick();
    assert.equal(await page.locator("#enemy").isVisible(), false);
    await shot("fallen-reloaded");
    await tick(120_000);
    await shot("cleared");
    await tick(150_000);
    assert.equal(await page.locator("#enemy").isVisible(), false);
    await tick(30_000);
    assert.equal(await page.locator("#enemy").isVisible(), true);
    assert.equal(await page.textContent("#enemy strong"), "Mireling");
    assert.equal(await page.textContent("#enemy span"), "3 / 3");
    assert.equal(await page.textContent("#kills"), "0");
  }
  assert.deepEqual(errors, []);
  console.log("Passed combat, kill credit, damage and automatic respawn");
} finally {
  await browser.close();
}
