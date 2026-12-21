# Testing Voxel42

Run `make test` from the repository root. The Rust suite covers collision detection, block targeting, reproducible terrain, streaming and eviction, chunk seams, culling, shaders, avatar geometry, edit validation, and SQLite persistence.

## Two-browser bridge test

This optional test needs Node.js, Playwright, and Chromium. Install the browser test dependencies once, then build the client and server.

```sh
npm install --prefix tools --no-save --no-package-lock playwright@1.66.1
tools/node_modules/.bin/playwright install chromium
make build server
node tools/bridge.mjs
```

The test starts a temporary server on a free loopback port with its own database. It opens two independent Chromium sessions, walks each player to a bank, and uses mouse and keyboard input to place five cedar blocks across the ravine. It removes and replaces one block, checking that both players receive the same changes in the same order.

Both players disconnect. The test restarts the server with a different default seed and the same database. Fresh clients verify the stored seed, reload the bridge and walk across in opposite directions. The test cleans up its own database. It simulates the return visit with a restart, without waiting overnight.

The same crossing was verified over HTTPS and WSS against a rootless Podman container on an isolated network with a named data volume. The browser test above uses local HTTP and WS.

## Rendering benchmark

Run `make run`, then use a second terminal.

```sh
node tools/benchmark.mjs http://localhost:8080
```

The benchmark uses a stationary camera at the seed 42 spawn. For each radius it waits until the mesh queue is empty, skips six warmup frames and samples 40 animation frame intervals. The table shows a reference run on headless Chromium 161 with WebGL 2 and ANGLE SwiftShader at 800×450 and device pixel ratio 1. This measures browser frame intervals on a software renderer. Results on physical GPUs will differ.

| Radius in chunks | Median frame | 95th percentile | Visible / resident meshes | Submitted triangles |
| --- | ---: | ---: | ---: | ---: |
| 2 | 33.3 ms | 50.1 ms | 17 / 66 | 26,466 |
| 4 | 50.0 ms | 50.1 ms | 47 / 230 | 65,446 |
| 8 | 83.3 ms | 83.4 ms | 143 / 835 | 194,492 |

The renderer combines four packed vertices per face with one shared index buffer. It skips buried faces, culls distant meshes and meshes outside the camera frustum, and submits visible geometry front to back. The client prioritizes nearby terrain and keeps an extra border of CPU blocks for lighting and face checks. On a block edit it rebuilds only meshes that can be affected.

For interactive testing, use **F3** and change the radius in the game menu. The overlay displays a rolling mean frame time, so it can differ from the median in the table.
