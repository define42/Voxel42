# Testing Voxel42

Run `make test` from the repository root. The Rust suite covers collision detection, block targeting, packed block fields, all 24 cube rotations, ramp and corner geometry, walking across paired shallow ramps, head clearance below flipped pieces, reproducible terrain and tree crowns, streaming and eviction, chunk seams, culling, shaders, avatar geometry, edit validation, and SQLite persistence.

## Multiplayer load test

The optional load test runs on Linux with Node.js 22.18 or later and the Rust toolchain. It starts a local release server with a temporary file-backed SQLite database, exercises the configured player limit, checks rejection of one extra connection and reconnects a replacement. It uses no browser or npm packages.

```sh
make load-test                              # 64 players, 10 seconds per scenario
make load-test PLAYERS=128 DURATION=15
make load-test PLAYERS=256 DURATION=15
```

[The simulator](../tools/load.mjs) moves each player 12 times a second. One player per group alternates between placing and mining a cedar block once a second. There are up to 32 groups. In the first scenario groups are at least 240 blocks apart. The first ten groups cover all ten biomes. In the second, everyone can see each other. At 64, 128 and 256 players each group has eight members. Both scenarios verify visibility, relative movement baselines, edit ordering, audience and acknowledgement counts.

CPU measures the server process only, with 100% equal to one logical CPU. Memory is the server's resident size at the end of each run. Outbound Mbps counts binary application payload, excluding transport headers. Edit p95 is the time by which 95% of edit acknowledgements reached the sender. The test uses loopback WebSockets, a fresh world and repeated edits at the same sites. It excludes browser rendering, TLS, internet latency, and large save histories. A passing run establishes correct delivery under that workload. Check latency, CPU and bandwidth before increasing a public server's limit.

On protocol 14 with monsters active, a 256-player run with 32 builders acknowledged 480 edits in each 15-second scenario. All visibility checks passed and no clients disconnected unexpectedly.

### Historical measurements on protocol 10

Each row covers 15 seconds of steady movement. The Linux release server built with `make server` ran on one logical CPU of an Intel Core i5-1340P. The simulated clients ran on other cores with Node.js 22.22.1. The world used seed 42, SQLite on ext4 and a four-column view distance. The server acknowledged all 1,680 edits across the six runs with no unexpected disconnects.

| Players | Layout | Builders | Server CPU | RSS (MiB) | Outbound (Mbps) | Edit p95 (ms) |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 64 | Dispersed | 8 | 11.7% | 18.2 | 1.08 | 51.5 |
| 64 | Crowd | 8 | 7.5% | 19.2 | 7.91 | 49.9 |
| 128 | Dispersed | 16 | 16.5% | 28.2 | 2.16 | 49.6 |
| 128 | Crowd | 16 | 12.1% | 31.8 | 21.42 | 50.8 |
| 256 | Dispersed | 32 | 22.7% | 47.2 | 4.32 | 52.5 |
| 256 | Crowd | 32 | 29.1% | 61.4 | 52.41 | 66.3 |

The 256-player crowd used about 12 times the outbound bandwidth of the same players in 32 separate groups. Use the crowd scenario when sizing for a busy spawn or a shared build. The configured limit is 1,024 players. These short tests only cover up to 256 on a local machine.

## Browser bridge test

This optional test needs Node.js, Playwright, and Chromium. Install the browser test dependencies once, then build the client and server.

```sh
npm install --prefix tools --no-save --no-package-lock playwright@1.66.1
tools/node_modules/.bin/playwright install chromium
make build server
node tools/bridge.mjs
```

The test starts a temporary server on a free loopback port with its own database. It opens two independent Chromium sessions, walks each player to a bank, and uses mouse and keyboard input to place five cedar blocks across the ravine with the front facing east and a 90° roll. It removes and replaces one block, checking that both players receive the same changes in the same order. Before completing the bridge, one player places a sun crystal at its midpoint. Both browsers must report more green light at eye height and return to their previous readings when the crystal is removed.

A third browser places and removes a 45° ramp, both 45° corners, and lower and upper amber leaf ramps. It then replaces a flipped upper outer corner with a flipped rounded inner corner from the picker. Shape 32 sets the high bit of the packed block. All three browsers verify each edit. The players disconnect and the test restarts the server with a different default seed and the same database. Fresh clients verify the stored seed, reload the bridge and flipped corner, then walk across in opposite directions. A player visits the hill at X = 5, Z = −1 and walks from Y = 6 to Y = 9 without jumping. Two further visits mine neighboring columns at X = 2⁵³ and X = 2⁵³ + 1. The players at spawn must receive neither distant avatars nor their edits. A returning visitor must load both distant changes, then recover the bridge and nearby players on return to spawn. Changing view distance while standing still also updates the subscription. A visitor at X = 5, Z = 16 cuts two neighboring clumps of wild long grass. Both other players must see the same individual removals, and only the cutter receives harvest credit. The test cleans up its own database. It simulates the return visit with a restart, without waiting overnight.

