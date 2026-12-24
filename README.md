# MineScribe

MineScribe detects Minesweeper boards in images and exports them as ASCII. It is structured as a Rust workspace targeting both a native CLI and a WebAssembly library.

## Workspace Layout

- `crates/minescribe-core` — Pure Rust image decoding, board model, detection pipeline (stub), and ASCII renderer.
- `crates/minescribe-cli` — `minescribe` binary for running MineScribe on local image files.
- `crates/minescribe-wasm` — `wasm-bindgen` bindings (`cdylib` + `rlib`) for browser/JS usage via `wasm-pack`.
- `extension/` — Manifest V3 browser extension that detects Minesweeper boards (DOM/HTML grids, known sites, canvas/image candidates) and parses them with `minescribe-wasm`.

## Toolchain

The workspace pins `nightly` via `rust-toolchain.toml` with:

- Components: `rustfmt`, `clippy`
- Targets: `wasm32-unknown-unknown`

Additional tooling:

- `wasm-pack` for building the WebAssembly package.
- `make` for running the shortcuts in `Makefile`.

## Common Commands

```sh
make check       # Type-check all workspace targets
make check-wasm  # Type-check the WASM crate for wasm32-unknown-unknown
make test        # Run workspace tests
make lint        # Run clippy (native and wasm32) with warnings as errors
make fmt         # Format all crates with rustfmt
make fmt-check   # Verify formatting without modifying files
make build-wasm  # Build crates/minescribe-wasm/pkg with wasm-pack
make build-ext   # Build WASM and copy it into extension/pkg
```

Running the CLI on a local image:

```sh
cargo run -p minescribe-cli -- path/to/board.png
```

## ASCII Representation

| Cell | Symbol |
| --- | --- |
| Hidden | `#` |
| Flagged | `F` |
| Empty (0) | `.` |
| Number (1–8) | `1`–`8` |
| Mine | `*` |
| Unknown | `?` |

## License

MineScribe is licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full text.
