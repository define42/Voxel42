import init, { start, atlas, palette, shape_preview } from "./pkg/voxel42.js";
import { combatHud } from "./combat.js";
import { Sound } from "./sound.js";
import { joinRoom } from "./room.js";
import { inventory, heading, monitor, biomePicker } from "./hud.js";
import { openSave } from "./save.js";

const el = id => document.getElementById(id);
let canvas = el("world");
const sound = new Sound();
const panel = el("panel");

// Keep two-finger movement and attacks in the game. WebKit also sends
// gesture events for pinches, independently of the pointer events below.
const stopZoom = event => {
  if (event.cancelable) event.preventDefault();
};
for (const type of ["gesturestart", "gesturechange"]) {
  document.addEventListener(type, stopZoom, { passive: false });
}
document.addEventListener("touchmove", event => {
  if (event.touches.length > 1) stopZoom(event);
}, { passive: false });

// Keep long presses in the game without cancelling the taps that activate
// buttons. The Worlds dialog still needs native selection and paste.
if (navigator.maxTouchPoints || matchMedia("(any-pointer: coarse)").matches) {
  for (const type of ["selectstart", "contextmenu"]) {
    document.addEventListener(type, event => {
      if (!panel.open) event.preventDefault();
    });
  }
}

function report(error, network = false) {
  console.error(error);
  el("hud").hidden = true;
  el("status").hidden = false;
  panel.close();
  el("status").textContent = network ? String(error) :
    "Could not render the world. Enable WebGPU or WebGL 2 and reload. " + error;
  const retry = document.createElement("button");
  retry.textContent = network ? "Rejoin world" : "Reload";
  retry.onclick = () => location.reload();
  el("status").append(retry);
  if (network) {
    const local = document.createElement("button");
    local.textContent = "Play single-player";
    local.onclick = () => location.search = "?seed=42";
    el("status").append(local);
  }
  document.exitPointerLock?.();
}

function size() {
  const scale = Math.min(devicePixelRatio, 2, 2560 / Math.max(innerWidth, innerHeight));
  canvas.width = Math.max(1, Math.round(innerWidth * scale));
  canvas.height = Math.max(1, Math.round(innerHeight * scale));
}

