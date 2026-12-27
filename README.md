# Voxel42

*Infinite worlds. Infinite possibilities.*

Voxel42 is an open-source 3D voxel sandbox built with Rust, WebAssembly and WebGPU, with a WebGL 2 fallback. Play solo or join friends on a self-hosted server. The game runs in your browser without extensions or a launcher.

[Quick start](#quick-start-on-ubuntu) · [Controls](#controls) · [Monsters](#fighting-monsters) · [Respawning](#respawning) · [Weather](#regional-weather) · [Hosting](docs/hosting.md) · [Roadmap](#development-roadmap)

## Play Sunfall Rift

You start with **10 hearts** on the bank of a river. In a two-player world, your friend starts on the opposite bank. Swim across, build a cedar bridge together or venture beyond the safe crossing to [hunt monsters](#fighting-monsters).

![A cedar bridge across the safe crossing with another explorer on the far bank and ten full hearts in the upper left](docs/sunfall-rift.jpg)

Beyond the crossing, explore [ten biomes](#exploring-biomes) from desert dunes to snowy ridges. Choose a building material and press **P** to browse [48 shapes](#building-and-walking-on-slopes), from gentle ramps to vaulted ceilings. Grow [five kinds of plants](#growing-and-harvesting-plants) or use [water springs](#water-and-swimming) to feed a garden pool. Your builds persist between visits. Voxel42 has its own original textures, environments, explorers and monsters.

### Quick start on Ubuntu

Install stable Rust with [rustup](https://rustup.rs/) and the Ubuntu build tools once.

```sh
sudo apt update
sudo apt install build-essential python3
```

From the repository root, run one of the following commands. Both serve the game on this computer by default.

```sh
make run           # Single-player, with local saves
make multiplayer   # Shared world, with a Rust server and SQLite
```

Open [localhost:8080](http://localhost:8080/) and click the world to look around. Press **Ctrl+C** in the terminal to stop the server. If the port is busy, run `make run PORT=9000` and open [localhost:9000](http://localhost:9000/).

For a multiplayer test on one machine, open the same URL in two browser windows. Each player gets a separate explorer. The server stores the seed and edits in `voxel42-v10.sqlite3`, so the world survives restarts. See [hosting a shared world](docs/hosting.md) for other computers, HTTPS, Docker, Podman, and offline deployment.

The multiplayer server defaults to a **1,024-player limit**. To change it, start the server with `VOXEL42_MAX_PLAYERS=64 make multiplayer`. The online counter shows the whole world. Each browser receives updates for nearby players, monsters and terrain changes. Use the [load test](docs/testing.md#multiplayer-load-test) to check capacity on your hardware.

The first build downloads the Rust WebAssembly target and dependencies. If the matching `wasm-bindgen` CLI is missing, Make installs it under `target/wasm-tools` in this checkout. Later runs reuse the build tools and compiled dependencies.

With Docker installed, you can also build from a clean checkout using `docker build -t voxel42:local .`. The [hosting guide](docs/hosting.md#docker-or-podman-on-linux) shows how to persist a world on disk.

| Command | Result |
| --- | --- |
| `make` or `make build` | Build the browser client without starting a server. |
| `make build CLIENT_PROFILE=performance` | Optimize the browser client for speed. The default release build optimizes for size. |
| `make server` | Build just the Rust multiplayer server. |
| `make image` | Build a Linux container using Docker. Use `make image ENGINE=podman` for Podman. |
| `make setup` | Prepare the WebAssembly target and CLI. |
| `make test` | Run the Rust tests. |
| `make load-test PLAYERS=128 DURATION=15` | Run two 15-second multiplayer scenarios on Linux with Node.js 22. |
| `make standalone` | Build a single file for offline play at `dist/Voxel42.html`. |
| `make clean` | Remove build output and project-local tools. Browser saves are unaffected. |
| `make help` | List the available commands. |

### Deploy to DigitalOcean App Platform

Start a new multiplayer demo using the [deployment template](.do/deploy.template.yaml). The button opens DigitalOcean's setup page so you can review the plan before creating the app.

[![Deploy to DigitalOcean](https://www.deploytodo.com/do-btn-blue.svg)](https://cloud.digitalocean.com/apps/new?repo=https://github.com/define42/Voxel42/tree/main)

**Already have an app?** Use [the app spec](.do/app.yaml) and [update the existing service](docs/hosting.md#fix-an-existing-rust-buildpack-deployment). App Platform discards local SQLite saves when it replaces the container.

### Fighting monsters

**Both spawn points are safe.** Monsters can't enter the 24-block radius around either starting point, even when chasing you. The boundary applies at every height. You can build at the crossing without taking monster damage.

For a first fight, start the game locally and [visit the clearing northwest of spawn](http://localhost:8080/?seed=42&x=-68&z=-94) on seed 42. A **Mireling** lives two blocks north of where you arrive. Look down slightly and watch for it patrolling the clearing.

Aim at its body to see its health. When the crosshair turns gold, you're within striking distance. Left-click or press **Q** to strike once. Hold **X** to keep swinging without digging if your target moves away. On iPad and other touch screens, **tap the crosshair** to strike once or **hold it** to keep swinging. You can also tap **Attack**.

![A fanged green Mireling, an armored Cinderhorn with glowing fissures and a skull-faced Riftwing with purple wings at dusk](docs/monsters.jpg)

**Turn on the speaker in the upper right** to hear nearby monsters, even behind you. Each species has its own warning, attack, pain and death calls. Stereo follows your view, and distant calls fade as you move away. Sound starts muted.

**Bigger monsters take more hits.** Each species has four sizes and eight color palettes. Aim at a monster to check its size and remaining health. Its size also determines which gaps it can fit through. A monster keeps the same size and colors when it returns home.

| Hits to defeat | Small | Regular | Large | Giant | Hearts lost to a melee hit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Mireling | 2 | 3 | 5 | 6 | 1 |
| Cinderhorn | 4 | 5 | 8 | 10 | 2 |
| Riftwing | 3 | 4 | 6 | 8 | 1 |

| Mirelings from small to giant | Cinderhorns from small to giant |
| --- | --- |
| ![Four Mirelings in gold, green, blue and red at sunset](docs/mireling-sizes.jpg) | ![Four Cinderhorns in blue, teal, red and gold](docs/cinderhorn-sizes.jpg) |

**Watch how they approach.** Some rush you, others hesitate or take aim from up to 12 blocks away. Once a monster starts aiming, sidestep or duck behind a solid block. Each projectile costs one heart. Wounded monsters are more likely to flee after a strike. They can turn around and attack again.

- **Mirelings** growl, snap their jaws and spit green venom.
- **Cinderhorns** bellow and lower their horns before charging. At range they hurl burning coals.
- **Riftwings** shriek before diving or firing a bright crystal. Aim between the wings.

Monsters flinch on impact, and cuts deepen as they lose health. Their eyes and markings glow after dark.

**Every monster has a home.** In generated worlds, the seed keeps roughly one in five suitable sites on clear, dry ground, with at most one home per 24×24 area. The same sites stay occupied across visits. Ember Isles has two fixed homes. You can spot monsters out to your terrain view distance (2–8 chunks, or 32–128 blocks), with fog at the horizon.

| Monster | Favorite terrain | Patrol radius | Home on seed 42 |
| --- | --- | ---: | --- |
| Mireling | Meadows and wetlands | 12 blocks | [X −68, Z −96](http://localhost:8080/?seed=42&x=-68&z=-94) |
| Cinderhorn | Savannas and deserts | 16 blocks | [X −70, Z −114](http://localhost:8080/?seed=42&x=-70&z=-110) |
| Riftwing | Mountains and colder forests | 24 blocks | [X 26, Z 48](http://localhost:8080/?seed=42&x=26&z=52) |

The links start you just south of each home. Patrols stay within the listed horizontal distance of home. Ground monsters turn away from drops, water and walls, so terrain can shorten their routes. Riftwings change altitude as they fly.

**To escape a chase**, return to either safe zone, move more than **32 blocks** horizontally from the monster's home or break its line of sight. A monster needs to spot you at close range to start chasing.

Each swing can hit one monster within **3.5 blocks**. Solid walls block attacks in both directions. In [multiplayer](docs/hosting.md#multiplayer-combat), friends fight the same monsters and can't hurt each other. The player who lands the final blow gets credit. The crossed swords beside your hearts show your kill count.

| Landing a hit on a Mireling | A Riftwing over the river |
| --- | --- |
| ![A gold crosshair on the Mireling, two of its three health segments left and ten player hearts](docs/mireling-fight.jpg) | ![A Riftwing swoops into reach as the player faces it with six hearts and one kill](docs/riftwing-fight.jpg) |

### Respawning

**Players return immediately.** Lose your last heart and you reappear on your bank with **10 hearts** and **four seconds of protection**. If someone built over your starting spot, the game looks for a clear spot nearby. Your kill count survives death. Pressing **R** returns you to spawn without healing.

**Fallen monsters stay visible for two minutes.** A defeated monster collapses where it fell. A flying Riftwing drops to the ground. [The bodies](docs/fallen-monsters.jpg) stay silent and harmless. You can aim through them.

**Monsters return home five minutes after death** with full health. The two minutes on the ground count toward those five minutes. A player standing at the home, a new wall or a missing floor can delay the return until the same spot is clear again. The clock keeps running while you're away. Solo saves remember the body and timer across reloads. Multiplayer shares both across players and server restarts when the server keeps its SQLite database.

| The player respawns with ten hearts | The Mireling respawns at full health |
| --- | --- |
| ![The respawn message, ten full hearts and the player's first kill still on the counter](docs/player-respawn.jpg) | ![The Mireling back in its clearing with all three health segments restored](docs/monster-respawn.jpg) |

Your health and kills reset when you reload or reconnect. Your builds stay in the world save.

### Worlds and view distance

- Choose **M → Worlds** to open a single-player seed from 0 to 4,294,967,295. The default is [seed 42](http://localhost:8080/?seed=42). Each seed has its own IndexedDB save for the current browser and origin.
- Select **Ember Isles** to reopen the [original floating islands](docs/ember-isles.jpg) with a separate local save.
- **M → View distance** sets the full-detail radius to 2–8 chunks (32–128 blocks). Lower this first if generating and drawing nearby terrain is slow.
- On seeded worlds, **M → Lighting and weather → Distant terrain** adds a landscape out to 256, 512 (default) or 1,024 blocks. Select **Off** to draw only nearby chunks. Distant hills, water and tree silhouettes come from the seed. Buildings, edits and moving objects appear as their detailed chunks load. This setting leaves the multiplayer subscription and simulation range unchanged.
- **Occlusion culling** skips batches hidden behind solid walls. It is enabled by default. Press **F3** to see frame time, visible and resident meshes, queued columns, total and distant triangles, occluded batches and position. See the [rendering checks](docs/testing.md#distant-terrain-and-occlusion) for a comparison.
- Build and mine across **65,536 levels**, from Y = −32,768 to Y = 32,767 inclusive. Seeded worlds continue underground with stone below Y = −16. Untouched deep rock uses one shared chunk of memory. Ember Isles keeps its open sky beneath the islands.
- Block and chunk addresses use signed 64-bit integers. You can travel to ±9,223,372,036,854,774,783 on X and Z. The engine reserves a small margin at the integer limits for nearby terrain. Player motion and rendering use local offsets to preserve precision.
- Add `x` and `z` to a seeded world URL to start on its surface. Try [a location beyond 2⁵³](http://localhost:8080/?seed=42&x=9007199254740993&z=-9007199254740995&stats) or use `/?multiplayer&x=9007199254740993&z=-9007199254740995` on your server. **R** returns to the original spawn.

### Exploring biomes

In a seeded single-player world, press **M → Worlds** and choose a biome under **Explore this seed**. You arrive on the highest solid block at that location, sometimes in the treetops. **R** takes you back to the river. The picker searches around spawn and lists the biomes it finds. In multiplayer, explore on foot or share the same starting coordinates in a server link.

All ten biomes generate **all [48 block shapes](#block-format)**. The mix depends on the local landscape. Broad slopes rise one block over four cells (14°), riverbanks can rise one over two (26.6°) and sharp ridges rise one per cell (45°). A steep face can rise two blocks in one cell (63.4°) using a pair of stacked wedges. Players and walking monsters can step up or down a quarter-block ledge without jumping.

Look for rounded snowdrifts, rippled desert sand, stone outcrops and channels cut into wetland mud. You may need to explore several areas of a biome to find every piece. Try the [snow slope across a chunk boundary](http://localhost:8080/?seed=42&x=-476&z=-97&weather=clear&stats) and walk east along the four sections of its 14° ramp.

Try the [seed 42 shoreline](http://localhost:8080/?seed=42&x=2&z=-443&weather=clear). Face north toward the water and follow the sand down. The two ramps at X 2, Z −445 and −446 meet halfway up a block. Press **F3** and aim at either piece to inspect its shape. You can mine them individually.

![Ten views of seed 42, from flower meadows and pine forests to snow-covered ridges, wetlands and a sandy coast](docs/biomes.jpg)

With `make run` active, open any of these locations in seed 42.

| Biome | X, Z | What to look for |
| --- | --- | --- |
| Meadows | [−125, 44](http://localhost:8080/?seed=42&x=-125&z=44) | Rolling turf, S-curves, wildflowers and amber trees |
| Autumn forest | [0, −96](http://localhost:8080/?seed=42&x=0&z=-96) | Overlapping red and amber crowns with mushrooms beneath |
| Pine forest | [−143, 139](http://localhost:8080/?seed=42&x=-143&z=139) | Dark, tiered evergreen branches |
| Desert | [96, 92](http://localhost:8080/?seed=42&x=96&z=92) | Wind ripples, dunes, sandstone and branching cacti |
| Savanna | [−47, −103](http://localhost:8080/?seed=42&x=-47&z=-103) | Terraces, acacia canopies, golden grass and thorn bushes |
| Mountains | [216, −71](http://localhost:8080/?seed=42&x=216&z=-71) | Stacked steep slopes, stone shelves and snowy peaks |
| Snowlands | [−168, 176](http://localhost:8080/?seed=42&x=-168&z=176) | Rounded drifts and white-capped pines |
| Wetlands | [−44, 136](http://localhost:8080/?seed=42&x=-44&z=136) | Hollows, intersecting channels, willows and reeds |
| Tropical forest | [192, −162](http://localhost:8080/?seed=42&x=192&z=-162) | Tall green crowns, hanging vines and thick undergrowth |
| Coast | [71, −415](http://localhost:8080/?seed=42&x=71&z=-415) | Sandy beaches, palms and rocky headlands |

Press **F3** to inspect the original terrain under your feet. Elevation is the top terrain cell's Y before trees, water and player edits. Temperature, humidity, continentalness and erosion are indices from 0 to 100. Higher continentalness favors inland terrain. Low erosion allows sharper ridges, and higher elevations cool the local climate.

The [climate fields](crates/world/src/terrain/climate.rs) guide [slope selection](crates/world/src/terrain/relief.rs) and [small landforms](crates/world/src/terrain/relief/landform.rs). Adjacent chunks sample the same quarter-block heights along a shared edge. The spawn valley keeps its original river crossing. The browser and server use the same Rust code and integer coordinates. The database only needs the seed, version and player changes to reconstruct the landscape.

### Regional weather

Rain at the crossing can turn to snow as you travel into colder country. Clouds soften the sunlight and its reflection on the river. Fog obscures distant hills, especially in the valleys. Stand under a solid roof to shelter from rain or snow. Mine an opening and watch the drops fall through.

| Rain at the crossing | Snow in the Snowlands |
| --- | --- |
| ![Rain streaks over the river and a glowing crystal on the opposite bank](docs/weather-rain.jpg) | ![Snow falling between white-capped pines at the same time on seed 42](docs/weather-snow.jpg) |

**Nearby players share the weather.** Every 96 blocks the game samples the original climate to decide how wet or cold the region is. Forecasts blend gradually between neighboring regions and repeat each [20-minute day](#day-and-night). On seed 42 at noon it rains at the crossing, snows at X −168, Z 176 and stays dry in the desert at X 96, Z 96. Check **F3** for local conditions.

Uncheck **M → Lighting and weather → Show clouds** to hide clouds in the sky and reflections and remove their dimming effect. This preference is saved on your device. Rain, snow and fog still follow the forecast.

Uncheck **M → Lighting and weather → Show fog** to remove distance haze and weather fog on this device. This makes the outer edge of the landscape and changes in terrain detail easier to see. Rain, snow, clouds and light shafts keep their own settings. The shared forecast stays the same.

**Try it in single-player.** Open **M → Lighting and weather → Weather** or use the local preview links for [clear skies](http://localhost:8080/?weather=clear), [clouds](http://localhost:8080/?weather=cloudy), [rain](http://localhost:8080/?weather=rain), [snow](http://localhost:8080/?weather=snow) and [fog](http://localhost:8080/?weather=fog). Select **Regional** to return to the current forecast. Time and weather previews work independently. Neither changes your save. Multiplayer always follows the shared forecast.

### Pre-production compatibility policy

Voxel42 supports only the current save format, terrain generator and multiplayer protocol during development. Breaking changes can require a fresh world. We keep version checks and skip automatic migrations.

**Generator 10 and multiplayer protocol 20 start fresh seeded worlds.** The new slopes change ground heights, so older seeded edits stay in their previous databases. The default paths change automatically. If you set `VOXEL42_DB`, choose a new file. [Deploy the browser and server together](docs/hosting.md#upgrading-a-shared-world) and reload open tabs. Ember Isles keeps its existing map and local save.

### Lighting a shelter

For even lighting under trees, open **M → Lighting and weather** and uncheck **Terrain shading**. This gives covered ground, interiors and caves the same skylight as open ground. It suspends ambient occlusion, leaf filtering, cascaded shadows and light shafts until you turn shading back on. Uncheck **Crystal lighting** separately to stop sun crystals glowing and lighting nearby surfaces. Both settings start on.

For lighter shade while keeping directional shadows, enable **Leaf light transmission** to brighten the ground under trees. Leaves filter skylight to level 14 of 15 and still cast directional shadows. Uncheck **Ambient occlusion** to remove extra shading where blocks meet. Both choices are saved on this device. By default, leaf transmission is off and ambient occlusion is on.

Build a roof and walls around a space, then select **5** and place a **sun crystal**. Its turquoise light spreads through open cells, around corners and across chunk boundaries. Remove it with **Q**, then open a hole in the roof to compare the daylight. Press **F3** to see the skylight and red, green and blue levels at eye height. Each ranges from 0 to 15.

![A crystal lights a slate staircase while two skylights illuminate the planted beds in the cedar hall](docs/crystal-hall.png)

The [lighting test](docs/testing.md#dynamic-lighting) builds this hall. Direct skylight reaches the bottom of an open shaft at full strength. Indirect skylight and crystal light lose one level per block. Plants let light through. By default each solid piece, including a ramp or corner, blocks its whole cell. Leaf light transmission lets vertical skylight through foliage only. Directional shadows follow the slope geometry.

The client calculates light from the blocks in view and their neighbors. It stores four 4-bit channels separately from the 32-bit block. The server sends the time of day. Clients derive the light levels from the blocks, so a change in sunlight needs no extra save data or per-block messages.

### Material finishes

All **18 solid materials** now have procedural surfaces on WebGPU and WebGL 2. Existing worlds pick up the finishes automatically. Toolbar icons keep their pixel art.

Build a low wall of slate, add a ramp at one end and follow the turquoise vein around the corner. Up close you can see thin layers of rock and tiny mineral flecks. Step back and the fine grain fades so the layers stay readable.

![Nine in-game walls and ramps showing slate, sandstone, cedar, grass, dry grass, soil, sand, snow and mud](docs/surfaces.jpg)

The [surface shader](crates/client/src/renderer/surfaces.wgsl) draws these nine finishes from the position on each face. Sand has wind ripples, sandstone has bands of sediment, snow has ice crystals and mud has smooth wet patches. Grass and dry grass meet the soil along an uneven fringe. Cedar fibres follow the beam and [growth rings connect across blocks](#building-with-connected-cedar).

![The same tree with natural bark and with placed cedar, above close views of clay brick, sun crystal, moss and flowering cacti](docs/finishes.jpg)

- **Cedar** grows with ridged bark, knots, cracks and patches of moss. Mine a trunk and place cedar with **3** in the gap to see the smoother timber. Cut ends show growth rings in both cases.
- **Clay brick** forms staggered rows with recessed mortar. Build a wall with **6** to see how the rounded edges, firing colours and cracks vary from brick to brick.
- **Sun crystal** has polished facets and fine fractures. Walk around a crystal to see the inner layer shift as highlights travel across it. The [crystal shader](crates/client/src/renderer/crystal.wgsl) simulates depth while the block stays opaque.
- **Moss** has soft fibres and damp patches. Loose strands hang from exposed faces and sway in the wind.
- **Cacti** have vertical ribs lined with gold spines. Look for pink blossoms on some upright tips in the [desert](http://localhost:8080/?seed=42&x=96&z=96).

The [3D strands, spines and blossoms](crates/client/src/mesh/foliage/fringe.rs) fade out between 11 and 18 blocks away. Mining the block removes them too. They have no separate collision or saved state. Sloped cactus pieces keep only the [surface detail](crates/client/src/renderer/finishes.wgsl).

Uncheck **M → Lighting and weather → Fancy block textures** to use the 16×16 pixel art from the block icons in place of procedural patterns and surface relief. Lighting and reflections keep their own settings. The choice is saved on this device.

Lay a path of slate beside grass and cedar. Look along the path toward the low sun, then walk around it. The warm highlight travels across the slate, follows the rings in the wood and spreads into a faint sheen on the grass. Place a sun crystal to see the light catch its polished facets. Press **F3** and aim at a nearby block to inspect its base roughness and metallic value.

![Sunlight reflected on a slate walkway between cedar beams, flowers and faceted sun crystals](docs/pbr.png)

The [material registry](crates/client/src/pbr.rs) defines the finish of each solid and plant species. A ramp or corner inherits the finish of its base material. Roughness ranges from 0% for a perfectly smooth surface to 100% for a very rough surface. Sun crystals start at 8%, slate at 65%, cedar at 75% and grass at 95%. All current materials are nonmetallic.

Both WebGPU and WebGL 2 use the same [physically based shading](docs/testing.md#material-rendering). Surface normals follow the geometry and fine details such as brick mortar, wood grain and mineral veins. Slate and sun crystals also reflect [nearby blocks](#reflections-and-ambient-occlusion).

### Sunlight and shadows

Open **M → Lighting and weather** in single-player. Place a pillar beside a path, switch between **Morning** and **Evening**, and watch its shadow cross the path. Mine the pillar to see sunlight return. Choose **Midnight** to see how the path looks in moonlight. Select **Day and night** to resume the cycle.

![The sun framed by a ring of slate, brick and sun crystals above a garden path](docs/sun-garden.png)

- **Exposure** adjusts brightness from 0.5× to 2×. High dynamic range (HDR) rendering keeps the sun and crystal highlights bright until tone mapping fits them to the screen.
- **Anti-aliasing** smooths stair steps on diagonal edges. Turn it off for crisp pixel-art edges or to reduce work at high resolutions.
- **Bloom** adds a soft glow around the brightest highlights. Try toggling it beside a crystal in a dark shelter.
- **Cascaded shadows** give nearby terrain finer shadow detail than distant terrain. Blocks and other players cast shadows. Small plants receive shadows and keep their soft contact shading at the roots.

The browser remembers exposure, anti-aliasing, bloom, shadows, block reflections and volumetric light when local storage is available. Press **F3** to see the HDR format, shadow, reflection and light ray settings, current time, and sun or moon elevation. On slower devices, try disabling volumetric light, reflections or bloom and lowering view distance.

### Day and night

A full day takes **20 real minutes**. The sun rises in the east at 06:00 and sets in the west at 18:00. At dusk the stars appear, the moon takes over the shadows, and sun crystals keep lighting the ground around them.

For constant daylight, enable **M → Lighting and weather → Fixed daylight** and choose an hour from 07:00 to 17:00. It starts at noon. Your device remembers the setting. The clock and weather keep running for everyone, and turning it off restores the current time or your previous preview.

In a shared world, the server controls time. Players share the same time of day, including after a late join or server restart. In single-player, the day starts shortly after sunrise each time you open the world. You can freeze the light for building or screenshots. These previews leave your save unchanged.

![The moon rises above a cedar garden while crystal lamps reflect in the slate path](docs/moon-garden.png)

### Reflections and ambient occlusion

Build a slate floor with **2**, then place a pillar topped with a sun crystal using **5**. Look down at the floor and toggle **M → Lighting and weather → Block reflections**. Even when the lamp is outside your view, its reflection moves as you walk. Mining it removes both its reflection and its glow.

Slate and sun crystals trace reflections of nearby solid blocks up to 10 blocks along a reflected ray. The effect fades with distance. Plants and explorers are outside this first version of the reflection pass. Ambient occlusion darkens surfaces where blocks meet. Sloped and upside-down pieces now leave more light in open corners than a full cube. See the [rendering tests](docs/testing.md#day-night-and-reflections) for examples.

### Atmosphere and volumetric light

Open **M → Lighting and weather** in single-player, choose **Low sun · North** and look north through a gap between trees. As the sun shines through, the air in the gap catches the light. Place a block across the opening to cut off the beam, then mine it to let the light back through.

![Early sunlight streams through a cedar arcade and reflects in a garden pool beside a flower-lined path](docs/light-garden.jpg)

The sky turns from warm peach at sunrise to blue overhead at midday. Clouds drift and change shape, even when you hold the sun still. In multiplayer, their motion follows the shared clock. Look for their reflections on the [river](#water-and-swimming). Distant hills fade into haze, which thins as you climb.

**Volumetric light** controls the shafts of sunlight and fainter moonlight. It requires **Cascaded shadows**. Turning shadows off pauses the effect and preserves your preference. The sky, clouds and distance haze remain visible either way. See the [atmosphere tests](docs/testing.md#atmosphere-and-volumetric-light) for how the renderer handles nearby walls, sealed rooms and high altitudes.

### Water and swimming

From the [seed 42 spawn](http://localhost:8080/?seed=42), walk straight ahead into the river. Hold **C** to dive or **Space** to rise. Release both to float. Swim toward the sandy ramps on either bank and hold **Space** as you climb out. On a touch screen, use **↓** and **↑** in the water.

![Sunrise over a pool with a stepped waterfall, a cedar pier and sun crystals reflected in the water](docs/water-garden.jpg)

**Build a waterfall.** Select **Water spring** with **=** or the blue toolbar slot. Aim at the top of a ledge and press **E** or tap **Pour**. A spring flows down open drops first and spreads sideways where supported. Each path travels up to seven cells. Build a wall to divert it, dig a channel to guide it or aim at the spring and press **Q** or tap **Scoop** to drain it. Streams can wash away plants.

On sloped banks, water covers the low part of each ramp or corner up to the waterline. Try the [sandy inlet on seed 42](http://localhost:8080/?seed=42&x=49&z=-422) and turn south. The water and sand share a cell. To scoop water, aim at a water block beside the slope. To mine the sand, select a building material.

Generated rivers and lakes hold still water. You can scoop it one cell at a time. Only springs feed streams, so digging under a lake leaves the surrounding water in place. Select a building material to mine the bed through the water or replace water with a block. In multiplayer, everyone nearby sees the same flow and the server saves it with the edit.

Look straight down to see the shallows, then lower your viewing angle to see the sky and banks reflected in the ripples. The water absorbs more red light with depth. **M → Lighting and weather → Block reflections** toggles reflections of nearby solid blocks. Sky reflections and refraction stay on. See the [water tests](docs/testing.md#water-and-swimming) for the rendering and gameplay checks.

### Grass in the wind

Visit the [meadow](http://localhost:8080/?seed=42&x=-125&z=44) or the [savanna](http://localhost:8080/?seed=42&x=-47&z=-103). Look across a hillside to see the breeze pass through short green blades or golden straw. The tips bend with the trees, moving a little farther in rain and snow. The roots stay on the ground, even on a sloping corner.

Open **M → Lighting and weather** and uncheck **Show short grass and straw** to hide the small blades on green and dry grass blocks. Planted grass and crops stay visible.

**Grass and straw animation** controls the sway of short grass, long grass, reeds and wheat. **Leaf animation** controls trees and bushes. All three settings start on and are saved on this device.

![The meadow before and after adding short grass, with views of a grassy slope and golden straw](docs/grass.jpg)

Short grass is part of the ground. You can build and plant through it. The taller **Long grass** clumps grow separately and can still be harvested one at a time. When you cut a clump, the short blades underneath remain.

### Growing and harvesting plants

Select **7** for wildflowers, **8** for mushrooms, **9** for berry bushes, **0** for wheat or **−** (minus) for long grass. Aim at a clear, flat patch of grass, dry grass, soil or mud and press **E**, right-click or tap **Plant**. Seeds are unlimited.

![Five 3D plants growing side by side in Sunfall Rift, from a wildflower on the left to long grass on the right](docs/vegetation.png)

Plants grow through four stages, advancing every 15 seconds. After **45 seconds**, aim at the plant and press **Q**, left-click or tap **Harvest**. The ground stays intact. The number on each toolbar icon counts your harvests this session. Removing a young plant, digging up its support or building over it earns no harvest.

Aim at the taller blades until you see **Long grass**, then press **Q** or left-click. Each clump occupies one cell above the ground. Its neighbors stay in place and the harvested clump stays gone after reloading. Select **−** and press **E** to replant it.

You can walk through all five plants. In seeded worlds and Ember Isles, wild long grass, wildflowers, mushrooms and berry bushes now occupy about **one in five** of their former sites. Plants you grow yourself, trees and cacti are unaffected. Players plant all wheat. Nearby plants have individual 3D blades, petals, caps, berries and ears of wheat. The wind moves the stems while their roots stay fixed. Long grass grows as reeds on mud and golden blades on dry grass. Berry bushes on dry grass have thorny branches. These plants keep their usual harvest counts and growth stages.

Solo plants grow while the world is open. Multiplayer plants grow while the server runs, even when everyone is away. Saves keep the last completed stage. Reloading a solo world or restarting the server starts a fresh 15-second interval for any unfinished stage.

### Tree canopies

Visit the [autumn forest](http://localhost:8080/?seed=42&x=0&z=-96) or the [pine forest](http://localhost:8080/?seed=42&x=-143&z=139). Look toward the sun through the edge of a crown. Light comes through the thin tips, and the leaves move together in the wind. Rain and snow make them sway a little farther.

![An amber tree in Voxel42 and close views of green, amber, red, pine and acacia foliage](docs/foliage.jpg)

The [canopy shader](crates/client/src/renderer/canopy.wgsl) draws overlapping green, amber and red leaves with veins, sprays of pine needles and paired acacia leaflets. Their patterns continue across blocks, ramps and corners. For a closer look, select **4** and build a row of amber leaves.

Nearby crowns have small, folded 3D leaves on exposed faces. They fade into the canopy between 11 and 18 blocks away. You can walk through the tips and aim at the solid blocks behind them. Mining a leaf block also removes its sprigs. The world stores the same block data as before.

### Building with connected cedar

Select **3** and place one upright cedar block where you want the centre of the trunk. Add a block against each of its four sides, then fill the four corners. Leave the orientation unchanged. The resulting 3×3 square has one set of growth rings. Mine the centre to expose the inside. The rings stay in place, even after saving and reloading.

[See the nine blocks together](docs/connected-cedar.png) and [after removing the centre](docs/mined-cedar.png).

| Material mapping | Blocks | Effect |
| --- | --- | --- |
| Connected | Cedar | Face neighbours with matching orientation share grain across cubes, slopes and chunk boundaries. Turn or roll the next piece to start a separate beam. |
| Continuous | Grass, dry grass, slate, soil, sand, snow, mud and sandstone | Colour patches, soil detail and rock veins follow the terrain through neighbouring blocks and sloping faces. |
| Continuous | Green, amber, red and acacia leaves, pine needles | Leaf patterns and wind follow the crown across block and chunk boundaries. |
| Continuous | Clay brick, sun crystal, moss and cactus | Mortar, facets and moss continue across adjoining faces. Cactus ribs run up the stem and each cut end has its own radial pattern. |

Extending a trunk keeps its original centre. When a new piece joins two separate builds, the smaller group takes the larger group's grain. A directly adjoining generated tree keeps its own grain. To bound work during a merge, groups larger than 4,096 pieces keep their existing centres. This limit only affects joining separate groups. You can keep extending a single trunk.

### Building and walking on slopes

Select a solid material with **1–6**. Press **P** or tap **Shapes** to see all 48 pieces in that material. Choose one, press **G** to turn it, then use **E** or **Place**. Press **T** to flip a slab, curve, shallow ramp or steep ramp for an underside. **B** cycles through the cube, ramp and two corner types. **V** changes the slope segment or slab thickness.

![A brick ramp rises between sandstone steps to three arches, with domes and a barrel roof](docs/shapes.jpg)

The [gallery scene](tools/shapes.mjs) shows several ways to join pieces.

- **14° approach** — Lay segments **1/4** through **4/4** in order on the same level. Point the thick ends uphill. The four pieces rise one block in total.
- **Slab steps** — Place **¼**, **½** and **¾** slabs beside each other, then a cube. Each cell holds one piece.
- **63.4° buttress** — Put the upper piece directly **above** the lower piece, facing the same way. The pair rises two blocks in one block of horizontal distance.
- **Arches and roofs** — Flip a **Channel** over a doorway or a **Vault** over a crossing. Use **Barrel** pieces along the roof and cap pillars with **Domes**.

For a **26.6°** hillside, place a lower and an upper ramp in consecutive cells on the same level. Inner corners turn around a hollow and outer corners wrap a ridge. Aim at a slope to build above it, at an underside to build below it, or at an exposed vertical face to build beside it. You can aim through the empty part of a piece.

Try the [hill near the crossing](http://localhost:8080/?seed=42&x=5&z=-1&stats) and hold **W** to walk up three levels without jumping. Beyond the valley, explore [naturally shaped hills and shores](#exploring-biomes). Tree crowns use shallow pieces on top and flipped pieces underneath. All 48 shapes are available for building in both seeded worlds and Ember Isles.

### Block format

Each voxel is one unsigned 32-bit integer. The [world registry](crates/world/src/block.rs) assigns each material one ID, regardless of its shape. All **18 solid materials** support the same **48 shapes**, giving **864 combinations** before rotation. Air, plants and water have separate rules.

| Bits | Field | Meaning |
|---|---|---|
| 0–15 | Block ID | 65,536 possible IDs, with 25 currently assigned |
| 16–20 | State | 32 values per ID, with narrower ranges for plants and water |
| 21–25 | Orientation | 24 cube rotations, four directions for other pieces and four additional flipped poses for shapes 4–47 |
| 26–31 | Shape | 64 codes, with 0–47 implemented and 48–63 reserved |

Bit 0 is the least significant bit. For valid fields, the packed value is `id | (state << 16) | (orientation << 21) | (shape << 26)`. Rust checks the fields before packing. JavaScript uses unsigned 32-bit reads and writes for blocks on the wire.

| IDs | Materials in order |
|---|---|
| 0 | Air |
| 1–6 | Meadow grass, slate, cedar, amber leaves, sun crystal, clay brick |
| 7–12 | Soil, red leaves, moss, sand, snow, dry grass |
| 13–18 | Mud, pine needles, green leaves, cactus, acacia leaves, sandstone |
| 19–23 | Wildflower, mushroom, berry bush, wheat, long grass |
| 24 | Water |

Air always has value 0. Plants and water use shape and orientation 0. Plant states 0–3 track growth. Water state 0 is still water, 1 is a spring and 2–8 encode increasing distance from a spring. The toolbar offers six solid materials, five plants and a spring.

The [shape registry](crates/world/src/block/shape.rs) lists slope pieces in groups of three, always in ramp, inner corner, outer corner order. Segments run from lowest to highest.

| Codes | Pieces |
|---|---|
| 0 | Cube |
| 1–3 | 45° slopes |
| 4–9 | 26.6° slopes, lower and upper |
| 10–21 | 14° slopes, four consecutive segments |
| 22–27 | 63.4° slopes, lower and upper |
| 28–30 | Quarter, half and three-quarter slabs |
| 31–36 | Rounded slopes followed by concave cove slopes |
| 37–39 | Barrel, dome, round corner |
| 40–42 | S-curve slopes |
| 43–47 | Channel, bowl, wave, saddle, vault |

For example, amber leaves always use ID 4. An east-facing upper outer corner uses shape 9 and orientation 4. Flip it to hang from the ceiling and only the orientation changes, from 4 to 6. Press **F3** and aim at a block to see the ID, state, orientation and shape.

Cube orientation is `4 × facing + roll`. Facing runs from 0 to 5 in the order north (−Z), east (+X), south (+Z), west (−X), up (+Y), down (−Y). Roll counts clockwise quarter turns as seen from outside the front face. Upright pieces use 0, 4, 8 and 12. Flipped pieces use 2, 6, 10 and 14. Values 24–31 are reserved.

A 16×16×16 chunk uses 16 KiB for block values. Saves store the latest edit at each changed coordinate, so unmodified terrain takes no space in the edits table. Connected cedar keeps two signed 16-bit offsets from the trunk axis as separate [material data](crates/world/src/material.rs). A cross-section can extend from −32,768 to +32,767 cells on each local axis. Beyond that a new centre starts.

### Build without Make

With stable Rust, rustup, and Python 3 installed, run these commands from the repository root in a POSIX shell.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
./build.sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory web
```

Open [localhost:8080](http://localhost:8080/). The client tries WebGPU first and falls back to WebGL 2. Open the game menu to see which renderer is active, or [force WebGL 2](http://localhost:8080/?backend=webgl) for testing.

For offline play, run `python3 tools/standalone.py` after building. Open the resulting `dist/Voxel42.html` in your browser. The file includes the WebAssembly client, shaders, textures, and audio. No server or network connection is required to play it.

### Controls

| Action | Keyboard and mouse |
| --- | --- |
| Move, sprint, jump | WASD, hold Shift, Space |
| Swim up or dive | Hold Space or C |
| Choose water spring | = (equals) |
| Pour or scoop with the spring selected | Right click or E to pour, left click or Q to scoop |
| Look around | Mouse, drag, or arrow keys |
| Choose a building material or plant | 1–6 for materials, 7, 8, 9, 0 or − for plants, scroll, or click a slot |
| Browse all 48 block shapes | P |
| Cycle through cube, ramp and corners | B |
| Change slope grade, segment or slab thickness | V |
| Turn the selected piece | G |
| Roll a cube 90° or flip a supported piece | T |
| Strike a monster under the crosshair | Left click or Q, hold X for repeated attacks |
| Break, remove or harvest | Left click or Q |
| Place a block or plant | Right click or E |
| Visit a biome in single-player | M → Worlds |
| Return to spawn without healing | R |
| Release the mouse | Esc |
| Controls, game menu, fullscreen | H, M, F |
| Show biome, climate, weather, time, graphics settings, block details and frame timings | F3 |

On touch screens, use the left stick to walk and swipe the world to look around. The game keeps the view at 1× during pinches and rapid taps. Holding a control or swiping across the display keeps game labels unselected. You can still select and paste the world seed in **Menu → Worlds**. Tap **Shapes** to browse all pieces. Tap the grade to change segments or slab thickness, the direction to turn, or **Flip** to shape an underside. Aim the crosshair at a nearby block, then tap **Break** or **Place**. When you aim at a monster, **Break** changes to **Attack**. You can also tap or hold the center of the screen to attack. A missed center tap leaves blocks intact.

For single-player, a local file and a hosted copy can have separate saves. If browser storage is unavailable, the game runs in session-only mode. In multiplayer, nearby players see changes after the server saves them to SQLite. Players arriving later receive the latest edits for the area.

### Development

- `crates/world` contains the browser-independent world, 16×16×16 chunks, player physics, block targeting and the shared combat simulation.
- `crates/client` contains the Rust WebAssembly client, chunk meshing, pixel art, wgpu renderer, and WGSL shaders.
- `crates/server` serves the client, checks proposed edits against the current world, and sends binary WebSocket updates to players watching the affected area.
- `web` contains the browser controls, interface, audio, and local storage. The build generates `web/pkg`.

Run `make test` for the simulation, meshing, texture, shader, and server tests. See [monster combat and respawn](docs/testing.md#monster-combat-and-respawn) for the solo, multiplayer and offline browser checks, or [browser tests and frame timings](docs/testing.md) for the bridge test and benchmark. After Rust or shader changes, run `make build` and refresh the browser.

### Multiplayer scaling

The first three multiplayer scaling phases run in one Rust server per world.

| Phase | Implementation | Load test target |
| --- | --- | ---: |
| 1 | Configurable player limit, automatic connection and load tests | 64 |
| 2 | Distance-based player updates and subscriptions to edited terrain | 128 |
| 3 | Binary messages, relative positions and batched updates | 256 |

These targets measure simulated clients. Capacity depends on the host, storage, network and how many players gather in one place. See [server configuration](docs/hosting.md#configuration) and [test methodology](docs/testing.md#multiplayer-load-test).

## First playable milestone

**Two players follow the same link, build a bridge together, and return the next day to cross it.**

The Phase 6 browser test covers the following sequence. It restarts the server immediately to check persistence across sessions.

1. Both players open the same URL and join the same procedurally generated world.
2. They build from opposite sides of a ravine. Each player sees the other place and remove blocks as they work.
3. Both players disconnect. The host restarts the server.
4. The next day, both players reopen the link and walk across the bridge they built.

## Project objectives

- Deliver high-performance, GPU-accelerated 3D graphics.
- Generate practically unlimited worlds procedurally.
- Let players reshape or destroy every part of the environment.
- Support single-player and cooperative multiplayer gameplay.
- Run across platforms in modern web browsers.
- Make game servers easy to self-host in containers.
- Keep the code open source and free of proprietary game engine dependencies.
- Support isolated and air-gapped deployments.

## Architecture principles

- **Server authority.** In multiplayer, the server validates player actions, resolves conflicting edits, and sends the results to clients.
- **Deterministic terrain.** The same world seed, coordinates, and generator version must produce the same initial terrain.
- **Chunk storage and streaming.** Divide the world into chunks. Load nearby chunks as players move, save edits, and unload distant chunks.
- **Shared Rust libraries.** Share block definitions, world generation, and network message types between the browser client and the server.
- **One simulation for both modes.** Run the same gameplay rules locally for single-player and on the server for multiplayer.
- **Independent hosting.** Bundle the game assets and let hosts run every required service on an isolated network.
- **Versioned saves.** When terrain generation changes incompatibly, bump the save format and multiplayer protocol together. Update the default save names and the [compatibility policy](#pre-production-compatibility-policy).

## Technology stack

| Component | Technology |
| --- | --- |
| Client engine | Rust |
| Browser runtime | WebAssembly |
| Graphics API | wgpu / WebGPU |
| Graphics fallback | WebGL 2 |
| Shaders | WGSL |
| Multiplayer server | Rust |
| Communication | Binary WebSockets over TLS (WSS) |
| Optional future transport | WebTransport |
| Local saves | IndexedDB |
| Server storage | SQLite / PostgreSQL |
| Deployment | Docker / Podman |
| Source control | GitHub |

## Development roadmap

The prototype implements the goals for Phases 1–6. See [the hosting guide](docs/hosting.md) for multiplayer limits and [the tests](docs/testing.md) for what has been verified.

**Phase 7 is in progress.** [Vegetation](#growing-and-harvesting-plants) and milestones 7.1 through 7.8 are playable. Milestone 7.9 now includes [ten biomes](#exploring-biomes) and [regional weather](#regional-weather).

| Milestone | Feature | Status |
| --- | --- | --- |
| 7.1 | [Dynamic lighting](#lighting-a-shelter) | Playable |
| 7.2 | [Physically based materials and surface normals](#material-finishes) | Playable |
| 7.3 | [HDR, tone mapping and bloom](#sunlight-and-shadows) | Playable |
| 7.4 | [Moving sunlight and cascaded shadows](#sunlight-and-shadows) | Playable |
| 7.5 | [Synchronized day and night](#day-and-night) | Playable |
| 7.6 | [Block reflections and ambient occlusion](#reflections-and-ambient-occlusion) | Playable |
| 7.7 | [Atmosphere and volumetric light](#atmosphere-and-volumetric-light) | Playable |
| 7.8 | [Water and swimming](#water-and-swimming) | Playable |
| 7.9 | Biomes and weather | In progress |
| 7.9.1 | [Seeded climate, sloped terrain and biome vegetation](#exploring-biomes) | Playable |
| 7.9.2 | [Weather shared by players in the same region](#regional-weather) | Playable |
| 7.9.3 | Wind and vegetation movement during weather changes | Next |
| 7.9.4 | Material response to weather | Planned |
| 7.9.5 | Environmental audio | Planned |
| 7.9.6 | Performance and multiplayer verification across weather conditions | Planned |
| 7.10 | Underground environments | Planned |

| Phase | Focus | Completion goal |
| --- | --- | --- |
| 1 | Browser rendering | Compile the Rust client to WebAssembly. Use wgpu to render a textured voxel with WebGPU and verify the WebGL 2 fallback. |
| 2 | First-person movement | Walk, look around, and jump on a test platform without passing through solid blocks. |
| 3 | Chunk rendering | Mesh adjacent chunks, skip hidden faces, and measure frame times as the view distance increases. |
| 4 | Procedural terrain | Generate terrain from a seed, stream chunks during exploration, and reproduce the same terrain on return. |
| 5 | Editing and local saves | Place and remove blocks, close the browser, and reload the edited world from IndexedDB. |
| 6 | Persistent multiplayer | Synchronize and save edits over secure WebSockets. Pass the [bridge test](#first-playable-milestone) on an isolated network with a dedicated Rust server running in a container. |
| 7 | Environments | Explore distinct biomes with lighting, water, and vegetation. |
| 8 | Crafting and survival | Hearts, damage and automatic respawn are playable. Resource gathering, inventory and crafting are planned. |
| 9 | Creatures and gameplay | [Three original monsters and co-op combat](#fighting-monsters) are playable in solo and shared worlds. |
| 10 | Modding and community tools | Let hosts install a mod, manage player permissions, and back up and restore a shared world. |

## Ideas to explore

These are candidates for future experiments beyond the current milestones.

- Dynamic ecosystems that respond to weather, seasons, and player activity.
- Geological layers with distinct underground environments.
- Mechanical and electrical systems that players can build and connect.
- Settlements that continue to evolve between visits.
- Programmable blocks that run sandboxed WebAssembly.
- World exports that players can share and host independently.
