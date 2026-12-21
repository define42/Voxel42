// Exercise the real Web Audio graph without speakers, a server or a running game.
// The audition plays Mireling, Cinderhorn, then Riftwing, six seconds each.
import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { chromium } from "playwright";

const rate = 22050;
const code = await readFile(new URL("../web/voices.js", import.meta.url), "base64");
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const result = await page.evaluate(async ({ code, rate }) => {
    const { MonsterVoices } = await import("data:text/javascript;base64," + code);
    const ctx = new OfflineAudioContext(2, 18 * rate, rate);
    const mixer = new MonsterVoices(ctx, ctx.destination);
    const events = [], steps = [];
    let rows = [], polls = 0;
    const game = { hear_monsters() { polls++; return Float32Array.from(rows); } };
    const at = (seconds, callback) => steps.push(ctx.suspend(seconds).then(() => {
      callback();
      return ctx.resume();
    }));
    const play = mixer.play.bind(mixer);
    mixer.play = (actor, call) => {
      events.push(actor.kind + " " + call);
      play(actor, call);
    };
    for (let kind = 0; kind < 3; kind++) {
      const start = kind * 6;
      const read = (d, pan, attack = 0, hurt = 0) => {
        rows = [kind + 1, kind, d, pan, attack, hurt];
        mixer.update(game);
        mixer.update(game); // no duplicate poll in the same frame
      };
      at(start + .1, () => read(15, -.8));
      at(start + .4, () => read(4, -.8)); // crosses into pursuit range
      at(start + 1, () => read(4, .8));
      at(start + 2.25, () => read(2, .4, .3));
      at(start + 2.6, () => read(2, .1, 1)); // same attack
      at(start + 3.28, () => read(2, -.25, 0, 1));
      at(start + 3.75, () => {
        mixer.defeat(kind);
        read(2, 0, 1); // a simultaneous attack must not mask a death
      });
      at(start + 4, () => { rows = []; mixer.update(game); });
    }
    const [audio] = await Promise.all([ctx.startRendering(), ...steps]);
    let peak = 0;
    const pcm = new Int16Array(audio.length * 2);
    for (let ch = 0; ch < 2; ch++) {
      audio.getChannelData(ch).forEach((value, i) => {
        peak = Math.max(peak, Math.abs(value));
        pcm[i * 2 + ch] = Math.round(value * 32767);
      });
    }
    return { peak, events, polls, pcm: new Uint8Array(pcm.buffer).toBase64() };
  }, { code, rate });
  assert.equal(result.polls, 24);
  assert.deepEqual(result.events, [0, 1, 2].flatMap(k =>
    ["growl", "attack", "pain", "death"].map(name => k + " " + name)));
  assert.ok(result.peak > .1 && result.peak < 1, "Invalid mix peak " + result.peak);
  const pcm = Buffer.from(result.pcm, "base64");
  function energy(start, ch) {
    let sum = 0;
    for (let i = Math.floor(start * rate); i < (start + .21) * rate; i++) {
      sum += pcm.readInt16LE(i * 4 + ch * 2) ** 2;
    }
    return sum;
  }
  for (const t of [0, 6, 12]) {
    assert.ok(energy(t + .57, 0) > energy(t + .57, 1) * 2, "Left pan");
    assert.ok(energy(t + 1.14, 1) > energy(t + 1.14, 0) * 2, "Right pan");
    for (const cue of [2.28, 3.31, 3.8]) assert.ok(energy(t + cue, 0) > 1e6);
  }
  const wav = Buffer.alloc(44);
  wav.write("RIFF");
  wav.writeUInt32LE(pcm.length + 36, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20); // PCM
  wav.writeUInt16LE(2, 22); // stereo
  wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate * 4, 28);
  wav.writeUInt16LE(4, 32);
  wav.writeUInt16LE(16, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(pcm.length, 40);
  await mkdir("dist/dread", { recursive: true });
  await writeFile("dist/dread/voices.wav", Buffer.concat([wav, pcm]));
  console.log("Passed twelve creature calls and positional playback. Listen in dist/dread/voices.wav");
} finally {
  await browser.close();
}
