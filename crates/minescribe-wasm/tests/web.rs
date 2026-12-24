use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn version_is_non_empty() {
    assert!(!minescribe_wasm::version().is_empty());
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test]
fn invalid_bytes_return_error() {
    assert!(minescribe_wasm::transcribe_image_bytes(b"not an image").is_err());
}
