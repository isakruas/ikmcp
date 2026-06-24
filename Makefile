# ikmcp — Makefile
#
# The MCP server itself needs no build (stdlib-only Python). These targets
# manage the vendored ikide toolchain submodule (which carries ik8b + ik8bvm)
# and run a smoke test.

IKIDE := tools/ikide
IK8B  := tools/ikide/tools/ik8b

.PHONY: all deps build test run clean help

all: help

# Initialise / update the vendored ikide (+ nested ik8b + ik8bvm) submodules.
deps:
	git submodule update --init --recursive

# Build the ik8b compiler CLI and the ikide binary (test runner), via Docker.
# Run `make deps` first on a fresh checkout.
build: deps
	$(MAKE) -C $(IK8B) build
	$(MAKE) -C $(IKIDE) build
	@echo "Building ikmcp (Rust MCP Server)..."
	docker run --rm -e CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse -v "$$(pwd):/workspace" -v $$HOME/.cargo:/root/.cargo -w /workspace rust:latest cargo build --release
	docker run --rm -v "$$(pwd):/workspace" -w /workspace rust:latest chown -R $$(id -u):$$(id -g) target || true

# Smoke-test end to end: protocol + language tools + IDE tools + live runner.
test:
	python3 tests/smoke.py
	python3 tests/test_all_features.py

# Start the server on stdio (normally a client spawns it).
run:
	./target/release/ikmcp

clean:
	rm -rf ikmcp/__pycache__ ikmcp/*/__pycache__ $(IK8B)/ikmcp_* /tmp/ikmcp_ws_*
	docker run --rm -v "$$(pwd):/workspace" -w /workspace rust:latest cargo clean || true

help:
	@echo "ikmcp targets:"
	@echo "  make deps   - init/update the ikide submodule (sources: ik8b + ik8bvm too)"
	@echo "  make build  - build ik8b CLI + ikide binary + Rust ikmcp server (Docker)"
	@echo "  make test   - run the end-to-end smoke test"
	@echo "  make run    - start the MCP server on stdio"
	@echo "  make clean  - remove caches, scratch dirs, and cargo build files"

