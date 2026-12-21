# Voxel42

*Infinite worlds. Infinite possibilities.*

Voxel42 is an open-source multiplayer 3D voxel sandbox game designed to run directly in modern web browsers using Rust, WebAssembly, and WebGPU. Playing will require no installation, browser extensions, or dedicated launcher.

Players will be able to explore procedurally generated worlds, craft tools, build shelters, and survive on their own or with friends. Each world will be fully destructible and persistent, saving players’ changes between sessions.

Voxel42 will have its own visual identity, with original textures, creatures, environments, and gameplay mechanics.

## Project objectives

- Deliver high-performance, GPU-accelerated 3D graphics.
- Generate practically unlimited worlds procedurally.
- Let players reshape or destroy every part of the environment.
- Support single-player and cooperative multiplayer gameplay.
- Run across platforms in modern web browsers.
- Make game servers easy to self-host in containers.
- Keep the code open source and free of proprietary game engine dependencies.
- Support isolated and air-gapped deployments.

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
