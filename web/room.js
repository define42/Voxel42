import { DAY_SECONDS, MONSTER_STRIDE, decodeFrame, encodeAttack, encodeEdit, encodeHello, encodeMove } from "./wire.js";

// Account for time spent compiling WASM and warming up the GPU after the
// welcome arrived. Use elapsed time only, independent of the device's date.
function syncClock(game, seconds, received) {
  const elapsed = (performance.now() - received) / 1000;
  game.sync_clock((seconds + elapsed) % DAY_SECONDS);
}

// The fourth i64 holds the packed block and the optional grain in separate
// 32-bit words. BigInt64Array preserves the bits even for negative offsets.
function pack(cells) {
  const values = new BigInt64Array(cells.length * 4);
  let p = 0;
  for (const { cell: [x, y, z, value], grain } of cells) {
    values[p++] = x;
    values[p++] = y;
    values[p++] = z;
    values[p++] = BigInt(value) | (BigInt(grain) << 32n);
  }
  return values;
}

// Subscribe before initializing the GPU. Keep frames in wire order so changes
// made during startup are applied after the initial snapshot.
export function joinRoom(radius, coords) {
  const url = new URL("/ws", location.href);
  url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  const socket = new WebSocket(url);
  socket.binaryType = "arraybuffer";
  socket.onopen = () => socket.send(encodeHello(radius, coords));
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => socket.close(), 15000);
    const pending = [];
    let joined = false, receive, onDisconnect;
    socket.onclose = () => {
      clearTimeout(timeout);
      if (!joined) reject(new Error("Cannot join this server. Check that the host is running make multiplayer."));
      else if (onDisconnect) onDisconnect();
    };
    socket.onmessage = event => {
      try {
        const received = performance.now();
        if (joined) {
          if (receive) receive(decodeFrame(event.data), received);
          else pending.push({ bytes: event.data, received });
          return;
        }
        const { type, id, seed, side, count, clock, records } = decodeFrame(event.data);
        if (type !== "welcome" || records.some(r => r.type !== "snapshot")) {
          throw new Error("Missing world snapshot");
        }
        clearTimeout(timeout);
        joined = true;
        resolve({
          seed, side,
          edits: pack(records),
          attach(game, callbacks) {
            onDisconnect = callbacks.disconnected;
            if (socket.readyState !== WebSocket.OPEN) {
              onDisconnect();
              return;
            }
            syncClock(game, clock, received);
            const room = play(socket, game, id, count, callbacks);
            receive = room.receive;
            for (const item of pending) receive(decodeFrame(item.bytes), item.received);
            pending.length = 0;
            return room;
          },
        });
      } catch (error) {
        reject(error);
        socket.close();
      }
    };
  });
}

