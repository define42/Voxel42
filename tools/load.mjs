// Node.js 22 on Linux. Only runs against a disposable server on loopback.
// Run "make server" and then "node tools/load.mjs --players 64 --seconds 10".
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { decodeFrame, encodeEdit, encodeHello, encodeMove } from "../web/wire.js";

const { values } = parseArgs({ options: {
  players: { type: "string", default: "64" },
  seconds: { type: "string", default: "10" },
} });
const players = Number(values.players), seconds = Number(values.seconds);
assert(Number.isInteger(players) && players >= 2 && players <= 65535, "Expected 2–65535 players");
assert(Number.isSafeInteger(seconds) && seconds >= 1, "Expected a positive whole number of seconds");
const ticks = Number(execFileSync("getconf", ["CLK_TCK"]));
const radius = 4, hz = 12;

// Each site on seed 42 has a clear line of sight two blocks north, past any
// wild plants. A group moves within the standing cell while its first player builds.
// The sites in the crowd fit inside one view. Other sites are ~256 blocks apart.
const crowd = [
  [0,-6,4], [-2,-6,4], [2,-6,4], [-5,6,-1], [-2,6,0], [0,6,0], [2,6,0], [4,-6,5],
  [-2,6,9], [-1,6,9], [1,6,9], [2,6,9], [4,6,-1], [5,6,9], [5,6,-2], [6,-6,5],
  [-8,6,9], [-9,6,-5], [-6,6,-4], [-5,6,12], [-5,6,-4], [-2,6,-4], [1,6,-4], [-11,6,9],
  [-4,6,13], [0,6,13], [2,6,12], [4,6,13], [6,6,13], [8,6,13], [-10,6,-6], [-10,-6,4],
];
const dispersed = [
  [1024,20,1026], [1278,7,1023], [1533,24,1024], [1791,17,1024],
  [2044,4,1028], [2302,6,1025], [2555,7,1020], [2814,12,1025],
  [3072,7,1025], [3331,11,1025], [3582,4,1025], [3839,14,1024],
  [4095,17,1025], [4346,5,1031], [4603,28,1016], [4865,9,1027],
  [5118,9,1027], [5382,12,1018], [5635,4,1023], [5886,5,1025],
  [6142,13,1024], [6397,2,1025], [6651,6,1020], [6911,15,1024],
  [7167,1,1024], [7424,22,1024], [7677,7,1020], [7940,8,1024],
  [8191,7,1024], [8449,7,1022], [8701,15,1023], [8961,7,1025],
];
const groups = Math.min(crowd.length, Math.max(2, Math.ceil(players / 8)));
const clients = [];
let failure, metrics;

async function until(check, label) {
  const deadline = performance.now() + 10000;
  while (!check()) {
    if (failure) throw failure;
    if (performance.now() > deadline) throw new Error("Timed out waiting for " + label);
    await sleep(10);
  }
  if (failure) throw failure;
}

function receive(client, data) {
  const frame = decodeFrame(data);
  if (frame.type === "welcome") {
    assert.equal(frame.seed, 42);
    client.id = frame.id;
  }
  client.count = frame.count;
  if (metrics) {
    metrics.bytes += data.byteLength;
    metrics.frames++;
  }
  for (const record of frame.records) {
    const { type, id } = record;
    if (type === "error") throw new Error("Server rejected request: " + record.message);
    if (type === "leave") client.visible.delete(id);
    if (type === "player" || type === "delta") {
      if (type === "delta") assert(client.visible.has(id), "Missing initial position");
      client.visible.set(id, record.yaw);
      if (metrics) {
        assert(client.expected.has(id), "Out-of-view movement");
        metrics.poses++;
        if (type === "delta") metrics.deltas++;
      }
    }
    if (type === "edit") {
      const source = client.edits.get(id);
      assert(source, "Out-of-view edit");
      const n = source.count++;
      const [x,y,z] = source.block;
      assert.deepEqual(record.cell, [x, y, z-2n, n % 2 ? 0 : 3], "Missing or out-of-order edit");
      if (client.id === id) metrics.acks.push(performance.now() - client.sent[n]);
    }
  }
}

function join(index) {
  const socket = new WebSocket(url);
  socket.binaryType = "arraybuffer";
  const group = index % groups;
  const [x,,z] = dispersed[group];
  const client = { index, group, socket, visible: new Map() };
  socket.onopen = () => socket.send(encodeHello(radius, [BigInt(x), BigInt(z)]));
  socket.onmessage = event => {
    try { receive(client, event.data); }
    catch (error) { failure ??= error; }
  };
  socket.onerror = event => { failure ??= event.error || new Error("WebSocket failed"); };
  socket.onclose = () => { failure ??= new Error("Unexpected disconnect of client " + index); };
  clients.push(client);
}

async function disconnect({ socket }) {
  socket.onclose = null;
  if (socket.readyState !== WebSocket.OPEN) return;
  const closed = once(socket, "close", {signal: AbortSignal.timeout(5000)});
  socket.close();
  await closed;
}

