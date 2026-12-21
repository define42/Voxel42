// Combat effects only follow confirmed results. The swing itself starts
// immediately, even while the next room snapshot is in flight.
const names = ["Mireling", "Cinderhorn", "Riftwing"];
const sizes = ["", "Small ", "Large ", "Giant "];
const el = id => document.getElementById(id);

export function combatHud(game, sound, notify, saveRespawn) {
  const meter = el("hearts");
  const hearts = meter.children;
  while (hearts.length < 10) meter.append(hearts[0].cloneNode(true));
  const enemy = el("enemy"), life = enemy.querySelector(".life");
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const touch = matchMedia("(pointer: coarse)");
  let health = 10, kills = 0, deaths = 0, lastHit;
  let previous = 0, previousHp = 0, previousSize = 0, inReach = false;
  let revivalTimer, nextSwing = 0, reverse = false;

  function hit(kind) {
    lastHit = kind;
    sound.play("hit");
    el("hit").animate([{opacity: 1}, {opacity: 0}], {duration: 190});
  }

  return {
    hit,
    attack(room, radius) {
      const now = performance.now();
      if (now < nextSwing) return;
      nextSwing = now + game.swing_ms();
      sound.play("swing");
      if (!reduced.matches) {
        const side = reverse ? -1 : 1;
        reverse = !reverse;
        el("slash").animate([
          { transform: "scaleX(" + side + ") rotate(-24deg) scale(.6)", opacity: 0 },
          { transform: "scaleX(" + side + ")", opacity: 1, offset: .36 },
          { transform: "scaleX(" + side + ") rotate(16deg) scale(1.12)", opacity: 0 },
        ], {duration: 240, easing: "ease-out"});
      }
      if (room) return room.attack(radius);
      const kind = game.strike();
      if (kind !== undefined) {
        hit(kind);
        const record = game.take_respawn();
        if (record) saveRespawn(record);
      }
    },
    update(resetInput) {
      const [hp, count, falls, species, lifeLeft, maximum, near, size] = game.combat_info();
      if (hp !== health || falls !== deaths) {
        meter.setAttribute("aria-valuenow", hp);
        for (let i = 0; i < hearts.length; i++) hearts[i].classList.toggle("empty", i >= hp);
        if (falls !== deaths) {
          resetInput();
          sound.play("respawn");
          el("revival").hidden = false;
          clearTimeout(revivalTimer);
          revivalTimer = setTimeout(() => el("revival").hidden = true, 2200);
          deaths = falls;
        } else if (hp < health) {
          sound.play("hurt");
          el("hurt").animate([{opacity: .94}, {opacity: 0}], {duration: 410});
          if (!reduced.matches) meter.animate([{transform: "scale(1.12)"}, {transform: "none"}], 210);
        }
        health = hp;
      }
      sound.listen(game, count > kills ? lastHit : undefined);
      if (count !== kills) {
        kills = count;
        el("kills").textContent = count;
        notify((names[lastHit] || "Monster") + " defeated");
      }
      if (species !== previous || lifeLeft !== previousHp || size !== previousSize || near !== inReach) {
        enemy.hidden = !species;
        el("crosshair").classList.toggle("hostile", !!near);
        if (species) {
          enemy.querySelector("strong").textContent = sizes[size] + names[species - 1];
          enemy.querySelector("span").textContent = lifeLeft + " / " + maximum;
          if (life.childElementCount !== maximum) {
            life.replaceChildren(...Array.from({length: maximum}, () => document.createElement("i")));
          }
          for (let i = 0; i < maximum; i++) life.children[i].classList.toggle("lit", i < lifeLeft);
          enemy.querySelector("small").textContent = near
            ? (touch.matches ? "Tap or hold the crosshair" : "Q  Strike   ·   Hold X")
            : "Move closer";
        }
        previous = species;
        previousHp = lifeLeft;
        previousSize = size;
        inReach = near;
      }
      return !!species;
    },
  };
}
