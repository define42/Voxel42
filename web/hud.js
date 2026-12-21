// Reuse the exact texels applied to the world geometry for the inventory.
const names = ["Meadow grass", "Slate", "Cedar", "Amber leaves", "Sun crystal", "Clay brick"];

function icon(atlas, block) {
  const size = 16;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size * 4;
  const ctx = canvas.getContext("2d");
  const tile = document.createElement("canvas");
  tile.width = size * 3;
  tile.height = atlas.length / (4 * tile.width);
  tile.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(atlas), tile.width), 0, 0);
  ctx.imageSmoothingEnabled = false;
  function face(column, shade, ...matrix) {
    ctx.setTransform(...matrix);
    ctx.drawImage(tile, column*size, block*size, size, size, 0, 0, size, size);
    ctx.fillStyle = 'rgba(22, 14, 43, ' + shade + ')';
    ctx.fillRect(0, 0, size, size);
  }
  face(1, .12, 2, 1, 0, 2, 0, 16);
  face(1, .36, 2, -1, 0, 2, 32, 32);
  face(0, 0, 2, 1, -2, 1, 32, 0);
  return canvas;
}

export function inventory(atlas, sound) {
  const bar = document.querySelector("#slots");
  const material = document.querySelector("#material");
  const facing = document.querySelector("#facing");
  const roll = document.querySelector("#roll");
  const buttons = names.map((name, i) => {
    const slot = document.createElement("button");
    slot.title = name;
    slot.setAttribute("aria-label", name);
    const key = document.createElement("small");
    key.textContent = i + 1;
    slot.append(icon(atlas, i + 1), key);
    bar.append(slot);
    slot.onclick = () => select(i);
    return slot;
  });
  let active;
  const orientation = () => 4 * facing.selectedIndex + roll.selectedIndex;
  function updateLabel() {
    material.textContent = names[active] + (orientation() ? " · " + facing.value + " " + roll.value : "");
  }
  facing.onchange = roll.onchange = updateLabel;
  function cycle(control) {
    control.selectedIndex = (control.selectedIndex + 1) % control.length;
    updateLabel();
    sound.play("select");
  }
  function select(index) {
    const next = (index + names.length) % names.length;
    if (active === next) return;
    if (active !== undefined) sound.play("select");
    active = next;
    updateLabel();
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", i === active));
  }
  select(0);
  return {
    select,
    get active() { return active; },
    get orientation() { return orientation(); },
    face: () => cycle(facing),
    roll: () => cycle(roll),
  };
}

const compass = document.querySelector("#compass canvas").getContext("2d");
const directions = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
let previous;
export function heading(degrees) {
  const angle = Math.round(degrees * 2) / 2;
  if (angle === previous) return;
  previous = angle;
  compass.clearRect(0, 0, 620, 74);
  compass.textAlign = "center";
  for (let d = 0; d < 360; d += 5) {
    const x = 310 + (((d - angle + 540) % 360) - 180) * 5;
    if (x < -40 || x > 660) continue;
    compass.fillStyle = d % 15 ? "#ffffffb3" : "#ffffff";
    compass.fillRect(x - 1, 14, 3, d % 15 ? 8 : 15);
    if (d % 45 === 0) {
      compass.font = d % 90 ? "600 21px system-ui" : "800 26px system-ui";
      compass.fillText(directions[d / 45], x, 63);
    }
  }
}

// Use actual requestAnimationFrame intervals, including slow frames. Do not
// include the menu or time spent in a background tab in measurements.
export function monitor(game, radius) {
  const panel = document.querySelector("#stats");
  const toggle = document.querySelector("#metrics");
  let previous, intervals = [];
  const reset = () => { previous = undefined; intervals = []; };
  toggle.onchange = () => { panel.hidden = !toggle.checked; reset(); };
  document.addEventListener("visibilitychange", reset);
  return {
    reset,
    update(now) {
      if (!toggle.checked || document.hidden) return;
      if (previous !== undefined) intervals.push(now - previous);
      previous = now;
      const elapsed = intervals.reduce((sum, value) => sum + value, 0);
      if (elapsed < 500 && panel.textContent) return;
      const [chunks, visible, triangles, pending] = game.stats();
      const target = game.target_info();
      const pose = game.pose();
      const xyz = Array.from(game.block(), (block, i) => {
        const n = block * 10n + BigInt(Math.round(pose[i] * 10));
        const abs = n < 0n ? -n : n;
        return (n < 0n ? "-" : "") + abs / 10n + "." + abs % 10n;
      });
      const mean = elapsed / Math.max(1, intervals.length);
      const timing = mean ? Math.round(1000/mean) + " fps · " + mean.toFixed(1) + " ms" : "Measuring…";
      panel.textContent = [
        game.backend() + " · " + timing,
        "View " + radius.value + " · " + visible + "/" + chunks + " chunks · " + pending + " queued",
        triangles.toLocaleString() + " triangles",
        ...(target ? ["ID " + target[0] + " · State " + target[1] + " · Orientation " + target[2]] : []),
        xyz.join().length > 30 ? xyz.map((v,i) => "XYZ"[i] + "  " + v).join("\n") : "XYZ  " + xyz.join("  "),
      ].join("\n");
      intervals = [];
    },
  };
}
