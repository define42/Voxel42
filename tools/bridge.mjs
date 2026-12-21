// End-to-end smoke test against a disposable SQLite world. Run from the repo
// root after "make build server" with Playwright and its Chromium installed.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdtemp, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { DAY_SECONDS, MONSTER_STRIDE, decodeFrame } from "../web/wire.js";
import { packed, plants, shape, solids, water as waterId } from "./blocks.mjs";

async function until(check, label, attempts = 200) {
  for (let i = 0; i < attempts; i++) {
    if (await check()) return;
    await sleep(50);
  }
  throw Error("Timed out waiting for " + label);
}

// Observe messages, but drive the game using only the two clients' normal
// controls. The browser clock makes walking independent of the test GPU speed.
async function join(browser, url, side, startupDelay = 0) {
  const page = await browser.newPage({ viewport: { width: 640, height: 400 } });
  const errors = [], frames = [], sent = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("websocket", ws => {
    ws.on("framereceived", f => frames.push(decodeFrame(f.payload)));
    ws.on("framesent", f => sent.push(f.payload));
  });
  const now = new Date("2026-01-01T00:00:00Z");
  await page.clock.install({ time: now });
  await page.clock.pauseAt(new Date(now.getTime() + 1000));
  // The room subscribes before the client downloads the renderer. Simulate a
  // slow startup on one machine without delaying the real server.
  if (startupDelay) await page.route("**/pkg/voxel42_bg.wasm", async route => {
    await page.clock.fastForward(startupDelay * 1000);
    await route.continue();
  });
  const before = Date.now();
  await page.goto(url);
  await until(() => page.locator("#hud").isVisible(), "game startup");
  const tick = () => page.clock.fastForward(100);
  await tick();
  const welcome = frames[0];
  assert.equal(welcome.type, "welcome");
  assert.equal(welcome.side, side);
  assert.ok(welcome.clock >= 0 && welcome.clock < DAY_SECONDS);
  const age = (Date.now() / 1000 - welcome.clock + DAY_SECONDS / 2) % DAY_SECONDS - DAY_SECONDS / 2;
  assert.ok(age >= -1 && age <= (Date.now() - before) / 1000 + 1, "Stale server time");
  assert.ok(await page.locator("#sun-position").isDisabled(), "Online time controls must be locked");
  assert.ok(await page.locator("#weather").isDisabled(), "Weather must follow the shared clock");
  assert.ok(sent.every(Buffer.isBuffer));
  const radius = Number(new URL(url).searchParams.get("distance") || 4);
  assert.deepEqual([...sent[0].subarray(0, 3)], [1, 20, radius]);
  const records = type => frames.flatMap(frame => frame.records.filter(r => r.type === type));
  const lastMove = () => sent.findLast(b => b[0] === 2);
  let dy = 0;
  return {
    page, errors, welcome, tick, records, lastMove, radius,
    changes: () => records("edit").map(e => e.cell),
    snapshot: () => records("snapshot").map(e => e.cell),
    async mine() {
      // Q attacks a monster in front of the block. Let a passing patrol
      // clear the crosshair before mining, just as a builder would.
      await until(async () => {
        await tick();
        return page.locator("#enemy").isHidden();
      }, "clear mining sight line");
      await page.keyboard.press("q");
    },
    async walk(frames) {
      await page.keyboard.down("w");
      for (let i = 0; i < frames; i++) await tick();
      await page.keyboard.up("w");
      await tick();
      await sleep(100);
      const pose = lastMove();
      assert.equal(pose.length, 46);
      return [0,1,2].map(i => Number(pose.readBigInt64LE(2 + 8*i)) + pose.readFloatLE(26 + 4*i));
    },
    async aim(length) {
      const target = Math.round((Math.atan2(2.12, length) - 0.18) / 0.003);
      await page.mouse.move(300, 85);
      await page.mouse.down();
      await page.mouse.move(300, 85 + target - dy);
      await page.mouse.up();
      dy = target;
      await tick();
    },
  };
}

