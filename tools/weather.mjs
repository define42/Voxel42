// Run against make run. Sample a complete regional forecast without waiting
// 20 minutes, then build and remove a roof in the same live scene.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 960, height: 540 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="96" height="64"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, [], 42, false, 3);
    const resize = (width, height) => {
      if (canvas.width === width) return;
      canvas.width = width;
      canvas.height = height;
      game.resize(width, height);
    };
    const draw = (elapsed = 0) => {
      game.frame(elapsed, 0, 0, false, false);
      return { label: game.lighting_info().match(/Weather (\w+)/)[1], triangles: game.stats()[2] };
    };
    window.site = (x, z) => {
      resize(96, 64);
      if (x === undefined) game.respawn();
      else if (!game.visit(x, z)) throw Error("Missing observation point");
      for (let i = 0; i < 80 && game.stats()[3]; i++) draw();
      if (game.stats()[3]) throw Error("Stream did not finish");
      resize(innerWidth, innerHeight);
    };
    window.show = (preset, elapsed) => {
      game.preview_weather(preset);
      return draw(elapsed);
    };
    window.setClouds = enabled => {
      game.set_clouds(enabled);
      return draw();
    };
    window.setFog = enabled => {
      game.set_fog(enabled);
      return draw();
    };
    window.shelter = () => {
      resize(96, 64);
      const [x,y,z] = game.block();
      const roof = [];
      for (let i = -13n; i <= 13n; i++) {
        for (let j = -13n; j <= 13n; j++) roof.push(x+i, y+14n, z+j, 2n);
      }
      const extra = () => show("rain").triangles - show("clear").triangles;
      game.apply_batch(roof);
      const covered = extra();
      game.apply(x, y+14n, z, 0);
      return [covered, extra()];
    };
    site();
    return game.backend();
  }, webgpu);
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  const shot = async (name, elapsed = 0, preview = "auto") => {
    const result = await page.evaluate(([mode, dt]) => show(mode, dt), [preview, elapsed]);
    console.log(backend, name, result);
    await page.screenshot({ path: "dist/weather/" + (webgpu ? "gpu-" : "gl-") + name + ".jpg", quality: 94 });
    return result;
  };
  const clear = await shot("river");
  assert.equal(clear.label, "Clear");
  const cloudy = await shot("clouds", 165);
  assert.equal(cloudy.label, "Cloudy");
  assert.equal(cloudy.triangles, clear.triangles);
  const overcast = await page.screenshot();
  assert.deepEqual(await page.evaluate(() => setClouds(false)), cloudy);
  assert.ok(!overcast.equals(await page.screenshot()), "Hiding clouds should change the view");
  assert.deepEqual(await page.evaluate(() => setClouds(true)), cloudy);
  assert.ok(overcast.equals(await page.screenshot()), "Restoring clouds should restore the view");
  const rain = await shot("rain", 100);
  assert.equal(rain.label, "Rain");
  assert.ok(rain.triangles > clear.triangles);
  await page.evaluate(() => site(-168n, 176n));
  const snow = await shot("snow");
  assert.equal(snow.label, "Snow");
  assert.ok(snow.triangles > (await shot("sunny-snowlands", 0, "clear")).triangles);
  await page.evaluate(() => site(96n, 96n));
  assert.ok(["Clear", "Cloudy"].includes((await shot("desert")).label));
  await page.evaluate(() => site());
  const fog = await shot("fog", 248);
  assert.equal(fog.label, "Fog");
  const misty = await page.screenshot();
  assert.deepEqual(await page.evaluate(() => setFog(false)), fog);
  assert.ok(!misty.equals(await page.screenshot()), "Hiding fog should change the view");
  assert.deepEqual(await page.evaluate(() => setFog(true)), fog);
  assert.ok(misty.equals(await page.screenshot()), "Restoring fog should restore the view");
  assert.equal((await shot("night", 352, "snow")).label, "Snow");
  assert.equal((await shot("next-day", 335)).label, "Clear");
  const [covered, open] = await page.evaluate(() => shelter());
  assert.equal(covered, 0, "Rain under a closed roof");
  assert.ok(open > 0 && open < rain.triangles - clear.triangles, "A single opening should admit some rain");
  assert.deepEqual(errors, []);
  console.log(backend, "Passed regional weather, independent previews, clock wrap and roof edits.");
} finally {
  await browser.close();
}
