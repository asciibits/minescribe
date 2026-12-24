use crate::board::{Board, Cell};

/// Formatting options for rendering a [`Board`] as ASCII text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsciiOptions {
    /// Insert a single space between adjacent cells in each row.
    pub spaced: bool,
    /// Wrap the rendered board in a `+---+` / `|...|` border.
    pub bordered: bool,
    /// Symbol for [`Cell::Hidden`].
    pub hidden: char,
    /// Symbol for [`Cell::Flagged`].
    pub flagged: char,
    /// Symbol for [`Cell::Empty`].
    pub empty: char,
    /// Symbol for [`Cell::Mine`].
    pub mine: char,
    /// Symbol for [`Cell::Unknown`] (or out-of-range numbers).
    pub unknown: char,
}

impl Default for AsciiOptions {
    fn default() -> Self {
        Self {
            spaced: false,
            bordered: false,
            hidden: '.',
            flagged: 'f',
            empty: '0',
            mine: '*',
            unknown: '?',
        }
    }
}

/// Maps a single [`Cell`] to its ASCII symbol using the default symbols.
pub fn cell_to_char(cell: Cell) -> char {
    cell_to_char_with_options(cell, &AsciiOptions::default())
}

/// Maps a single [`Cell`] to its ASCII symbol using `options`.
pub fn cell_to_char_with_options(cell: Cell, options: &AsciiOptions) -> char {
    match cell {
        Cell::Hidden => options.hidden,
        Cell::Flagged => options.flagged,
        Cell::Empty => options.empty,
        Cell::Number(n @ 1..=8) => (b'0' + n) as char,
        Cell::Number(_) => options.unknown,
        Cell::Mine => options.mine,
        Cell::Unknown => options.unknown,
    }
}

/// Renders a [`Board`] as newline-separated ASCII rows using default options.
pub fn render_board(board: &Board) -> String {
    render_board_with_options(board, &AsciiOptions::default())
}

/// Renders a [`Board`] as ASCII text using the provided [`AsciiOptions`].
pub fn render_board_with_options(board: &Board, options: &AsciiOptions) -> String {
    if board.width() == 0 || board.height() == 0 {
        return String::new();
    }

    let inner_width = if options.spaced {
        board.width() * 2 - 1
    } else {
        board.width()
    };
    let line_cap = inner_width + if options.bordered { 3 } else { 1 };
    let total_rows = board.height() + if options.bordered { 2 } else { 0 };
    let mut out = String::with_capacity(total_rows * line_cap);

    let push_border = |buf: &mut String| {
        buf.push('+');
        for _ in 0..(inner_width + 2) {
            buf.push('-');
        }
        buf.push('+');
    };

    if options.bordered {
        push_border(&mut out);
        out.push('\n');
    }

    for (idx, row) in board.rows().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if options.bordered {
            out.push('|');
            out.push(' ');
        }
        for (c_idx, &cell) in row.iter().enumerate() {
            if options.spaced && c_idx > 0 {
                out.push(' ');
            }
            out.push(cell_to_char_with_options(cell, options));
        }
        if options.bordered {
            out.push(' ');
            out.push('|');
        }
    }

    if options.bordered {
        out.push('\n');
        push_border(&mut out);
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

        assert_eq!(render_board(&board), "01f\n2.*");
        assert_eq!(board.to_string(), "01f\n2.*");
    }

    #[test]
    fn renders_with_spaced_bordered_and_custom_symbols() {
        let board = Board::new(
            3,
            2,
            vec![
                Cell::Empty,
                Cell::Number(1),
                Cell::Flagged,
                Cell::Hidden,
                Cell::Mine,
                Cell::Unknown,
            ],
        )
        .expect("valid dimensions");

        let opts = AsciiOptions {
            spaced: true,
            bordered: true,
            hidden: '?',
            flagged: 'P',
            empty: '_',
            mine: 'X',
            unknown: '!',
        };
        assert_eq!(
            render_board_with_options(&board, &opts),
            "+-------+\n| _ 1 P |\n| ? X ! |\n+-------+"
        );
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
