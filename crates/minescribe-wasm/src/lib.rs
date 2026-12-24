//! WebAssembly bindings for [`minescribe_core`].

use minescribe_core::{AsciiOptions, ascii::cell_to_char, render_board_with_options};
use wasm_bindgen::prelude::*;

/// Structured result returned by [`parse_image_bytes`].
#[wasm_bindgen]
pub struct ParsedBoard {
    width: usize,
    height: usize,
    style: String,
    mine_count: Option<i32>,
    ascii: String,
    cells: String,
}

#[wasm_bindgen]
impl ParsedBoard {
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.width
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> usize {
        self.height
    }

    #[wasm_bindgen(getter)]
    pub fn style(&self) -> String {
        self.style.clone()
    }

    /// Remaining mine counter displayed in the board UI, or `undefined` when unavailable.
    #[wasm_bindgen(getter)]
    pub fn mine_count(&self) -> Option<i32> {
        self.mine_count
    }

    /// Newline-separated ASCII representation of the board.
    #[wasm_bindgen(getter)]
    pub fn ascii(&self) -> String {
        self.ascii.clone()
    }

    /// Flat row-major ASCII cell characters (length = `width * height`).
    #[wasm_bindgen(getter)]
    pub fn cells(&self) -> String {
        self.cells.clone()
    }
}

/// Returns the version of the `minescribe-wasm` package.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Decodes raw image bytes (PNG, JPEG, or WebP) and returns structured board metadata
/// including dimensions, detected style, optional mine count, ASCII output, and flat cells.
#[wasm_bindgen]
pub fn parse_image_bytes(bytes: &[u8]) -> Result<ParsedBoard, JsValue> {
    let parsed = minescribe_core::parse_image_bytes(bytes)
        .map_err(|err| JsValue::from_str(&err.to_string()))?;
    let ascii = minescribe_core::render_board(&parsed.board);
    let cells: String = parsed
        .board
        .rows()
        .flat_map(|row| row.iter().copied())
        .map(cell_to_char)
        .collect();

    Ok(ParsedBoard {
        width: parsed.board.width(),
        height: parsed.board.height(),
        style: parsed.style.to_string(),
        mine_count: parsed.mine_count,
        ascii,
        cells,
    })
}

/// Decodes raw image bytes (PNG, JPEG, or WebP), detects a Minesweeper board,
/// and returns its ASCII representation using default options.
#[wasm_bindgen]
pub fn transcribe_image_bytes(bytes: &[u8]) -> Result<String, JsValue> {
    minescribe_core::transcribe_image_bytes(bytes)
        .map_err(|err| JsValue::from_str(&err.to_string()))
}

/// Decodes raw image bytes (PNG, JPEG, or WebP) and renders the board using formatting options.
#[wasm_bindgen]
pub fn transcribe_image_bytes_with_options(
    bytes: &[u8],
    spaced: bool,
    bordered: bool,
) -> Result<String, JsValue> {
    let parsed = minescribe_core::parse_image_bytes(bytes)
        .map_err(|err| JsValue::from_str(&err.to_string()))?;
    let options = AsciiOptions {
        spaced,
        bordered,
        ..AsciiOptions::default()
    };
    Ok(render_board_with_options(&parsed.board, &options))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_package_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
