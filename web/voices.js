// A call is a pair of irregular vocal folds and breath passing through three
// resonant cavities. Make each mono sample once, then vary playback speed,
// position and distance in Web Audio. No sample files or network requests.
const rate = 22050;
const tau = Math.PI * 2;
const throats = [
  // Pitch, three formants in Hz, breath, and durations for each gesture.
  { hz: 78, peaks: [224, 630, 1610], air: .33, growl: 1.52, attack: .63, pain: .36, death: 1.72 },
  { hz: 47, peaks: [132, 375, 1050], air: .74, growl: 1.93, attack: 1.05, pain: .44, death: 2.24 },
  { hz: 457, peaks: [750, 1450, 3320], air: .42, growl: 1.26, attack: .74, pain: .32, death: 1.63 },
];

function resonator(damping) {
  let low = 0, band = 0;
  return (input, frequency) => {
    const f = tau * frequency / rate;
    low += f * band;
    band += f * (input - low - damping * band);
    return band * damping;
  };
}

function synth(ctx, kind, call) {
  const { hz, peaks, air, [call]: length } = throats[kind];
  const growl = call === "growl", pain = call === "pain", death = call === "death";
  const sample = ctx.createBuffer(1, Math.ceil(rate * (length + .32)), rate);
  const data = sample.getChannelData(0);
  const chest = resonator(.56), throat = resonator(.32), mouth = resonator(.23);
  let fold = 0, torn = 0, jitter = 1, crack = 0, gain = 0;
  const noise = () => Math.random() * 2 - 1;
  // Update muscular gestures at ~690 Hz and interpolate their amplitude.
  // This keeps synthesis cheap enough to run when the sound first plays.
  const end = Math.ceil(rate * length / 32) * 32;
  for (let frame = 0; frame < end; frame += 32) {
    const t = (frame + 32) / rate, x = (frame + 32) / end;
    // A low warning swells over several breaths. A strike has a sharp
    // onset, while the voice fractures and loses pitch as the lungs empty.
    const rise = Math.min(1, t / (growl ? .29 : .014));
    const fall = Math.min(1, (1 - x) / (death ? .55 : .32));
    const jaw = Math.sin(Math.PI * Math.min(1, x * (growl ? 1 : 1.32)));
    let tone = growl ? .72 + .26 * jaw : pain ? 1.83 - x : death ? 1.44 - 1.08 * x : 1 + .67 * jaw;
    let pressure = rise * fall;
    if (kind === 0) {
      // Wet, irregular throat pulses and a second gulp.
      const gulp = Math.sin(tau * (13 * t + .53 * Math.sin(17 * t)));
      pressure *= (.68 + .32 * gulp) * (.8 + .2 * Math.cos(13 * x));
      tone *= 1 + .17 * gulp;
    } else if (kind === 1) {
      // A heavy snort that opens into a sustained, gravelly bellow.
      pressure *= .83 + .17 * Math.cos(26 * x) + .09 * Math.sin(79 * t);
      tone *= 1 + .12 * Math.sin(15 * t);
    } else {
      // Break register between the two shrieks, with a rapid wing flutter.
      const beat = Math.sin(47 * t + 3 * Math.sin(13 * t));
      pressure *= (.77 + .23 * beat) * (.68 + .32 * Math.sin(14 * x));
      tone *= (.92 + .28 * Math.sin(14 * x) + .1 * beat) * (x < .36 ? 1.13 : .85);
    }
    if (death) pressure *= 1 - x * (.45 + .44 * Math.sin(72 * t));

    const pitch = hz * tone / rate;
    const sub = pitch * (.54 + .08 * Math.sin(33 * t));
    const open = .84 + .3 * jaw + .018 * noise() + .12 * (tone - 1);
    const step = (pressure - gain) / 32;
    for (let i = frame; i < frame + 32; i++) {
      fold += pitch * jitter;
      if (fold >= 1) {
        fold -= 1;
        jitter = 1 + noise() * (kind === 2 ? .05 : .22);
      }
      torn += sub;
      if (torn >= 1) torn -= 1;
      const fry = Math.exp(-10 * fold) + .67 * Math.exp(-7 * torn);
      const breath = noise();
      if (Math.random() < .003) crack = 1;
      crack *= .982;
      const rasp = fry * (1 + breath * .68) + breath * (air * .5 + crack * .53);
      const bass = chest(rasp, peaks[0] * open);
      const snarl = throat(rasp, peaks[1] * open);
      const hiss = mouth(rasp, peaks[2] * open);
      gain += step;
      data[i] = gain * Math.tanh(5 * bass + 4 * snarl + 1.7 * hiss);
    }
  }
  // Uneven early reflections soften the close, dry vocal sound.
  for (let i = 991; i < data.length; i++) {
    data[i] += .19 * data[i - 991] - .13 * (data[i - 1573] || 0) + .09 * (data[i - 2431] || 0);
  }
  return sample;
}

