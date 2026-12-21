# Voxel42

*Infinite worlds. Infinite possibilities.*

Voxel42 is an open-source multiplayer 3D voxel sandbox game designed to run directly in modern web browsers using Rust, WebAssembly, and WebGPU. Playing will require no installation, browser extensions, or dedicated launcher.

Players will be able to explore procedurally generated worlds, craft tools, build shelters, and survive on their own or with friends. Each world will be fully destructible and persistent, saving players’ changes between sessions.

Voxel42 will have its own visual identity, with original textures, creatures, environments, and gameplay mechanics.

## Play the Ember Isles prototype

Explore a small group of floating islands in single-player. Cross the timber bridge, climb the stone arch, or build a path to another island. The prototype includes six building materials, collision detection, and local saves. The map is finite. Multiplayer and terrain streaming are still on the roadmap.

![Ember Isles at sunset, with a timber bridge, glowing crystals, and autumn trees](docs/ember-isles.jpg)

### Quick start on Ubuntu

Install stable Rust with [rustup](https://rustup.rs/) and the Ubuntu build tools once.

```sh
sudo apt update
sudo apt install build-essential python3
```

From the repository root, start the game with one command.

```sh
make run
```

Open [localhost:8080](http://localhost:8080/) and click the world to look around. Press **Ctrl+C** in the terminal to stop the server. If the port is busy, run `make run PORT=9000` and open [localhost:9000](http://localhost:9000/).

The first build downloads the Rust WebAssembly target and dependencies. If the matching `wasm-bindgen` CLI is missing, Make installs it under `target/wasm-tools` in this checkout. Later runs reuse the build tools and compiled dependencies.

| Command | Result |
| --- | --- |
| `make` or `make build` | Build the browser client without starting a server. |
| `make setup` | Prepare the WebAssembly target and CLI. |
| `make test` | Run the Rust tests. |
| `make standalone` | Build a single file for offline play at `dist/Voxel42.html`. |
| `make clean` | Remove build output and project-local tools. Browser saves are unaffected. |
| `make help` | List the available commands. |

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
| Look around | Mouse, drag, or arrow keys |
| Choose a material | 1–6, scroll, or click a slot |
| Break or place a block | Left or right click, or Q or E |
| Return to spawn | R |
| Release the mouse | Esc |
| Controls, game menu, fullscreen | H, M, F |

On touch screens, use the left stick to walk and swipe the world to look around. Aim the crosshair at a nearby block, then tap **Break** or **Place**.

Block edits are saved in IndexedDB for the current browser and origin. A local file and a hosted copy can have separate saves. If storage is unavailable, the game runs in session-only mode.

### Development

- `crates/world` contains the browser-independent world, 16×16×16 chunks, player physics, and block targeting.
- `crates/client` contains the Rust WebAssembly client, chunk meshing, pixel art, wgpu renderer, and WGSL shaders.
- `web` contains the browser controls, interface, audio, and local storage. The build generates `web/pkg`.

Run `make test` for the native simulation, meshing, texture, and shader tests. After Rust or shader changes, run `make build` and refresh the browser.

## First playable milestone

**Two players follow the same link, build a bridge together, and return the next day to cross it.**

The goal for the end of Phase 6 is to pass this test in two separate browsers.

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
- **Versioned saves.** Record the save format and terrain generator versions with each world. Provide migrations when the format changes to preserve existing worlds.

## Technology stack

| Component | Technology |
| --- | --- |
| Client engine | Rust |
| Browser runtime | WebAssembly |
| Graphics API | wgpu / WebGPU |
| Graphics fallback | WebGL 2 |
| Shaders | WGSL |
| Multiplayer server | Rust |
| Communication | Secure WebSockets (WSS) |
| Optional future transport | WebTransport |
| Local saves | IndexedDB |
| Server storage | SQLite / PostgreSQL |
| Deployment | Docker / Podman |
| Source control | GitHub |

## Development roadmap

| Phase | Focus | Completion goal |
| --- | --- | --- |
| 1 | Browser rendering | Compile the Rust client to WebAssembly. Use wgpu to render a textured voxel with WebGPU and verify the WebGL 2 fallback. |
| 2 | First-person movement | Walk, look around, and jump on a test platform without passing through solid blocks. |
| 3 | Chunk rendering | Mesh adjacent chunks, skip hidden faces, and measure frame times as the view distance increases. |
| 4 | Procedural terrain | Generate terrain from a seed, stream chunks during exploration, and reproduce the same terrain on return. |
| 5 | Editing and local saves | Place and remove blocks, close the browser, and reload the edited world from IndexedDB. |
| 6 | Persistent multiplayer | Synchronize and save edits over secure WebSockets. Pass the [bridge test](#first-playable-milestone) on an isolated network with a dedicated Rust server running in a container. |
| 7 | Environments | Explore distinct biomes with lighting, water, and vegetation. |
| 8 | Crafting and survival | Gather resources, manage an inventory, craft tools, and build shelter to survive the first night. |
| 9 | Creatures and gameplay | Introduce an original creature whose behavior changes how players explore or build. |
| 10 | Modding and community tools | Let hosts install a mod, manage player permissions, and back up and restore a shared world. |

## Ideas to explore

These are candidates for future experiments beyond the current milestones.

- Dynamic ecosystems that respond to weather, seasons, and player activity.
- Geological layers with distinct underground environments.
- Mechanical and electrical systems that players can build and connect.
- Settlements that continue to evolve between visits.
- Programmable blocks that run sandboxed WebAssembly.
- World exports that players can share and host independently.
