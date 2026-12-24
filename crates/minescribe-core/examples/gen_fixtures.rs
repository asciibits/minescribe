use minescribe_core::board::{Board, Cell};
use minescribe_core::image::{Rgb, RgbImage};

const CELL: u32 = 32;
const PAD: u32 = 16;

struct Theme {
    frame: [u8; 3],
    grid_line: [u8; 3],
    revealed_bg: [u8; 3],
    raised_bg: [u8; 3],
    bevel_hi: [u8; 3],
    bevel_lo: [u8; 3],
    flag_red: [u8; 3],
    flag_pole: [u8; 3],
    mine_body: [u8; 3],
    mine_glint: [u8; 3],
    exploded_bg: [u8; 3],
    digits: [[u8; 3]; 8],
}

fn light_theme() -> Theme {
    Theme {
        frame: [192, 192, 192],
        grid_line: [128, 128, 128],
        revealed_bg: [192, 192, 192],
        raised_bg: [192, 192, 192],
        bevel_hi: [255, 255, 255],
        bevel_lo: [128, 128, 128],
        flag_red: [255, 0, 0],
        flag_pole: [0, 0, 0],
        mine_body: [0, 0, 0],
        mine_glint: [255, 255, 255],
        exploded_bg: [255, 0, 0],
        digits: [
            [0, 0, 255],     // 1 blue
            [0, 128, 0],     // 2 green
            [255, 0, 0],     // 3 red
            [0, 0, 128],     // 4 navy
            [128, 0, 0],     // 5 maroon
            [0, 128, 128],   // 6 teal
            [0, 0, 0],       // 7 black
            [128, 128, 128], // 8 gray
        ],
    }
}

fn dark_theme() -> Theme {
    Theme {
        frame: [48, 54, 60],
        grid_line: [32, 36, 40],
        revealed_bg: [58, 66, 74],
        raised_bg: [76, 84, 92],
        bevel_hi: [112, 122, 132],
        bevel_lo: [42, 47, 52],
        flag_red: [235, 70, 70],
        flag_pole: [16, 18, 20],
        mine_body: [16, 18, 20],
        mine_glint: [235, 240, 245],
        exploded_bg: [190, 48, 48],
        digits: [
            [123, 197, 255], // 1 sky blue
            [102, 193, 102], // 2 green
            [254, 118, 135], // 3 red
            [168, 128, 224], // 4 purple
            [225, 185, 50],  // 5 golden yellow (matches minesweeper.online dark)
            [0, 185, 185],   // 6 teal
            [153, 153, 153], // 7 medium gray (matches minesweeper.online & asciibits dark)
            [210, 215, 220], // 8 bright light gray
        ],
    }
}

// 5x7 crisp bitmap font for digits 1..=8.
const FONT: [[&str; 7]; 8] = [
    [
        "..#..", ".##..", "#.#..", "..#..", "..#..", "..#..", "#####",
    ],
    [
        ".###.", "#...#", "....#", "..##.", ".#...", "#....", "#####",
    ],
    [
        ".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###.",
    ],
    [
        "...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#.",
    ],
    [
        "#####", "#....", "####.", "....#", "....#", "#...#", ".###.",
    ],
    [
        "..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###.",
    ],
    [
        "#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#...",
    ],
    [
        ".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###.",
    ],
];

fn fill_rect(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, color: [u8; 3]) {
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            img.put_pixel(x, y, Rgb(color));
        }
    }
}

fn draw_raised(img: &mut RgbImage, x0: u32, y0: u32, theme: &Theme) {
    fill_rect(img, x0, y0, CELL, CELL, theme.raised_bg);
    // 1px outer border
    for i in 0..CELL {
        img.put_pixel(x0 + i, y0, Rgb(theme.grid_line));
        img.put_pixel(x0, y0 + i, Rgb(theme.grid_line));
    }
    // 3px inner 3D bevel
    for b in 1..4 {
        for i in b..(CELL - b) {
            img.put_pixel(x0 + i, y0 + b, Rgb(theme.bevel_hi));
            img.put_pixel(x0 + b, y0 + i, Rgb(theme.bevel_hi));
            img.put_pixel(x0 + i, y0 + CELL - b, Rgb(theme.bevel_lo));
            img.put_pixel(x0 + CELL - b, y0 + i, Rgb(theme.bevel_lo));
        }
    }
}

