// Run with the single-player web server active. Keep one stationary camera,
// resolution and seed so only the view distance changes between samples.
import { chromium } from "playwright";

const origin = process.argv[2] || "http://localhost:8080";
const browser = await chromium.launch({
  args: ["--disable-webgpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
});
try {
  console.log("Chromium", browser.version(), "· 800×450 · seed 42 · WebGL 2");
  for (const distance of [2, 4, 8]) {
    const page = await browser.newPage({ viewport: {width: 800, height: 450}, deviceScaleFactor: 1 });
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
    if (distance === 2) console.log(result.renderer);
    console.log(result.stats, "\nMedian", median.toFixed(1), "ms · p95", p95.toFixed(1), "ms");
    await page.close();
  }
} finally {
  await browser.close();
}
