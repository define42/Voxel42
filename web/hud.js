// Reuse the exact texels applied to the world geometry for the inventory.
const names = ["Meadow grass", "Slate", "Cedar", "Amber leaves", "Sun crystal", "Clay brick"];

// The four corners of each preview are ordered back, right, front, left.
// Show the low edge toward the camera so the inclination is always visible.
function icon(tile, block, profile, rise = 0, flipped = false) {
  const size = 16;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size * 4;
  const ctx = canvas.getContext("2d");
  ctx.imageSmoothingEnabled = false;
  function face(column, shade, path, ...matrix) {
    ctx.save();
    ctx.beginPath();
    for (const [x, y] of path) ctx.lineTo(x, y);
    ctx.clip();
    ctx.setTransform(...matrix);
    ctx.drawImage(tile, column*size, block*size, size, size, 0, 0, size, size);
    ctx.fillStyle = 'rgba(22, 14, 43, ' + shade + ')';
    ctx.fillRect(0, 0, size, size);
    ctx.restore();
  }
  const mask = [[1,1,1,1], [1,1,0,0], [1,1,0,1], [1,0,0,0]][profile];
  const thickness = mask.map(h => rise ? (h + rise - 1) / 2 : h);
  const corners = [[32,0], [64,16], [32,32], [0,16]];
  const upper = corners.map(([x,y], i) => [x, y + (flipped ? 0 : 32 * (1-thickness[i]))]);
  const lower = upper.map(([x,y], i) => [x, y + 32 * thickness[i]]);
  const [back, right, front, left] = upper;
  face(1, .12, [left, front, lower[2], lower[3]], 2, 1, 0, 2, 0, 16);
  face(1, .36, [front, right, lower[1], lower[2]], 2, -1, 0, 2, 32, 32);
  // Two independently lit planes share a diagonal on corner pieces.
  face(0, profile > 1 && !flipped ? .24 : 0, [back, right, front],
    2, (right[1]-back[1])/size, -2, (front[1]-right[1])/size, 32, back[1]);
  face(0, 0, [back, front, left],
    2, (front[1]-left[1])/size, -2, (left[1]-back[1])/size, 32, back[1]);
  return canvas;
}