The test checks the time in **F3** on two clients after a server restart. One simulates a 60-second delay while loading WebAssembly. Both browsers must account for the delay and then agree on the next server sample while idle. Both players see the same meadow climate at spawn. The time selector stays locked and the single-player biome shortcuts stay hidden in multiplayer.

Two players also test water across a chunk boundary. One pours a spring from the toolbar, both verify the same flow, then a server restart reloads the spring and its stream from SQLite. Scooping the source must drain the water for both players.

The local test also keeps a multiplayer tab open across two deployments on the same address. It changes only the contents of `wire.js`, keeping its size and timestamp identical. With Chromium's cache enabled, a normal reload must load the changed module, fetch all client code from the same build and rejoin the world.

The browser test above uses local HTTP and WS. To exercise HTTPS and WSS, run the server with the [certificate settings](hosting.md#configuration) and a disposable database.

## Monster combat and respawn

Use the [browser bridge test prerequisites](#browser-bridge-test). Start a fresh seed 42 server with an empty database. Leave that server running while you run the browser checks in a second terminal.

```sh
VOXEL42_DB="$(mktemp -d)/combat.sqlite3" make multiplayer
```

```sh
node tools/combat.mjs http://localhost:8080 --multiplayer
node tools/combat.mjs http://localhost:8080 --webgpu
node tools/combat.mjs http://localhost:8080 --tablet
node tools/voices.mjs
make standalone
node tools/combat.mjs "file://$PWD/dist/Voxel42.html" --touch
```

The [test](../tools/combat.mjs) starts in a clearing at X −68, Z −94 on seed 42, strikes a wild Mireling and holds X to finish the fight. It then walks north toward a Cinderhorn, takes damage and waits for automatic player respawn. It checks the spawn coordinates, all ten hearts and the retained kill. Solo tests reload the save and advance the browser clock to verify the Mireling returns at full health after five minutes. Compare the `fallen`, `fallen-reloaded` and `cleared` screenshots in `dist/combat/` to see the body persist until its two-minute deadline. The two-browser run checks that both players see the Mireling moving before either one attacks. It also checks visibility beyond 32 blocks, a shared body with the same ID and appearance, and credit for the attacker alone. The offline run disables networking and tests the touch Attack button.

The tablet run uses a 1024×768 touch viewport. It holds a finger over the stats, checks that game text and controls block selection and context menus, and edits the world seed in the Worlds dialog. On an iPad, also check that holding the joystick while swiping across the screen brings up no blue handles or copy menu. A pinch and rapid center taps must leave the page at 1× zoom. Swiping from the crosshair should turn the camera, and an off-center tap should leave the monster unharmed. A center tap must land one hit, a hold must finish the fight, and a missed tap aimed at the ground must leave the saved block list empty. Add `--tablet` to the multiplayer command to test repeated center taps against a moving monster in a fresh room.

The Rust tests simulate 90 seconds of patrol on open ground for all three species. A separate simulation with 32 players checks that both spawn areas stay clear. Tests cover charges and projectiles at the safe zone boundary, all three patrol radii, walls, banks, cliffs, low ceilings and edits in unloaded terrain. Players on opposite banks must receive identical positions for roaming monsters.

The chase tests follow a Mireling across two region boundaries. They check that it can attack at 32 blocks from home, loses interest at 32.1 and stays visible when its home leaves view. Another test checks that a charging Cinderhorn turns back at the boundary. Combat tests also cover size, health, aim, collision, delayed attacks, dodging, building cover after a shot, fleeing and resuming a chase. The world and server tests check the body at 119,999 and 120,000 milliseconds, then the return home at 300,000 milliseconds.

The [voice test](../tools/voices.mjs) renders all 12 creature calls using Chromium's offline audio graph. It checks stereo direction, peak level and duplicate events, then writes an 18-second stereo preview to `dist/dread/voices.wav`. Each monster gets six seconds, starting with the Mireling, followed by the Cinderhorn and Riftwing.

The [Rust tests](../crates/world/src/combat/tests.rs) check the same home from opposite directions, a blocked home, the last millisecond before respawn, both Ember Isles homes and distant coordinates. [Habitat tests](../crates/world/src/terrain/habitat.rs) check generated sites in every biome and compare occupied homes with suitable sites across four seeds. The [server tests](../crates/server/src/room/tests.rs) cover SQLite restarts, discarded bodies from the former crossing homes, view distance and delayed actions from a previous life.

## Coordinate and browser save tests

The [packing tests](../crates/world/src/block.rs) cover all 18 solids and 48 shapes with all 32 states and four upright directions. The [server tests](../crates/server/src/room/tests.rs) compare all 864 combinations across live updates, SQLite restart and a reconnect. They also check that the server refuses a version 9 file before reinterpreting any of its edits.

With the same browser dependencies installed, start `make run` and run this command in a second terminal.

```sh
node tools/coordinates.mjs http://localhost:8080
```

In a disposable Chromium profile the test saves and reads back all 864 combinations from IndexedDB. It verifies that edits at the same coordinate in version 8 and 9 saves stay isolated. It also checks that Ember Isles retains its existing edit, that different seeds have separate saves and that editing the same cell replaces its value. It reads a cedar block with state 31 and orientation 23 from IndexedDB at Y = 32,767, verifies the values through F3, removes the block, reloads the world and checks its neighbor. It then generates a shaft in memory and targets the block at Y = −32,768. Finally it uses the toolbar to place an east-facing grass ramp, reloads the page, inspects the saved orientation and mines it. It then places a flipped upper amber leaf ramp and checks its ID, orientation and shape after another reload. It checks all 48 picker entries and reloads a slate dome chosen from the panel. The Rust suite also writes all 65,536 heights in a column and checks each cell after unloading and regenerating the column.

### Shape gallery

With the same server running, render the [gallery](shapes.jpg) on both backends.

```sh
node tools/shapes.mjs http://localhost:8080
node tools/shapes.mjs http://localhost:8080 --webgpu
```

The [test](../tools/shapes.mjs) checks that the 48 previews have distinct height grids and the first reserved code is rejected. It renders a four-segment ramp, three slab heights, stacked steep slopes, arches and curved roofs. It then adds 512 domes to a single chunk to exercise large mesh draws. Screenshots go to `dist/shapes/`. The scene lives in memory and leaves saved worlds untouched.

## Biomes and climate

Start `make run` after installing the [browser test dependencies](#browser-bridge-test). Run the [biome test](../tools/biomes.mjs) on both graphics backends.

```sh
node tools/biomes.mjs http://localhost:8080
node tools/biomes.mjs http://localhost:8080 --webgpu
```

The test visits all ten destinations in seed 42 without adding blocks, checks that the first physics tick leaves the player standing on the surface, waits for streaming to finish, checks the biome, climate indices, position and triangle count, and captures each view in `dist/biomes/`. It verifies the menu coordinates on a 320-pixel-wide screen, travels to the desert, returns to spawn and checks that Ember Isles hides the picker.

The [landscape tests](../crates/world/src/terrain/relief.rs) check every non-flat two-level corner pattern over one, two and four cells. They load representative seed 42 columns in each biome, check all 48 shapes against the actual ground after decoration, and verify that both halves of a steep slope share a facing. Other tests mine and reload both sides of 14° and 26.6° ramps across both chunk axes. The [water mesh tests](../crates/client/src/mesh/water.rs) cover the sand ramps at X 2, Z −446 and −445, sand and mud seams and submerged two-layer banks.

Other Rust tests check climate ranges, the surface at chunk boundaries beyond 2⁵³, representative terrain and vegetation, stable column signatures, and a cross-column pine branch after mining and eviction. They also cut wild reeds, golden grass and a thorn bush and verify that the ground stays intact after a reload. The server test mines natural snow, restarts with a different default seed and verifies that the saved seed and single removal take precedence.

## Regional weather

Run these checks against `make run` with the [browser test dependencies](#browser-bridge-test).

```sh
node tools/weather.mjs http://localhost:8080
node tools/weather.mjs http://localhost:8080 --webgpu
```

The [weather test](../tools/weather.mjs) advances through a day on seed 42 and saves screenshots to `dist/weather/`. At local noon it visits the crossing, Snowlands and desert without advancing time. It checks for rain, snow and dry conditions respectively. It also checks the return to regional weather after a solo preview. A roof over the entire particle area must remove all precipitation triangles. Removing one block must restore just a portion of them.

The [bridge test](../tools/bridge.mjs) verifies that the weather menu is locked online and a weather parameter in the join link has no effect. After a delayed join and clock correction, it compares the F3 weather, cloud and mist readings on both banks. Rust tests cover the day boundary, travel across negative and distant coordinates, and roof edits.

## Growing and harvesting plants

With the same browser dependencies and `make run` active, run both renderers from a second terminal.

```sh
node tools/vegetation.mjs http://localhost:8080
node tools/vegetation.mjs http://localhost:8080 --webgpu
```

The test uses the toolbar to plant all five species and advances the browser clock through each growth stage. It checks IndexedDB after every stage, reloads a growing wheat plant, verifies that early removal earns nothing and harvests each mature plant without disturbing the ground. On seed 42 it cuts two adjacent clumps of wild grass, reloading between cuts, and verifies that the underlying grass block still has ID 1. Screenshots go to `dist/garden/`. The Rust server tests cover saved growth, multiplayer updates and harvest credit. The [density tests](../crates/world/src/terrain/flora/density_tests.rs) compare wild grass and other wild plants with their previous counts over 100 columns across four seeds and on Ember Isles. They also verify that a harvested cell stays clear and wheat planted on a former wild site grows after reloading.

## Connected materials

With the browser test dependencies above and `make run` active, run these checks from a second terminal.

```sh
node tools/materials.mjs http://localhost:8080
node tools/materials.mjs http://localhost:8080 --webgpu
node tools/surfaces.mjs http://localhost:8080
node tools/surfaces.mjs http://localhost:8080 --webgpu
```

`materials.mjs` builds a 3×3 cedar square across a chunk boundary, joins an isolated corner, removes the centre and reloads the IndexedDB save. It compares pixels on a surviving block and checks that deliberately clearing the offsets changes those pixels. It disables cast shadows and bloom so light from the changed geometry cannot affect the pixel comparison. It also checks that a rotated piece starts fresh. Both WebGL 2 and WebGPU use Chromium's software renderer. Screenshots go to `dist/materials/`.

`surfaces.mjs` places two adjoining blocks of each of the 18 solids across X = 0. These include [terrain and wood](surfaces.jpg), [foliage](foliage.jpg) and [brick, crystal, moss and cactus](finishes.jpg). This crosses both a chunk edge and the 256-block wrap in terrain coordinates. The test compares adjacent pixels inside and along the edges of the former 16×16 grid (48×48 for cedar). It checks that the colour change across X = 0 is comparable to nearby changes, except on cactus tops where each stem has a separate radial cap.

The test samples consecutive brick courses to check the staggered joints. Two images taken at equal crystal emission must still show moving glints. At a tree on seed 42, replacing a trunk with cedar must change its appearance even if its block ID and grain offset stay the same. Mining that block and placing cedar again must reproduce the timber image exactly. Rust tests check both finishes across column eviction and distinguish tree trunks from bridge timbers in Ember Isles.

The same test places a row of leaf blocks beside slate, then moves the sun behind them. It checks that all five leaf materials brighten more than the slate. With the sun fixed, advancing the wind by one second must change the leaves while the slate stays still. A separate overhead view checks for moving blades on meadow and dry grass with no plants above them. Comparing rows of leaves, moss, cactus and both types of grass with slate measures the extra triangles from the 3D details. The test requires extra geometry nearby and none beyond 18 blocks.

The [canopy shader](../crates/client/src/renderer/canopy.wgsl) estimates backlighting by checking the shadow maps up to 1.12 blocks toward the sun. The effect tints the visible surface. Crown blocks remain opaque to collision, shadow casting and the world light solver.

## Dynamic lighting

With the same browser dependencies and `make run` active, run the following in a second terminal.

```sh
node tools/lighting.mjs http://localhost:8080
node tools/lighting.mjs http://localhost:8080 --webgpu
```

The test builds a [cedar hall](crystal-hall.png) spanning two sides of X = 0. It compares pixels on the same slate floor and flower bed in darkness, under crystal light and through skylights. The crystal sits in a different chunk from the sampled floor. Streaming the hall out and back must restore the light. Removing the crystal and closing the skylights must restore darkness. Screenshots go to `dist/lighting/`. A separate check extends an island into an empty column in Ember Isles.

The [client lighting code](../crates/client/src/lighting.rs) computes a skyline from occupied chunks, then propagates skylight and RGB through adjacent open cells. The maximum reach of 14 cells plus a one-cell margin for smooth vertex shading fits inside the existing terrain border. Nearby edits share a bounded calculation. The client keeps 18×18×18 two-byte samples per cached chunk including its margin, and evicts them with the column. Terrain vertices use 28 bytes, including four bytes for the nighttime light. Plants and explorers receive their tint in the instance buffer.

The Rust tests check channel arithmetic, blocked diagonals, opposite sides of chunk seams, distant roofs, light removal, overlapping sources, and the full height range.

## Material rendering

Run these checks against `make run` with the same Playwright installation.

```sh
node tools/pbr.mjs http://localhost:8080
node tools/pbr.mjs http://localhost:8080 --webgpu
```

The test builds a [sunlit terrace](pbr.png) and observes the same tile from two directions at equal distance and elevation. One camera looks into the sun's reflection. The other looks across the path. Switching between slate, grass and sun crystal isolates the material response from the warm horizon haze. The test requires slate to brighten more than grass and the crystal to retain a highlight. Captures go to `dist/pbr-art/`.

With volumetric lighting, HDR and the low northern sun preset, the mean of the three color channels on the layered slate patch increased by 55 on a 0–255 scale on both backends. Grass increased by 26 and crystal by 39. The 7.2 reference results for slate and grass were 50 and 15 respectively.

The [shader](../crates/client/src/voxel.wgsl) reconstructs each triangle's normal from camera-relative position derivatives. Gradients in the same coordinates as the pigment perturb that normal and fade as the projected detail gets smaller. This keeps rotated grain and clipped faces aligned. The shader combines the existing diffuse light with GGX highlights, Smith visibility, Schlick Fresnel and a sky approximation in linear color space. Sky and direct sun visibility occupy the upper four bits of the two existing UV bytes. The vertex shader blends day and night colors without a second terrain pass.

The [registry](../crates/client/src/pbr.rs) uploads two four-component vectors per atlas row (1,280 bytes total). The first 48×32 pixels of the RGBA8 detail texture hold a repeating 32×32 lattice (6 KiB including padding). Monster maps follow it. [Rust](../crates/client/src/texture.rs) packs the four corners of each cell into one texel. The [surface shader](../crates/client/src/renderer/surfaces.wgsl) interpolates them to compute smooth grain and its slope in one texture read. Rust tests verify that adjacent cells share corners across the wrap.

## Sunlight and shadows

Run the following against `make run` to test both backends and simulate WebGL 2 without floating-point color attachments.

```sh
node tools/sunlight.mjs http://localhost:8080
node tools/sunlight.mjs http://localhost:8080 --webgpu
node tools/sunlight.mjs http://localhost:8080 --rgbm
```

The test renders the [sun garden](sun-garden.png) with fixed sunlight and compares pixels under a crystal with bloom enabled and disabled. It halves exposure and resizes to 961×561, then moves the sun from east to west over three pillars. Each pillar casts a shadow in a different cascade. Disabling shadows and removing the pillars must both restore the lit ground. The test saves its captures in `dist/sunlight/`.

In Chromium with SwiftShader, bloom raised the mean RGB value on the post from 87 to 93 in half-float mode and to 92 in RGBM. Halving exposure reduced the path from 167 to 123. Cast shadows darkened the ground across all three ranges. Removing the pillars brought all six samples within two points of their readings with shadows off.

The [post-processing passes](../crates/client/src/renderer/post.wgsl) extract highlights from linear scene color and combine glow at ¼, ⅛, ¹⁄₁₆ and ¹⁄₃₂ resolution. The final pass applies exposure, rolls highlights toward white and encodes the output for the canvas. The default scene format is RGBA16Float. The RGBM fallback stores radiance up to 16 using an 8-bit multiplier in alpha and decodes each pixel before filtering. The HUD stays outside these passes.

The [shadow pass](../crates/client/src/renderer/shadows.rs) draws terrain and remote explorers into three 512×512 regions in a depth atlas. At four chunks the cascades extend to 10, 32 and 64 blocks. The far limit is 96 blocks at larger distances. Four filtered depth comparisons soften edges. The outer 14% of each range blends into the next map or the skylight estimate. Small plants receive shadows and retain local contact shading.

The renderer reuses the atlas until the sun direction, integer eye position, draw distance or caster revision changes. The [projection tests](../crates/client/src/cascade.rs) cover off-screen casters, depth ordering and shadow grid alignment during camera movement beyond 2⁵³. The [clock tests](../crates/client/src/sun.rs) cover the complete cycle, including sunrise, midnight, tab suspension and resynchronization. Moving light does not remesh terrain or write to saves.

## Day, night and reflections

Run these checks against `make run` with the same Playwright installation.

```sh
node tools/daylight.mjs http://localhost:8080
node tools/daylight.mjs http://localhost:8080 --webgpu
node tools/reflections.mjs http://localhost:8080
node tools/reflections.mjs http://localhost:8080 --webgpu
```

The [daylight test](../tools/daylight.mjs) samples a crystal-lined deck at sunrise, noon, sunset and midnight. On Chromium with SwiftShader on both backends, the mean sky brightness fell from 174 at noon to 44 at midnight on a 0–255 scale. The floor fell from 175 to 74 while the lamp stayed bright at 195 and 193. Mining the lamp at midnight reduced a nearby patch from 68 to 49.

The [reflection test](../tools/reflections.mjs) aims the camera down so the lamp is outside the frame. It compares the same patch with block reflections on and off, holding emitted light constant. Moving the lamp must move its reflection, leaving and revisiting must restore it and removing the lamp must clear it. On both backends the mean of green and blue increased by 18–19 points in the lit patch, with zero difference after removal. Screenshots go to `dist/daylight/` and `dist/reflections/`.

The [reflection field](../crates/client/src/reflections.rs) packs a 32³ neighborhood into a 32×1,024 RGBA8 texture (128 KiB). It follows the camera in four-block steps. Edits and nearby column changes invalidate it. The world shader traces a single bounce through the cells and shades hits using the material textures and local light levels. On partial blocks it follows the same grid and triangle diagonals as the mesh. The GPU atlas stores a 48 KiB table of surface heights in steps of 1/120 block for the 48 shapes and their four horizontal directions. Flipped pieces reuse the same heights measured down from the ceiling. The effect fades as the reflective surface moves from 9 to 12 blocks away or the traced ray travels from 7 to 10 blocks. This approximation omits plant and avatar geometry and fine procedural detail on reflected surfaces.

The [ambient occlusion tests](../crates/client/src/mesh/occlusion.rs) compare contact shading from cubes, slopes and inverted pieces. They check shared vertices across a chunk boundary at 2⁶⁰ and ensure that one dark corner does not streak across a flat face. The mesh still samples a one-cell margin.

## Atmosphere and volumetric light

Start `make run` with the [browser test dependencies](#browser-bridge-test) installed. Run the [atmosphere test](../tools/atmosphere.mjs) on WebGL 2, WebGPU and WebGL 2 with packed HDR.

```sh
node tools/atmosphere.mjs http://localhost:8080
node tools/atmosphere.mjs http://localhost:8080 --webgpu
node tools/atmosphere.mjs http://localhost:8080 --rgbm
```

The [sky shader](../crates/client/src/renderer/sky.wgsl) approximates wavelength-dependent Rayleigh scattering and forward scattering by aerosols. Clouds are a procedural layer with a shaded underside. The client wraps integer camera coordinates before converting to floating point. The wind moves the cloud pattern by one 1,024-block tile per day. Smaller features drift at different speeds. [Clock tests](../crates/client/src/sun.rs) check continuity across the day boundary, late joins, previews and movement near the 64-bit coordinate limits.

The [light pass](../crates/client/src/renderer/air.wgsl) samples the shadow atlas along each viewing ray. A 256×144 RGBA8 texture (144 KiB) stores average light in four intervals ending at 4, 10, 19 and 32 blocks. Each interval uses eight samples. The shader weights the averages by the length of each interval in front of the visible surface. This approximation can soften thin shadows near an interval boundary. The [renderer](../crates/client/src/renderer/air.rs) reuses the result while the view, light and shadow casters stay fixed. It skips the pass underwater, in complete shelter and when volumetric light or shadows are disabled.

The test compares dawn, midday and midnight, checks cloud drift with a fixed sun and moves the camera to check parallax. It then moves an opening above two shaded wall patches, with reflections and bloom off. Each patch should brighten only when sunlight passes through the air in front of it. A screen half a block away must hide the beam, a sealed room must stay dark and a deck 256 blocks higher must show less haze. Screenshots go to `dist/atmosphere/tests/`.

On Chromium 161 with SwiftShader, the right-hand patch's mean red value rose from 127 to 151 out of 255 on all three paths. Raising the deck reduced the gain from 24 to 8. Closing the room left both samples within one point of their values with volumetric lighting disabled. In a separate view with the sun fixed at noon, over 50,800 of 154,560 sampled sky pixels changed by more than eight red levels in 3.2 seconds.

## Water and swimming

With `make run` running and Playwright installed, run the [water test](../tools/water.mjs) on each graphics path.

```sh
node tools/water.mjs http://localhost:8080
node tools/water.mjs http://localhost:8080 --webgpu
node tools/water.mjs http://localhost:8080 --rgbm
```

The test takes the player into the river, dives and resurfaces. It checks the underwater tint and looks for sky leaking through distant water. It then builds a striped pool, pours a spring, checks movement of refracted stripe edges, targets the submerged bed and scoops the spring. All 70 affected cells must drain. The sampled dry region returned exactly on all three paths in Chromium with SwiftShader. With the water moving, 1,797 pixels crossed the test's threshold for a change at a stripe edge.

A final check replaces the striped bed with sand, fills the pool with still water and positions a sun crystal above it at midnight. With the camera and lamp fixed, enabling block reflections raised the mean green channel of the sampled patch from 131 to 136 on all three paths. Screenshots go to `dist/water/`.

The [water renderer](../crates/client/src/renderer/water.wgsl) reads the opaque scene and a two-byte per-pixel distance map with 1/128-block precision. The nearest water surface uses that distance to estimate water depth, distort the view of the bed and reject foreground objects at the shoreline. A second scene color target is allocated on demand. The water pass is skipped when no water is visible and the camera is dry.

For a shoreline check, visit [seed 42 at X = 2, Z = −447](http://localhost:8080/?seed=42&x=2&z=-447) and look west along the beach. The surface at Y = 3.875 should meet the sand without a vertical sheet or a foam line at the grid boundary. The [mesh tests](../crates/client/src/mesh/water.rs) cover this exact shore, a submerged ramp across a vertical chunk boundary, and the exposed water area for all 47 upright shapes other than the cube in four directions at four water levels. Player tests check the wet interval between the sloping bed and the surface.

Run `make test` for the [flow rules](../crates/world/src/water.rs), swimming, ramp exits, mesh seams, server validation and transaction rollback. The [browser bridge test](#browser-bridge-test) covers multiplayer persistence and drainage.

## Edge smoothing

With the client running, use these commands to check the final image on WebGL 2 and WebGPU.

```sh
node tools/antialias.mjs http://localhost:8080
node tools/antialias.mjs http://localhost:8080 --webgpu
```

The [test](../tools/antialias.mjs) renders a row of ramps at 240×160 with anti-aliasing off and on. It averages each 4×4 group of pixels in a 960×640 reference frame in linear color. The filtered frame must reduce total squared error by at least 5% and change fewer than 15% of the RGB channel values in this scene. The screenshots are in `dist/antialias/`.

The [final shader](../crates/client/src/renderer/post.wgsl) compares the center pixel with four neighbors after decoding HDR and tone mapping. A stair step must have contrast on both axes. It blends at most 22% of the neighboring color into the center before sRGB conversion. This adds four scene reads per pixel when enabled. It requires no additional render target or history, so it cannot recover geometry missed entirely between pixels.

## Distant terrain and occlusion

With the client running, use these commands to capture the same camera with each setting off and on. Add `--webgpu` to run either test on WebGPU.

```sh
node tools/horizon.mjs http://localhost:8080
node tools/occlusion.mjs http://localhost:8080
```

The [lookout test](../tools/horizon.mjs) compares the sky, distant ridges and foreground from a platform above the crossing. It checks all three distances, crosses X = 0, changes the detailed radius and checks a valley with fog disabled. Ember Isles must submit zero horizon triangles. See `dist/horizon/` for the frames.

The [landscape mesh](../crates/client/src/horizon.rs) doubles the sample spacing at each ring. Adjacent rings share edge vertices. The inner edge dips under the detailed ground. Heights, biome colors and simplified trees use the original seed, so distant scenery can change as full chunks and player edits arrive. The renderer reuses the mesh while the eye stays in one column and the settings stay constant. It tests eight sectors against the sides of the camera view and draws adjacent visible sectors together. F3 includes submitted distant triangles in the total.

The [wall test](../tools/occlusion.mjs) checks that disabling and enabling occlusion produces identical frames for a brick wall, a one-block window and the repaired wall. The closed wall must reduce the triangle count. Opening the window must restore hidden geometry. See `dist/occlusion/` for the frames.

The [visibility test](../crates/client/src/occlusion.rs) uses exposed rectangles of solid cube faces from nearby meshes. A single rectangle must cover the entire padded box, with the wall between the near clipping plane and the candidate. A smaller opening can therefore retain a whole batch. Shadow maps and reflections keep their own geometry. F3 counts rejected solid and water batches separately from the visible chunk count.

## Rendering benchmark

The running clock updates direct lighting eight times per second. Shadows and volumetric light share a direction for two ticks, so the sun alone usually triggers four updates per second. Camera movement and changes to shadow casters still invalidate the relevant caches. Manual lighting previews use the selected direction exactly.

To compare client build profiles, run `make run` and then `make run CLIENT_PROFILE=performance` in separate runs. Use the same browser, scene and settings for both. Compare compressed download size with `gzip -9nc web/pkg/voxel42_bg.wasm | wc -c` after each build. Both profiles write to the same web directory.

Run `make run`, then use a second terminal.

```sh
node tools/benchmark.mjs http://localhost:8080
node tools/benchmark.mjs http://localhost:8080 --distance=4 --horizon=0
node tools/benchmark.mjs http://localhost:8080 --distance=4 --horizon=512 --no-occlusion
node tools/benchmark.mjs http://localhost:8080 --distance=4 --no-antialias
node tools/benchmark.mjs http://localhost:8080 --distance=4 --no-volumetrics
node tools/benchmark.mjs http://localhost:8080 --distance=4 --no-bloom --no-shadows --no-reflections
```

The benchmark uses a stationary camera at the seed 42 spawn. The reference table below records milestone 7.6 with terrain generator 4, before water. For each radius it waits until the mesh queue is empty, skips six warmup frames and samples 40 animation frame intervals. The table shows a run with HDR16F, bloom, the day and night cycle, block reflections and cascaded shadows on headless Chromium 161 with WebGL 2 and ANGLE SwiftShader at 800×450 and device pixel ratio 1. This measures browser frame intervals on a software renderer. Results on physical GPUs will differ.

| Radius in chunks | Median frame | 95th percentile | Visible / resident meshes | Submitted triangles |
| --- | ---: | ---: | ---: | ---: |
| 2 | 183.3 ms | 200.0 ms | 12 / 40 | 20,912 |
| 4 | 250.0 ms | 266.7 ms | 42 / 136 | 51,184 |
| 8 | 416.6 ms | 633.3 ms | 140 / 510 | 159,800 |

At radius 4, the 7.4 reference run measured 183.3 ms median, compared with 250.0 ms for 7.6. This comparison includes the new sun direction and terrain shading as well as reflections. A separate 7.6 run with bloom, block reflections and cascaded shadows disabled measured 233.3 ms median and 233.4 ms at the 95th percentile. Triangle counts cover the main world pass and exclude the shadow atlas and full-screen passes.

For **7.8 with terrain generator 5**, a separate radius 4 run with the same settings on Chromium 161 and SwiftShader measured **300.0 ms median** and **550.0 ms at the 95th percentile**. It drew 42 of 136 resident meshes and 51,626 triangles, including the river. Both terrain and rendering changed since 7.6. A single software run cannot isolate the cost of the water pass or predict performance on a hardware GPU.

With **water and atmosphere enabled**, two separate runs at radius 4 used the same 800×450 view and Chromium 161 with WebGL 2 and ANGLE SwiftShader. Each drew 42 of 136 resident meshes and 51,626 triangles. Use `--distance=4` for both runs and add `--no-volumetrics` for the second.

| Volumetric light | Median frame | 95th percentile |
| --- | ---: | ---: |
| On | 350.0 ms | 683.3 ms |
| Off | 333.3 ms | 350.1 ms |

The sun continued moving during each run. These are single 40-frame samples on a software renderer. The slowest frames varied substantially, so measure on the intended GPU before choosing settings for a device.

The rasterizer skips back faces on solid terrain and explorers. Both sides of plant leaves and cutouts remain visible.

The renderer combines four packed vertices per face with one shared index buffer. It skips buried faces, culls distant meshes and meshes outside the camera frustum, and submits visible geometry front to back. The client prioritizes nearby terrain and keeps an extra border of CPU blocks for lighting and face checks. On a block edit it rebuilds only meshes that can be affected.

The client builds one shared template per plant appearance, growth stage and level of detail. It draws visible plants in batches using GPU instancing. Each resident plant adds four bytes to its chunk's list of instances. Camera movement changes the draw lists without rebuilding terrain.

The same batches draw [sprigs](../crates/client/src/mesh/foliage/sprig.rs) on selected exposed faces of leaf blocks. Each sprig uses a four-byte instance with an attachment point in sixteenths of a block and a model index. The model fixes the species and face direction. It contains seven folded leaves or nine pine needles. Sprigs shrink from 11 to 18 blocks and are culled at 18. Rust tests check anchors on slopes and inverted pieces, light samples, culling, and removal when an edit covers an exposed face across a chunk boundary.

Each exposed, upright [grass surface](../crates/client/src/mesh/foliage/turf.rs) uses one four-byte instance. Its packed coordinates include the shape, direction and grid size. The [grass shader](../crates/client/src/renderer/grass.wgsl) uses the reflection height table to anchor each blade and skips roots where the block has zero thickness. The wind moves the tips and the finer strands in the ground material. Rust tests check every upright slope in all four directions, the lighting sample above the turf, and removal under water or a covering block across chunk boundaries.

At close range a patch has 100 blades (320 triangles). From 5 to 8 blocks away, 60 shorter blades fade out. The remaining 40 use 80 triangles and fade from 11 to 18 blocks. The separate harvestable long grass uses the plant models below.

| Distance to cell center | Plant geometry | Triangles per mature long grass clump |
| --- | --- | ---: |
| Under 10 blocks | Detailed 3D model | 68 |
| 10 to under 28 blocks | Simplified 3D model | 24 |
| 28 blocks and beyond | Three textured cutouts | 6 |

The targeting and collision rules use the same world data at every distance. The Rust suite checks all 96 combinations of appearance, stage and detail level, including selection bounds and transitions at both distances.

For interactive testing, use **F3** and change the radius in the game menu. The overlay displays a rolling mean frame time, so it can differ from the median in the table.
