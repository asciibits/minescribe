pub mod classify;
pub mod clean_one;
pub mod grid;
pub mod style;

use image::{DynamicImage, Rgb, RgbImage};

use crate::board::Board;
use crate::error::MineScribeError;
pub use grid::Grid;
pub use style::BoardStyle;

/// Intermediate artifacts produced during detection for visual debugging.
#[derive(Debug, Clone)]
pub struct DetectionDebug {
    pub grid: Option<Grid>,
    pub style: Option<BoardStyle>,
}

/// Detects a Minesweeper board inside the provided image.
pub fn detect_board(image: &DynamicImage) -> Result<Board, MineScribeError> {
    let rgb = image.to_rgb8();
    if clean_one::looks_like_clean_one(&rgb)
        && let Some(grid) = clean_one::find_clean_one_grid(&rgb)
    {
        return clean_one::classify_clean_one_board(&rgb, &grid);
    }

    let grid = grid::find_grid_by_edges(&rgb).ok_or(MineScribeError::BoardNotFound)?;
    let style = style::classify_grid_style(&rgb, &grid);
    let (board, _) = classify::classify_grid_board(&rgb, &grid, style)?;
    Ok(board)
}

/// Runs the grid-localization and style-detection stages without requiring classification.
pub fn analyze_image(image: &DynamicImage) -> DetectionDebug {
    let rgb = image.to_rgb8();
    if clean_one::looks_like_clean_one(&rgb)
        && let Some(grid) = clean_one::find_clean_one_grid(&rgb)
    {
        return DetectionDebug {
            grid: Some(grid),
            style: Some(BoardStyle::CleanOne),
        };
    }

    let grid = grid::find_grid_by_edges(&rgb);
    let style = grid.map(|g| style::classify_grid_style(&rgb, &g));
    DetectionDebug { grid, style }
}

/// Draws the detected grid lines and bounding box onto a copy of `image`.
pub fn render_grid_overlay(image: &DynamicImage, grid: &Grid) -> RgbImage {
    let mut out = image.to_rgb8();
    let w = out.width();
    let h = out.height();
    let line_color = Rgb([255, 0, 255]); // Bright magenta stands out on all themes.
    let border_color = Rgb([0, 255, 255]); // Cyan outer frame.

    let x_start = grid.col_x(0).round().clamp(0.0, (w - 1) as f64) as u32;
    let x_end = grid.col_x(grid.cols).round().clamp(0.0, (w - 1) as f64) as u32;
    let y_start = grid.row_y(0).round().clamp(0.0, (h - 1) as f64) as u32;
    let y_end = grid.row_y(grid.rows).round().clamp(0.0, (h - 1) as f64) as u32;

    for col in 0..=grid.cols {
        let x = grid.col_x(col).round().clamp(0.0, (w - 1) as f64) as u32;
        let color = if col == 0 || col == grid.cols {
            border_color
        } else {
            line_color
        };
        for y in y_start..=y_end {
            out.put_pixel(x, y, color);
        }
    }

    for row in 0..=grid.rows {
        let y = grid.row_y(row).round().clamp(0.0, (h - 1) as f64) as u32;
        let color = if row == 0 || row == grid.rows {
            border_color
        } else {
            line_color
        };
        for x in x_start..=x_end {
            out.put_pixel(x, y, color);
        }
    }

    out
}
