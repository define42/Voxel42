# Hosting a shared world

One Voxel42 server hosts one world. For a test on Ubuntu, run `make multiplayer` in the repository root and open [localhost:8080](http://localhost:8080/) twice. The server sends both windows to `/?multiplayer`. The online counter shows how many players have joined.

The prototype is intended for trusted groups. It has no accounts, roles, or private rooms. Anyone who can reach the game can change the world. The server checks block selection, reach, materials, player overlap, and conflicting edits. Movement is simulated by clients, so the server relies on reported player positions.

## Play across a local network

Use a hostname that players can resolve and a certificate they trust. For example, with a certificate for `voxel42.lan` and a matching private key, run the following on the host.

```sh
VOXEL42_ADDR=0.0.0.0:8443 \
VOXEL42_CERT=/path/to/fullchain.pem \
VOXEL42_KEY=/path/to/private-key.pem \
make multiplayer
```

Open `https://voxel42.lan:8443/` on both computers. Open **M → Copy invite link** from that address to invite another player. A link using `localhost` only works on the host. HTTPS selects secure WebSockets (WSS) automatically. The loopback development server uses HTTP and WS. Keep certificates and database files outside the public web directory.

If the host restarts, select **Rejoin world** to load the latest snapshot. Players start at the ravine after each connection. Only the terrain changes and seed persist.

## Configuration

| Environment variable | Default | Purpose |
| --- | --- | --- |
| `VOXEL42_ADDR` | `127.0.0.1:8080` | Bind address and port. With Make, `PORT=9000` sets the port when the address is omitted. |
| `VOXEL42_MAX_PLAYERS` | `1024` | Maximum concurrent WebSocket connections for one world. Set an integer from 1 to 65,535 and restart the server. |
| `VOXEL42_DB` | `voxel42-v9.sqlite3` | Path to a writable SQLite database. |
| `VOXEL42_SEED` | `42` | Unsigned 32-bit seed for a new database. An existing database retains its seed. |
| `VOXEL42_WEB` | `web` | Directory containing the built browser client. |
| `VOXEL42_CERT`, `VOXEL42_KEY` | Unset | Supply both PEM paths for HTTPS and WSS. |

To start another world, use a different file, for example `VOXEL42_DB=river.sqlite3 VOXEL42_SEED=99 make multiplayer`. Stop the server before copying its database for backup. Use one process per database.

To allow 64 players on Ubuntu, run `VOXEL42_MAX_PLAYERS=64 make multiplayer`. With Docker or Podman, add `-e VOXEL42_MAX_PLAYERS=64` before the image name. Both DigitalOcean specs expose the same runtime variable. Set it in the existing game service to change that service's limit. The setting controls admission. Run the [load test](testing.md#multiplayer-load-test) to determine what the host can sustain. A full server refuses new WebSocket upgrades with HTTP 503 and frees slots on disconnect.

### Nearby updates

The online counter includes everyone in the world. The server groups players into spatial buckets and uses each viewer's distance setting (2–8 terrain columns in each horizontal direction) to choose which avatars to send. Avatars also have a vertical limit of `(distance + 1) × 16` blocks. Leaving view removes the avatar. Returning starts with a full position.

Every 50 ms the server batches changes for each viewer. A player moving several times between batches contributes just the latest pose. Nearby avatars can update at up to 20 Hz. Beyond two columns horizontally or 32 blocks vertically, the maximum is 5 Hz. The limit drops as more avatars enter a view, reaching 4 Hz in crowds of more than 128 other players. The browser interpolates between poses. Slow clients that fill their 16-frame queues disconnect and can rejoin for a fresh snapshot.

The browser generates base terrain. On join it receives saved edits in its view plus one border column for terrain seams. Moving or increasing view distance brings in the latest values for newly visible columns, including mined cells. Those columns cover all heights. Live edits arrive in commit order and the builder receives an acknowledgement. SQLite commits each edit before the server publishes it. The server caches up to 64 generated terrain columns for edit checks and retains the latest change to every edited cell in memory. Long-lived worlds with many distinct changes need additional memory.

### Multiplayer combat

The server runs [combat](../README.md#fighting-monsters) at 20 Hz. Players in the same area share monsters. Each player sends their pose and aim to strike. The server checks reach, terrain and attack timing, assigns damage and kill credit, and handles respawn. Each action includes the player's death count so the server can discard inputs from a previous life. As with building, the server relies on client-reported movement.

Both spawn points have a 24-block safe radius. Monsters cannot enter or damage players inside it. The world seed selects roughly 20% of suitable wild homes, so the same monsters return after a restart. Old saves cannot restore fallen monsters inside the safe zones.

The server sends personal health, kills, deaths and monsters out to each player's terrain view distance (32–128 blocks horizontally), with two extra blocks for bodies crossing the boundary. A snapshot costs 12 bytes plus 48 per visible monster, fallen body or projectile. The size, palette and projectile flag share one byte with the species. The server chooses when monsters attack or retreat and checks incoming shots against players and terrain. Changes normally arrive at up to 10 Hz, with hits and damage sent on the next server tick. The server skips identical snapshots. Roaming changes the roster even when everyone stands still. With 24 visible monsters and 10 updates per second, each player receives about 11.6 KB/s of combat data before WebSocket overhead.

The server loads terrain within 34 blocks along each horizontal axis around each active player. This covers a 32-block chase plus two blocks for movement and collision. Depending on the player's position within a chunk, this keeps 25–36 terrain columns loaded in addition to the edit cache. Players in the same area share columns, so widely separated players use more memory. Distant monsters take short steps within known clear space, allowing them to move without generating terrain out to the horizon.

Player health and scores reset on reconnect. Monster homes come from the map. A kill adds a row to SQLite's `monster_respawns` table with the home region, species, return time in Unix milliseconds and a 64-byte death pose. The pose records the body’s position, facing, size and color. The body disappears after two minutes. The monster returns home five minutes after death. Both timers run during server downtime. The server adds the optional pose column to existing worlds on startup. Earlier kills retain their original deadlines. The server removes expired rows on startup and every 15 seconds. Keep the database on persistent storage to retain timers across deployments.

## Upgrading a shared world

**Seeded worlds require generator 9 and protocol 18.** The [terrain generator](../crates/world/src/terrain/relief.rs) now places shallow ramps and corners across all ten biomes. Old edits could end up above or below the new ground, so the server refuses incompatible saves and clients. Deploy the server and browser files together and reload open tabs. See the [pre-production compatibility policy](../README.md#pre-production-compatibility-policy).

- The native server opens `voxel42-v9.sqlite3`. Containers use `/data/world-v9.sqlite3`. If you already use a persistent volume, keep it mounted. Earlier files stay separate.
- For a custom `VOXEL42_DB`, choose a new path when changing formats. Renaming a previous database does not convert it. Keep the same path for subsequent restarts of this build.
- Single-player seeded worlds use `voxel42-blocks-v9` in IndexedDB. Older seeded edits stay separate. The hand-built Ember Isles map continues to use its existing records in `voxel42-blocks-v8`.
- To revisit a previous world, keep its database and matching release together. Back up persistent data with the server stopped.

After a deployment, press **F5** or select **Rejoin world** in the existing tab. The Rust server sends a fresh page on each visit. At startup it computes a version from the contents of the web directory. The page uses that version in the URLs for JavaScript, WebAssembly, CSS and images, so the browser can reuse files from the same build.

If you manage `VOXEL42_WEB` yourself, stop the server before replacing the files and restart it once the build is complete. Let any reverse proxy honor the server's `Cache-Control` headers.

The client and server derive [biomes](../README.md#exploring-biomes) and vegetation from the same world seed. Exploring a region needs no extra database rows or climate messages. Mining a generated block stores a removal at that coordinate. Multiplayer uses the server seed even when joining at a specific X and Z.

The server validates [planting and harvesting](../README.md#growing-and-harvesting-plants) and advances unfinished plants every 15 seconds, including in unloaded columns. The plant ID and stage fit in `edits.value`. Wild plants need no database rows until someone changes them. Cutting one clump of long grass saves air in the plant cell so it stays clear. The client generates the 3D geometry and wind animation locally. Growth and removals reach nearby players through ordinary edits and snapshots. Only the player who harvests a mature plant receives the harvest confirmation. Session counts stay in the browser. After a restart, growth resumes from the last stage committed to SQLite.

The server validates [water edits](../README.md#water-and-swimming) and calculates the resulting stream before committing the source edit and all affected cells in one SQLite transaction. Generated water needs no rows until someone changes it. Placed springs, flowing water and drained cells use the ordinary packed block value in `edits.value`. The server sends the resulting cells to nearby clients. Restarts and late joins restore the saved result directly.

The server assigns [cedar grain](../README.md#building-with-connected-cedar) when it accepts a placement. It saves all affected offsets in `edits.grain` in one transaction. Clients watching a changed cell receive the new value, including any grain corrections to existing pieces. Nonzero offsets add four bytes to that cell's snapshot or edit record. Removing a block clears its offset. Generated branches need no database records.

The server sets [world time](../README.md#day-and-night) from its Unix clock modulo 1,200 seconds, with phase zero at sunrise. The welcome frame includes a four-byte millisecond count. Every 15 seconds, even an idle client gets a five-byte clock record (eight bytes including an otherwise empty batch header). The browser counts elapsed time since receipt, including time spent loading the game. A restart picks up the cycle without a database write. Network delay and changes to the host clock can cause small differences until the next sample. No external time service is required.

[Regional weather](../README.md#regional-weather) uses the same clock, the world seed and each player's horizontal position. Browsers calculate the forecast locally, including after a late join or restart. The server sends no extra weather messages and stores no forecast rows. A multiplayer link ignores the single-player weather preview.

Each WebSocket message is a little-endian binary frame. The client starts with the protocol version, view distance and optional visit coordinates. Each server batch contains the world population and a sequence of typed records. Absolute positions and cell addresses use signed 64-bit integers. Following the first sighting, avatars use signed one-byte block offsets relative to the last position sent to that viewer when all three offsets fit. Packed blocks remain unsigned 32-bit values. The [server codec](../crates/server/src/room/wire.rs) and [browser codec](../web/wire.js) define the layout.

## Docker or Podman on Linux

The root Dockerfile builds the WebAssembly client and Rust server from source. From a clean checkout, run these commands with Docker or replace `docker` with `podman` for both commands.

```sh
docker build -t voxel42:local .
docker run --rm --name voxel42 -p 127.0.0.1:8080:8080 \
  -v voxel42-data:/data voxel42:local
```

If you already have the Rust build tools on Linux, `make image` or `make image ENGINE=podman` builds the same runtime using your local toolchain. This path prepares a separate [offline build context](#isolated-deployment).

The container runs as UID and GID 10001. Its SQLite file is `/data/world-v9.sqlite3`. Reuse the same named volume after a restart or image update. To host on a LAN, publish the intended network interface, mount the certificate directory read-only, and pass both paths inside the container.

```sh
podman run --rm --name voxel42 -p 8443:8080 \
  -v voxel42-data:/data -v /path/to/certs:/tls:ro \
  -e VOXEL42_CERT=/tls/fullchain.pem -e VOXEL42_KEY=/tls/private-key.pem \
  voxel42:local
```

The container user needs read access to the mounted files. On a host using SELinux, use a dedicated certificate directory with an appropriate volume label.

## DigitalOcean App Platform

Use App Platform for a temporary shared world. [App Platform has no persistent volumes](https://docs.digitalocean.com/products/app-platform/details/limits/#storage-limits) and a redeploy or container replacement loses the local SQLite database. For a lasting world, run the [Docker commands above](#docker-or-podman-on-linux) on a Droplet with a named volume and configure HTTPS for remote players. The current server supports SQLite only.

Both files in `.do/` define one service that builds the root Dockerfile and listens on port 8080. Each instance has its own players and world. Anyone with access to the URL can edit the world.

- **New app** — The [README button](../README.md#deploy-to-digitalocean-app-platform) loads [`.do/deploy.template.yaml`](../.do/deploy.template.yaml) from the public repository. Review the plan before creating the app.
- **Existing app** — In the [App Spec editor](https://docs.digitalocean.com/products/app-platform/how-to/update-app-spec/), set `deploy_on_push: true` under the game service’s `github` section as shown in [`.do/app.yaml`](../.do/app.yaml). Apply this setting once to the live app. Future pushes to `main` trigger a deployment, which resets the local SQLite world. Changes to the spec itself still need to be applied separately.

If you want the complete repository spec to replace the existing configuration, set `APP_ID` to your app's ID and run the following command from the repo root with an authenticated `doctl`. This redeploys the app. If you have custom names, domains, environment variables, or other components, merge the service changes below instead.

```sh
doctl apps update "$APP_ID" --spec .do/app.yaml
```

### Fix an existing Rust buildpack deployment

If the log shows `cargo install --path=/workspace/crates/world` followed by `no packages found with binaries or examples`, the buildpack is trying to install a library. The [Dockerfile build](https://docs.digitalocean.com/products/app-platform/reference/dockerfile/) compiles the browser and server targets separately.

1. In your app, open **Settings → App Spec → Edit**. Keep the existing app name, service name, GitHub source, domain, and ingress. Use the `main` branch of `define42/Voxel42`.
2. Under the game entry in `services`, remove the Rust `environment_slug` and any `build_command` or `run_command` overrides. Set these fields at the same indentation as the service's `name` field. Use one fixed instance with autoscaling off.

   ```yaml
   source_dir: /
   dockerfile_path: Dockerfile
   http_port: 8080
   instance_count: 1
   health_check:
     http_path: /index.html
   ```

3. Route `/` to that service so it receives the game, assets and `/ws` connections. Leave the container listening on HTTP at `0.0.0.0:8080`. DigitalOcean handles public HTTPS. The browser automatically uses WSS. Leave `VOXEL42_CERT` and `VOXEL42_KEY` unset.
4. [Save the spec to redeploy](https://docs.digitalocean.com/products/app-platform/how-to/update-app-spec/). The build log should now show Dockerfile steps. Open the public HTTPS address in two browser windows and check for **2 online**.

## Isolated deployment

1. On a connected Linux machine of the same architecture as the host, run `make container-context`. The build compiles a static Rust binary and bundles the web assets. The initial Rust build needs access to its dependencies.
2. Transfer the generated `dist/container/` directory, including its Dockerfile and empty `data/` directory, to the isolated machine.
3. In that directory run `podman build --network=none -t voxel42:local .` or the Docker equivalent. The image starts from `scratch` and requires no base image download.
4. Start it with the volume and port settings above. Players only need access to the host. The game uses no external asset or authentication service.
