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

// The indices match the shared shape codes. Every slope grade comes with
// a ramp and the two corner pieces. Keep names identical in menus and F3.
const slope = grade => ["Ramp", "Inner corner", "Outer corner"].map(name => [name, grade]);
const forms = [
  ["Cube"], ...slope("45°"), ...slope("26.6° lower"), ...slope("26.6° upper"),
  ...slope("14° 1/4"), ...slope("14° 2/4"), ...slope("14° 3/4"), ...slope("14° 4/4"),
  ...slope("63.4° lower"), ...slope("63.4° upper"),
  ["Slab", "¼"], ["Slab", "½"], ["Slab", "¾"],
  ...slope("Rounded"), ...slope("Cove"), ["Barrel"], ["Dome"], ["Round corner"],
  ...slope("S-curve"), ["Channel"], ["Bowl"], ["Wave"], ["Saddle"], ["Vault"],
];
const profiles = [...new Set(forms.map(([name]) => name))];
const shapeName = code => code <= 3 ? forms[code][0] : forms[code].join(" · ");

// Trace each pixel of an isometric preview against the 9×9 height grid
// exported by Rust. View flipped pieces from below to show the underside.
function icon(atlas, row, grid, flipped = false) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext("2d");
  const image = ctx.createImageData(64, 64);
  const texel = n => Math.min(15, Math.floor(n * 16));
  for (let px = 0; px < 64; px++) {
    // Along a diagonal ray, x increases as z and y decrease.
    const sum = (px + 0.5) / 32;
    for (let py = 0; py < 64; py++) {
      const intercept = (3 + sum) / 2 - (py + 0.5) / 32;
      const start = Math.max(0, sum - 1, intercept - 1);
      const end = Math.min(1, sum, intercept);
      for (let x = start; x <= end; x += 1 / 64) {
        const z = sum - x, y = intercept - x;
        const i = Math.min(7, Math.floor(x * 8)), j = Math.min(7, Math.floor(z * 8));
        const cell = j * 9 + i;
        const s = x * 8 - i, t = z * 8 - j;
        const a = grid[cell], b = grid[cell + 1], c = grid[cell + 9], d = grid[cell + 10];
        const h = (a * (1-s) + b * s) * (1-t) + (c * (1-s) + d * s) * t;
        if (h <= 0 || y > h) continue;
        const side = x === start && y < 1;
        const u = side ? 16 + texel(x === 0 ? z : x) : texel(x);
        const v = texel(side ? 1 - y : z);
        const src = ((16 * row + v) * 48 + u) * 4;
        const dst = ((flipped ? 63 - py : py) * 64 + px) * 4;
        const dx = 8 * ((b-a) * (1-t) + (d-c) * t);
        const dz = 8 * ((c-a) * (1-s) + (d-b) * s);
        const light = side ? (x === 0 ? 0.84 : 0.58)
          : Math.max(0.55, 0.6 + (0.46 + 0.28 * dx - 0.08 * dz) / Math.sqrt(1 + dx*dx + dz*dz));
        for (let k = 0; k < 3; k++) image.data[dst + k] = atlas[src + k] * light;
        image.data[dst + 3] = 255;
        break;
      }
    }
  }
  ctx.putImageData(image, 0, 0);
  return canvas;
}

// Keep related sections in placement order. Tablet users can reach any
// individual piece directly, without cycling through the entire catalog.
const groups = [
  ["Cube and slabs", [0, 28, 29, 30]],
  ["45° slopes", [1, 2, 3]],
  ["26.6° slopes", [4, 5, 6, 7, 8, 9], "Place the lower piece first, then the upper piece one cell ahead."],
  ["14° slopes", [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21], "Build from 1/4 to 4/4 on the same level, all facing the same way."],
  ["63.4° slopes", [22, 23, 24, 25, 26, 27], "Stack the upper piece directly on the lower piece."],
  ["Rounded", [31, 32, 33, 34, 35, 36, 37, 38, 39]],
  ["Curved", [40, 41, 42, 43, 44, 45, 46, 47], "Flip a channel or vault to make an arch or ceiling."],
];