async function boot() {
  const query = new URLSearchParams(location.search);
  const multiplayer = query.has("multiplayer");
  const distance = el("distance");
  distance.value = query.get("distance") || (matchMedia("(pointer: coarse)").matches ? 3 : 4);
  el("radius").value = distance.value;
  // Choose the initial subscription before loading the saved terrain. The
  // WASM and binary protocol boundaries both wrap out-of-range integers.
  const visiting = query.has("x") || query.has("z");
  const raw = ["x","z"].map(axis => query.get(axis) ?? "0");
  const valid = raw.every(s => /^-?\d{1,19}$/.test(s) && BigInt.asIntN(64, BigInt(s)) === BigInt(s));
  const coords = visiting && valid ? raw.map(BigInt) : null;
  let session;
  if (multiplayer) {
    el("status").lastChild.textContent = "Joining the shared world…";
    try { session = await joinRoom(distance.valueAsNumber, coords); }
    catch (error) { return report(error.message, true); }
  }
  const input = Number(query.get("seed") ?? 42);
  const localSeed = Number.isInteger(input) && input >= 0 && input <= 4294967295 ? input : 42;
  const seed = session ? session.seed : query.get("world") === "isles" ? undefined : localSeed;
  const title = seed === undefined ? "Ember Isles" : "Sunfall Rift";
  document.title = "Voxel42 · " + title;
  el("status").lastChild.textContent = "Loading " + title + "…";
  let save = multiplayer ? null : await openSave(seed).catch(() => null);
  await init();
  size();
  const forceGL = query.get("backend") === "webgl";
  const edits = session?.edits || save?.edits || new BigInt64Array();
  const create = webgl => start(canvas, webgl, edits, seed, session?.side ?? false, distance.valueAsNumber);
  let game;
  try {
    game = await create(forceGL);
  } catch (error) {
    if (forceGL) throw error;
    // A canvas previously bound to WebGPU cannot also acquire a GL context.
    const replacement = canvas.cloneNode();
    canvas.replaceWith(replacement);
    canvas = replacement;
    game = await create(true);
  }
  document.body.dataset.backend = game.backend();
  const bar = inventory(atlas(), palette(), shape_preview, sound, game);
  // A mouse click should return Space to the game. Keep focus for keyboard users.
  el("hud").addEventListener("click", event => {
    if (event.detail > 0) event.target.closest("button")?.blur();
  }, true);
  el("status").hidden = true;
  el("hud").hidden = false;
  window.addEventListener("resize", () => {
    size();
    game.resize(canvas.width, canvas.height);
  });
  let notification;
  function notify(text) {
    clearTimeout(notification);
    el("message").textContent = text;
    notification = setTimeout(() => el("message").textContent = "", 2000);
  }
  function noSave() {
    save = null;
    notify("Local saves unavailable · Session only");
  }
  if (!save && !multiplayer) noSave();
  if (seed !== undefined && visiting && (!coords || !game.visit(...coords))) {
    notify("Location unavailable · Back at spawn");
  }
  game.enable_combat(multiplayer);
  if (save) game.restore_respawns(save.respawns);
  const combat = combatHud(game, sound, notify, record => save?.putRespawn(record).catch(noSave));
  let disconnected = false;
  function edited(value) {
    sound.play((value & 0xffff) === bar.waterId || (value === 0 && bar.water) ? "splash" : value === 0 ? "break" : "place");
    el("message").textContent = "";
  }
  const room = session?.attach(game, {
    notify, edited, hit: combat.hit, respawn: resetInput,
    harvest(id) { notify(bar.harvest(id)); },
    count(n) {
      el("population").textContent = n + " online";
      el("online").hidden = false;
    },
    disconnected() {
      disconnected = true;
      sound.setEnabled(false);
      report("Connection lost. Rejoin to load the latest saved world.", true);
    },
  });
  if (disconnected) return;
  function edit(place) {
    if (disconnected) return;
    // A monster takes priority over a block behind it. The dedicated
    // swing key never digs, even when the target moves or dies.
    if (!place && game.combat_info()[3]) return combat.attack(room, distance.valueAsNumber);
    const slot = place ? bar.active : bar.water ? -2 : -1;
    const point = game.propose(slot, 0, bar.orientation, bar.shape);
    if (!point && bar.water) return notify(place ? "Pour onto a nearby surface" : "Aim at still water or a spring");
    if (!point) return notify(slot >= 6 ? "Plant on clear, level grass or soil" : "Aim at a nearby block");
    const [x, y, z, value] = point;
    const cell = [x, y, z, Number(value)];
    if (room) return room.edit(cell, distance.valueAsNumber);
    const target = place ? null : game.target_info();
    const batch = game.apply(...cell);
    edited(cell[3]);
    if (target && bar.plantName(target[0]) && target[1] === 3) {
      notify(bar.harvest(target[0]));
    }
    save?.putBatch(batch).catch(noSave);
  }

  const performancePanel = monitor(game, distance, bar);
  const horizon = el("horizon"), occlusion = el("occlusion");
  el("horizon-control").hidden = seed === undefined;
  const antialias = el("antialias");
  const bloom = el("bloom"), shadows = el("shadows"), exposure = el("exposure");
  const reflections = el("reflections"), sunPosition = el("sun-position");
  const ambientOcclusion = el("ambient-occlusion"), leafTransmission = el("leaf-transmission");
  const fancyTextures = el("fancy-textures");
  const terrainShading = el("terrain-shading"), crystalLighting = el("crystal-lighting");
  const fixedDaylight = el("fixed-daylight"), daylightHour = el("daylight-hour");
  const showClouds = el("show-clouds");
  const showFog = el("show-fog");
  const shortGrass = el("short-grass");
  const grassAnimation = el("grass-animation"), leafAnimation = el("leaf-animation");
  const volumetrics = el("volumetrics");
  const weather = el("weather");
  const phases = { morning: 105, midday: 300, evening: 548, night: 900 };
  if (room) {
    sunPosition.disabled = true;
    sunPosition.options[0].textContent = "Server time";
    weather.disabled = true;
    weather.options[0].textContent = "Shared weather";
  } else {
    const preview = query.get("weather");
    if (preview && Array.from(weather.options).some(option => option.value === preview)) {
      weather.value = preview;
      game.preview_weather(preview);
    }
  }
  // Graphics preferences belong to the device. The world clock keeps running.
  const graphicsKey = "voxel42-lighting";
  try {
    const saved = JSON.parse(localStorage.getItem(graphicsKey));
    if ([0, 256, 512, 1024].includes(saved?.horizon)) horizon.value = saved.horizon;
    if (typeof saved?.occlusion === "boolean") occlusion.checked = saved.occlusion;
    if (typeof saved?.antialias === "boolean") antialias.checked = saved.antialias;
    if (typeof saved?.bloom === "boolean") bloom.checked = saved.bloom;
    if (typeof saved?.shadows === "boolean") shadows.checked = saved.shadows;
    if (typeof saved?.reflections === "boolean") reflections.checked = saved.reflections;
    if (typeof saved?.volumetrics === "boolean") volumetrics.checked = saved.volumetrics;
    if (typeof saved?.ambientOcclusion === "boolean") ambientOcclusion.checked = saved.ambientOcclusion;
    if (typeof saved?.leafTransmission === "boolean") leafTransmission.checked = saved.leafTransmission;
    if (typeof saved?.fancyTextures === "boolean") fancyTextures.checked = saved.fancyTextures;
    if (typeof saved?.terrainShading === "boolean") terrainShading.checked = saved.terrainShading;
    if (typeof saved?.crystalLighting === "boolean") crystalLighting.checked = saved.crystalLighting;
    if (typeof saved?.fixedDaylight === "boolean") fixedDaylight.checked = saved.fixedDaylight;
    if (Number.isFinite(saved?.daylightHour)) daylightHour.value = saved.daylightHour;
    if (typeof saved?.showClouds === "boolean") showClouds.checked = saved.showClouds;
    if (typeof saved?.showFog === "boolean") showFog.checked = saved.showFog;
    if (typeof saved?.shortGrass === "boolean") shortGrass.checked = saved.shortGrass;
    if (typeof saved?.grassAnimation === "boolean") grassAnimation.checked = saved.grassAnimation;
    if (typeof saved?.leafAnimation === "boolean") leafAnimation.checked = saved.leafAnimation;
    if (Number.isFinite(saved?.exposure)) exposure.value = saved.exposure;
  } catch { /* Storage is optional, including in the offline edition. */ }
  function applyLighting() {
    game.set_horizon(Number(horizon.value));
    game.set_occlusion(occlusion.checked);
    el("exposure-value").value = exposure.valueAsNumber.toFixed(1) + "×";
    game.set_reflections(reflections.checked);
    el("time-control").hidden = fixedDaylight.checked;
    el("daylight-control").hidden = !fixedDaylight.checked;
    el("daylight-value").value = daylightHour.value.padStart(2, "0") + ":00";
    game.set_fixed_daylight(fixedDaylight.checked ? daylightHour.valueAsNumber : 0);
    const shaded = terrainShading.checked;
    ambientOcclusion.disabled = leafTransmission.disabled = shadows.disabled = !shaded;
    volumetrics.disabled = !shaded || !shadows.checked;
    el("rays-help").hidden = !volumetrics.disabled;
    game.set_fancy_textures(fancyTextures.checked);
    game.set_terrain_lighting(ambientOcclusion.checked, leafTransmission.checked, shaded, crystalLighting.checked);
    game.set_clouds(showClouds.checked);
    game.set_fog(showFog.checked);
    game.set_short_grass(shortGrass.checked);
    game.set_vegetation_animation(grassAnimation.checked, leafAnimation.checked);
    game.set_antialias(antialias.checked);
    game.set_volumetrics(volumetrics.checked);
    game.set_effects(bloom.checked, shaded && shadows.checked, exposure.valueAsNumber);
  }
  applyLighting();
  el("lighting").oninput = event => {
    if (event.target === weather) {
      if (room) return;
      game.preview_weather(weather.value);
    } else if (event.target === sunPosition) {
      if (room) return;
      const preset = sunPosition.value;
      if (preset === "low") game.set_sun(4.94, 9.2);
      else if (Object.hasOwn(phases, preset)) game.set_time_of_day(phases[preset]);
      else game.follow_sun();
    } else {
      applyLighting();
      try {
        localStorage.setItem(graphicsKey, JSON.stringify({
          horizon: Number(horizon.value), occlusion: occlusion.checked,
          antialias: antialias.checked, bloom: bloom.checked, shadows: shadows.checked, reflections: reflections.checked,
          ambientOcclusion: ambientOcclusion.checked, leafTransmission: leafTransmission.checked,
          fancyTextures: fancyTextures.checked,
          terrainShading: terrainShading.checked, crystalLighting: crystalLighting.checked,
          fixedDaylight: fixedDaylight.checked, daylightHour: daylightHour.valueAsNumber,
          showClouds: showClouds.checked, showFog: showFog.checked,
          shortGrass: shortGrass.checked,
          grassAnimation: grassAnimation.checked, leafAnimation: leafAnimation.checked,
          volumetrics: volumetrics.checked, exposure: exposure.valueAsNumber,
        }));
      } catch { /* Keep using the session settings. */ }
    }
    // The menu pauses movement. Render the preview without advancing time.
    game.frame(0, 0, 0, false, false);
  };
  distance.oninput = () => {
    el("radius").value = distance.value;
    game.set_distance(distance.valueAsNumber);
    performancePanel.reset();
  };
  if (query.has("stats")) el("metrics").click();
  el("seed").value = seed ?? 42;
  function switchWorld(params) {
    if (forceGL) params.backend = "webgl";
    location.search = new URLSearchParams(params);
  }
  el("open-world").onsubmit = event => {
    event.preventDefault();
    switchWorld({ seed: el("seed").valueAsNumber });
  };
  el("classic").onclick = () => switchWorld({ world: "isles" });
  el("invite").hidden = !room;
  el("invite").onclick = async () => {
    try {
      await navigator.clipboard.writeText(location.href);
      el("invite").textContent = "Link copied";
    } catch { window.prompt("Copy this world link", location.href); }
  };
  el("host-guide").hidden = multiplayer;

  const keys = new Set();
  let drag, stick, horizontal = 0, vertical = 0, jump = false;
  let touchRise = false, touchDive = false;
  const locked = () => document.pointerLockElement === canvas;
  function resetInput() {
    keys.clear();
    touchRise = touchDive = false;
    jump = false;
    drag = stick = null;
    horizontal = vertical = 0;
    el("stick").firstElementChild.style.transform = "";
  }
  const sections = { options: title, guide: "Controls", choose: "Worlds", "shape-picker": "Block shapes" };
  function openMenu(section = "options") {
    if (disconnected) return;
    performancePanel.reset();
    resetInput();
    if (locked()) document.exitPointerLock();
    el("heading").textContent = sections[section];
    for (const id of Object.keys(sections)) el(id).hidden = id !== section;
    if (section === "choose" && !multiplayer && seed !== undefined) {
      biomePicker(game, (name, x, z) => {
        panel.close();
        if (!game.visit(x, z)) return notify("Location unavailable");
        const pose = game.pose();
        game.look(-pose[3], pose[4] + 0.18);
        performancePanel.reset();
        notify(name + " · X " + x + " · Z " + z);
      });
    }
    const storage = room ? "Shared world" : save ? "Local save" : "Session only";
    el("details").textContent = [game.backend(), storage, seed === undefined ? "" : "Seed " + seed].filter(Boolean).join(" · ");
    if (!panel.open) panel.showModal();
    if (section === "shape-picker") bar.showShapes();
  }
  const respawn = () => { game.respawn(); notify("Back at spawn"); };
  el("worlds").onclick = () => openMenu("choose");
  el("menu").onclick = el("back").onclick = () => openMenu();
  el("help").onclick = el("controls").onclick = () => openMenu("guide");
  el("open-shapes").onclick = el("all-shapes").onclick = () => openMenu("shape-picker");
  el("close").onclick = el("resume").onclick = el("done").onclick = () => panel.close();
  el("return").onclick = () => { panel.close(); respawn(); };
  el("sound").onclick = () => {
    const on = sound.setEnabled(el("sound").ariaPressed !== "true");
    el("sound").setAttribute("aria-pressed", on);
    if (on) sound.play("select");
  };
  el("full").hidden = !document.fullscreenEnabled;
  el("full").onclick = async () => {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await document.documentElement.requestFullscreen();
    } catch { notify("Fullscreen unavailable"); }
  };
  document.addEventListener("fullscreenchange", () => el("full").setAttribute("aria-pressed", !!document.fullscreenElement));
  document.addEventListener("pointerlockchange", () => {
    resetInput();
    el("hint").hidden = locked();
  });
  let dragOnly = !canvas.requestPointerLock;
  const fallback = () => { dragOnly = true; el("hint").querySelector("span").textContent = "Drag to look around"; };
  document.addEventListener("pointerlockerror", fallback);
  if (!canvas.requestPointerLock) fallback();
  window.addEventListener("blur", resetInput);
  window.addEventListener("keydown", event => {
    const key = event.code;
    if (disconnected || event.ctrlKey || event.metaKey || event.altKey) return;
    if (key === "F3") {
      event.preventDefault();
      if (!event.repeat) el("metrics").click();
    }
    if (panel.open) return;
    if (key === "Space" && event.target instanceof HTMLButtonElement && event.target.matches(":focus-visible")) return;
    if (key === "Space" || key.startsWith("Arrow")) event.preventDefault();
    if (event.repeat) return;
    keys.add(key);
    bar.selectKey(event);
    if (key === "KeyQ" || key === "KeyE") edit(key === "KeyE");
    if (key === "KeyX") combat.attack(room, distance.valueAsNumber);
    if (key === "KeyB") bar.changeShape();
    if (key === "KeyV") bar.changeRise();
    if (key === "KeyG") bar.face();
    if (key === "KeyT") bar.roll();
    if (key === "KeyR") respawn();
    if (key === "KeyP" && !el("open-shapes").hidden) openMenu("shape-picker");
    if (key === "KeyH" || key === "KeyM") openMenu(key === "KeyH" ? "guide" : "options");
    if (key === "KeyF" && !el("full").hidden) el("full").click();
    if (key === "Space") jump = true;
  });
  window.addEventListener("keyup", event => keys.delete(event.code));
  window.addEventListener("wheel", event => {
    if (event.ctrlKey) {
      // Trackpad pinches can arrive as Ctrl + wheel on a tablet.
      if (navigator.maxTouchPoints) stopZoom(event);
      return;
    }
    if (panel.open) return;
    event.preventDefault();
    bar.select(bar.active + Math.sign(event.deltaY));
  }, {passive: false});

  const look = (x,y) => {
    const scale = el("sensitivity").valueAsNumber * 0.003;
    game.look(x * scale, y * scale);
  };
  const tapSlop = 10;
  // Measure the hit area in CSS pixels, independent of the canvas resolution.
  function centerTouch(event) {
    if (event.pointerType !== "touch") return false;
    const box = canvas.getBoundingClientRect();
    return Math.hypot(event.clientX - box.left - box.width / 2,
      event.clientY - box.top - box.height / 2) <= 56;
  }
  canvas.oncontextmenu = event => event.preventDefault();
  // The canvas uses pointer events exclusively. Suppress the browser's
  // double-tap action here without cancelling taps on buttons or fields.
  canvas.addEventListener("touchend", stopZoom, { passive: false });
  canvas.onpointerdown = event => {
    if (panel.open || disconnected) return;
    if (event.pointerType !== "touch" && (locked() || event.button === 2)) {
      if (event.button === 0 || event.button === 2) edit(event.button === 2);
    } else if (!drag) {
      canvas.setPointerCapture(event.pointerId);
      drag = {
        id: event.pointerId, x: event.clientX, y: event.clientY, moved: false,
        holdAt: centerTouch(event) ? performance.now() + 300 : null,
        held: false,
      };
    }
  };
  document.addEventListener("mousemove", e => {
    if (locked()) look(e.movementX, e.movementY);
  });
  canvas.onpointermove = event => {
    if (drag?.id !== event.pointerId || locked()) return;
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
    // Let a resting finger drift a little. Once a swipe starts, releasing
    // it must never strike, even if it ends right back on the crosshair.
    if (!drag.moved && Math.hypot(dx,dy) < (drag.holdAt === null ? 3 : tapSlop)) return;
    drag.moved = true;
    look(dx, dy);
    drag.x = event.clientX;
    drag.y = event.clientY;
  };
  canvas.onpointerup = event => {
    if (event.pointerId !== drag?.id) return;
    const press = drag;
    drag = null;
    if (press.moved || panel.open || disconnected) return;
    if (press.holdAt !== null && !press.held &&
        Math.hypot(event.clientX - press.x, event.clientY - press.y) < tapSlop) {
      // Use the dedicated strike path so a miss can never mine a block.
      combat.attack(room, distance.valueAsNumber);
    } else if (event.pointerType === "mouse") {
      if (!dragOnly) canvas.requestPointerLock()?.catch(fallback);
      else edit(false);
    }
  };
  canvas.onpointercancel = canvas.onlostpointercapture = event => {
    if (event.pointerId === drag?.id) drag = null;
  };
  el("jump").onpointerdown = event => {
    event.currentTarget.setPointerCapture(event.pointerId);
    touchRise = jump = true;
  };
  el("jump").onlostpointercapture = () => touchRise = false;
  el("dive").onpointerdown = event => {
    event.currentTarget.setPointerCapture(event.pointerId);
    touchDive = true;
  };
  el("dive").onlostpointercapture = () => touchDive = false;
  el("mine").onclick = () => edit(false);
  el("build").onclick = () => edit(true);
  const joystick = el("stick");
  joystick.onpointerdown = e => {
    stick = e.pointerId;
    joystick.setPointerCapture(stick);
    joystick.onpointermove(e);
  };
  joystick.onpointermove = e => {
    if (stick !== e.pointerId) return;
    const rect = joystick.getBoundingClientRect();
    const x = e.clientX - rect.x - rect.width / 2, y = e.clientY - rect.y - rect.height / 2;
    const distance = Math.max(32, Math.hypot(x,y));
    horizontal = x / distance;
    vertical = -y / distance;
    joystick.firstElementChild.style.transform = 'translate(' + 28 * horizontal + 'px,' + -28 * vertical + 'px)';
  };
  joystick.onlostpointercapture = () => {
    horizontal = vertical = 0;
    stick = null;
    joystick.firstElementChild.style.transform = "";
  };

  let last = performance.now(), lastStep = 0, grounded = false;
  let growthClock = last, plant = 0, wet = 0, waterTool = false, aiming = false;
  const axis = (plus, minus) => Number(keys.has(plus)) - Number(keys.has(minus));
  function frame(now) {
    if (disconnected) return;
    const elapsed = Math.max(0, (now - last) / 1000);
    const dt = Math.min(elapsed, 0.1);
    last = now;
    room?.move(now, distance.valueAsNumber);
    if (!room && now - growthClock >= 1000) {
      const elapsed = Math.floor((now - growthClock) / 1000);
      growthClock += elapsed * 1000;
      const changes = game.grow(elapsed);
      if (changes.length) save?.putBatch(changes).catch(noSave);
    }
    if (!panel.open) {
      const forward = axis("KeyW","KeyS") + vertical;
      const strafe = axis("KeyD","KeyA") + horizontal;
      const sprint = keys.has("ShiftLeft") || keys.has("ShiftRight");
      game.look(axis("ArrowRight","ArrowLeft") * dt * 2.2, axis("ArrowDown","ArrowUp") * dt * 1.8);
      if (jump && grounded && !wet) sound.play("jump");
      game.swim(touchRise || keys.has("Space"), touchDive || keys.has("KeyC"));
      grounded = game.frame(elapsed, forward, strafe, jump, sprint);
      jump = false;
      const holding = drag && !drag.moved && drag.holdAt !== null && now >= drag.holdAt;
      if (holding) drag.held = true;
      if (keys.has("KeyX") || holding) combat.attack(room, distance.valueAsNumber);
      const level = game.water_level();
      if (wet !== level) {
        if (!wet || !level) sound.play("splash");
        wet = level;
        el("dive").hidden = !wet;
        el("jump").setAttribute("aria-label", wet ? "Swim up" : "Jump");
      }
      if (!wet && grounded && (forward || strafe) && now - lastStep > (sprint ? 230 : 350)) {
        sound.play("step");
        lastStep = now;
      }
      const target = game.target_plant();
      const enemy = combat.update(resetInput);
      if (plant !== target || waterTool !== bar.water || aiming !== enemy) {
        aiming = enemy;
        waterTool = bar.water;
        plant = target;
        bar.target(plant & 0xffff, (plant >>> 16) & 31, aiming);
      }
      performancePanel.update(now);
      heading(game.heading());
    }
    requestAnimationFrame(tick);
  }
  function tick(now) {
    try { frame(now); } catch (error) { report(error); }
  }
  requestAnimationFrame(tick);
}

boot().catch(report);