async function capacity() {
  for (let i = 0; i < players; i++) join(i);
  const full = () => clients.every(c => c.id && c.count === players);
  await until(full, "all players");
  const extra = new WebSocket(url);
  await until(() => extra.readyState !== WebSocket.CONNECTING, "capacity check");
  assert.equal(extra.readyState, WebSocket.CLOSED, "Expected server to refuse an extra player");
  await disconnect(clients.pop());
  await until(() => clients.every(c => c.count === players - 1), "released slot");
  join(players - 1);
  await until(full, "slot reuse");
  assert.equal(new Set(clients.map(c => c.id)).size, players);
  console.log(players, "players connected, excess connection refused, slot reused.");
}

function stats() {
  const stat = readFileSync("/proc/" + server.pid + "/stat", "utf8").split(" ");
  const status = readFileSync("/proc/" + server.pid + "/status", "utf8");
  return {
    cpu: (Number(stat[13]) + Number(stat[14])) / ticks,
    rss: Number(status.match(/VmRSS:\s+(\d+)/)[1]) / 1024,
    time: performance.now(),
  };
}

function step(client, frame) {
  const { index, socket, block } = client;
  const angle = frame * 0.21 + index;
  const dx = 0.17 * Math.sin(angle), dz = 0.17 * Math.cos(angle);
  const pose = { block, feet: [0.5+dx, 0, 0.5+dz], yaw: Math.atan2(-dx, 2+dz) };
  socket.send(encodeMove(pose, radius));
  if (index >= groups || frame % hz !== Math.floor(index * hz / groups)) return;
  const value = client.sent.length % 2 ? 0 : 3;
  pose.pitch = -Math.atan2(1.62, Math.hypot(dx, 2+dz));
  client.sent.push(performance.now());
  socket.send(encodeEdit(pose, radius, [block[0], block[1], block[2] - 2n], value));
}

// A marker facing distinguishes fresh visibility data from previous poses.
// Only the latest pose needs to arrive. Every edit must arrive in order.
async function settle(yaw) {
  for (const { socket, block } of clients) {
    socket.send(encodeMove({ block, feet: [0.5, 0, 0.5], yaw }, radius));
  }
  await until(() => clients.every(c => c.visible.size === c.expected.size &&
    [...c.expected].every(id => c.visible.get(id) === yaw)), "visible avatars");
}

async function measure(name, sites) {
  for (const c of clients) {
    c.block = sites[c.group].map(BigInt);
    const nearby = clients.filter(p => sites === crowd || p.group === c.group);
    c.expected = new Set(nearby.filter(p => p !== c).map(p => p.id));
    c.edits = new Map(nearby.filter(p => p.index < groups).map(p =>
      [p.id, { count: 0, block: sites[p.group].map(BigInt) }]));
    c.sent = [];
  }
  await settle(1);
  await sleep(650);
  metrics = { bytes: 0, frames: 0, poses: 0, deltas: 0, acks: [] };
  const start = stats();
  // Stagger players over each tick. Use a fixed clock to avoid timer drift.
  const moves = players * hz * seconds;
  for (let n = 0; n < moves; n++) {
    const wait = start.time + 1000 * n / (players * hz) - performance.now();
    if (wait >= 1) await sleep(wait);
    if (failure) throw failure;
    step(clients[n % players], Math.floor(n / players));
  }
  await sleep(Math.max(0, start.time + 1000 * seconds - performance.now()));
  const end = stats();
  const elapsed = (end.time - start.time) / 1000;
  const { bytes, frames, poses, deltas, acks } = metrics;
  await settle(2);
  await until(() => clients.every(c => [...c.edits.values()].every(e => e.count === seconds)),
    "all committed edits");
  metrics = null;
  assert.equal(acks.length, groups * seconds);
  assert(acks.every(Number.isFinite));
  if (sites === crowd || players > groups) assert(deltas, "No movement deltas received");
  acks.sort((a,b) => a - b);
  console.log({
    name, players, builders: groups, seconds: +elapsed.toFixed(2), moves,
    serverCpuPctOfOneCore: +((end.cpu - start.cpu) * 100 / elapsed).toFixed(1),
    serverRssMiB: +end.rss.toFixed(1),
    outboundPayloadMbps: +(bytes * 8 / 1e6 / elapsed).toFixed(2),
    frames, poses, deltas, editsAcknowledged: acks.length,
    editP95ms: +acks[Math.ceil(acks.length * 0.95) - 1].toFixed(1),
  });
}

const listener = createServer().listen(0, "127.0.0.1");
await once(listener, "listening");
const addr = "127.0.0.1:" + listener.address().port;
await new Promise(resolve => listener.close(resolve));
const url = "ws://" + addr + "/ws";
const dir = mkdtempSync("target/load-");
const server = spawn(process.env.VOXEL42_SERVER || "target/release/voxel42-server", [], {
  env: { VOXEL42_ADDR: addr, VOXEL42_DB: dir + "/world.sqlite3", VOXEL42_SEED: "42",
    VOXEL42_MAX_PLAYERS: String(players) },
  stdio: ["ignore", "pipe", "inherit"],
});
try {
  await once(server, "spawn");
  await once(server.stdout, "data", {signal: AbortSignal.timeout(5000)});
  await capacity();
  await measure("Dispersed", dispersed);
  await measure("Crowd", crowd);
  console.log("Visibility and edit checks passed with no disconnects.");
} finally {
  await Promise.allSettled(clients.map(disconnect));
  if (server.kill()) await once(server, "exit");
  rmSync(dir, {recursive: true, force: true});
}
