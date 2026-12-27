# Build the browser client and server from a clean Git checkout.
FROM docker.io/library/rust:1.100.1-bookworm AS build
WORKDIR /src

# Cache the WebAssembly target and CLI until the locked version changes.
COPY Makefile Cargo.lock ./
RUN make setup
COPY Cargo.toml build.sh ./
COPY crates/ crates/
COPY web/ web/
COPY docker/Dockerfile.offline docker/
RUN make container-context CLIENT_PROFILE=performance

# Only the standalone server, browser assets and writable data directory ship.
FROM scratch
COPY --from=build /src/dist/container/voxel42-server /voxel42-server
COPY --from=build /src/dist/container/web /web
COPY --from=build --chown=10001:10001 /src/dist/container/data /data
USER 10001:10001
ENV VOXEL42_ADDR=0.0.0.0:8080 VOXEL42_WEB=/web VOXEL42_DB=/data/world-v10.sqlite3
EXPOSE 8080
ENTRYPOINT ["/voxel42-server"]
