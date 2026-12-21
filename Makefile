.DEFAULT_GOAL := build
.PHONY: setup build run standalone test clean help

PORT ?= 8080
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

standalone: build
	python3 tools/standalone.py

test:
	cargo test --workspace --locked

clean:
	cargo clean
	rm -f web/pkg/voxel42.js web/pkg/voxel42_bg.wasm dist/Voxel42.html

help:
	@echo "make run         Build and serve locally (override with PORT=9000)"
	@echo "make build       Build the browser client (default)"
	@echo "make setup       Prepare the Rust target and matching wasm-bindgen CLI"
	@echo "make standalone  Package dist/Voxel42.html for offline play"
	@echo "make test        Run the Rust tests"
	@echo "make clean       Remove generated files and local build tools"