// One real second advances the sky by 1.2 game minutes. Compare the time
// actually presented by the renderer, accounting for the midnight boundary.
async function checkTime(client, phase) {
  await client.page.keyboard.press("F3");
  await client.tick();
  await client.page.clock.fastForward(600);
  const stats = await client.page.textContent("#stats");
  assert.match(stats, /Meadows · Terrain Y 5/);
  const time = stats.match(/Time ([01]\d|2[0-3]):([0-5]\d)/);
  await client.page.keyboard.press("F3");
  assert.ok(time, "Missing shared time in F3");
  const expected = (360 + phase * 1.2) % 1440;
  const error = Math.abs(Number(time[1]) * 60 + Number(time[2]) - expected);
  assert.ok(Math.min(error, 1440 - error) < 2, time[0] + " disagrees with phase " + phase);
  const weather = stats.match(/^Weather .+$/m);
  assert.ok(weather, "Missing regional weather in F3");
  return weather[0];
}

export async function testBridge(url, restart, extraArgs = []) {
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader", ...extraArgs] });
  try {
    const first = await join(browser, url, false);
    const second = await join(browser, url, true);
    const pair = [first, second];
    await first.page.keyboard.press("m");
    await first.page.evaluate(() => document.getElementById("worlds").click());
    assert.ok(await first.page.locator("#choose").isVisible());
    assert.ok(await first.page.locator("#explore").isHidden(), "Biome shortcuts are solo only");
    await first.page.evaluate(() => document.getElementById("close").click());
    assert.deepEqual(first.snapshot(), []);
    assert.equal(second.welcome.count, 2);
    await until(() => pair.every((p,i) => p.records("player").some(r => r.id === pair[1-i].welcome.id)), "both avatars");
    await until(() => pair.every(p => p.records("combat").length), "both combat rosters");
    const [left, right] = pair.map(p => p.records("combat")[0]);
    assert.equal(left.hearts, 10);
    assert.equal(right.hearts, 10);
    // Distant patrols are visible from either bank, but the river crossing
    // and both spawn points must remain clear.
    for (const r of [left, right]) {
      for (let i = 0; i < r.ids.length; i++) {
        const k = i * MONSTER_STRIDE;
        const x = Number(r.blocks[3*i]) + r.poses[k];
        const z = Number(r.blocks[3*i+2]) + r.poses[k+2];
        for (const bank of [-1.5, 10.5]) {
          assert.ok(Math.hypot(x - 0.5, z - bank) > 24, "Spawn is occupied");
        }
      }
    }
    await until(async () => await first.page.locator("#population").textContent() === "2 online", "population");
    for (const [i, client] of pair.entries()) {
      const [,y,z] = await client.walk(7);
      assert.equal(y, 6);
      assert.ok(Math.abs(z - (i ? 1.65 : 7.35)) < 0.02, "unexpected bank z=" + z);
      await client.page.keyboard.press("3");
      await client.page.keyboard.press("g");
      await client.page.keyboard.press("t");
      assert.equal(await client.page.textContent("#material"), "Cedar · East 90°");
    }
    await until(() => pair.every(p => p.records("delta").length), "relative positions");
    const cedar = packed(solids.cedar, { orientation: 5 });
    const expected = [];
    async function edit(client, z, value) {
      if (value) await client.page.keyboard.press("e");
      else await client.mine();
      expected.push([0n, 5n, BigInt(z), value]);
      await until(() => pair.every(p => p.changes().length >= expected.length), "edit " + expected.length);
      for (const p of pair) assert.deepEqual(p.changes(), expected);
    }
    for (const [i,z] of [2,6,3,5,4].entries()) {
      const client = pair[i % 2];
      await client.aim(5.35 - Math.floor(i / 2));
      if (z === 4) {
        // A temporary crystal at the midpoint reaches both observers.
        // Each client derives its own light levels from the ordinary edit.
        const green = () => Promise.all(pair.map(async p => {
          await p.page.clock.fastForward(600);
          const text = await p.page.textContent("#stats");
          const match = text.match(/RGB \d+ (\d+) \d+/);
          assert.ok(match, "Missing light levels in F3");
          return Number(match[1]);
        }));
        for (const p of pair) await p.page.keyboard.press("F3");
        const before = await green();
        await client.page.keyboard.press("5");
        await edit(client, z, packed(solids.crystal, { orientation: 5 }));
        const lit = await green();
        assert.ok(lit.every((n, i) => n > before[i]), "Both players should receive crystal light");
        await edit(client, z, 0);
        assert.deepEqual(await green(), before);
        for (const p of pair) await p.page.keyboard.press("F3");
        await client.page.keyboard.press("3");
        console.log("Both players saw the crystal brighten the bridge and return to normal.");
      }
      await edit(client, z, cedar);
      if (i === 0) {
        await edit(client, z, 0);
        await edit(client, z, cedar);
      }
    }
    console.log("Both clients received all placements and the removal in order.");
    // Test ordinary slopes, then shallow leaves in the same cell.
    // Leave a flipped rounded corner (high bit set) during the restart.
    const near = new URL(url);
    near.searchParams.set("x", "2");
    near.searchParams.set("z", "12");
    const builder = await join(browser, near.href, false);
    await builder.aim(2.8);
    await builder.page.keyboard.press("g");
    const pieces = [];
    for (const [keys, id, form, orientation] of [
      ["b", solids.grass, shape.ramp, 4],
      ["b", solids.grass, shape.inner, 4],
      ["b", solids.grass, shape.outer, 4],
      ["b4v", solids.amber, shape.lowRamp, 4],
      ["v", solids.amber, shape.highRamp, 4],
      ["bbt", solids.amber, shape.highOuter, 6],
      ["p", solids.amber, shape.roundInner, 6],
    ]) {
      for (const key of keys) await builder.page.keyboard.press(key);
      if (keys === "p") {
        await builder.page.locator(`#shape-picker [data-shape="${form}"]`).click();
        await builder.tick();
      }
      const placed = packed(id, { shape: form, orientation });
      for (const value of form === shape.roundInner ? [placed] : [placed, 0]) {
        if (value) await builder.page.keyboard.press("e");
        else await builder.mine();
        pieces.push([2n, 6n, 10n, value]);
        await until(() => builder.changes().length >= pieces.length &&
          pair.every(p => p.changes().length >= expected.length + pieces.length), "slope edit");
        assert.deepEqual(builder.changes(), pieces);
        for (const p of pair) assert.deepEqual(p.changes(), [...expected, ...pieces]);
      }
    }
    assert.deepEqual(builder.errors, []);
    await builder.page.close();
    for (const p of pair) {
      assert.deepEqual(p.errors, []);
      await p.page.close();
    }
    await restart();
    const a = await join(browser, url, false);
    const late = new URL(url);
    late.searchParams.set("weather", "snow");
    const b = await join(browser, late.href, true, 60);
    assert.equal(await b.page.locator("#weather").inputValue(), "auto");
    await checkTime(a, a.welcome.clock);
    await checkTime(b, b.welcome.clock + 60);
    // Both clients stay idle with their clocks paused an entire minute
    // apart. The next 15-second server broadcast must reconcile both.
    await until(() => [a,b].every(p => p.records("clock").length), "idle clock update", 400);
    const phase = a.records("clock")[0].clock;
    assert.equal(b.records("clock")[0].clock, phase);
    const forecasts = await Promise.all([a,b].map(client => checkTime(client, phase)));
    assert.equal(forecasts[0], forecasts[1], "Different weather on opposite banks");
    console.log("Both skies and forecasts agreed after restart, slow startup and idle clock correction.", forecasts[0]);
    const bridge = [...[2n,3n,4n,5n,6n].map(z => [0n, 5n, z, cedar]), pieces.at(-1)];
    const byZ = (p, q) => Number(p[2] - q[2]);
    for (const [i, client] of [a,b].entries()) {
      assert.equal(client.welcome.seed, first.welcome.seed);
      assert.deepEqual(client.snapshot().sort(byZ), bridge);
      const [,y,z] = await client.walk(23);
      assert.equal(y, 6);
      assert.ok(i ? z > 7 : z < 2, "player did not reach opposite bank");
      assert.deepEqual(client.errors, []);
    }
    console.log("Restart restored the seed, bridge and inverted leaf corner. Both players crossed.");

    near.searchParams.set("x", "5");
    near.searchParams.set("z", "-1");
    const hiker = await join(browser, near.href, false);
    const [, height] = await hiker.walk(16);
    assert.equal(height, 9);
    assert.deepEqual(hiker.errors, []);
    await hiker.page.close();
    await until(async () => await a.page.locator("#population").textContent() === "2 online", "hill departure");
    console.log("Walked up three levels without jumping.");

    // Two neighboring blocks beyond Number precision must stay distinct.
    // The pair by the bridge sees the global population, but no distant edits.
    const far = new URL(url);
    const z = -9007199254740995n;
    far.searchParams.set("z", String(z));
    const distant = [];
    for (const x of [9007199254740992n, 9007199254740993n]) {
      far.searchParams.set("x", String(x));
      const visitor = await join(browser, far.href, false);
      assert.deepEqual(visitor.snapshot(), distant);
      await until(async () => await a.page.textContent("#population") === "3 online", "remote join");
      await visitor.page.keyboard.down("ArrowDown");
      for (let i = 0; i < 9; i++) await visitor.tick();
      await visitor.page.keyboard.up("ArrowDown");
      await visitor.mine();
      await until(() => visitor.changes().length, "distant edit acknowledgement");
      const change = visitor.changes()[0];
      assert.deepEqual(change, [x, change[1], z, 0]);
      distant.push(change);
      assert.deepEqual(visitor.errors, []);
      assert.deepEqual(visitor.records("player"), []);
      await visitor.page.close();
      await until(async () => await a.page.textContent("#population") === "2 online", "departure");
      for (const local of [a,b]) {
        assert.deepEqual(local.changes(), []);
        assert.ok(!local.records("player").some(r => r.id === visitor.welcome.id));
      }
    }

    const returning = await join(browser, far.href, false);
    assert.deepEqual(returning.snapshot().sort((p,q) => Number(p[0] - q[0])), distant);
    await returning.page.keyboard.press("r");
    await returning.tick();
    await until(() => returning.snapshot().length >= distant.length + bridge.length, "spawn area refresh");
    assert.deepEqual(returning.snapshot().slice(distant.length).sort(byZ), bridge);
    await until(() => returning.records("player").length >= 2, "visible players on return");

    // A view change must update the subscription even while standing still.
    await returning.page.keyboard.press("m");
    const change = returning.radius === 8 ? -1 : 1;
    await returning.page.locator("#distance").press(change === -1 ? "ArrowLeft" : "ArrowRight");
    await returning.tick();
    await until(() => returning.lastMove()[1] === returning.radius + change, "new view distance");
    for (const client of [a, b, returning]) assert.deepEqual(client.errors, []);
    console.log("Distant changes stayed local. Revisiting and returning to spawn restored the correct edits.");

    // This sight line hits wild long grass at z=-4, then z=-5. A cut
    // should remove one clump for everyone, with credit only to the cutter.
    await returning.page.close();
    await until(async () => await a.page.textContent("#population") === "2 online", "departure");
    const field = new URL(url);
    field.searchParams.set("x", "-5");
    field.searchParams.set("z", "-3");
    const mower = await join(browser, field.href, false);
    await mower.aim(2.62);
    const target = mower.page.locator("#plant-target span");
    assert.equal(await target.isVisible(), true);
    assert.equal(await target.textContent(), "Long grass");
    await mower.mine();
    await until(() => [a,b,mower].every(p => p.changes().length), "shared grass removal");
    for (const p of [a,b,mower]) {
      assert.deepEqual(p.changes(), [[-5n,6n,-4n,0]]);
      assert.deepEqual(p.records("harvest"), p === mower ? [{type:"harvest", id:plants.longGrass}] : []);
    }
    // At this viewport size the harvest notification temporarily takes
    // the place of the targeting prompt.
    await mower.page.clock.fastForward(2500);
    assert.equal(await mower.page.locator("#slots .plant b").last().textContent(), "1");
    assert.equal(await target.isVisible(), true);
    assert.equal(await target.textContent(), "Long grass");
    await mower.mine();
    await until(() => [a,b,mower].every(p => p.changes().length === 2), "second grass removal");
    for (const p of [a,b,mower]) assert.deepEqual(p.changes()[1], [-5n,6n,-5n,0]);
    assert.deepEqual(mower.errors, []);
    console.log("Cut one wild grass clump for all players. The next clump remained harvestable.");
  } finally { await browser.close(); }
}

