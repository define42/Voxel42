import { MonsterVoices } from "./voices.js";

// Voices are [wave, start Hz, end Hz, peak gain, duration, optional delay].
// For noise, the pitches control the center of a moving band-pass filter.
const effects = {
  swing: [["noise", 640, 4500, 0.1, 0.13], ["noise", 2800, 320, 0.09, 0.16, 0.07]],
  hit: [["noise", 2800, 210, 0.37, 0.12], ["triangle", 176, 38, 0.23, 0.18],
    ["noise", 1700, 400, 0.23, 0.14, 0.036], ["noise", 4100, 630, 0.18, 0.07, 0.073]],
  hurt: [["triangle", 143, 42, 0.23, 0.22], ["noise", 500, 140, 0.22, 0.2]],
  respawn: [["sine", 196, 294, 0.1, 0.3], ["sine", 392, 588, 0.08, 0.55, 0.18]],
  place: [
    ["triangle", 240, 76, 0.17, 0.11],
    ["noise", 1500, 340, 0.22, 0.07],
  ],
  break: [
    ["noise", 2600, 530, 0.28, 0.13],
    ["noise", 1050, 280, 0.21, 0.16, 0.045],
    ["triangle", 120, 55, 0.08, 0.12],
  ],
  splash: [
    ["noise", 420, 2200, 0.21, 0.17],
    ["noise", 1600, 240, 0.16, 0.32, 0.08],
    ["sine", 290, 520, 0.036, 0.10, 0.055],
    ["sine", 440, 700, 0.025, 0.09, 0.16],
  ],
  jump: [["noise", 380, 1250, 0.17, 0.22]],
  step: [
    ["noise", 800, 230, 0.16, 0.12],
    ["sine", 120, 65, 0.05, 0.09],
  ],
  select: [["sine", 740, 980, 0.055, 0.07]],
};

export class Sound {
  constructor() {
    this.ctx = null;
    this.visibility = () => {
      clearTimeout(this.timer);
      const ctx = this.ctx;
      if (document.hidden) {
        this.monsters.clear();
        ctx.suspend();
      } else {
        ctx.resume().catch(() => {
          if (this.ctx === ctx) this.setEnabled(false);
        });
        this.scheduleAmbience();
      }
    };
  }

  setEnabled(on) {
    if (on && !this.ctx && window.AudioContext) {
      this.ctx = new AudioContext();
      // Leave headroom for several attackers, melee effects and the wind.
      this.output = this.ctx.createDynamicsCompressor();
      this.output.threshold.value = -9;
      this.output.knee.value = 4;
      this.output.ratio.value = 12;
      this.output.release.value = .15;
      this.output.connect(this.ctx.destination);
      this.monsters = new MonsterVoices(this.ctx, this.output);
      this.startWind();
      document.addEventListener("visibilitychange", this.visibility);
      this.visibility();
    } else if (!on && this.ctx) {
      clearTimeout(this.timer);
      document.removeEventListener("visibilitychange", this.visibility);
      this.monsters.clear();
      this.ctx.close();
      this.ctx = this.noise = this.output = this.monsters = null;
    }
    return !!this.ctx;
  }

  startWind() {
    const ctx = this.ctx;
    this.noise = ctx.createBuffer(1, ctx.sampleRate * 3, ctx.sampleRate);
    const data = this.noise.getChannelData(0);
    for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;

    const wind = ctx.createBufferSource();
    wind.buffer = this.noise;
    wind.loop = true;
    const lowpass = ctx.createBiquadFilter();
    lowpass.frequency.value = 350;
    const level = ctx.createGain();
    level.gain.value = 0.09;
    wind.connect(lowpass).connect(level).connect(this.output);

    const breeze = ctx.createOscillator();
    breeze.frequency.value = 0.071;
    const depth = ctx.createGain();
    depth.gain.value = 160;
    breeze.connect(depth).connect(lowpass.frequency);
    breeze.start();
    wind.start();
  }

  scheduleAmbience() {
    this.timer = setTimeout(() => {
      if (!this.ctx || document.hidden) return;
      this.scheduleAmbience();
      if (this.monsters.nearby.size) return;
      const pitch = [587, 659, 740, 880, 988][Math.floor(Math.random() * 5)];
      if (Math.random() < 0.5) {
        this.voice("sine", pitch, pitch, 0.022, 2.4);
        this.voice("sine", pitch * 2, pitch * 2, 0.009, 1.4, 0.22);
      } else {
        this.voice("sine", pitch * 2, pitch * 2.7, 0.017, 0.14);
        this.voice("sine", pitch * 2.8, pitch * 2.1, 0.013, 0.18, 0.16);
      }
    }, 5500 + Math.random() * 9500);
  }

  listen(game, defeated) {
    if (!this.ctx || document.hidden) return;
    if (defeated !== undefined) this.monsters.defeat(defeated);
    this.monsters.update(game);
  }

  play(event) {
    if (!this.ctx || document.hidden) return;
    for (const spec of effects[event] ?? []) this.voice(...spec);
  }

  voice(wave, from, to, peak, duration, delay = 0) {
    const ctx = this.ctx;
    const start = ctx.currentTime + delay;
    const noisy = wave === "noise";
    const source = noisy ? ctx.createBufferSource() : ctx.createOscillator();
    const node = noisy ? source.connect(ctx.createBiquadFilter()) : source;
    if (noisy) source.buffer = this.noise;
    node.type = noisy ? "bandpass" : wave;
    node.frequency.setValueAtTime(from, start);
    node.frequency.exponentialRampToValueAtTime(to, start + duration);
    const level = ctx.createGain();
    level.gain.setValueAtTime(0, start);
    level.gain.linearRampToValueAtTime(peak, start + Math.min(0.03, duration * 0.06));
    level.gain.exponentialRampToValueAtTime(0.00001, start + duration);
    node.connect(level).connect(this.output);
    if (noisy) source.start(start, Math.random() * 2);
    else source.start(start);
    source.stop(start + duration);
  }
}
