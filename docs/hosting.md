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
| `VOXEL42_DB` | `voxel42.sqlite3` | Path to a writable SQLite database. |
| `VOXEL42_SEED` | `42` | Unsigned 32-bit seed for a new database. An existing database retains its seed. |
| `VOXEL42_WEB` | `web` | Directory containing the built browser client. |
| `VOXEL42_CERT`, `VOXEL42_KEY` | Unset | Supply both PEM paths for HTTPS and WSS. |

To start another world, use a different file, for example `VOXEL42_DB=river.sqlite3 VOXEL42_SEED=99 make multiplayer`. Stop the server before copying its database for backup. Use one process per database.

The server accepts up to 32 simultaneous connections. It keeps up to 64 terrain columns for edit checks. Each client generates its own terrain and receives the latest change to every edited cell when joining. The snapshot and in-memory edit history grow with the number of distinct edited cells. Large, heavily modified worlds have not been load tested.

## Docker or Podman on Linux

On a Linux host with Rust and the Ubuntu build prerequisites, choose one engine. The example uses Podman. Replace `podman` with `docker` in both commands to use Docker.

```sh
make image ENGINE=podman
podman run --rm --name voxel42 -p 127.0.0.1:8080:8080 \
  -v voxel42-data:/data voxel42:local
```

The container runs as UID and GID 10001. Its SQLite file is `/data/world.sqlite3`. Reuse the same named volume after a restart or image update. To host on a LAN, publish the intended network interface, mount the certificate directory read-only, and pass both paths inside the container.

```sh
podman run --rm --name voxel42 -p 8443:8080 \
  -v voxel42-data:/data -v /path/to/certs:/tls:ro \
  -e VOXEL42_CERT=/tls/fullchain.pem -e VOXEL42_KEY=/tls/private-key.pem \
  voxel42:local
```

The container user needs read access to the mounted files. On a host using SELinux, use a dedicated certificate directory with an appropriate volume label.

## Isolated deployment

1. On a connected Linux machine of the same architecture as the host, run `make container-context`. The build compiles a static Rust binary and bundles the web assets. The initial Rust build needs access to its dependencies.
2. Transfer the generated `dist/container/` directory, including its Dockerfile and empty `data/` directory, to the isolated machine.
3. In that directory run `podman build --network=none -t voxel42:local .` or the Docker equivalent. The image starts from `scratch` and requires no base image download.
4. Start it with the volume and port settings above. Players only need access to the host. The game uses no external asset or authentication service.