// Check the explicit spring edit and the derived flow records together.
// Work on the bank at the X=0 chunk seam from the normal spawn point.
async function testWater(url, restart) {
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader"] });
  try {
    const pair = async () => [await join(browser, url, false), await join(browser, url, true)];
    const point = cell => cell.slice(0, 3).join();
    const ordered = cells => cells.toSorted((a, b) => point(a).localeCompare(point(b)));
    const source = [0n, 6n, 8n, packed(waterId, { state: 1 })];
    const players = await pair();
    const before = players.map(p => p.snapshot().length);
    await players[0].aim(2.62);
    await players[0].page.keyboard.press("=");
    await players[0].page.keyboard.press("e");
    await until(() => players.every(p => p.changes().length), "spring placement");
    const flow = players[0].snapshot().slice(before[0]);
    assert.ok(flow.some(([x]) => x < 0n), "Flow did not cross the chunk boundary");
    assert.ok(flow.every(([,,, value]) => (value & 65535) === waterId && (value >>> 16) >= 2 && (value >>> 16) <= 8));
    for (const [i, p] of players.entries()) {
      assert.deepEqual(p.changes(), [source]);
      assert.deepEqual(p.snapshot().slice(before[i]), flow);
      assert.deepEqual(p.errors, []);
      await p.page.close();
    }

    await restart();
    const visitors = await pair();
    const water = ordered([source, ...flow]);
    for (const p of visitors) {
      assert.deepEqual(ordered(p.snapshot().filter(cell => (cell[3] & 65535) === waterId)), water);
    }
    const baseline = visitors.map(p => p.snapshot().length);
    await visitors[0].aim(2.62);
    await visitors[0].page.keyboard.press("=");
    await visitors[0].mine();
    await until(() => visitors.every(p => p.changes().length), "spring removal");
    const drained = ordered(flow.map(([x, y, z]) => [x, y, z, 0]));
    for (const [i, p] of visitors.entries()) {
      assert.deepEqual(p.changes(), [[0n, 6n, 8n, 0]]);
      assert.deepEqual(ordered(p.snapshot().slice(baseline[i])), drained);
      assert.deepEqual(p.errors, []);
    }
    console.log("Both players saw", flow.length, "flow cells, restored them after restart and drained the spring.");
  } finally { await browser.close(); }
}

