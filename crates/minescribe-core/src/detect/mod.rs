pub mod classify;
pub mod clean_one;
pub mod deskew;
pub mod glyph;
pub mod grid;
pub mod mine_count;
pub mod style;

use image::{DynamicImage, Rgb, RgbImage};

use crate::ascii::cell_to_char;
use crate::board::{Board, Cell, CellEstimate};
use crate::error::MineScribeError;
pub use grid::Grid;
pub use style::BoardStyle;

/// Structured output from parsing a Minesweeper board image with per-cell confidence estimates.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfidenceBoard {
    pub board: Board,
    pub style: BoardStyle,
    /// Remaining mine counter displayed in the board UI, when available.
    pub mine_count: Option<i32>,
    /// Row-major per-cell candidate confidence distributions (length = `width * height`).
    pub estimates: Vec<CellEstimate>,
}

impl ConfidenceBoard {
    /// Returns the candidate estimate at `(row, col)`, if in bounds.
    pub fn estimate(&self, row: usize, col: usize) -> Option<&CellEstimate> {
        if row >= self.board.height() || col >= self.board.width() {
            return None;
        }
        self.estimates.get(row * self.board.width() + col)
    }

    /// Serializes this board and its per-cell candidate distributions as JSON
    /// (without adding a `serde` dependency).
    pub fn to_json(&self) -> String {
        use std::fmt::Write as _;

        let w = self.board.width();
        let h = self.board.height();
        let mut out = String::with_capacity(w * h * 64 + 128);
        let mine_json = match self.mine_count {
            Some(n) => n.to_string(),
            None => "null".to_owned(),
        };
        let _ = write!(
            out,
            "{{\"width\":{w},\"height\":{h},\"style\":\"{}\",\"mine_count\":{mine_json},\"cells\":[",
            self.style
        );

        for (idx, est) in self.estimates.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"cell\":\"{}\",\"candidates\":[",
                cell_to_char(est.cell)
            );
            for (ci, cand) in est.candidates.iter().enumerate() {
                if ci > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"cell\":\"{}\",\"p\":{:.3}}}",
                    cell_to_char(cand.cell),
                    cand.probability
                );
            }
            let _ = write!(out, "],\"other\":{:.3}}}", est.other_probability());
        }

        out.push_str("]}");
        out
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBoard {
    pub board: Board,
    pub style: BoardStyle,
    /// Remaining mine counter displayed in the board UI, when available.
    pub mine_count: Option<i32>,
}

/// Intermediate artifacts produced during detection for visual debugging.
#[derive(Debug, Clone)]
pub struct DetectionDebug {
    pub grid: Option<Grid>,
    pub style: Option<BoardStyle>,
    pub mine_count: Option<i32>,
}

fn is_mine_capable(cell: Cell) -> bool {
    matches!(
        cell,
        Cell::Hidden | Cell::Flagged | Cell::Mine | Cell::Unknown
    )
}

fn count_mine_capable_neighbors(board: &Board, row: usize, col: usize) -> u8 {
    let mut count = 0u8;
    let r0 = row.saturating_sub(1);
    let r1 = (row + 1).min(board.height() - 1);
    let c0 = col.saturating_sub(1);
    let c1 = (col + 1).min(board.width() - 1);
    for nr in r0..=r1 {
        for nc in c0..=c1 {
            if (nr != row || nc != col) && board.get(nr, nc).is_some_and(is_mine_capable) {
                count += 1;
            }
        }
    }
    count
}

fn has_starved_number_on_row(board: &Board, row: usize) -> bool {
    (0..board.width()).any(|col| {
        matches!(board.get(row, col), Some(Cell::Number(n)) if count_mine_capable_neighbors(board, row, col) < n)
    })
}

fn has_starved_number_on_col(board: &Board, col: usize) -> bool {
    (0..board.height()).any(|row| {
        matches!(board.get(row, col), Some(Cell::Number(n)) if count_mine_capable_neighbors(board, row, col) < n)
    })
}

