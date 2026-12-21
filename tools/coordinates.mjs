// Run against a local build in an isolated browser. No multiplayer DB is used.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { packed, shape, solids } from "./blocks.mjs";

const origin = process.argv[2] || "http://localhost:8080";
const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader"] });
try {
  const page = await browser.newPage({ viewport: {width: 640, height: 360} });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const home = origin + "/?seed=42&backend=webgl&distance=2&stats";
  await page.goto(home);
  await page.waitForSelector("#hud");
  // The same coordinates can have different ground in each generator.
  // Exercise the same keys in all three databases in a disposable profile.
  const pieces = Object.values(solids).flatMap(id => Object.values(shape).map(code =>
    packed(id, { shape: code, state: 31, orientation: code >= shape.lowRamp ? 14 : 12 })));
  await page.evaluate(async pieces => {
    const { openSave } = await import("./save.js");
    const result = req => new Promise((resolve, reject) => {
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
    const key = [73, "100", "5", "10"];
    const old = [];
    for (const version of [8, 9]) {
      const request = indexedDB.open("voxel42-blocks-v" + version, 1);
      request.onupgradeneeded = () => request.result.createObjectStore("edits");
      const db = await result(request);
      const edits = db.transaction("edits", "readwrite").objectStore("edits");
      if (version === 8) edits.put(["0", "5", "10", 2n], ["isles", "0", "5", "10"]);
      await result(edits.put([...key.slice(1), 11n], key));
      old.push(db);
    }
    const save = await openSave(73);
    if (save.edits.length) throw Error("Loaded an incompatible save");
    const records = pieces.flatMap((value, i) => [BigInt(100+i), 5n, 10n, BigInt(value)]);
    await save.putBatch(records);
    if ((await openSave(73)).edits.join() !== records.join()) throw Error("Shape round trip failed");
    for (const db of old) {
      const previous = await result(db.transaction("edits").objectStore("edits").get(key));
      db.close();
      if (previous[3] !== 11n) throw Error(db.name + " was overwritten");
    }
  }, pieces);
  console.log("Restored", pieces.length, "solid shapes and preserved separate v8 and v9 saves.");
  const x = 9007199254740993n, z = -9223372036854770700n;
  // Keep the entire packed block at coordinates that a JS Number would round.
  const cedar = packed(solids.cedar, { state: 31, orientation: 23 });
  const cells = await page.evaluate(async ([x, z, cedar]) => {
    const { openSave } = await import("./save.js");
    const save = await openSave(42);
    await save.putBatch([0n, 5n, 10n, cedar]);
    await save.putBatch([
      0n, 5n, 10n, 1,
      x, 32767n, z, cedar,
      x, 32766n, z, 3,
      x - 1n, 32767n, z, 4,
    ]);
    // The hand-built islands still use their original v8 edit.
    for (const [seed, expected] of [[0, ""], [undefined, "0,5,10,2"]]) {
      const other = await openSave(seed);
      if (other.edits.join() !== expected) throw Error("Seeds and islands must have independent saves");
      await other.putBatch([0n, 5n, 10n, 4]);
      if ((await openSave(seed)).edits.join() !== "0,5,10,4") throw Error("Missing row");
    }
    return Array.from((await openSave(42)).edits);
  }, [x,z,cedar]);
  assert.equal(cells.length, 16);
  const rows = Array.from({length: 4}, (_, i) => cells.slice(i*4, i*4+4).join());
  assert.ok(rows.includes("0,5,10,1"));
  assert.ok(rows.includes([x,32767,z,cedar].join()));
  assert.ok(rows.includes([x-1n,32767,z,4].join()));

  const waitForHeight = height => page.waitForFunction(h =>
    document.querySelector("#stats").textContent.includes("Y  " + h + ".0"), height);
  await page.goto(home + "&x=" + x + "&z=" + z);
  await waitForHeight(32768);
  assert.match(await page.textContent("#stats"), /X  9007199254740993\.5/);
  for (let i = 0; i < 3; i++) {
    await page.mouse.move(280, 90);
    await page.mouse.down();
    await page.mouse.move(280, 295);
    await page.mouse.up();
  }
  await page.waitForFunction(() =>
    document.querySelector("#stats").textContent.includes("ID 3 · State 31 · Orientation 23"));
  assert.match(await page.textContent("#stats"), /Base roughness 75% · Metallic 0%/);
  await page.keyboard.press("q");
  await waitForHeight(32767);
  await page.reload();
  await waitForHeight(32767);
  await page.goto(home + "&x=" + (x-1n) + "&z=" + z);
  await waitForHeight(32768);
  console.log("Packed and distant IndexedDB edits survived reload. Adjacent columns stayed distinct.");

  // Build an excavated column in memory to exercise the other end of the
  // range without making the tester dig through 32,000 blocks by hand.
  const deep = await page.evaluate(async ([x,z]) => {
    const { start } = await import("./pkg/voxel42.js");
    const canvas = document.createElement("canvas");
    const changes = [];
    for (let y = -32767; y < 64; y++) changes.push(x, BigInt(y), z, 0n);
    const game = await start(canvas, true, BigInt64Array.from(changes), 42, false, 2);
    if (!game.visit(x,z)) throw Error("No floor at bottom of shaft");
    game.look(0, 1.5);
    game.frame(0.1, 0, 0, false, false);
    const target = game.propose(-1, 0, 0, 0);
    const result = [game.block().join(), target?.join()];
    game.free();
    return result;
  }, [x,z]);
  assert.deepEqual(deep, [[x,-32767,z].join(), [x,-32768,z,0].join()]);
  console.log("Standing and targeting at the bottom of a 32,000+ block shaft passed.");

  // Place a real ramp with the toolbar and verify the picked face after reload.
  await page.goto(home);
  const aim = async () => {
    await page.waitForFunction(() => document.querySelector("#stats").textContent.includes("· 0 queued"));
    await page.mouse.move(280, 80);
    await page.mouse.down();
    await page.mouse.move(280, 236);
    await page.mouse.up();
  };
  // The target can appear on screen before the IndexedDB write completes.
  // Read back the packed edit before tearing down the document.
  const reloadWith = async (id, form, orientation) => {
    const stored = await page.evaluate(async packed => {
      const { openSave } = await import("./save.js");
      const { edits } = await openSave(42);
      return edits.some((value, i) => i % 4 === 3 && BigInt.asUintN(32, value) === packed);
    }, BigInt(packed(id, { shape: form, orientation })));
    assert.ok(stored, "Missing saved block " + id);
    await page.reload();
  };
  const ramp = () => page.waitForFunction(() =>
    document.querySelector("#stats").textContent.includes("ID 1 · State 0 · Orientation 4\nRamp · Shape 1"));
  await aim();
  await page.click("#cycle-shape");
  await page.click("#turn-slope");
  await page.keyboard.press("e");
  await ramp();
  assert.match(await page.textContent("#stats"), /Base roughness 95% · Metallic 0%/);
  await reloadWith(solids.grass, shape.ramp, 4);
  await aim();
  await ramp();
  await page.keyboard.press("q");
  await page.waitForFunction(() =>
    document.querySelector("#stats").textContent.includes("ID 1 · State 0 · Orientation 0\nCube · Shape 0"));
  await page.keyboard.press("4");
  await page.keyboard.press("v");
  await page.click("#cycle-rise");
  await page.click("#turn-slope");
  await page.click("#flip-slope");
  await page.keyboard.press("e");
  const underside = () => page.waitForFunction(() =>
    document.querySelector("#stats").textContent.includes("ID 4 · State 0 · Orientation 6\nRamp · 26.6° upper · flipped · Shape 7"));
  await underside();
  assert.match(await page.textContent("#stats"), /Base roughness 62% · Metallic 0%/);
  await reloadWith(solids.amber, shape.highRamp, 6);
  await aim();
  await underside();
  await page.keyboard.press("q");
  await page.waitForFunction(() => document.querySelector("#stats").textContent.includes("Cube · Shape 0"));
  await page.keyboard.press("2");
  await page.click("#open-shapes");
  const choices = page.locator("#shape-picker button[data-shape]");
  assert.deepEqual(await choices.evaluateAll(buttons => buttons.map(b => Number(b.dataset.shape)).sort((a,b) => a-b)),
    Object.values(shape));
  await page.click(`#shape-picker [data-shape="${shape.dome}"]`);
  await page.keyboard.press("e");
  const dome = () => page.waitForFunction(() =>
    document.querySelector("#stats").textContent.includes("ID 2 · State 0 · Orientation 0\nDome · Shape 38"));
  await dome();
  await reloadWith(solids.slate, shape.dome, 0);
  await aim();
  await dome();
  assert.deepEqual(errors, []);
  console.log("Saved and reloaded a ramp, an inverted shallow leaf and a stone dome from the picker.");
} finally {
  await browser.close();
}
