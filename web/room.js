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
        clearTimeout(timeout);
        snapshot = data;
        resolve({
          seed: data.seed,
          side: data.side,
          edits: Int32Array.from(data.edits.flat()),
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
    const poses = [];
    for (const peer of peers.values()) {
      if (peer.from) {
        const t = Math.min(1, Math.max(0, (now - peer.start) / 70));
        peer.display = peer.from.map((v, i) => v + (peer.feet[i] - v) * t);
        if (t === 1) peer.from = null;
        dirty = true;
      }
      poses.push(peer.id, ...(peer.display || peer.feet), peer.yaw);
    }
    game.set_players(Float32Array.from(poses));
  }

  const send = message => {
    if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
  };
  let lastPose = "", lastTime = 0;
  return {
    move(now) {
      showPlayers(now);
      if (now - lastTime < 70) return;
      lastTime = now;
      const [x,y,z,yaw] = game.pose();
      const pose = [x,y,z,yaw].join(",");
      if (pose === lastPose) return;
      send({ type: "move", feet: [x,y,z], yaw });
      lastPose = pose;
    },
    edit([cx,cy,cz,slot]) {
      const [x,y,z,yaw,pitch] = game.pose();
      send({ type: "edit", feet: [x,y,z], yaw, pitch, slot, cell: [cx,cy,cz] });
    },
    receive(message) {
      switch (message.type) {
        case "player": {
          const previous = peers.get(message.id);
          const from = previous?.display || previous?.feet;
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
          game.apply(...message.cell);
          if (message.id === id) callbacks.edited(message.cell[3]);
          break;
        case "error":
          callbacks.notify(message.message);
          break;
      }
    },
  };
}
