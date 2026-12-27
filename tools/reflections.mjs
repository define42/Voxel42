// Look down at the terrace so both crystal lamps are outside the camera.
// Isolate reflection from emitted light by sampling each scene on and off.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = new URL(process.argv.slice(2).find(a => !a.startsWith("--")) || "http://localhost:8080").origin;
const webgpu = process.argv.includes("--webgpu");
const args = ["--enable-unsafe-swiftshader"];
if (webgpu) args.push("--enable-unsafe-webgpu", "--use-angle=vulkan",
  "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface");
const browser = await chromium.launch({ args });
try {
  const page = await browser.newPage({ viewport: { width: 960, height: 640 } });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route(origin + "/", route => route.fulfill({
    contentType: "text/html",
    body: '<body style="margin:0"><canvas width="960" height="640"></canvas>',
  }));
  await page.goto(origin + "/");
  const backend = await page.evaluate(async webgpu => {
    const { default: init, start } = await import("./pkg/voxel42.js");
    await init();
    const blocks = [];
    for (let z = -4; z <= 12; z++) {
      for (let x = -8; x <= 8; x++) blocks.push(x,15,z,2);
    }
    const canvas = document.querySelector("canvas");
    const game = await start(canvas, !webgpu, blocks.map(BigInt), 42, false, 2);
    const draw = () => game.frame(0,0,0,false,false);
    game.set_time_of_day(900);
    game.set_effects(false,false,1);
    window.observe = () => {
      if (!game.visit(0n, 8n)) throw Error("Missing observation point");
      game.look(-game.pose()[3], game.pose()[4] + 50 * Math.PI / 180);
      // Finish the stream at low resolution so the screenshot waits for
      // just one full-size render on software WebGL implementations.
      canvas.width = 120;
      canvas.height = 80;
      game.resize(120, 80);
      for (let i = 0; i < 60 && game.stats()[3]; i++) draw();
      canvas.width = 960;
      canvas.height = 640;
      game.resize(960, 640);
      if (game.stats()[3]) throw Error("Unfinished terrain");
    };
    window.observe();
    window.show = (x, enabled) => {
      game.apply_batch([-2,18,2, x === -2 ? 5 : 0, 2,18,2,x === 2 ? 5 : 0].map(BigInt));
      game.set_reflections(enabled);
      draw();
    };
    window.turf = pose => {
      // Flat slate gives an undistorted mirror. Rotate only the grass block
      // to swap the green fringe with the soil on the same reflected wall.
      game.set_fancy_textures(false);
      game.set_time_of_day(300);
      game.preview_weather("clear");
      game.apply_batch([0,18,2,1 + pose * 2**21].map(BigInt));
      draw();
    };
    window.travel = () => {
      if (!game.visit(256n, 8n)) throw Error("Failed to leave the terrace");
      draw();
      window.observe();
      draw();
    };
    return game.backend();
  }, webgpu);
  assert.equal(backend, webgpu ? "WebGPU" : "WebGL 2");
  const suffix = webgpu ? "-webgpu" : "";
  async function sample(name, turf = false) {
    const image = await page.screenshot({path: "dist/reflections/" + name + suffix + ".png"});
    return page.evaluate(async ({src, turf}) => {
      const img = new Image();
      img.src = src;
      await img.decode();
      const ctx = new OffscreenCanvas(img.width, img.height).getContext("2d", {willReadFrequently:true});
      ctx.drawImage(img, 0, 0);
      if (turf) {
        // The near wall is 5.5 blocks ahead. Its top projects below the
        // bottom in the mirror at rows 237 and 178 respectively.
        return [230,185].map(y => {
          const { data } = ctx.getImageData(460, y - 2, 40, 4);
          let sum = 0;
          for (let i=0; i<data.length; i+=4) sum += data[i+1] - data[i];
          return sum / (40*4);
        });
      }
      // A horizontal mirror creates a virtual source 4.12 blocks below the eye
      // and six blocks ahead. The projected patch is centered at Y=188.
      return [345,615].map(x => {
        const { data } = ctx.getImageData(x - 15, 173, 30, 30);
        let sum = 0;
        for (let i=0; i<data.length; i+=4) sum += data[i+1] + data[i+2];
        return Math.round(sum / (30*30*2));
      });
    }, {src: "data:image/png;base64," + image.toString("base64"), turf});
  }
  async function compare(name,x) {
    await page.evaluate(x => window.show(x,false), x);
    const off = await sample(name+"-off");
    await page.evaluate(x => window.show(x,true), x);
    const on = await sample(name);
    console.log(backend, name, { off, on });
    return { on, delta: on.map((n,i) => n-off[i]) };
  }
  const left = await compare("left",-2);
  const right = await compare("right",2);
  await page.evaluate(() => window.travel());
  const back = await sample("revisited");
  const gone = await compare("removed",0);
  await page.evaluate(() => window.turf(0));
  const upright = await sample("turf",true);
  await page.evaluate(() => window.turf(2));
  const flipped = await sample("turf-flipped",true);
  console.log(backend, "reflected grass green minus red", {upright, flipped});
  assert.deepEqual(errors, []);
  assert.ok(upright[0] > flipped[0] + 1 && flipped[1] > upright[1] + 1, "Reflected grass UVs do not follow the block");
  assert.ok(left.delta[0] > 12 && right.delta[1] > 12, "Missing offscreen crystal reflection");
  assert.ok(Math.abs(left.delta[1]) < 2 && Math.abs(right.delta[0]) < 2, "Reflection at the wrong position");
  assert.ok(back.every((n,i) => Math.abs(n-right.on[i]) <= 1), "Stale reflection after streaming");
  assert.ok(gone.delta.every(n => Math.abs(n) < 2), "Reflection remained after mining");
} finally {
  await browser.close();
}
