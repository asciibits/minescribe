//! Core library for detecting Minesweeper boards in images and exporting them as ASCII.

pub mod ascii;
pub mod board;
pub mod detect;
pub mod error;

pub use ascii::render_board;
pub use board::{Board, Cell};
pub use detect::detect_board;
pub use error::MineScribeError;
pub use image;

/// Decodes raw image bytes (PNG, JPEG, or WebP), detects a Minesweeper board,
/// and renders it as ASCII text.
pub fn transcribe_image_bytes(bytes: &[u8]) -> Result<String, MineScribeError> {
    let image = image::load_from_memory(bytes)?;
    transcribe_image(&image)
}

/// Detects a Minesweeper board in a decoded image and renders it as ASCII text.
pub fn transcribe_image(image: &image::DynamicImage) -> Result<String, MineScribeError> {
    let board = detect_board(image)?;
    Ok(render_board(&board))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_image_bytes_return_decode_error() {
        let err = transcribe_image_bytes(b"not an image").unwrap_err();
        assert!(matches!(err, MineScribeError::ImageDecode(_)));
    }
}
