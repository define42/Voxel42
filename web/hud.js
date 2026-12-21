// Reuse the exact texels applied to the world geometry for the inventory.
const blocks = ["Meadow grass", "Slate", "Cedar", "Amber leaves", "Sun crystal", "Clay brick"];
const plants = ["Wildflower", "Mushroom", "Berry bush", "Wheat", "Long grass"];
const names = [...blocks, ...plants, "Water spring"];
const waterSlot = names.length - 1;
const slotKeys = "1234567890-=";
const slotCodes = Array.from(slotKeys, key => key === "-" ? "Minus" : key === "=" ? "Equal" : "Digit" + key);
const stages = ["Planted", "Sprout", "Growing", "Mature"];

// Each plant has a transparent mature sprite in the first column of the atlas.
function plantIcon(tile, species) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 16;
  canvas.getContext("2d").drawImage(tile, 0, (tile.height / 16 - 1 - stages.length * plants.length + species) * 16, 16, 16, 0, 0, 16, 16);
  return canvas;
}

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

export function inventory(atlas, palette, sound, game) {
  const plantIds = palette.slice(blocks.length, waterSlot);
  const plantName = id => plants[plantIds.indexOf(id)];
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
  const plantTip = document.querySelector("#plant-tip");
  const plantTarget = document.querySelector("#plant-target");
  const build = document.querySelector("#build");
  const mine = document.querySelector("#mine");
  const counts = plants.map(() => 0);
  const tile = document.createElement("canvas");
  tile.width = 3 * 16;
  tile.height = atlas.length / (4 * tile.width);
  tile.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(atlas), tile.width), 0, 0);
  const buttons = names.map((name, i) => {
    const slot = document.createElement("button");
    slot.title = name;
    slot.setAttribute("aria-label", name);
    const key = document.createElement("small");
    key.textContent = slotKeys[i] === "-" ? "−" : slotKeys[i];
    slot.setAttribute("aria-keyshortcuts", slotKeys[i]);
    if (i < blocks.length) {
      slot.append(icon(tile, palette[i], 0), key);
    } else if (i === waterSlot) {
      slot.append(icon(tile, tile.height / 16 - 1, 0), key);
    } else {
      slot.className = "plant";
      const count = document.createElement("b");
      slot.append(plantIcon(tile, i - blocks.length), key, count);
    }
    bar.append(slot);
    slot.onclick = () => select(i);
    return slot;
  });
  let active, lastIcon = 0;
  const special = () => active >= blocks.length;
  const water = () => active === waterSlot;
  const isSlope = () => shape.selectedIndex !== 0;
  const isShallow = () => isSlope() && rise.selectedIndex !== 0;
  const flipped = () => isShallow() && inverted.checked;
  // Each rise has the same three profiles in the world's Shape enum.
  const shapeId = () => isSlope() ? shape.selectedIndex + 3 * rise.selectedIndex : 0;
  const orientation = () => 4 * facing.selectedIndex + (isSlope() ? Number(flipped()) * 2 : roll.selectedIndex);
  function updateLabel() {
    material.textContent = names[active] + (!special() && !isSlope() && orientation() ? " · " + facing.value + " " + roll.value : "");
    plantTip.hidden = !special() || water();
    document.getElementById("water-tip").hidden = !water();
    if (water()) mine.textContent = "Scoop";
    else if (mine.textContent === "Scoop") mine.textContent = "Break";
    build.textContent = water() ? "Pour" : special() ? "Plant" : "Place";
    cycleShape.hidden = special();
    cycleShape.firstElementChild.textContent = shape.value;
    cycleRise.hidden = special() || !isSlope();
    cycleRise.firstElementChild.textContent = ["45°", "Lower", "Upper"][rise.selectedIndex];
    flipSlope.hidden = special() || !isShallow();
    flipSlope.setAttribute("aria-pressed", flipped());
    flipSlope.firstElementChild.textContent = flipped() ? "Flipped" : "Flip";
    turnSlope.hidden = special() || !isSlope();
    turnSlope.firstElementChild.textContent = facing.value;
  }
  function updateShape() {
    const preview = shapeId() * 2 + Number(flipped());
    if (lastIcon !== preview) {
      lastIcon = preview;
      buttons.slice(0, blocks.length).forEach((b, i) => b.firstElementChild.replaceWith(
        icon(tile, palette[i], shape.selectedIndex, isSlope() ? rise.selectedIndex : 0, flipped())
      ));
    }
    shape.closest("label").hidden = facing.closest("label").hidden = special();
    rise.closest("label").hidden = special() || !isSlope();
    inverted.closest("label").hidden = special() || !isShallow();
    const corner = shape.selectedIndex > 1;
    document.querySelector("#facing-label").textContent = isSlope() ? "Thick end (G)" : "Block facing (G)";
    roll.closest("label").hidden = special() || isSlope();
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
    if (special()) return;
    const count = control === facing && isSlope() ? 4 : control.length;
    control.selectedIndex = (control.selectedIndex + 1) % count;
    if (control === shape || control === rise) updateShape();
    else updateLabel();
    sound.play("select");
  }
  cycleShape.onclick = () => cycle(shape);
  cycleRise.onclick = () => {
    if (special()) return;
    if (!isSlope()) {
      shape.selectedIndex = 1;
      rise.selectedIndex = 0;
    }
    cycle(rise);
  };
  turnSlope.onclick = () => cycle(facing);
  flipSlope.onclick = () => {
    if (special()) return;
    inverted.checked = !inverted.checked;
    updateShape();
    sound.play("select");
  };
  function select(index) {
    const next = (index + names.length) % names.length;
    if (active === next) return;
    if (active !== undefined) sound.play("select");
    active = next;
    game.set_water_tool(water());
    updateShape();
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", i === active));
  }
  select(0);
  return {
    select,
    selectKey(event) {
      // Some layouts put a minus sign on a digit key. Keep the number row intact.
      const index = slotCodes.indexOf(event.code);
      if (index >= 0) select(index);
      else if (event.key === "=") select(waterSlot);
      else if (event.key === "-") select(slotKeys.indexOf("-"));
    },
    plantName,
    waterId: palette[waterSlot],
    get active() { return active; },
    get water() { return water(); },
    get orientation() { return special() ? 0 : orientation(); },
    get shape() { return special() ? 0 : shapeId(); },
    target(id, stage, enemy) {
      const name = water() ? null : plantName(id);
      const ready = name && stage === 3;
      mine.classList.toggle("attack", enemy);
      mine.textContent = enemy ? "Attack" : water() ? "Scoop" : ready ? "Harvest" : name ? "Remove" : "Break";
      plantTarget.hidden = enemy || !name;
      if (!name) return;
      plantTarget.querySelector("span").textContent = name;
      plantTarget.querySelector("b").textContent = ready ? "Harvest" : stages[stage] + " · " + (stage + 1) + "/4";
      plantTarget.querySelector("kbd").hidden = !ready;
    },
    harvest(id) {
      const species = plantIds.indexOf(id);
      const name = plants[species];
      const count = ++counts[species];
      const slot = buttons[blocks.length + species];
      slot.querySelector("b").textContent = count > 99 ? "99+" : count;
      slot.title = name + " · " + count + " harvested this session";
      slot.setAttribute("aria-description", count + " harvested this session");
      return "+1 " + name + " · " + count + " harvested";
    },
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
// Display order is the world crate's Biome discriminant.
const biomes = [
  ["Meadows", "#abcc65"], ["Autumn forest", "#ef8351"], ["Pine forest", "#75ac93"],
  ["Desert", "#efbd75"], ["Savanna", "#d9cb65"], ["Mountains", "#a9afca"],
  ["Snowlands", "#daefff"], ["Wetlands", "#72c8c0"], ["Tropical forest", "#61cd79"],
  ["Coast", "#72bef1"],
];

export function biomePicker(game, visit) {
  const list = document.querySelector("#biome-sites");
  if (list.childElementCount) return;
  const sites = game.biome_sites();
  for (let i = 0; i < sites.length; i += 3) {
    const [name, color] = biomes[Number(sites[i])];
    const x = sites[i + 1], z = sites[i + 2];
    const button = document.createElement("button");
    button.style.setProperty("--biome", color);
    const coords = document.createElement("small");
    coords.textContent = "X " + x + "   Z " + z;
    button.append(name, coords);
    button.onclick = () => visit(name, x, z);
    list.append(button);
  }
  document.querySelector("#explore").hidden = !list.childElementCount;
}

function climateInfo(game) {
  const c = game.climate();
  if (!c) return [];
  const [id, heat, humidity, y, continent, erosion] = c;
  return [
    biomes[id][0] + " · Terrain Y " + y,
    "Temperature " + heat + " · Humidity " + humidity,
    "Continentalness " + continent + " · Erosion " + erosion,
  ];
}

export function monitor(game, radius, bar) {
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
      const [chunks, visible, triangles, pending, sky, red, green, blue] = game.stats();
      const target = game.target_info();
      const inspection = [];
      if (target) {
        const [id, state, orientation, shape, roughness, metallic] = target;
        inspection.push("ID " + id + " · State " + state + " · Orientation " + orientation);
        const plant = bar.plantName(id);
        if (id === bar.waterId) {
          inspection.push(state === 0 ? "Still water" : "Water spring");
        } else if (plant) {
          inspection.push(plant + " · " + stages[state] + " · " + (state + 1) + "/4");
        } else if (shape) {
          const profile = (shape-1) % 3 + 1;
          const rise = Math.floor((shape-1) / 3);
          const suffix = rise ? " · " + rises[rise].textContent + (orientation % 4 === 2 ? " · flipped" : "") : "";
          inspection.push(shapes[profile].textContent + suffix + " · Shape " + shape);
        } else {
          inspection.push("Cube · Shape 0");
        }
        inspection.push("Base roughness " + roughness + "% · Metallic " + metallic + "%");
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
        "Skylight " + sky + " · RGB " + [red, green, blue].join(" "),
        game.lighting_info() + ["", " · In water", " · Submerged"][game.water_level()],
        ...climateInfo(game),
        ...inspection,
        xyz.join().length > 30 ? xyz.map((v,i) => "XYZ"[i] + "  " + v).join("\n") : "XYZ  " + xyz.join("  "),
      ].join("\n");
      intervals = [];
    },
  };
}
