# Voxel42

*Infinite worlds. Infinite possibilities.*

Voxel42 is an open-source multiplayer 3D voxel sandbox game designed to run directly in modern web browsers using Rust, WebAssembly, and WebGPU. Playing will require no installation, browser extensions, or dedicated launcher.

Players will be able to explore procedurally generated worlds, craft tools, build shelters, and survive on their own or with friends. Each world will be fully destructible and persistent, saving players’ changes between sessions.

Voxel42 will have its own visual identity, with original textures, creatures, environments, and gameplay mechanics.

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
