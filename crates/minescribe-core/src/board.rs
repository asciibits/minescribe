use std::fmt;

use crate::error::MineScribeError;

/// A candidate cell classification with its heuristic probability in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellConfidence {
    pub cell: Cell,
    /// Normalized confidence score in `[0.0, 1.0]`.
    pub probability: f32,
}

/// Ranked candidate classifications for a single cell.
#[derive(Debug, Clone, PartialEq)]
pub struct CellEstimate {
    /// Winning classification (matches the corresponding entry in [`Board`]).
    pub cell: Cell,
    /// Candidate `(cell, probability)` pairs sorted descending by probability.
    pub candidates: Vec<CellConfidence>,
}

impl CellEstimate {
    /// Creates an estimate representing high certainty for a single cell state.
    pub fn certain(cell: Cell) -> Self {
        Self::single(cell, 1.0)
    }

    /// Creates an estimate with a single candidate at `probability` (remaining mass is `other`).
    pub fn single(cell: Cell, probability: f32) -> Self {
        let p = probability.clamp(0.0, 1.0);
        Self {
            cell,
            candidates: vec![CellConfidence {
                cell,
                probability: p,
            }],
        }
    }

    /// Converts raw similarity scores into a temperature-scaled softmax distribution,
    /// retaining candidates with `probability >= min_prob` up to `max_candidates`.
    ///
    /// If a structural tie-breaker overrode the raw top score to `chosen`, `chosen`
    /// is ensured to lead the returned distribution.
    pub fn from_scores(
        chosen: Cell,
        scores: &[(Cell, f32)],
        temperature: f32,
        min_prob: f32,
        max_candidates: usize,
    ) -> Self {
        if scores.is_empty() || temperature <= 0.0 || max_candidates == 0 {
            return Self::single(chosen, 1.0);
        }

        let max_s = scores
            .iter()
            .map(|&(_, s)| s)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut exps: Vec<(Cell, f32)> = scores
            .iter()
            .map(|&(c, s)| (c, ((s - max_s) / temperature).exp()))
            .collect();
        let sum: f32 = exps.iter().map(|&(_, e)| e).sum();
        if sum <= 0.0 || !sum.is_finite() {
            return Self::single(chosen, 1.0);
        }

        for item in &mut exps {
            item.1 /= sum;
        }
        exps.sort_by(|a, b| b.1.total_cmp(&a.1));

        // If a structural tie-breaker selected `chosen` over a slightly higher raw NCC score,
        // swap their probabilities so the reported winner always has the top confidence.
        if let Some(chosen_idx) = exps.iter().position(|&(c, _)| c == chosen)
            && chosen_idx != 0
        {
            let top_p = exps[0].1;
            let chosen_p = exps[chosen_idx].1;
            exps[0].1 = chosen_p;
            exps[chosen_idx].1 = top_p;
            exps.swap(0, chosen_idx);
        }

        let candidates: Vec<CellConfidence> = exps
            .into_iter()
            .filter(|&(c, p)| c == chosen || p >= min_prob)
            .take(max_candidates)
            .map(|(cell, probability)| CellConfidence { cell, probability })
            .collect();

        Self {
            cell: chosen,
            candidates,
        }
    }

    /// Probability assigned to the winning [`CellEstimate::cell`].
    pub fn top_probability(&self) -> f32 {
        self.candidates
            .first()
            .map_or(0.0, |c| c.probability.clamp(0.0, 1.0))
    }

    /// Residual probability mass not covered by [`CellEstimate::candidates`] ("other").
    pub fn other_probability(&self) -> f32 {
        let sum: f32 = self.candidates.iter().map(|c| c.probability).sum();
        (1.0 - sum).clamp(0.0, 1.0)
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_estimate_softmax_ranks_and_tracks_other_probability() {
        let est = CellEstimate::from_scores(
            Cell::Number(6),
            &[
                (Cell::Number(6), 0.78),
                (Cell::Number(1), 0.70),
                (Cell::Number(8), 0.50),
                (Cell::Number(3), 0.10),
            ],
            0.14,
            0.05,
            2,
        );
        assert_eq!(est.cell, Cell::Number(6));
        assert_eq!(est.candidates.len(), 2);
        assert_eq!(est.candidates[0].cell, Cell::Number(6));
        assert_eq!(est.candidates[1].cell, Cell::Number(1));
        assert!(est.candidates[0].probability > est.candidates[1].probability);
        let total: f32 =
            est.candidates.iter().map(|c| c.probability).sum::<f32>() + est.other_probability();
        assert!((total - 1.0).abs() < 1e-4);
    }

    #[test]
    fn cell_estimate_tie_breaker_swaps_winner_to_front() {
        let est = CellEstimate::from_scores(
            Cell::Number(5),
            &[(Cell::Number(3), 0.80), (Cell::Number(5), 0.77)],
            0.14,
            0.01,
            4,
        );
        assert_eq!(est.cell, Cell::Number(5));
        assert_eq!(est.candidates[0].cell, Cell::Number(5));
        assert!(est.candidates[0].probability >= est.candidates[1].probability);
    }
}
