// Exercise actual game controls. For --multiplayer use a fresh, empty server
// so the first player spawns on the south bank and all three monsters are alive.
import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright";
import { decodeFrame, MONSTER_STRIDE } from "../web/wire.js";

const origin = process.argv[2] || "http://localhost:8080";
const webgpu = process.argv.includes("--webgpu");
const online = process.argv.includes("--multiplayer");
const tablet = process.argv.includes("--tablet");
const touch = tablet || process.argv.includes("--touch");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
const errors = [];
const url = new URL(origin);
url.search = "?seed=42&distance=" + (online ? "4&multiplayer" : "2") + (webgpu ? "" : "&backend=webgl");
const home = [2.35, 6, 7.85];

async function enter(mobile) {
  const page = await browser.newPage({
    viewport: !mobile ? { width: 640, height: 400 }
      : tablet ? { width: 1024, height: 768 } : { width: 390, height: 844 },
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
  return { page, tick, updates };
}

// Measure movement in world coordinates, including when a monster crosses
// a block boundary. These tests run near the origin on seed 42.
function position(record, id) {
  const i = record.ids.indexOf(id);
  assert.ok(i >= 0, "Missing monster " + id);
  return [0, 1, 2].map(j => Number(record.blocks[3 * i + j]) + record.poses[MONSTER_STRIDE * i + j]);
}

async function roamingMireling(updates, witness) {
  for (let i = 0; i < 30 && !updates.length; i++) await sleep(100);
  const first = updates[0];
  assert.ok(first, "Missing first combat snapshot");
  const frog = first.ids.find((id, i) => {
    if (first.poses[i * MONSTER_STRIDE + 4] !== 0) return false;
    const [x, , z] = position(first, id);
    return Math.hypot(x - home[0], z - home[2]) < 4.1;
  });
  assert.ok(frog, "Expected a Mireling on the near bank");
  assert.ok(first.ids.some((_, i) => Math.abs(Number(first.blocks[3*i])) > 32));
  // Both players are still at spawn. Check horizontal travel before a
  // strike can provoke a chase. Turning and idle animations don't count.
  function moved(records) {
    if (records.length < 2) return false;
    const [x, , z] = position(records[0], frog);
    const [a, , b] = position(records.at(-1), frog);
    return Math.hypot(a - x, b - z) > 0.1;
  }
  // A full patrol can carry the Mireling beyond melee range. Wait until
  // it's close enough for a strike with room to move during the screenshot.
  for (let i = 0; i < 300; i++) {
    const [x, , z] = position(updates.at(-1), frog);
    if (moved(updates) && moved(witness.updates) && Math.hypot(x - 0.5, 10.5 - z) < 3.4) return frog;
    await sleep(100);
  }
  assert.fail("Expected both players to see the Mireling roam into reach");
}

try {
  const player = await enter(touch);
  const witness = online && await enter(false);
  // The room starts moving the monsters on the first player pose. Load
  // both browsers before sending it so GPU startup can't steal the hunt.
  await Promise.all((online ? [player, witness] : [player]).map(async client => {
    await client.tick();
    assert.equal(await client.page.locator("#hearts svg:not(.empty)").count(), 10);
  }));
  const { page, tick, updates } = player;
  const frog = online && await roamingMireling(updates, witness);
  const shot = label => page.screenshot({
    timeout: 90000,
    path: "dist/combat/" + label + (online ? "-room" : "") + (tablet ? "-tablet" : touch ? "-touch" : "") + (webgpu ? "-webgpu" : "") + ".png"
  });
  const { width, height } = page.viewportSize();
  const cx = width / 2, cy = height / 2;
  // Playwright's touchscreen only taps. Use Chromium touch events to keep
  // a finger down across frames and exercise real pointer capture on swipes.
  const session = tablet && await page.context().newCDPSession(page);
  const contacts = (type, touchPoints = []) => session.send("Input.dispatchTouchEvent", { type, touchPoints });
  const finger = (type, x = cx, y = cy) => contacts(type, type === "touchEnd" ? [] : [{ x, y }]);
  async function swipe(x, y) {
    await finger("touchStart");
    await finger("touchMove", cx + x, cy + y);
    await finger("touchEnd");
  }
  if (tablet && !online) {
    // Keep the first finger still to preserve aim while spreading the pair.
    const pinch = x => [{ id: 1, x: cx - 80, y: cy }, { id: 2, x: cx + x, y: cy }];
    await contacts("touchStart", pinch(80));
    for (const x of [150, 245, 345]) await contacts("touchMove", pinch(x));
    await contacts("touchEnd");
    assert.equal(await page.evaluate(() => visualViewport.scale), 1, "Pinch zoomed the game");
  }
  // Solo time is paused next to the home. In a room the monster can keep
  // moving while we capture a screenshot.
  let dx = 0, dy = 0;
  async function aim() {
    const [x, y, z] = online ? position(updates.at(-1), frog) : home;
    // The first player looks down 0.18 radians from eye (0.5, 7.62, 10.5).
    // A drag on the canvas turns by 0.003 radians per pixel.
    const yaw = Math.atan2(x - 0.5, 10.5 - z);
    const down = Math.atan2(7.62 - y - 0.5, Math.hypot(x - 0.5, 10.5 - z));
    const nextX = Math.round(yaw / 0.003), nextY = Math.round((down - 0.18) / 0.003);
    if (Math.hypot(nextX - dx, nextY - dy) < (tablet ? 10 : 3)) return;
    if (tablet) {
      await swipe(nextX - dx, nextY - dy);
    } else {
      await page.mouse.move(100, 165);
      await page.mouse.down();
      await page.mouse.move(100 + nextX - dx, 165 + nextY - dy);
      await page.mouse.up();
    }
    dx = nextX;
    dy = nextY;
  }
  for (let i = 0; i < 10; i++) {
    await aim();
    await tick();
    if (await page.locator("#crosshair.hostile").count()) break;
  }
  assert.equal(await page.textContent("#enemy strong"), "Mireling");
  assert.equal(await page.textContent("#enemy span"), "3 / 3");
  assert.equal(await page.locator("#crosshair.hostile").count(), 1);
  await shot("aim");
  if (online) await aim();
  if (tablet) {
    if (!online) {
      // Neither a tap away from the crosshair nor a swipe starting on it
      // should damage the target. Look down at the ground, then back up.
      await page.touchscreen.tap(cx + 180, cy);
      await swipe(0, 200);
      await tick();
      assert.ok(await page.locator("#enemy").isHidden());
      await swipe(0, -200);
      await tick();
      assert.ok(await page.locator("#crosshair.hostile").count());
      assert.equal(await page.textContent("#enemy span"), "3 / 3");
    }
    await page.touchscreen.tap(cx, cy);
  } else if (touch) {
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
  if (online) {
    await sleep(180);
    await aim();
  }
  await tick();
  assert.equal(await page.textContent("#enemy span"), "2 / 3");
  if (tablet && !online) {
    // Extra taps during the cooldown must neither zoom nor deal extra damage.
    await page.touchscreen.tap(cx, cy);
    await page.touchscreen.tap(cx, cy);
    await tick(50);
    assert.equal(await page.evaluate(() => visualViewport.scale), 1, "Double tap zoomed the game");
    assert.equal(await page.textContent("#enemy span"), "2 / 3");
  }
  // Hold in solo. In multiplayer, lift the finger between strikes so
  // we can keep tracking the moving target with a fresh swipe.
  if (!tablet) await page.keyboard.down("x");
  else if (!online) await finger("touchStart");
  for (let i = 0; i < 20; i++) {
    if (online) {
      await sleep(160);
      await aim();
      if (tablet) await page.touchscreen.tap(cx, cy);
    }
    await tick(200);
    if (await page.textContent("#kills") === "1") break;
  }
  if (!tablet) await page.keyboard.up("x");
  else if (!online) await finger("touchEnd");
  assert.equal(await page.textContent("#kills"), "1");
  const defeatedAt = await page.evaluate(() => Date.now());
  assert.equal(await page.locator("#enemy").isVisible(), false);
  assert.match(await page.textContent("#message"), /Mireling defeated/);
  if (online) await sleep(700);
  await tick(700);
  await shot("fallen");
  if (online) {
    const first = updates[0];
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
    if (tablet) {
      // A missed swing at the ground must leave the saved edit list empty.
      await swipe(0, 200);
      await tick();
      assert.equal(await page.textContent("#mine"), "Break");
      await page.touchscreen.tap(cx, cy);
    }
    const sizes = await page.evaluate(async () => {
      const save = await (await import("./save.js")).openSave(42);
      return [save.edits.length, save.respawns.length];
    });
    assert.deepEqual(sizes, [0, 12]);
  }
  // Wait on the Riftwing's route to the west. It may have flown to the
  // far edge of its patrol by the time the Mireling goes down.
  await page.keyboard.press("r");
  for (const [key, steps] of [["a", 7], ["w", 6]]) {
    await page.keyboard.down(key);
    for (let i = 0; i < steps; i++) await tick();
    await page.keyboard.up(key);
  }
  let damaged = false;
  for (let i = 0; i < 180; i++) {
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
    dx = dy = 0;
    await aim();
    await tick();
    assert.equal(await page.locator("#enemy").isVisible(), false);
    await shot("fallen-reloaded");
    // Measure both deadlines from the kill, regardless of how long it
    // took the next monster to find us.
    const advanceTo = async ms => tick(defeatedAt + ms - await page.evaluate(() => Date.now()));
    await advanceTo(120_100);
    await shot("cleared");
    await advanceTo(299_900);
    assert.equal(await page.locator("#enemy").isVisible(), false);
    await advanceTo(300_100);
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
