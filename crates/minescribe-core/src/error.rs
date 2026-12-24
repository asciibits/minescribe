use thiserror::Error;

/// Errors returned while decoding images, detecting boards, or rendering ASCII output.
#[derive(Debug, Error)]
pub enum MineScribeError {
    #[error("failed to decode image: {0}")]
    ImageDecode(#[from] image::ImageError),

    #[error("invalid board dimensions: {width}x{height} cannot hold {cell_count} cells")]
    InvalidBoardDimensions {
        width: usize,
        height: usize,
        cell_count: usize,
    },

    #[error("no Minesweeper board detected in image")]
    BoardNotFound,

    #[error("board detection is not yet implemented")]
    NotImplemented,
}
