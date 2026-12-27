.DEFAULT_GOAL := build
.PHONY: setup build run standalone test load-test clean help server multiplayer container-context image

PORT ?= 8080
PLAYERS ?= 64
DURATION ?= 10
VOXEL42_ADDR ?= 127.0.0.1:$(PORT)
ENGINE ?= docker
IMAGE ?= voxel42:local
# build.sh reads the release binary from the repository's target directory.
export CARGO_TARGET_DIR := $(CURDIR)/target
TOOLS := $(CARGO_TARGET_DIR)/wasm-tools
export PATH := $(TOOLS)/bin:$(PATH)
BINDGEN_VERSION := $(shell awk -F '"' '/^name = "wasm-bindgen"$$/ { getline; print $$2; exit }' Cargo.lock)

setup:
	@command -v rustup >/dev/null || { echo "Install stable Rust with rustup from https://rustup.rs/ first." >&2; exit 1; }
	@rustup target list --installed | grep -qx wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown
	@test -n "$(BINDGEN_VERSION)" || { echo "Missing wasm-bindgen version in Cargo.lock" >&2; exit 1; }
	@if [ "$$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $(BINDGEN_VERSION)" ]; then \
		cargo install --locked --root "$(TOOLS)" --version "=$(BINDGEN_VERSION)" wasm-bindgen-cli; \
	fi

build: setup
	./build.sh

run: build
	@echo "Open http://localhost:$(PORT)/ in your browser. Press Ctrl+C to stop."
	python3 -m http.server "$(PORT)" --bind 127.0.0.1 --directory web

server:
	cargo build --locked --release -p voxel42-server

multiplayer: build server
	VOXEL42_ADDR="$(VOXEL42_ADDR)" ./target/release/voxel42-server

# Assemble a self-contained Linux build context. No base image, source tree,
# development database or TLS keys are sent to the container engine.
container-context: build
	@host=$$(rustc --print host-tuple); \
		RUSTFLAGS="-C target-feature=+crt-static" cargo build --locked --release --target "$$host" -p voxel42-server && \
		install -Dm755 "target/$$host/release/voxel42-server" dist/container/voxel42-server
	mkdir -p dist/container/data dist/container/web/pkg
	cp docker/Dockerfile.offline dist/container/Dockerfile
	cp web/*.js web/*.html web/*.svg web/*.css dist/container/web/
	cp web/pkg/voxel42.js web/pkg/voxel42_bg.wasm dist/container/web/pkg/

image: container-context
	$(ENGINE) build --network=none -t "$(IMAGE)" dist/container

standalone: build
	python3 tools/standalone.py

test:
	cargo test --workspace --locked

load-test: server
	node tools/load.mjs --players "$(PLAYERS)" --seconds "$(DURATION)"

clean:
	cargo clean
	rm -f web/pkg/voxel42.js web/pkg/voxel42_bg.wasm dist/Voxel42.html
	rm -rf dist/container

help:
	@echo "make run         Build and serve locally (override with PORT=9000)"
	@echo "make multiplayer Build the game and host a persistent shared world"
	@echo "make server      Build the multiplayer server binary only"
	@echo "make image       Build a Linux container (ENGINE=docker or podman)"
	@echo "make container-context  Prepare an offline Linux container build"
	@echo "make build       Build the browser client (optional CLIENT_PROFILE=performance)"
	@echo "make setup       Prepare the Rust target and matching wasm-bindgen CLI"
	@echo "make standalone  Package dist/Voxel42.html for offline play"
	@echo "make test        Run the Rust tests"
	@echo "make load-test   Simulate WebSocket players on Linux (PLAYERS=64 DURATION=10)"
	@echo "make clean       Remove generated files and local build tools"
