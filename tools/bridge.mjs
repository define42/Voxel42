// End-to-end smoke test against a disposable SQLite world. Run from the repo
// root after "make build server" with Playwright and its Chromium installed.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

async function until(check, label) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await sleep(50);
  }
  throw Error("Timed out waiting for " + label);
}

// Observe messages, but drive the game using only the two clients' normal
// controls. The browser clock makes walking independent of the test GPU speed.
async function join(browser, url, side) {
  const page = await browser.newPage({ viewport: { width: 640, height: 400 } });
  const errors = [], events = [], sent = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("websocket", ws => {
    ws.on("framereceived", f => events.push(JSON.parse(f.payload)));
    ws.on("framesent", f => sent.push(JSON.parse(f.payload)));
  });
  const now = new Date("2026-01-01T00:00:00Z");
  await page.clock.install({ time: now });
  await page.clock.pauseAt(new Date(now.getTime() + 1000));
  await page.goto(url);
  await until(() => page.locator("#hud").isVisible(), "game startup");
  const tick = () => page.clock.fastForward(100);
  await tick();
  const welcome = events[0];
  assert.equal(welcome.type, "welcome");
  assert.equal(welcome.protocol, 5);
  assert.equal(welcome.side, side);
  let dy = 0;
  return {
    page, errors, welcome, tick,
    changes: () => events.filter(e => e.type === "edit").map(e => e.cell),
    async walk(frames) {
      await page.keyboard.down("w");
      for (let i = 0; i < frames; i++) await tick();
      await page.keyboard.up("w");
      await tick();
      await sleep(100);
      const pose = sent.filter(e => e.type === "move").at(-1);
      return pose.feet.map((offset,i) => Number(pose.block[i]) + offset);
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

export async function testBridge(url, restart, extraArgs = []) {
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader", ...extraArgs] });
  try {
    const first = await join(browser, url, false);
    const second = await join(browser, url, true);
    const pair = [first, second];
    assert.deepEqual(first.welcome.edits, []);
    assert.equal(second.welcome.players.length, 1);
    await until(async () => await first.page.locator("#population").textContent() === "2 online", "second avatar");
    for (const [i, client] of pair.entries()) {
      const [,y,z] = await client.walk(7);
      assert.equal(y, 6);
      assert.ok(Math.abs(z - (i ? 1.65 : 7.35)) < 0.02, "unexpected bank z=" + z);
      await client.page.keyboard.press("3");
      await client.page.keyboard.press("g");
      await client.page.keyboard.press("t");
      assert.equal(await client.page.textContent("#material"), "Cedar · East 90°");
    }
    const cedar = 3 | (5 << 21);
    const expected = [];
    async function edit(client, z, value) {
      await client.page.keyboard.press(value === 0 ? "q" : "e");
      expected.push(["0","5",String(z),value]);
      await until(() => pair.every(p => p.changes().length >= expected.length), "edit " + expected.length);
      for (const p of pair) assert.deepEqual(p.changes(), expected);
    }
    for (const [i,z] of [2,6,3,5,4].entries()) {
      const client = pair[i % 2];
      await client.aim(5.35 - Math.floor(i / 2));
      await edit(client, z, cedar);
      if (i === 0) {
        await edit(client, z, 0);
        await edit(client, z, cedar);
      }
    }
    console.log("Both clients received all placements and the removal in order.");
    // Test ordinary slopes, then shallow leaves in the same cell.
    // Leave an inverted upper corner in place during the restart.
    const near = new URL(url);
    near.searchParams.set("x", "2");
    near.searchParams.set("z", "10");
    const builder = await join(browser, near.href, false);
    await builder.aim(2.8);
    await builder.page.keyboard.press("g");
    const pieces = [];
    for (const [keys, id] of [
      ["b", 11], ["b", 21], ["b", 31],
      ["b4v", 44], ["v", 74], ["bbt", 94],
    ]) {
      for (const key of keys) await builder.page.keyboard.press(key);
      const placed = id | ((id === 94 ? 6 : 4) << 21);
      for (const value of id === 94 ? [placed] : [placed, 0]) {
        await builder.page.keyboard.press(value ? "e" : "q");
        pieces.push(["2","6","8",value]);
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
    const b = await join(browser, url, true);
    for (const [i, client] of [a,b].entries()) {
      assert.equal(client.welcome.seed, first.welcome.seed);
      assert.deepEqual(client.welcome.edits.sort((p,q) => p[2] - q[2]),
        [...[2,3,4,5,6].map(z => ["0","5",String(z),cedar]), pieces.at(-1)]);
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

    // Visit two adjacent columns beyond JS Number precision. The other
    // clients stay near spawn and must still receive both edits exactly.
    const far = new URL(url);
    const z = "-9007199254740995";
    far.searchParams.set("z", z);
    for (const x of ["9007199254740992", "9007199254740993"]) {
      far.searchParams.set("x", x);
      const visitor = await join(browser, far.href, false);
      await visitor.page.keyboard.down("ArrowDown");
      for (let i = 0; i < 9; i++) await visitor.tick();
      await visitor.page.keyboard.up("ArrowDown");
      await visitor.page.keyboard.press("q");
      await until(() => visitor.changes().length && a.changes().length === b.changes().length
        && a.changes().at(-1)?.[0] === x, "distant edit");
      const change = visitor.changes()[0];
      assert.deepEqual(change, [x, change[1], z, 0]);
      assert.deepEqual(a.changes().at(-1), change);
      assert.deepEqual(b.changes().at(-1), change);
      assert.deepEqual(visitor.errors, []);
      await visitor.page.close();
      await until(async () => await a.page.locator("#population").textContent() === "2 online", "departure");
    }
    console.log("Both clients received distinct edits beyond 2^53.");
  } finally { await browser.close(); }
}

async function localTest() {
  const dir = await mkdtemp("target/bridge-");
  const listener = createServer().listen(0, "127.0.0.1");
  await once(listener, "listening");
  const addr = "127.0.0.1:" + listener.address().port;
  await new Promise(resolve => listener.close(resolve));
  let server;
  async function start(seed) {
    server = spawn("target/release/voxel42-server", [], {
      env: { VOXEL42_ADDR: addr, VOXEL42_DB: dir + "/world.sqlite3", VOXEL42_SEED: seed },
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
    await start("42");
    await testBridge("http://" + addr + "/?multiplayer&backend=webgl&distance=2", async () => {
      await stop();
      await start("1234");
    });
  } finally {
    await stop();
    await rm(dir, {recursive:true,force:true});
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await localTest();