// Keep the same tab, URL and real browser cache across two deployments.
// Request interception would disable Chromium's HTTP cache.
async function testReload(url, deploy) {
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader"] });
  try {
    const page = await browser.newPage({ viewport: { width: 640, height: 400 } });
    async function check(response, build) {
      assert.equal(response.headers()["cache-control"], "no-store");
      await page.waitForSelector("#hud:visible");
      assert.equal(await page.textContent("#population"), "1 online");
      assert.equal(await page.evaluate(() => window.testBuild), build);
      const base = await page.evaluate(() => document.baseURI);
      const urls = await page.evaluate(() => performance.getEntriesByType("resource").map(r => r.name));
      for (const file of ["main.js", "room.js", "wire.js", "pkg/voxel42.js", "pkg/voxel42_bg.wasm", "style.css"]) {
        assert.ok(urls.includes(new URL(file, base).href), file + " did not use the current build");
      }
      return base;
    }
    await deploy("a");
    const first = await check(await page.goto(url), "a");
    await deploy("b");
    const second = await check(await page.reload(), "b");
    assert.notEqual(first, second);
    assert.equal(page.url(), url);
    console.log("Normal reload picked up the updated wire module and rejoined in the same tab.");
  } finally { await browser.close(); }
}

async function localTest() {
  const dir = await mkdtemp("target/bridge-");
  const listener = createServer().listen(0, "127.0.0.1");
  await once(listener, "listening");
  const addr = "127.0.0.1:" + listener.address().port;
  await new Promise(resolve => listener.close(resolve));
  let server;
  async function start(seed, web = "web") {
    server = spawn("target/release/voxel42-server", [], {
      env: { VOXEL42_ADDR: addr, VOXEL42_DB: dir + "/world.sqlite3", VOXEL42_SEED: seed, VOXEL42_WEB: web },
      stdio: ["ignore", "pipe", "inherit"],
    });
    let started = false;
    server.stdout.once("data", () => { started = true; });
    await until(() => started, "Rust server");
  }
  async function stop() {
    if (server?.kill()) await once(server, "exit");
  }
  try {
    const url = "http://" + addr + "/?multiplayer&backend=webgl&distance=2";
    await start("42");
    const restart = async () => {
      await stop();
      await start("1234");
    };
    await testBridge(url, restart);
    await testWater(url, restart);
    const web = dir + "/web";
    await cp("web", web, { recursive: true });
    const wire = web + "/wire.js";
    const source = await readFile(wire, "utf8");
    await testReload(url, async build => {
      await stop();
      // Only this transitive import changes. Keep the size and timestamp equal.
      await writeFile(wire, source + '\nwindow.testBuild = "' + build + '";\n');
      await utimes(wire, 1700000000, 1700000000);
      await start("42", web);
    });
  } finally {
    await stop();
    await rm(dir, {recursive:true,force:true});
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await localTest();