export function inventory(atlas, sound) {
  const bar = document.querySelector("#slots");
  const material = document.querySelector("#material");
  const facing = document.querySelector("#facing");
  const roll = document.querySelector("#roll");
  const shape = document.querySelector("#shape");
  const rise = document.querySelector("#rise");
  const inverted = document.querySelector("#inverted");
  const cycleRise = document.querySelector("#cycle-rise");
  const flipSlope = document.querySelector("#flip-slope");
  const cycleShape = document.querySelector("#cycle-shape");
  const turnSlope = document.querySelector("#turn-slope");
  const tile = document.createElement("canvas");
  tile.width = 3 * 16;
  tile.height = atlas.length / (4 * tile.width);
  tile.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(atlas), tile.width), 0, 0);
  const buttons = names.map((name, i) => {
    const slot = document.createElement("button");
    slot.title = name;
    slot.setAttribute("aria-label", name);
    const key = document.createElement("small");
    key.textContent = i + 1;
    slot.append(icon(tile, i + 1, 0), key);
    bar.append(slot);
    slot.onclick = () => select(i);
    return slot;
  });
  let active, lastIcon = 0;
  const isSlope = () => shape.selectedIndex !== 0;
  const isShallow = () => isSlope() && rise.selectedIndex !== 0;
  const flipped = () => isShallow() && inverted.checked;
  // Each rise has the same three profiles in the world's Shape enum.
  const shapeId = () => isSlope() ? shape.selectedIndex + 3 * rise.selectedIndex : 0;
  const orientation = () => 4 * facing.selectedIndex + (isSlope() ? Number(flipped()) * 2 : roll.selectedIndex);
  function updateLabel() {
    material.textContent = names[active] + (!isSlope() && orientation() ? " · " + facing.value + " " + roll.value : "");
    cycleShape.firstElementChild.textContent = shape.value;
    cycleRise.hidden = !isSlope();
    cycleRise.firstElementChild.textContent = ["45°", "Lower", "Upper"][rise.selectedIndex];
    flipSlope.hidden = !isShallow();
    flipSlope.setAttribute("aria-pressed", flipped());
    flipSlope.firstElementChild.textContent = flipped() ? "Flipped" : "Flip";
    turnSlope.hidden = !isSlope();
    turnSlope.firstElementChild.textContent = facing.value;
  }
  function updateShape() {
    const preview = shapeId() * 2 + Number(flipped());
    if (lastIcon !== preview) {
      lastIcon = preview;
      buttons.forEach((b, i) => b.firstElementChild.replaceWith(
        icon(tile, i + 1, shape.selectedIndex, isSlope() ? rise.selectedIndex : 0, flipped())
      ));
    }
    rise.closest("label").hidden = !isSlope();
    inverted.closest("label").hidden = !isShallow();
    const corner = shape.selectedIndex > 1;
    document.querySelector("#facing-label").textContent = isSlope() ? "Thick end (G)" : "Block facing (G)";
    roll.closest("label").hidden = isSlope();
    if (isSlope() && facing.selectedIndex >= 4) facing.selectedIndex = 0;
    for (let i = 0; i < 4; i++) {
      facing.options[i].textContent = corner ? directions[2*i+1] : ["North", "East", "South", "West"][i];
    }
    for (const i of [4, 5]) facing.options[i].hidden = facing.options[i].disabled = isSlope();
    updateLabel();
  }
  shape.onchange = rise.onchange = inverted.onchange = updateShape;
  facing.onchange = roll.onchange = updateLabel;
  function cycle(control) {
    const count = control === facing && isSlope() ? 4 : control.length;
    control.selectedIndex = (control.selectedIndex + 1) % count;
    if (control === shape || control === rise) updateShape();
    else updateLabel();
    sound.play("select");
  }
  cycleShape.onclick = () => cycle(shape);
  cycleRise.onclick = () => {
    if (!isSlope()) {
      shape.selectedIndex = 1;
      rise.selectedIndex = 0;
    }
    cycle(rise);
  };
  turnSlope.onclick = () => cycle(facing);
  flipSlope.onclick = () => {
    inverted.checked = !inverted.checked;
    updateShape();
    sound.play("select");
  };
  function select(index) {
    const next = (index + names.length) % names.length;
    if (active === next) return;
    if (active !== undefined) sound.play("select");
    active = next;
    updateLabel();
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", i === active));
  }
  select(0);
  updateShape();
  return {
    select,
    get active() { return active; },
    get orientation() { return orientation(); },
    get shape() { return shapeId(); },
    changeRise: cycleRise.onclick,
    changeShape: cycleShape.onclick,
    face: turnSlope.onclick,
    roll() {
      if (!isSlope()) cycle(roll);
      else if (isShallow()) flipSlope.onclick();
    },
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
  const shapes = document.querySelector("#shape").options;
  const rises = document.querySelector("#rise").options;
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
      const inspection = [];
      if (target) {
        const [id, state, orientation, shape] = target;
        inspection.push("ID " + id + " · State " + state + " · Orientation " + orientation);
        if (shape) {
          const profile = (shape-1) % 3 + 1;
          const rise = Math.floor((shape-1) / 3);
          const suffix = rise ? " · " + rises[rise].textContent + (orientation % 4 === 2 ? " · flipped" : "") : "";
          inspection.push(shapes[profile].textContent + suffix);
        }
      }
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
        ...inspection,
        xyz.join().length > 30 ? xyz.map((v,i) => "XYZ"[i] + "  " + v).join("\n") : "XYZ  " + xyz.join("  "),
      ].join("\n");
      intervals = [];
    },
  };
}