function play(socket, game, id, population, callbacks) {
  const peers = new Map();
  let dirty = false;
  callbacks.count(population);

  // The interpolation interval follows each avatar's update rate. Snap large
  // jumps immediately and keep small steps precise across block boundaries.
  function updatePeer(peer, now) {
    const previous = peers.get(peer.id);
    if (peer.type === "delta") {
      if (!previous) throw new Error("Missing initial player position");
      peer.block = peer.block.map((d, i) => previous.block[i] + BigInt(d));
    }
    peer.start = now;
    if (previous) {
      const from = (previous.display || previous.feet).map((v, i) =>
        v + Number(previous.block[i] - peer.block[i]));
      if (from.every((v, i) => Math.abs(v - peer.feet[i]) < 3)) {
        peer.from = from;
        peer.duration = Math.max(50, Math.min(250, now - previous.start));
      }
    }
    peers.set(peer.id, peer);
    dirty = true;
  }

  // Reuse the upload arrays while the number of nearby avatars is stable.
  let ids, blocks, poses;
  function showPlayers(now) {
    if (!dirty) return;
    dirty = false;
    if (ids?.length !== peers.size) {
      ids = new Uint32Array(peers.size);
      blocks = new BigInt64Array(peers.size * 3);
      poses = new Float32Array(peers.size * 4);
    }
    let i = 0;
    for (const peer of peers.values()) {
      if (peer.from) {
        const t = Math.min(1, Math.max(0, (now - peer.start) / peer.duration));
        peer.display = peer.from.map((v, j) => v + (peer.feet[j] - v) * t);
        if (t === 1) peer.from = null;
        dirty = true;
      }
      ids[i] = peer.id;
      blocks.set(peer.block, i * 3);
      poses.set(peer.display || peer.feet, i * 4);
      poses[i * 4 + 3] = peer.yaw;
      i++;
    }
    game.set_players(ids, blocks, poses);
  }

  // Only blend living monsters. Shots and bodies follow the server's timing.
  let combat, deaths = 0;
  function updateCombat(next, now) {
    const previous = combat;
    combat = next;
    next.start = now;
    next.display = next.poses;
    if (deaths !== next.deaths) {
      deaths = next.deaths;
      lastPose = undefined;
      callbacks.respawn?.();
    } else if (previous) {
      for (let i = 0; i < next.ids.length; i++) {
        const k = MONSTER_STRIDE * i;
        if (!next.poses[k + 5] || (next.poses[k + 8] & 32)) continue;
        const old = previous.ids.indexOf(next.ids[i]);
        if (old < 0) continue;
        const l = MONSTER_STRIDE * old;
        for (let j = 0; j < 4; j++) {
          let delta = previous.display[l + j] - next.poses[k + j];
          if (j === 3) delta = Math.atan2(Math.sin(delta), Math.cos(delta));
          else delta += Number(previous.blocks[3 * old + j] - next.blocks[3 * i + j]);
          if (delta === 0 || Math.abs(delta) > 4) continue;
          if (!next.from) {
            next.duration = Math.max(50, Math.min(150, now - previous.start));
            next.from = next.poses.slice();
            next.display = next.poses.slice();
          }
          next.from[k + j] += delta;
        }
      }
    }
    showCombat(now);
  }

  function showCombat(now) {
    const { hearts, kills, ids, blocks, poses, from, display } = combat;
    if (from) {
      const t = Math.max(0, Math.min(1, (now - combat.start) / combat.duration));
      for (let i = 0; i < poses.length; i += MONSTER_STRIDE) {
        for (let j = i; j < i + 4; j++) display[j] = from[j] + t * (poses[j] - from[j]);
      }
      if (t === 1) combat.from = null;
    }
    game.set_combat(hearts, kills, deaths, ids, blocks, display);
  }

  function position() {
    const [x,y,z,yaw,pitch] = game.pose();
    return { block: game.block(), feet: [x,y,z], yaw, pitch, deaths };
  }
  let lastPose, lastRadius, lastTime = 0;
  return {
    move(now, radius) {
      showPlayers(now);
      if (combat?.from) showCombat(now);
      if (now - lastTime < 70 || socket.readyState !== WebSocket.OPEN) return;
      lastTime = now;
      const pose = position();
      if (lastPose && radius === lastRadius && pose.yaw === lastPose.yaw &&
          pose.block.every((v, i) => v === lastPose.block[i] && pose.feet[i] === lastPose.feet[i])) return;
      socket.send(encodeMove(pose, radius));
      lastPose = pose;
      lastRadius = radius;
    },
    attack(radius) {
      if (socket.readyState === WebSocket.OPEN) {
        lastPose = position();
        lastRadius = radius;
        socket.send(encodeAttack(lastPose, radius));
      }
    },
    edit(cell, radius) {
      if (socket.readyState === WebSocket.OPEN) {
        lastPose = position();
        lastRadius = radius;
        socket.send(encodeEdit(lastPose, radius, cell, cell[3]));
      }
    },
    receive(frame, received) {
      if (frame.type !== "batch") throw new Error("Unexpected world snapshot");
      if (frame.count !== population) {
        population = frame.count;
        callbacks.count(population);
      }
      const now = performance.now();
      const cells = [];
      let encounter;
      for (const message of frame.records) {
        switch (message.type) {
          case "player":
          case "delta":
            updatePeer(message, now);
            break;
          case "leave":
            peers.delete(message.id);
            dirty = true;
            break;
          case "snapshot":
          case "edit":
            cells.push(message);
            if (message.id === id) callbacks.edited(message.cell[3]);
            break;
          case "harvest":
            callbacks.harvest(message.id);
            break;
          case "combat":
            encounter = message;
            break;
          case "hit":
            callbacks.hit?.(message.kind);
            break;
          case "clock":
            syncClock(game, message.clock, received);
            break;
          case "error":
            callbacks.notify(message.message);
            break;
        }
      }
      if (cells.length) game.apply_batch(pack(cells));
      // Respawning needs the terrain at spawn, including any edits above.
      if (encounter) updateCombat(encounter, now);
    },
  };
}
