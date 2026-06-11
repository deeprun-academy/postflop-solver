# Postflop Solver API - convenience commands
# Usage: `make <target>`  (run `make help` to list targets)

PKG        := postflop-api
HOST       ?= 127.0.0.1
PORT       ?= 8080
OUTPUT_DIR ?= output

# Environment passed to the server binary.
RUN_ENV := API_HOST=$(HOST) API_PORT=$(PORT) API_OUTPUT_DIR=$(OUTPUT_DIR)

.DEFAULT_GOAL := help

.PHONY: help check install build run fmt lint clean

help: ## Show this help
	@echo "Postflop Solver API - available commands:"
	@echo ""
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) \
		| awk 'BEGIN {FS = ":.*?## "}; {printf "  make %-10s %s\n", $$1, $$2}'
	@echo ""
	@echo "Variables: HOST=$(HOST) PORT=$(PORT) OUTPUT_DIR=$(OUTPUT_DIR)"
	@echo "Example:   make run PORT=9000"

check: ## Verify the Rust toolchain is installed
	@command -v cargo >/dev/null 2>&1 \
		&& echo "OK: $$(cargo --version)" \
		|| (echo "ERROR: Rust is not installed. See https://rustup.rs" && exit 1)

install: check ## One-step setup: download dependencies and build, ready to run
	cargo fetch
	cargo build --release -p $(PKG)
	@echo ""
	@echo "Ready. Start the server with:  make run"

build: check ## Build the API (release, optimized)
	cargo build --release -p $(PKG)

run: build ## Build then start the server (Swagger at /swagger-ui/)
	@mkdir -p $(OUTPUT_DIR)
	@echo "Starting on http://$(HOST):$(PORT)  (Swagger: http://$(HOST):$(PORT)/swagger-ui/)"
	$(RUN_ENV) ./target/release/$(PKG)

fmt: ## Format the API code
	cargo fmt -p $(PKG)

lint: ## Run clippy on the API code
	cargo clippy -p $(PKG)

clean: ## Remove build artifacts
	cargo clean