export class MonsterVoices {
  constructor(ctx, output) {
    this.ctx = ctx;
    this.output = output;
    this.samples = new Map();
    this.playing = new Map();
    this.nearby = new Map();
    this.nextPoll = this.nextCombat = this.nextWarning = 0;
    this.nextGrowl = ctx.currentTime + .32;
  }

  stop(id) {
    const voice = this.playing.get(id);
    if (!voice) return;
    const now = this.ctx.currentTime;
    voice.gain.setTargetAtTime(0, now, .009);
    voice.source.stop(now + .05);
    this.playing.delete(id);
  }

  clear() {
    for (const id of this.playing.keys()) this.stop(id);
    this.nearby.clear();
  }

  position(voice, { distance, pan }) {
    const now = this.ctx.currentTime;
    const strength = Math.min(1, Math.max(0, (18 - distance) / 16)) ** 2;
    voice.gain.setTargetAtTime(voice.volume * strength, now, .025);
    voice.pan.setTargetAtTime(pan * .84, now, .035);
    voice.cutoff.setTargetAtTime(1300 + strength * 7600, now, .05);
  }

  play(monster, call) {
    const { ctx } = this;
    const { id, kind } = monster;
    this.stop(id);
    if (this.playing.size >= 3) this.stop(this.playing.keys().next().value);
    const key = kind + call;
    if (!this.samples.has(key)) this.samples.set(key, synth(ctx, kind, call));
    const source = ctx.createBufferSource(), filter = ctx.createBiquadFilter();
    const panner = ctx.createStereoPanner(), gain = ctx.createGain();
    source.buffer = this.samples.get(key);
    source.playbackRate.value = .84 + Math.random() * .31;
    source.connect(filter).connect(panner).connect(gain).connect(this.output);
    gain.gain.value = 0;
    const volume = { growl: .33, attack: .52, pain: .45, death: .61 }[call] * [1.12, .87, .92][kind];
    const voice = { source, volume, gain: gain.gain, pan: panner.pan, cutoff: filter.frequency };
    this.playing.set(id, voice);
    this.position(voice, monster);
    source.onended = () => {
      if (this.playing.get(id) === voice) this.playing.delete(id);
    };
    source.start();
    this.nextGrowl = ctx.currentTime + 4.5 + Math.random() * 5;
    this.nextWarning = ctx.currentTime + 2;
    if (call !== "growl") this.nextCombat = ctx.currentTime + (call === "death" ? .33 : .19);
  }

  // A vanishing ID can also mean the player moved away or changed worlds.
  // Only award a death cry when the local player's kill count increases.
  defeat(kind) {
    const victim = [...this.nearby.values()].find(m => m.kind === kind && m.distance < 5);
    if (victim) this.stop(victim.id);
    this.play({ id: -1, kind, distance: 2, pan: victim?.pan ?? 0 }, "death");
  }

  update(game) {
    const now = this.ctx.currentTime;
    if (now < this.nextPoll) return;
    this.nextPoll = now + .075;
    const rows = game.hear_monsters();
    const live = new Map();
    let action, actor, approaching;
    // The game returns at most eight living creatures, closest first.
    for (let i = 0; i < rows.length; i += 6) {
      const [id, kind, distance, pan, attack, hurt] = rows.subarray(i, i + 6);
      const monster = { id, kind, distance, pan, attack, hurt };
      live.set(id, monster);
      const previous = this.nearby.get(id);
      const voice = this.playing.get(id);
      if (voice) this.position(voice, monster);
      if (!actor) {
        if (hurt && !previous?.hurt) action = "pain";
        else if (attack && !previous?.attack) action = "attack";
        if (action) actor = monster;
      }
      const reach = 5 + kind;
      if (previous?.distance > reach && distance <= reach) approaching ??= monster;
    }
    for (const id of this.nearby.keys()) {
      if (!live.has(id)) this.stop(id);
    }
    this.nearby = live;
    if (actor && now >= this.nextCombat) {
      this.play(actor, action);
    } else if (approaching && now >= this.nextWarning) {
      this.play(approaching, "growl");
    } else if (now >= this.nextGrowl && live.size) {
      const close = [...live.values()].filter(m => m.distance < 14);
      if (close.length) this.play(close[Math.floor(Math.random() * close.length)], "growl");
    }
  }
}
