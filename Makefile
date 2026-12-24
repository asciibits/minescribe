.PHONY: check check-wasm build build-wasm build-ext test lint fmt fmt-check clean

check:
	cargo check --workspace --all-targets

check-wasm:
	cargo check -p minescribe-wasm --target wasm32-unknown-unknown

build:
	cargo build --workspace

build-wasm:
	wasm-pack build crates/minescribe-wasm --target web --out-dir pkg

build-ext: build-wasm
	rm -rf extension/pkg
	cp -r crates/minescribe-wasm/pkg extension/pkg
	rm -f extension/pkg/.gitignore

test:
	cargo test --workspace

lint:
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy -p minescribe-wasm --target wasm32-unknown-unknown -- -D warnings

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

clean:
	cargo clean
	rm -rf pkg crates/minescribe-wasm/pkg extension/pkg
