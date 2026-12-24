use image::DynamicImage;

use crate::board::Board;
use crate::error::MineScribeError;

/// Detects a Minesweeper board inside the provided image.
///
/// This is a stub entry point for the upcoming detection pipeline:
/// grid localization, cell cropping, and state classification.
pub fn detect_board(_image: &DynamicImage) -> Result<Board, MineScribeError> {
    Err(MineScribeError::NotImplemented)
}