export function inventory(atlas, palette, shapePreview, sound, game) {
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
  const cube = shapePreview(0);
  const buttons = names.map((name, i) => {
    const slot = document.createElement("button");
    slot.title = name;
    slot.setAttribute("aria-label", name);
    const key = document.createElement("small");
    key.textContent = slotKeys[i] === "-" ? "−" : slotKeys[i];
    slot.setAttribute("aria-keyshortcuts", slotKeys[i]);
    if (i < blocks.length) {
      slot.append(icon(atlas, palette[i], cube), key);
    } else if (i === waterSlot) {
      slot.append(icon(atlas, tile.height / 16 - 1, cube), key);
    } else {
      slot.className = "plant";
      const count = document.createElement("b");
      slot.append(plantIcon(tile, i - blocks.length), key, count);
    }
    bar.append(slot);
    slot.onclick = () => select(i);
    return slot;
  });
  let active, lastIcon = 0, code = 0;
  const special = () => active >= blocks.length;
  const water = () => active === waterSlot;
  const flippable = () => code >= 4;
  const flipped = () => flippable() && inverted.checked;
  const orientation = () => 4 * facing.selectedIndex + (code ? Number(flipped()) * 2 : roll.selectedIndex);
  function updateLabel() {
    material.textContent = names[active] + (!special() && !code && orientation() ? " · " + facing.value + " " + roll.value : "");
    plantTip.hidden = !special() || water();
    document.getElementById("water-tip").hidden = !water();
    if (water()) mine.textContent = "Scoop";
    else if (mine.textContent === "Scoop") mine.textContent = "Break";
    build.textContent = water() ? "Pour" : special() ? "Plant" : "Place";
    const [name, grade] = forms[code];
    cycleShape.firstElementChild.textContent = name;
    cycleRise.firstElementChild.textContent = grade;
    flipSlope.setAttribute("aria-pressed", flipped());
    flipSlope.firstElementChild.textContent = flipped() ? "Flipped" : "Flip";
    turnSlope.firstElementChild.textContent = facing.value;
  }
  function updateShape() {
    const preview = code * 2 + Number(flipped());
    if (lastIcon !== preview) {
      lastIcon = preview;
      const grid = shapePreview(code);
      buttons.slice(0, blocks.length).forEach((b, i) => b.firstElementChild.replaceWith(
        icon(atlas, palette[i], grid, flipped())
      ));
    }
    const [name, grade] = forms[code];
    shape.value = name;
    const variants = forms.flatMap(([n, g], id) => n === name && g ? [new Option(g, id)] : []);
    rise.replaceChildren(...variants);
    rise.value = String(code);
    document.querySelector("#rise-label").textContent = name === "Slab" ? "Height (V)" : "Slope (V)";
    for (const id of ["#open-shapes", "#all-shapes"]) document.querySelector(id).hidden = special();
    shape.closest("label").hidden = facing.closest("label").hidden = cycleShape.hidden = special();
    rise.closest("label").hidden = cycleRise.hidden = special() || !grade;
    inverted.closest("label").hidden = flipSlope.hidden = special() || !flippable();
    roll.closest("label").hidden = special() || code !== 0;
    turnSlope.hidden = special() || !code;
    const corner = name.endsWith("corner");
    document.querySelector("#facing-label").textContent = profiles.slice(1, 4).includes(name) ? "Thick end (G)" : "Block facing (G)";
    if (code && facing.selectedIndex >= 4) facing.selectedIndex = 0;
    for (let i = 0; i < 4; i++) {
      facing.options[i].textContent = corner ? directions[2*i+1] : ["North", "East", "South", "West"][i];
    }
    for (const i of [4, 5]) facing.options[i].hidden = facing.options[i].disabled = code !== 0;
    updateLabel();
  }
  function choose(next) {
    code = next;
    updateShape();
    sound.play("select");
  }
  function profile(name) {
    const sameGrade = forms.findIndex(([n, g]) => n === name && g === forms[code][1]);
    choose(sameGrade < 0 ? forms.findIndex(([n]) => n === name) : sameGrade);
  }
  shape.replaceChildren(...profiles.map(name => new Option(name)));
  shape.onchange = () => profile(shape.value);
  rise.onchange = () => choose(Number(rise.value));
  inverted.onchange = updateShape;
  facing.onchange = roll.onchange = updateLabel;
  function cycle(control) {
    if (special()) return;
    const count = control === facing && code ? 4 : control.length;
    control.selectedIndex = (control.selectedIndex + 1) % count;
    control.onchange();
    sound.play("select");
  }
  cycleShape.onclick = () => {
    if (special()) return;
    // Keep the four-key cube, ramp, inner, outer building sequence.
    profile(profiles[shape.selectedIndex < 3 ? shape.selectedIndex + 1 : 0]);
  };
  cycleRise.onclick = () => {
    if (special()) return;
    if (!rise.length) choose(4);
    else choose(Number(rise.options[(rise.selectedIndex + 1) % rise.length].value));
  };
  turnSlope.onclick = () => cycle(facing);
  flipSlope.onclick = () => {
    if (special() || !flippable()) return;
    inverted.checked = !inverted.checked;
    updateShape();
    sound.play("select");
  };
  const picker = document.querySelector("#shape-picker");
  let pickerSlot;
  function showShapes() {
    if (active !== pickerSlot) {
      pickerSlot = active;
      picker.replaceChildren();
      for (const [title, codes, hint] of groups) {
        const section = document.createElement("section");
        const heading = document.createElement("h2");
        heading.textContent = title;
        section.append(heading);
        if (hint) {
          const note = document.createElement("p");
          note.textContent = hint;
          section.append(note);
        }
        const grid = document.createElement("div");
        for (const id of codes) {
          const [name, grade] = forms[id];
          const button = document.createElement("button");
          button.dataset.shape = id;
          button.setAttribute("aria-label", forms[id].join(" · "));
          button.append(icon(atlas, palette[active], shapePreview(id)), name);
          if (grade && id >= 4) {
            const detail = document.createElement("small");
            detail.textContent = grade.replace(/^(26.6°|14°|63.4°) /, "");
            button.append(detail);
          }
          button.onclick = () => {
            choose(id);
            document.querySelector("#panel").close();
          };
          grid.append(button);
        }
        section.append(grid);
        picker.append(section);
      }
    }
    for (const b of picker.querySelectorAll("button")) b.setAttribute("aria-pressed", Number(b.dataset.shape) === code);
    const selected = picker.querySelector('[aria-pressed="true"]');
    selected.focus({preventScroll: true});
    selected.scrollIntoView({block:"center"});
  }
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
    showShapes,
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
    get shape() { return special() ? 0 : code; },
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
      if (!code) cycle(roll);
      else flipSlope.onclick();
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
      const [chunks, visible, triangles, pending, sky, red, green, blue, horizon, hidden] = game.stats();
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
        } else {
          const flip = shape >= 4 && orientation % 4 === 2 ? " · flipped" : "";
          inspection.push(shapeName(shape) + flip + " · Shape " + shape);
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
        "Distant " + horizon.toLocaleString() + " triangles · " + hidden + " occluded",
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