/// Inserts a row or column of `Cell::Hidden` (`.` in solver spec) along any board edge
/// that both touches the image boundary and contains a number with too few in-bounds
/// mine-capable neighbors (indicating the screenshot cropped off part of the board).
fn pad_cropped_edges(
    board: Board,
    estimates: Vec<CellEstimate>,
    grid: &Grid,
    img_w: u32,
    img_h: u32,
) -> Result<(Board, Vec<CellEstimate>), MineScribeError> {
    let w = board.width();
    let h = board.height();
    if w == 0 || h == 0 {
        return Ok((board, estimates));
    }

    let pad_top = grid.y0 <= grid.cell_h && has_starved_number_on_row(&board, 0);
    let pad_bottom = grid.row_y(grid.rows) >= img_h as f64 - grid.cell_h
        && has_starved_number_on_row(&board, h - 1);
    let pad_left = grid.x0 <= grid.cell_w && has_starved_number_on_col(&board, 0);
    let pad_right = grid.col_x(grid.cols) >= img_w as f64 - grid.cell_w
        && has_starved_number_on_col(&board, w - 1);

    if !pad_top && !pad_bottom && !pad_left && !pad_right {
        return Ok((board, estimates));
    }

    let new_w = w + usize::from(pad_left) + usize::from(pad_right);
    let new_h = h + usize::from(pad_top) + usize::from(pad_bottom);
    let mut cells = vec![Cell::Hidden; new_w * new_h];
    let mut new_estimates = vec![CellEstimate::certain(Cell::Hidden); new_w * new_h];
    let r_off = usize::from(pad_top);
    let c_off = usize::from(pad_left);

    for r in 0..h {
        for c in 0..w {
            if let Some(cell) = board.get(r, c) {
                let dst = (r + r_off) * new_w + (c + c_off);
                cells[dst] = cell;
                if let Some(est) = estimates.get(r * w + c) {
                    new_estimates[dst] = est.clone();
                }
            }
        }
    }

    Ok((Board::new(new_w, new_h, cells)?, new_estimates))
}

/// Parses a Minesweeper board image into structured board contents, style, optional mine count,
/// and per-cell confidence distributions.
pub fn parse_board_with_confidence(
    image: &DynamicImage,
) -> Result<ConfidenceBoard, MineScribeError> {
    let rgb = image.to_rgb8();
    if clean_one::looks_like_clean_one(&rgb)
        && let Some(grid) = clean_one::find_clean_one_grid(&rgb)
    {
        let (board, estimates) = clean_one::classify_clean_one_board_with_confidence(&rgb, &grid)?;
        // Trim a leading Clean One header row (lone mine-count digit cluster) + empty spacer
        // row so `final_grid.y0` aligns to the board and the header mine counter is visible.
        let (board, estimates, grid) = {
            let w = board.width();
            let h = board.height();
            let mut drop_top = 0usize;
            if h >= 6 {
                let row0_hidden = (0..w)
                    .filter(|&c| board.get(0, c) == Some(Cell::Hidden))
                    .count();
                let row0_flags = (0..w)
                    .filter(|&c| board.get(0, c) == Some(Cell::Flagged))
                    .count();
                let row0_digits = (0..w)
                    .filter(|&c| matches!(board.get(0, c), Some(Cell::Number(_))))
                    .count();
                let row1_all_empty = (0..w).all(|c| board.get(1, c) == Some(Cell::Empty));
                if row0_hidden == 0 && row0_flags == 0 && row0_digits <= 4 && row1_all_empty {
                    drop_top = 2;
                    while drop_top + 1 < h
                        && (0..w).all(|c| board.get(drop_top, c) == Some(Cell::Empty))
                    {
                        drop_top += 1;
                    }
                }
            }
            if drop_top > 0 && h - drop_top >= 4 {
                let new_h = h - drop_top;
                let new_est = estimates[drop_top * w..].to_vec();
                let new_cells: Vec<Cell> = new_est.iter().map(|e| e.cell).collect();
                let new_grid = Grid {
                    y0: grid.row_y(drop_top),
                    rows: new_h,
                    ..grid
                };
                (Board::new(w, new_h, new_cells)?, new_est, new_grid)
            } else {
                (board, estimates, grid)
            }
        };
        let (board, estimates) =
            pad_cropped_edges(board, estimates, &grid, rgb.width(), rgb.height())?;
        let mine_count = mine_count::detect_mine_count(&rgb, &grid, BoardStyle::CleanOne);
        return Ok(ConfidenceBoard {
            board,
            style: BoardStyle::CleanOne,
            mine_count,
            estimates,
        });
    }

    if let Some(grid) = grid::find_grid_by_edges(&rgb) {
        let style = style::classify_grid_style(&rgb, &grid);
        let (board, final_grid, estimates) =
            classify::classify_grid_board_with_confidence(&rgb, &grid, style)?;
        let (board, estimates) =
            pad_cropped_edges(board, estimates, &final_grid, rgb.width(), rgb.height())?;
        let mine_count = mine_count::detect_mine_count(&rgb, &final_grid, style);
        return Ok(ConfidenceBoard {
            board,
            style,
            mine_count,
            estimates,
        });
    }

    // Fallback for tilted/moired camera photos of screens.
    if let Some((deskewed, _)) = deskew::deskew_photo(&rgb)
        && let Some(grid) = grid::find_grid_by_edges(&deskewed)
    {
        let style = style::classify_grid_style(&deskewed, &grid);
        let (board, final_grid, estimates) =
            classify::classify_grid_board_with_confidence(&deskewed, &grid, style)?;
        let (board, estimates) = pad_cropped_edges(
            board,
            estimates,
            &final_grid,
            deskewed.width(),
            deskewed.height(),
        )?;
        let mine_count = mine_count::detect_mine_count(&deskewed, &final_grid, style);
        return Ok(ConfidenceBoard {
            board,
            style,
            mine_count,
            estimates,
        });
    }

    Err(MineScribeError::BoardNotFound)
}

