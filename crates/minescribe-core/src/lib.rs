//! Core library for detecting Minesweeper boards in images and exporting them as ASCII.

pub mod ascii;
pub mod board;
pub mod detect;
pub mod error;

pub use ascii::{AsciiOptions, render_board, render_board_with_options};
pub use board::{Board, Cell, CellConfidence, CellEstimate};
pub use detect::{
    BoardStyle, ConfidenceBoard, ParsedBoard, detect_board, parse_board,
    parse_board_with_confidence,
};
pub use error::MineScribeError;
pub use image;

/// Decodes raw image bytes (PNG, JPEG, or WebP) and returns structured board metadata
/// including per-cell candidate confidence distributions.
pub fn parse_image_bytes_with_confidence(bytes: &[u8]) -> Result<ConfidenceBoard, MineScribeError> {
    let image = image::load_from_memory(bytes)?;
    parse_board_with_confidence(&image)
}

/// Decodes raw image bytes (PNG, JPEG, or WebP) and returns structured board metadata
/// (grid contents, detected style, and optional remaining mine count).
pub fn parse_image_bytes(bytes: &[u8]) -> Result<ParsedBoard, MineScribeError> {
    let image = image::load_from_memory(bytes)?;
    parse_image(&image)
}

/// Parses a decoded image into structured board metadata.
pub fn parse_image(image: &image::DynamicImage) -> Result<ParsedBoard, MineScribeError> {
    parse_board(image)
}

/// Decodes raw image bytes (PNG, JPEG, or WebP), detects a Minesweeper board,
/// and renders it as ASCII text.
pub fn transcribe_image_bytes(bytes: &[u8]) -> Result<String, MineScribeError> {
    let image = image::load_from_memory(bytes)?;
    transcribe_image(&image)
}

/// Detects a Minesweeper board in a decoded image and renders it as ASCII text.
pub fn transcribe_image(image: &image::DynamicImage) -> Result<String, MineScribeError> {
    let parsed = parse_image(image)?;
    Ok(render_board(&parsed.board))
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
