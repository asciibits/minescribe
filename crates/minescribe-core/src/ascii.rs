use crate::board::{Board, Cell};

/// Maps a single [`Cell`] to its ASCII symbol.
pub fn cell_to_char(cell: Cell) -> char {
    match cell {
        Cell::Hidden => '#',
        Cell::Flagged => 'F',
        Cell::Empty => '.',
        Cell::Number(n @ 1..=8) => (b'0' + n) as char,
        Cell::Number(_) => '?',
        Cell::Mine => '*',
        Cell::Unknown => '?',
    }
}

/// Renders a [`Board`] as newline-separated ASCII rows.
pub fn render_board(board: &Board) -> String {
    if board.width() == 0 || board.height() == 0 {
        return String::new();
    }

    let mut out = String::with_capacity(board.height() * (board.width() + 1));
    for (idx, row) in board.rows().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for &cell in row {
            out.push(cell_to_char(cell));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_small_board() {
        let board = Board::new(
            3,
            2,
            vec![
                Cell::Empty,
                Cell::Number(1),
                Cell::Flagged,
                Cell::Number(2),
                Cell::Hidden,
                Cell::Mine,
            ],
        )
        .expect("valid dimensions");

        assert_eq!(render_board(&board), ".1F\n2#*");
        assert_eq!(board.to_string(), ".1F\n2#*");
    }

    #[test]
    fn rejects_mismatched_dimensions() {
        let err = Board::new(2, 2, vec![Cell::Hidden; 3]).unwrap_err();
        assert!(matches!(
            err,
            crate::MineScribeError::InvalidBoardDimensions { .. }
        ));
    }
}