/// Parses a Minesweeper board image into structured board contents, style, and optional mine count.
pub fn parse_board(image: &DynamicImage) -> Result<ParsedBoard, MineScribeError> {
    let result = parse_board_with_confidence(image)?;
    Ok(ParsedBoard {
        board: result.board,
        style: result.style,
        mine_count: result.mine_count,
    })
}

/// Detects a Minesweeper board inside the provided image.
pub fn detect_board(image: &DynamicImage) -> Result<Board, MineScribeError> {
    Ok(parse_board(image)?.board)
}

/// Runs the grid-localization, style-detection, and mine-counter stages without full classification.
pub fn analyze_image(image: &DynamicImage) -> DetectionDebug {
    let rgb = image.to_rgb8();
    if clean_one::looks_like_clean_one(&rgb)
        && let Some(grid) = clean_one::find_clean_one_grid(&rgb)
    {
        let mine_count = mine_count::detect_mine_count(&rgb, &grid, BoardStyle::CleanOne);
        return DetectionDebug {
            grid: Some(grid),
            style: Some(BoardStyle::CleanOne),
            mine_count,
        };
    }

    let grid = grid::find_grid_by_edges(&rgb);
    let style = grid.map(|g| style::classify_grid_style(&rgb, &g));
    let mine_count = match (grid, style) {
        (Some(g), Some(s)) => mine_count::detect_mine_count(&rgb, &g, s),
        _ => None,
    };
    DetectionDebug {
        grid,
        style,
        mine_count,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_only_cropped_starved_edges() {
        // 3x2 board touching left and top edges of a 200x200 image.
        // Cell (0,0) is `4` with only 1 mine-capable neighbor (top & left are starved).
        let board = Board::new(
            3,
            2,
            vec![
                Cell::Number(4),
                Cell::Empty,
                Cell::Empty,
                Cell::Hidden,
                Cell::Empty,
                Cell::Empty,
            ],
        )
        .unwrap();
        let grid = Grid {
            x0: 0.0,
            y0: 0.0,
            cell_w: 20.0,
            cell_h: 20.0,
            cols: 3,
            rows: 2,
            line_contrast: 3.0,
        };
        let estimates: Vec<CellEstimate> = (0..6)
            .map(|i| CellEstimate::certain(board.get(i / 3, i % 3).unwrap()))
            .collect();
        let (padded, padded_est) = pad_cropped_edges(board, estimates, &grid, 200, 200).unwrap();
        assert_eq!((padded.width(), padded.height()), (4, 3));
        assert_eq!(padded_est.len(), 12);
        assert_eq!(padded.to_string(), "....\n.400\n..00");
        assert_eq!(padded_est[0].cell, Cell::Hidden);
        assert_eq!(padded_est[5].cell, Cell::Number(4));
    }

    #[test]
    fn does_not_pad_valid_edge_away_from_boundary() {
        let board = Board::new(
            2,
            2,
            vec![Cell::Number(4), Cell::Empty, Cell::Empty, Cell::Empty],
        )
        .unwrap();
        let grid = Grid {
            x0: 50.0,
            y0: 50.0,
            cell_w: 20.0,
            cell_h: 20.0,
            cols: 2,
            rows: 2,
            line_contrast: 3.0,
        };
        let estimates = vec![CellEstimate::certain(Cell::Hidden); 4];
        let (out, _) = pad_cropped_edges(board.clone(), estimates, &grid, 200, 200).unwrap();
        assert_eq!(out, board);
    }

    #[test]
    fn confidence_board_serializes_valid_json() {
        let board = Board::new(2, 1, vec![Cell::Number(6), Cell::Empty]).unwrap();
        let cb = ConfidenceBoard {
            board,
            style: BoardStyle::ClassicDark,
            mine_count: Some(5),
            estimates: vec![
                CellEstimate {
                    cell: Cell::Number(6),
                    candidates: vec![
                        crate::board::CellConfidence {
                            cell: Cell::Number(6),
                            probability: 0.55,
                        },
                        crate::board::CellConfidence {
                            cell: Cell::Number(1),
                            probability: 0.30,
                        },
                    ],
                },
                CellEstimate::single(Cell::Empty, 0.98),
            ],
        };
        assert_eq!(
            cb.to_json(),
            r#"{"width":2,"height":1,"style":"classic-dark","mine_count":5,"cells":[{"cell":"6","candidates":[{"cell":"6","p":0.550},{"cell":"1","p":0.300}],"other":0.150},{"cell":"0","candidates":[{"cell":"0","p":0.980}],"other":0.020}]}"#
        );
    }
}
