// Run against make run. An isolated browser profile supplies real IndexedDB
// and WASM while a fixed camera keeps pixel comparisons repeatable.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = new URL(process.argv[2] || "http://localhost:8080").origin;
const webgpu = process.argv[3] === "--webgpu";
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 2250, height: 2250 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  // Only replace the shell so the normal HUD and animation loop never start.
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="2250" height="2250"></canvas>',
  }));
  async function load() {
    await page.goto(origin + "/");
    return page.evaluate(async webgpu => {
      const { default: init, start } = await import("./pkg/voxel42.js");
      const { openSave } = await import("./save.js");
      await init();
      const save = await openSave(42);
      const game = await start(document.querySelector("canvas"), !webgpu, save.edits, 42, false, 2);
      if (game.backend() !== (webgpu ? "WebGPU" : "WebGL 2")) throw Error("Unexpected backend");
      // Isolate grain from the changing light around the mined cell. The
      // sundial test checks bloom and moving shadows with both enabled.
      game.set_effects(false, false, 1);
      // Stand above the grass outside selection range so no outline covers the grain.
      game.apply(-4n, 10n, 6n, 2);
      if (!game.visit(-4n, 6n)) throw Error("Missing observation point");
      game.look(Math.atan2(4, -5), Math.atan2(12.62 - 6.45, Math.hypot(4, 5)) - 0.18);
      window.draw = () => game.frame(0, 0, 0, false, false);
      window.place = async (x, z, value) => {
        const changes = game.apply(x, 6n, 11n + z, value);
        await save.putBatch(changes);
        return Array.from(changes);
      };
      window.resetOffsets = () => game.apply_batch(save.edits.map((v, i) =>
        i % 4 === 3 ? BigInt.asUintN(32, v) : v));
      window.draw();
      return Array.from(save.edits);
    }, webgpu);
  }

  assert.deepEqual(await load(), []);
  // The western edge lies in the next chunk across X = 0. Start its first
  // corner separately to test the multi-row save when the two builds join.
  const cells = [[0n, 0n], [1n, 0n], [0n, 1n], [-1n, -1n], [0n, -1n],
                 [-1n, 0n], [-1n, 1n], [1n, -1n], [1n, 1n]];
  const expected = new Map();
  for (const [x, z] of cells) {
    const change = await page.evaluate(([x, z]) => window.place(x, z, 3), [x, z]);
    const value = 3n | (BigInt.asUintN(16, x) << 32n) | (z << 48n);
    if (x === -1n && z === -1n) {
      assert.deepEqual(change, [-1n, 6n, 10n, 3n]);
    } else if (x === 0n && z === -1n) {
      assert.deepEqual(change, [0n, 6n, 10n, value, -1n, 6n, 10n, expected.get("-1,6,10")]);
    } else {
      assert.deepEqual(change, [x, 6n, 11n + z, value]);
    }
    expected.set([x, 6n, 11n + z].join(), value);
  }
  await page.evaluate(() => window.draw());
  const shot = name => page.screenshot({
    path: "dist/materials/" + name + (webgpu ? "-webgpu" : "") + ".png",
    clip: { x: 600, y: 733, width: 1050, height: 840 },
  });
  await shot("connected-cedar");
  // Compare a patch on the far corner, safely away from the mined face.
  const patch = () => page.screenshot({ clip: { x: 1010, y: 860, width: 180, height: 75 } });
  const grain = await patch();
  const removed = await page.evaluate(() => window.place(0n, 0n, 0));
  assert.deepEqual(removed, [0n, 6n, 11n, 0n]);
  expected.set("0,6,11", 0n);
  await page.evaluate(() => window.draw());
  assert.ok(grain.equals(await patch()), "Removing the centre shifted the surviving grain");

  const saved = await load();
  assert.equal(saved.length, cells.length * 4);
  for (let i = 0; i < saved.length; i += 4) {
    const key = saved.slice(i, i + 3).join();
    assert.equal(saved[i + 3], expected.get(key));
    expected.delete(key);
  }
  assert.equal(expected.size, 0);
  assert.ok(grain.equals(await patch()), "Reload changed the grain");
  await shot("mined-cedar");
  // A metadata-only correction must invalidate the mesh. This also guards
  // against a renderer that ignores grain offsets entirely.
  await page.evaluate(() => { window.resetOffsets(); window.draw(); });
  assert.ok(!grain.equals(await patch()), "Clearing grain offsets had no visible effect");
  const turned = 3 | (4 << 21);
  const rotated = await page.evaluate(value => window.place(2n, 0n, value), turned);
  assert.deepEqual(rotated, [2n, 6n, 11n, BigInt(turned)], "Different orientations joined");
  assert.deepEqual(errors, []);
  console.log("Connected 3×3 cedar survived mining and reload across a chunk boundary.");
} finally {
  await browser.close();
}
