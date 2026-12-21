// Take a snapshot first, then consume updates in wire order. A client joining
// during GPU initialization must not miss an edit between the two steps.
export function joinRoom() {
  const url = new URL("/ws", location.href);
  url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  const socket = new WebSocket(url);
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => socket.close(), 15000);
    const pending = [];
    let snapshot, receive, onDisconnect;
    socket.onclose = () => {
      clearTimeout(timeout);
      if (!snapshot) reject(new Error("Cannot join this server. Check that the host is running make multiplayer."));
      else if (onDisconnect) onDisconnect();
    };
    socket.onmessage = event => {
      const data = JSON.parse(event.data);
      if (!snapshot) {
        if (data.type !== "welcome") return socket.close();
        if (data.protocol !== 5) {
          reject(new Error("The client and server versions differ. Reload after updating both."));
          return socket.close();
        }
        clearTimeout(timeout);
        snapshot = data;
        resolve({
          seed: data.seed,
          side: data.side,
          edits: BigInt64Array.from(data.edits.flat(), BigInt),
          attach(game, callbacks) {
            onDisconnect = callbacks.disconnected;
            if (socket.readyState !== WebSocket.OPEN) {
              onDisconnect();
              return;
            }
            const room = play(socket, game, snapshot.id, snapshot.players, callbacks);
            // The browser and World now have their own copies of the initial state.
            snapshot.edits = [];
            snapshot.players = [];
            receive = room.receive;
            for (const update of pending) receive(update);
            pending.length = 0;
            return room;
          },
        });
      } else if (receive) receive(data);
      else pending.push(data);
    };
  });
}

function play(socket, game, id, players, callbacks) {
  const peers = new Map(players.map(peer => [peer.id, peer]));
  let dirty = true;
  callbacks.count(peers.size + 1);
  // Blend short steps between network updates, but snap respawns immediately.
  // Upload at most once per frame even if several players moved.
  function showPlayers(now) {
    if (!dirty) return;
    dirty = false;
    const ids = [], blocks = [], poses = [];
    for (const peer of peers.values()) {
      if (peer.from) {
        const t = Math.min(1, Math.max(0, (now - peer.start) / 70));
        peer.display = peer.from.map((v, i) => v + (peer.feet[i] - v) * t);
        if (t === 1) peer.from = null;
        dirty = true;
      }
      ids.push(peer.id);
      blocks.push(...peer.block);
      poses.push(...(peer.display || peer.feet), peer.yaw);
    }
    game.set_players(Uint32Array.from(ids), BigInt64Array.from(blocks), Float32Array.from(poses));
  }

  const send = message => {
    if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
  };
  function position() {
    const [x,y,z,yaw,pitch] = game.pose();
    return { block: Array.from(game.block(), String), feet: [x,y,z], yaw, pitch };
  }
  let lastPose = "", lastTime = 0;
  return {
    move(now) {
      showPlayers(now);
      if (now - lastTime < 70) return;
      lastTime = now;
      const {block,feet,yaw} = position();
      const pose = [...block,...feet,yaw].join(",");
      if (pose === lastPose) return;
      send({ type: "move", block, feet, yaw });
      lastPose = pose;
    },
    edit([cx,cy,cz,value]) {
      send({ type: "edit", ...position(), value, cell: [cx,cy,cz].map(String) });
    },
    receive(message) {
      switch (message.type) {
        case "player": {
          const previous = peers.get(message.id);
          // Interpolate in the new block's local frame, including when a
          // player crosses a block boundary between WebSocket messages.
          const from = previous && (previous.display || previous.feet).map((v, i) =>
            v + Number(BigInt(previous.block[i]) - BigInt(message.block[i])));
          if (from && from.every((v, i) => Math.abs(v - message.feet[i]) < 3)) {
            message.from = from;
            message.start = performance.now();
          }
          peers.set(message.id, message);
          if (!previous) callbacks.count(peers.size + 1);
          dirty = true;
          break;
        }
        case "leave":
          peers.delete(message.id);
          callbacks.count(peers.size + 1);
          dirty = true;
          break;
        case "edit":
          game.apply(...message.cell.slice(0, 3).map(BigInt), message.cell[3]);
          if (message.id === id) callbacks.edited(message.cell[3]);
          break;
        case "error":
          callbacks.notify(message.message);
          break;
      }
    },
  };
}