fn draw_revealed(img: &mut RgbImage, x0: u32, y0: u32, bg: [u8; 3], grid_line: [u8; 3]) {
    fill_rect(img, x0, y0, CELL, CELL, bg);
    for i in 0..CELL {
        img.put_pixel(x0 + i, y0, Rgb(grid_line));
        img.put_pixel(x0, y0 + i, Rgb(grid_line));
    }
}

fn draw_digit(img: &mut RgbImage, x0: u32, y0: u32, d: u8, color: [u8; 3]) {
    let glyph = FONT[(d - 1) as usize];
    let scale = 3u32;
    let ox = x0 + (CELL - 5 * scale) / 2;
    let oy = y0 + (CELL - 7 * scale) / 2;
    for (ry, row) in glyph.iter().enumerate() {
        for (cx, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                fill_rect(
                    img,
                    ox + cx as u32 * scale,
                    oy + ry as u32 * scale,
                    scale,
                    scale,
                    color,
                );
            }
        }
    }
}

fn draw_flag(img: &mut RgbImage, x0: u32, y0: u32, theme: &Theme) {
    draw_raised(img, x0, y0, theme);
    // Black pole and base
    fill_rect(img, x0 + 15, y0 + 8, 2, 14, theme.flag_pole);
    fill_rect(img, x0 + 11, y0 + 21, 10, 2, theme.flag_pole);
    fill_rect(img, x0 + 9, y0 + 23, 14, 2, theme.flag_pole);
    // Red flag triangle pointing left
    for dy in 0..9u32 {
        let width = (dy + 1).min(9 - dy / 3 + 2);
        let x_end = x0 + 17;
        let x_start = x_end.saturating_sub(width);
        for x in x_start..x_end {
            img.put_pixel(x, y0 + 8 + dy, Rgb(theme.flag_red));
        }
    }
}

fn draw_mine(img: &mut RgbImage, x0: u32, y0: u32, theme: &Theme, exploded: bool) {
    let bg = if exploded {
        theme.exploded_bg
    } else {
        theme.revealed_bg
    };
    draw_revealed(img, x0, y0, bg, theme.grid_line);
    let cx = x0 as f64 + CELL as f64 * 0.5;
    let cy = y0 as f64 + CELL as f64 * 0.5;
    // Spikes (horizontal, vertical, diagonal)
    fill_rect(img, x0 + 5, y0 + 15, 22, 2, theme.mine_body);
    fill_rect(img, x0 + 15, y0 + 5, 2, 22, theme.mine_body);
    for d in -8i32..=8 {
        let px = (cx + d as f64).round() as u32;
        let py1 = (cy + d as f64).round() as u32;
        let py2 = (cy - d as f64).round() as u32;
        img.put_pixel(px, py1, Rgb(theme.mine_body));
        img.put_pixel(px, py2, Rgb(theme.mine_body));
    }
    // Round mine body
    for y in y0..y0 + CELL {
        for x in x0..x0 + CELL {
            let dx = x as f64 + 0.5 - cx;
            let dy = y as f64 + 0.5 - cy;
            if dx * dx + dy * dy <= 7.8 * 7.8 {
                img.put_pixel(x, y, Rgb(theme.mine_body));
            }
        }
    }
    // Classic white specular highlight glint
    fill_rect(img, x0 + 12, y0 + 12, 3, 3, theme.mine_glint);
}

