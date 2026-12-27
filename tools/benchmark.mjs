// Run with the single-player web server active. Keep one stationary camera,
// resolution and seed so only the view distance changes between samples.
import { chromium } from "playwright";

const args = process.argv.slice(2);
const origin = args.find(arg => !arg.startsWith("--")) || "http://localhost:8080";
const radius = args.find(arg => arg.startsWith("--distance="))?.split("=")[1];
const distances = radius === undefined ? [2, 4, 8] : [Number(radius)];
if (!distances.every(n => Number.isInteger(n) && n >= 2 && n <= 8)) {
  throw Error("Use a whole number from 2 to 8 for --distance");
}
const horizon = Number(args.find(arg => arg.startsWith("--horizon="))?.split("=")[1] ?? 512);
if (![0, 256, 512, 1024].includes(horizon)) throw Error("Use 0, 256, 512 or 1024 for --horizon");
const settings = {
  horizon,
  occlusion: !args.includes("--no-occlusion"),
  antialias: !args.includes("--no-antialias"),
  bloom: !args.includes("--no-bloom"),
  shadows: !args.includes("--no-shadows"),
  reflections: !args.includes("--no-reflections"),
  volumetrics: !args.includes("--no-volumetrics"),
};
const browser = await chromium.launch({
  args: ["--disable-webgpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
});
try {
  console.log("Chromium", browser.version(), "· 800×450 · seed 42 · WebGL 2");
  console.log(settings);
  for (const distance of distances) {
    const page = await browser.newPage({ viewport: {width: 800, height: 450}, deviceScaleFactor: 1 });
    await page.addInitScript(effects => {
      localStorage.setItem("voxel42-lighting", JSON.stringify(effects));
    }, settings);
    await page.goto(origin + "/?seed=42&backend=webgl&stats&distance=" + distance);
    await page.waitForFunction(() => document.getElementById("stats").textContent.includes("· 0 queued"),
      null, {timeout: 180000});
    const result = await page.evaluate(async () => {
      const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
      for (let i = 0; i < 6; i++) await frame();
      let previous = await frame();
      const samples = [];
      for (let i = 0; i < 40; i++) {
        const now = await frame();
        samples.push(now - previous);
        previous = now;
      }
      const gl = document.getElementById("world").getContext("webgl2");
      const ext = gl.getExtension("WEBGL_debug_renderer_info");
      return {
        renderer: ext && gl.getParameter(ext.UNMASKED_RENDERER_WEBGL),
        stats: document.getElementById("stats").textContent,
        samples,
      };
    });
    const sorted = result.samples.sort((a,b) => a - b);
    const median = (sorted[19] + sorted[20]) / 2;
    const p95 = sorted[37];
    if (distance === distances[0]) console.log(result.renderer);
    console.log(result.stats, "\nMedian", median.toFixed(1), "ms · p95", p95.toFixed(1), "ms");
    await page.close();
  }
} finally {
  await browser.close();
}
