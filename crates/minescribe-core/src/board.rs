use std::fmt;

use crate::error::MineScribeError;

/// Logical state of a single cell on a Minesweeper board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Hidden,
    Flagged,
    Empty,
    Number(u8),
    Mine,
    Unknown,
}

/// Row-major representation of a detected Minesweeper board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}

impl Board {
    /// Creates a new board from a row-major vector of cells.
    pub fn new(width: usize, height: usize, cells: Vec<Cell>) -> Result<Self, MineScribeError> {
        let expected =
            width
                .checked_mul(height)
                .ok_or(MineScribeError::InvalidBoardDimensions {
                    width,
                    height,
                    cell_count: cells.len(),
                })?;
        if cells.len() != expected {
            return Err(MineScribeError::InvalidBoardDimensions {
                width,
                height,
                cell_count: cells.len(),
            });
        }

        Ok(Self {
            width,
            height,
            cells,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn get(&self, row: usize, col: usize) -> Option<Cell> {
        if row >= self.height || col >= self.width {
            return None;
        }
        self.cells.get(row * self.width + col).copied()
    }

    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        // When width is 0, Board::new guarantees cells is empty, so max(1) yields no rows.
        self.cells.chunks_exact(self.width.max(1))
    }
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::ascii::render_board(self))
    }
}