fn render_fixture(board: &Board, theme: &Theme, exploded: &[(usize, usize)]) -> RgbImage {
    let w = board.width() as u32 * CELL + PAD * 2;
    let h = board.height() as u32 * CELL + PAD * 2;
    let mut img = RgbImage::from_pixel(w, h, Rgb(theme.frame));

    for row in 0..board.height() {
        for col in 0..board.width() {
            let x0 = PAD + col as u32 * CELL;
            let y0 = PAD + row as u32 * CELL;
            match board.get(row, col).unwrap() {
                Cell::Hidden => draw_raised(&mut img, x0, y0, theme),
                Cell::Flagged => draw_flag(&mut img, x0, y0, theme),
                Cell::Empty => draw_revealed(&mut img, x0, y0, theme.revealed_bg, theme.grid_line),
                Cell::Number(n) => {
                    draw_revealed(&mut img, x0, y0, theme.revealed_bg, theme.grid_line);
                    draw_digit(&mut img, x0, y0, n, theme.digits[(n - 1) as usize]);
                }
                Cell::Mine => draw_mine(&mut img, x0, y0, theme, exploded.contains(&(row, col))),
                Cell::Unknown => {
                    draw_revealed(&mut img, x0, y0, theme.revealed_bg, theme.grid_line)
                }
            }
        }
    }

    // Outer bottom/right grid border
    let gx0 = PAD;
    let gy0 = PAD;
    let gx1 = PAD + board.width() as u32 * CELL;
    let gy1 = PAD + board.height() as u32 * CELL;
    for x in gx0..=gx1 {
        img.put_pixel(x, gy1, Rgb(theme.grid_line));
    }
    for y in gy0..=gy1 {
        img.put_pixel(gx1, y, Rgb(theme.grid_line));
    }

    img
}

fn sample_board() -> Board {
    use Cell::*;
    // 10x8 board containing every cell state: `.`, `#`, `F`, `1`..=`8`, and `*`.
    let rows = [
        [
            Empty,
            Empty,
            Number(1),
            Hidden,
            Hidden,
            Flagged,
            Number(2),
            Number(1),
            Empty,
            Empty,
        ],
        [
            Empty,
            Number(1),
            Number(2),
            Number(3),
            Number(4),
            Number(3),
            Number(2),
            Number(1),
            Number(1),
            Empty,
        ],
        [
            Empty,
            Number(1),
            Flagged,
            Mine,
            Flagged,
            Mine,
            Number(2),
            Mine,
            Number(1),
            Empty,
        ],
        [
            Number(1),
            Number(2),
            Number(3),
            Number(7),
            Number(8),
            Number(6),
            Number(4),
            Number(2),
            Number(1),
            Empty,
        ],
        [
            Flagged,
            Number(2),
            Mine,
            Number(5),
            Number(6),
            Number(7),
            Mine,
            Number(3),
            Number(2),
            Number(1),
        ],
        [
            Number(1),
            Number(2),
            Number(3),
            Number(4),
            Mine,
            Number(8),
            Number(3),
            Number(4),
            Flagged,
            Number(1),
        ],
        [
            Empty,
            Empty,
            Number(1),
            Number(2),
            Number(3),
            Number(4),
            Number(2),
            Number(3),
            Number(2),
            Number(1),
        ],
        [
            Hidden,
            Hidden,
            Empty,
            Number(1),
            Flagged,
            Number(1),
            Empty,
            Number(1),
            Mine,
            Hidden,
        ],
    ];
    let cells: Vec<Cell> = rows.into_iter().flatten().collect();
    Board::new(10, 8, cells).expect("valid 10x8 board")
}

fn main() {
    let board = sample_board();
    let exploded = [(2, 3)];

    let light = render_fixture(&board, &light_theme(), &exploded);
    light
        .save("tests/fixtures/synth_classic_light_all.png")
        .expect("save light fixture");

    let dark = render_fixture(&board, &dark_theme(), &exploded);
    dark.save("tests/fixtures/synth_classic_dark_all.png")
        .expect("save dark fixture");

    println!(
        "Generated:\n  tests/fixtures/synth_classic_light_all.png\n  tests/fixtures/synth_classic_dark_all.png"
    );
    println!("\nExpected ASCII:\n{board}");
}
