# Testing Voxel42

Run `make test` from the repository root. The Rust suite covers collision detection, block targeting, packed block fields, all 24 cube rotations, ramp and corner geometry, walking across paired shallow ramps, head clearance below flipped pieces, reproducible terrain and tree crowns, streaming and eviction, chunk seams, culling, shaders, avatar geometry, edit validation, and SQLite persistence.

## Two-browser bridge test

This optional test needs Node.js, Playwright, and Chromium. Install the browser test dependencies once, then build the client and server.

```sh
npm install --prefix tools --no-save --no-package-lock playwright@1.66.1
tools/node_modules/.bin/playwright install chromium
make build server
node tools/bridge.mjs
```

The test starts a temporary server on a free loopback port with its own database. It opens two independent Chromium sessions, walks each player to a bank, and uses mouse and keyboard input to place five cedar blocks across the ravine with the front facing east and a 90° roll. It removes and replaces one block, checking that both players receive the same changes in the same order.

A third browser places and removes a 45° ramp, both 45° corners, and lower and upper amber leaf ramps. It leaves a flipped upper outer corner in place. All three browsers verify each edit. The players disconnect and the test restarts the server with a different default seed and the same database. Fresh clients verify the stored seed, reload the bridge and flipped corner, then walk across in opposite directions. A player visits the hill at X = 5, Z = −1 and walks from Y = 6 to Y = 9 without jumping. Two further visits mine neighboring columns at X = 2⁵³ and X = 2⁵³ + 1. The original clients must receive distinct edits. The test cleans up its own database. It simulates the return visit with a restart, without waiting overnight.

The same crossing was verified over HTTPS and WSS against a rootless Podman container on an isolated network with a named data volume. The browser test above uses local HTTP and WS.

## Coordinate and browser save tests

With the same browser dependencies installed, start `make run` and run this command in a second terminal.

```sh
node tools/coordinates.mjs http://localhost:8080
```

In a disposable Chromium profile the test checks that seeds and Ember Isles have separate saves and that editing the same cell replaces its value. It reads a cedar block with state 31 and orientation 23 from IndexedDB at Y = 32,767, verifies the values through F3, removes the block, reloads the world and checks its neighbor. It then generates a shaft in memory and targets the block at Y = −32,768. Finally it uses the toolbar to place an east-facing grass ramp, reloads the page, inspects the saved orientation and mines it. It then places a flipped upper amber leaf ramp and checks its ID, orientation and shape after another reload. The Rust suite also writes all 65,536 heights in a column and checks each cell after unloading and regenerating the column.

## Rendering benchmark

Run `make run`, then use a second terminal.

```sh
node tools/benchmark.mjs http://localhost:8080
```

The benchmark uses a stationary camera at the seed 42 spawn. For each radius it waits until the mesh queue is empty, skips six warmup frames and samples 40 animation frame intervals. The table shows a reference run on headless Chromium 161 with WebGL 2 and ANGLE SwiftShader at 800×450 and device pixel ratio 1. This measures browser frame intervals on a software renderer. Results on physical GPUs will differ.

| Radius in chunks | Median frame | 95th percentile | Visible / resident meshes | Submitted triangles |
| --- | ---: | ---: | ---: | ---: |
| 2 | 33.3 ms | 50.0 ms | 14 / 48 | 22,226 |
| 4 | 50.0 ms | 50.1 ms | 44 / 156 | 61,206 |
| 8 | 83.4 ms | 100.0 ms | 140 / 556 | 190,252 |

The renderer combines four packed vertices per face with one shared index buffer. It skips buried faces, culls distant meshes and meshes outside the camera frustum, and submits visible geometry front to back. The client prioritizes nearby terrain and keeps an extra border of CPU blocks for lighting and face checks. On a block edit it rebuilds only meshes that can be affected.

For interactive testing, use **F3** and change the radius in the game menu. The overlay displays a rolling mean frame time, so it can differ from the median in the table.
