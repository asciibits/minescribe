//! WebAssembly bindings for [`minescribe_core`].

use wasm_bindgen::prelude::*;

/// Returns the version of the `minescribe-wasm` package.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Decodes raw image bytes (PNG, JPEG, or WebP), detects a Minesweeper board,
/// and returns its ASCII representation.
#[wasm_bindgen]
pub fn transcribe_image_bytes(bytes: &[u8]) -> Result<String, JsValue> {
    minescribe_core::transcribe_image_bytes(bytes)
        .map_err(|err| JsValue::from_str(&err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_package_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
