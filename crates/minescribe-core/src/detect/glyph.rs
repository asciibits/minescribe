//! Shared shape-first `8x12` glyph extraction and normalized cross-correlation (NCC) matching.

use image::RgbImage;

use crate::board::Cell;

pub const TW: usize = 8;
pub const TH: usize = 12;
pub const T_LEN: usize = TW * TH;

#[inline]
fn color_dist_sq(a: [u8; 3], b: [u8; 3]) -> f64 {
    let dr = a[0] as f64 - b[0] as f64;
    let dg = a[1] as f64 - b[1] as f64;
    let db = a[2] as f64 - b[2] as f64;
    dr * dr + dg * dg + db * db
}

/// Renders an `8x12` template string (`'#'` = 1.0, `'.'` = 0.0) into `[f32; 96]`.
pub const fn parse_template(rows: [&str; TH]) -> [f32; T_LEN] {
    let mut out = [0.0f32; T_LEN];
    let mut r = 0;
    while r < TH {
        let bytes = rows[r].as_bytes();
        let mut c = 0;
        while c < TW {
            out[r * TW + c] = if bytes[c] == b'#' { 1.0 } else { 0.0 };
            c += 1;
        }
        r += 1;
    }
    out
}

/// Bold block font templates extracted from classic Minesweeper / `minesweeper.online`.
pub const CLASSIC_TEMPLATES: [(Cell, [f32; T_LEN]); 9] = [
    (
        Cell::Number(1),
        parse_template([
            "...###..", "..####..", ".#####..", "######..", "######..", "..####..", "..####..",
            "..####..", "..####..", "########", "########", "########",
        ]),
    ),
    (
        Cell::Number(2),
        parse_template([
            "########", "########", "########", "##....##", ".....###", "...#####", ".######.",
            "#####...", "###.....", "########", "########", "########",
        ]),
    ),
    (
        Cell::Number(3),
        parse_template([
            "########", "########", ".....###", "......##", "...#####", "..######", "..######",
            ".....###", "......##", "########", "########", "########",
        ]),
    ),
    (
        Cell::Number(4),
        parse_template([
            ".######.", ".######.", ".######.", ".##.###.", "###.####", "########", "########",
            "....####", "....###.", "....###.", "....###.", "....###.",
        ]),
    ),
    (
        Cell::Number(5),
        parse_template([
            "########", "########", "###.....", "###.....", "########", "########", "########",
            ".....###", ".....###", "########", "########", "########",
        ]),
    ),
    (
        Cell::Number(6),
        parse_template([
            "#######.", "#######.", "#######.", "###.....", "###.....", "########", "########",
            "########", "###..###", "###..###", "########", "########",
        ]),
    ),
    (
        Cell::Number(7),
        parse_template([
            "########", "########", "########", ".....###", ".....###", ".....###", ".....##.",
            "....###.", "....###.", "...###..", "...###..", "...##...",
        ]),
    ),
    (
        Cell::Number(8),
        parse_template([
            "########", "########", "########", "##...###", "###..###", "#######.", "#######.",
            "###..###", "##...###", "###..###", "########", "########",
        ]),
    ),
    (
        Cell::Mine,
        parse_template([
            "...##...", ".######.", ".######.", ".######.", "#######.", "########", "###.####",
            "#######.", ".######.", ".######.", "#######.", "...##...",
        ]),
    ),
];

/// Clean sans-serif digit prototypes (used by *Minesweeper - The Clean One* and Google).
pub const SANS_TEMPLATES: [(Cell, [f32; T_LEN]); 8] = [
    (
        Cell::Number(1),
        parse_template([
            "....####", ".#######", "#####.##", "#....###", ".....###", ".....###", ".....###",
            ".....###", ".....###", ".....###", ".....###", ".....###",
        ]),
    ),
    (
        Cell::Number(2),
        parse_template([
            ".######.", "########", "##....##", "......##", ".....###", "....###.", "...###..",
            "..###...", ".###....", "###.....", "########", "########",
        ]),
    ),
    (
        Cell::Number(3),
        parse_template([
            ".######.", "########", "##....##", "......##", ".....###", "..#####.", "..#####.",
            "......##", "......##", "##....##", "########", ".######.",
        ]),
    ),
    (
        Cell::Number(4),
        parse_template([
            ".....##.", "....###.", "...####.", "..#####.", ".###.##.", "###..##.", "##...##.",
            "########", "########", ".....##.", ".....##.", ".....##.",
        ]),
    ),
    (
        Cell::Number(5),
        parse_template([
            "#######.", "#######.", "##......", "##......", "######..", "#######.", ".....###",
            "......##", "......##", "##...###", "#######.", ".#####..",
        ]),
    ),
    (
        Cell::Number(6),
        parse_template([
            "..#####.", ".######.", "###.....", "##......", "##.###..", "#######.", "###..###",
            "##....##", "##....##", "###..###", ".######.", "..####..",
        ]),
    ),
    (
        Cell::Number(7),
        parse_template([
            "########", "########", "......##", ".....##.", ".....##.", "....##..", "....##..",
            "...##...", "...##...", "..##....", "..##....", "..##....",
        ]),
    ),
    (
        Cell::Number(8),
        parse_template([
            ".######.", "########", "##....##", "##....##", ".######.", ".######.", "##....##",
            "##....##", "##....##", "##....##", "########", ".######.",
        ]),
    ),
];

/// Sans-serif prototypes for `'0'` and `'9'` (used by header mine-count parsers alongside
/// [`SANS_TEMPLATES`]).
pub const SANS_ZERO_TEMPLATE: [f32; T_LEN] = parse_template([
    ".######.", "########", "##....##", "##....##", "##....##", "##....##", "##....##", "##....##",
    "##....##", "##....##", "########", ".######.",
]);

pub const SANS_NINE_TEMPLATE: [f32; T_LEN] = parse_template([
    "..####..", ".######.", "###..###", "##....##", "##....##", "###..###", ".#######", "..###.##",
    "......##", ".....###", ".######.", ".#####..",
]);

/// Shifts an `8x12` bitmap by `(dx, dy)` pixels, zero-padding out-of-bounds edges.
fn shift_bitmap(sample: &[f32; T_LEN], dx: isize, dy: isize) -> [f32; T_LEN] {
    let mut out = [0.0f32; T_LEN];
    for r in 0..TH {
        let sr = r as isize - dy;
        if !(0..TH as isize).contains(&sr) {
            continue;
        }
        for c in 0..TW {
            let sc = c as isize - dx;
            if (0..TW as isize).contains(&sc) {
                out[r * TW + c] = sample[sr as usize * TW + sc as usize];
            }
        }
    }
    out
}

/// Evaluates NCC at `(0, 0)` plus cardinal `±1px` shifts (with a small penalty on shifted
/// matches so exact alignments always break ties) to absorb minor bounding-box wobble.
pub fn ncc_shift_tolerant(sample: &[f32; T_LEN], tmpl: &[f32; T_LEN]) -> f32 {
    const SHIFT_PENALTY: f32 = 0.025;
    let mut best = ncc(sample, tmpl);
    for &(dx, dy) in &[(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
        let shifted = shift_bitmap(sample, dx, dy);
        best = best.max(ncc(&shifted, tmpl) - SHIFT_PENALTY);
    }
    best
}

/// Computes normalized cross-correlation (in `[-1, 1]`) between two `8x12` vectors.
pub fn ncc(sample: &[f32; T_LEN], tmpl: &[f32; T_LEN]) -> f32 {
    let s_mean: f32 = sample.iter().sum::<f32>() / T_LEN as f32;
    let t_mean: f32 = tmpl.iter().sum::<f32>() / T_LEN as f32;
    let mut dot = 0.0f32;
    let mut s_norm_sq = 0.0f32;
    let mut t_norm_sq = 0.0f32;
    for i in 0..T_LEN {
        let ds = sample[i] - s_mean;
        let dt = tmpl[i] - t_mean;
        dot += ds * dt;
        s_norm_sq += ds * ds;
        t_norm_sq += dt * dt;
    }
    let denom = (s_norm_sq * t_norm_sq).sqrt();
    if denom < 1e-4 { 0.0 } else { dot / denom }
}

/// Prototype template paired with its target cell label and optional horizontal mirror flag.
#[derive(Debug, Clone, Copy)]
pub struct Prototype {
    pub cell: Cell,
    pub bitmap: [f32; T_LEN],
    pub allow_flip_h: bool,
}

/// Classic/modern flag silhouettes (matched with horizontal mirroring so left- and
/// right-pointing flags share the same compact templates).
pub const CLASSIC_FLAG_TEMPLATES: [Prototype; 3] = [
    // Classic Win95 / Minesweeper X pedestal flag.
    Prototype {
        cell: Cell::Flagged,
        allow_flip_h: true,
        bitmap: parse_template([
            "..###...", ".####...", "#####...", ".####...", "..###...", "...##...", "...##...",
            "..###...", ".#####..", ".#####..", "########", "########",
        ]),
    },
    // Modern slim-pole flag with stepped base (e.g., minesweeper.online dark).
    Prototype {
        cell: Cell::Flagged,
        allow_flip_h: true,
        bitmap: parse_template([
            "...##...", "..###...", ".####...", "#####...", "..###...", "...##...", "...##...",
            "...##...", "...##...", "..####..", ".######.", "########",
        ]),
    },
    // Centered pennant/triangle flag on a thin vertical pole (e.g., rounded dark skins).
    Prototype {
        cell: Cell::Flagged,
        allow_flip_h: true,
        bitmap: parse_template([
            "..#.....", "..##....", "..###...", "..####..", "..#####.", "..#####.", "..####..",
            "..###...", "..##....", "..#.....", "..###...", "#######.",
        ]),
    },
];

/// Fixture-derived soft `[0.0, 1.0]` prototypes averaged across real `minesweeper.online` and
/// `asciibits` light/dark golden fixtures (`n = 2,270` glyphs total).
pub const CLASSIC_SOFT_TEMPLATES: [(Cell, [f32; T_LEN]); 9] = [
    // Cell::Number(1) (n=913)
    (
        Cell::Number(1),
        [
            0.00, 0.00, 0.03, 0.53, 0.90, 0.51, 0.02, 0.00, 0.00, 0.01, 0.21, 0.81, 1.00, 0.57,
            0.02, 0.00, 0.03, 0.25, 0.73, 0.99, 1.00, 0.57, 0.02, 0.00, 0.47, 0.82, 0.99, 1.00,
            1.00, 0.57, 0.02, 0.00, 0.42, 0.52, 0.75, 0.99, 1.00, 0.57, 0.02, 0.00, 0.00, 0.01,
            0.47, 0.97, 1.00, 0.57, 0.02, 0.00, 0.00, 0.00, 0.47, 0.97, 1.00, 0.57, 0.02, 0.00,
            0.00, 0.00, 0.47, 0.97, 1.00, 0.57, 0.02, 0.00, 0.00, 0.01, 0.48, 0.97, 1.00, 0.57,
            0.03, 0.00, 0.40, 0.48, 0.73, 0.98, 1.00, 0.78, 0.51, 0.45, 0.77, 0.94, 0.96, 0.99,
            1.00, 0.98, 0.95, 0.87, 0.62, 0.77, 0.78, 0.78, 0.78, 0.78, 0.78, 0.72,
        ],
    ),
    // Cell::Number(2) (n=751)
    (
        Cell::Number(2),
        [
            0.50, 0.84, 0.86, 0.86, 0.86, 0.86, 0.85, 0.49, 0.76, 1.00, 0.99, 0.99, 0.99, 0.99,
            1.00, 0.77, 0.80, 0.99, 0.66, 0.43, 0.43, 0.61, 0.99, 0.83, 0.43, 0.52, 0.22, 0.03,
            0.03, 0.31, 0.98, 0.83, 0.00, 0.00, 0.01, 0.06, 0.39, 0.72, 0.99, 0.76, 0.00, 0.02,
            0.24, 0.55, 0.95, 0.99, 0.98, 0.57, 0.18, 0.63, 0.95, 0.99, 0.94, 0.71, 0.27, 0.03,
            0.58, 0.96, 0.98, 0.81, 0.46, 0.18, 0.02, 0.00, 0.80, 1.00, 0.57, 0.11, 0.02, 0.01,
            0.01, 0.01, 0.81, 0.99, 0.73, 0.54, 0.53, 0.53, 0.53, 0.41, 0.80, 0.99, 0.99, 0.99,
            0.99, 0.99, 0.98, 0.78, 0.45, 0.57, 0.59, 0.60, 0.62, 0.64, 0.67, 0.54,
        ],
    ),
    // Cell::Number(3) (n=421)
    (
        Cell::Number(3),
        [
            0.83, 0.97, 0.97, 0.97, 0.97, 0.97, 0.90, 0.46, 0.88, 0.98, 0.98, 0.98, 0.99, 0.99,
            0.99, 0.77, 0.35, 0.40, 0.39, 0.39, 0.40, 0.67, 1.00, 0.83, 0.01, 0.02, 0.02, 0.02,
            0.03, 0.41, 0.99, 0.83, 0.00, 0.00, 0.13, 0.24, 0.25, 0.57, 0.99, 0.66, 0.00, 0.00,
            0.44, 0.82, 0.82, 0.91, 0.92, 0.31, 0.00, 0.00, 0.49, 0.91, 0.92, 0.96, 0.90, 0.24,
            0.00, 0.00, 0.20, 0.37, 0.38, 0.66, 0.98, 0.52, 0.01, 0.01, 0.01, 0.01, 0.02, 0.41,
            0.99, 0.82, 0.22, 0.25, 0.25, 0.25, 0.26, 0.59, 0.99, 0.83, 0.78, 0.88, 0.88, 0.88,
            0.88, 0.95, 0.99, 0.82, 0.86, 0.99, 0.99, 0.99, 0.99, 0.99, 0.98, 0.65,
        ],
    ),
    // Cell::Number(4) (n=126)
    (
        Cell::Number(4),
        [
            0.00, 0.35, 0.91, 0.71, 0.30, 0.93, 0.80, 0.11, 0.02, 0.59, 0.99, 0.55, 0.33, 0.97,
            0.83, 0.11, 0.09, 0.78, 0.95, 0.31, 0.34, 0.98, 0.83, 0.11, 0.27, 0.92, 0.82, 0.12,
            0.35, 0.98, 0.83, 0.11, 0.53, 1.00, 0.71, 0.14, 0.44, 0.99, 0.85, 0.19, 0.74, 1.00,
            0.89, 0.75, 0.84, 1.00, 0.95, 0.61, 0.82, 0.92, 0.92, 0.92, 0.95, 1.00, 0.99, 0.76,
            0.31, 0.36, 0.36, 0.36, 0.59, 0.99, 0.90, 0.37, 0.00, 0.00, 0.00, 0.00, 0.36, 0.99,
            0.83, 0.12, 0.00, 0.00, 0.00, 0.00, 0.36, 0.99, 0.83, 0.11, 0.00, 0.00, 0.00, 0.00,
            0.35, 0.99, 0.83, 0.11, 0.00, 0.00, 0.00, 0.00, 0.35, 0.99, 0.83, 0.11,
        ],
    ),
    // Cell::Number(5) (n=29)
    (
        Cell::Number(5),
        [
            0.84, 0.95, 0.95, 0.95, 0.95, 0.95, 0.95, 0.81, 0.89, 1.00, 1.00, 1.00, 1.00, 1.00,
            1.00, 0.80, 0.89, 1.00, 0.66, 0.42, 0.42, 0.43, 0.42, 0.30, 0.89, 1.00, 0.39, 0.01,
            0.01, 0.01, 0.01, 0.00, 0.89, 1.00, 0.53, 0.22, 0.22, 0.22, 0.22, 0.09, 0.89, 1.00,
            0.91, 0.86, 0.86, 0.86, 0.85, 0.57, 0.84, 0.94, 0.94, 0.94, 0.94, 0.98, 1.00, 0.87,
            0.30, 0.34, 0.34, 0.34, 0.35, 0.65, 1.00, 0.87, 0.00, 0.00, 0.00, 0.00, 0.00, 0.44,
            1.00, 0.87, 0.29, 0.33, 0.33, 0.33, 0.33, 0.64, 1.00, 0.87, 0.86, 0.97, 0.97, 0.97,
            0.97, 0.99, 1.00, 0.86, 0.86, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 0.70,
        ],
    ),
    // Cell::Number(6) (n=12)
    (
        Cell::Number(6),
        [
            0.63, 0.95, 0.95, 0.95, 0.95, 0.95, 0.95, 0.25, 0.93, 1.00, 1.00, 1.00, 1.00, 1.00,
            0.96, 0.21, 0.97, 1.00, 0.68, 0.45, 0.45, 0.45, 0.42, 0.06, 0.97, 1.00, 0.41, 0.00,
            0.00, 0.00, 0.00, 0.00, 0.97, 1.00, 0.59, 0.30, 0.30, 0.30, 0.29, 0.11, 0.97, 1.00,
            0.99, 0.98, 0.98, 0.98, 0.97, 0.62, 0.97, 1.00, 0.97, 0.95, 0.95, 0.98, 1.00, 0.96,
            0.97, 1.00, 0.57, 0.27, 0.28, 0.58, 1.00, 0.96, 0.97, 1.00, 0.39, 0.00, 0.00, 0.39,
            1.00, 0.96, 0.97, 1.00, 0.62, 0.36, 0.36, 0.63, 1.00, 0.96, 0.93, 1.00, 1.00, 1.00,
            1.00, 1.00, 1.00, 0.92, 0.62, 1.00, 1.00, 1.00, 1.00, 1.00, 0.98, 0.58,
        ],
    ),
    // Cell::Number(7) (n=9)
    (
        Cell::Number(7),
        [
            0.83, 0.87, 0.87, 0.87, 0.87, 0.87, 0.87, 0.79, 0.94, 1.00, 1.00, 1.00, 1.00, 1.00,
            1.00, 0.91, 0.53, 0.60, 0.60, 0.60, 0.60, 0.78, 1.00, 0.91, 0.00, 0.00, 0.00, 0.00,
            0.00, 0.44, 1.00, 0.90, 0.00, 0.00, 0.00, 0.00, 0.00, 0.47, 1.00, 0.87, 0.00, 0.00,
            0.00, 0.00, 0.02, 0.65, 1.00, 0.68, 0.00, 0.00, 0.00, 0.00, 0.17, 0.96, 0.97, 0.29,
            0.00, 0.00, 0.00, 0.00, 0.43, 1.00, 0.85, 0.06, 0.00, 0.00, 0.00, 0.06, 0.72, 1.00,
            0.61, 0.00, 0.00, 0.00, 0.00, 0.17, 0.96, 0.95, 0.28, 0.00, 0.00, 0.00, 0.00, 0.40,
            1.00, 0.84, 0.06, 0.00, 0.00, 0.00, 0.00, 0.55, 0.94, 0.59, 0.00, 0.00,
        ],
    ),
    // Cell::Number(8) (n=9)
    (
        Cell::Number(8),
        [
            0.58, 0.93, 0.93, 0.93, 0.93, 0.93, 0.93, 0.52, 0.90, 1.00, 0.98, 0.96, 0.96, 0.98,
            1.00, 0.84, 0.94, 1.00, 0.64, 0.45, 0.45, 0.69, 1.00, 0.89, 0.94, 1.00, 0.33, 0.00,
            0.00, 0.42, 1.00, 0.89, 0.90, 1.00, 0.54, 0.28, 0.28, 0.59, 1.00, 0.83, 0.53, 0.99,
            1.00, 1.00, 1.00, 1.00, 1.00, 0.47, 0.50, 0.99, 0.98, 0.96, 0.96, 0.98, 1.00, 0.44,
            0.91, 1.00, 0.51, 0.24, 0.24, 0.57, 1.00, 0.84, 0.94, 1.00, 0.33, 0.00, 0.00, 0.42,
            1.00, 0.89, 0.94, 1.00, 0.58, 0.34, 0.34, 0.63, 1.00, 0.89, 0.92, 1.00, 1.00, 1.00,
            1.00, 1.00, 1.00, 0.85, 0.60, 0.96, 0.96, 0.96, 0.96, 0.96, 0.95, 0.49,
        ],
    ),
    // Cell::Mine (n=10)
    (
        Cell::Mine,
        [
            0.00, 0.00, 0.00, 0.19, 0.30, 0.00, 0.00, 0.00, 0.00, 0.14, 0.04, 0.34, 0.49, 0.05,
            0.15, 0.01, 0.00, 0.45, 0.48, 0.69, 0.77, 0.50, 0.55, 0.02, 0.00, 0.28, 0.81, 0.71,
            0.82, 0.91, 0.47, 0.00, 0.00, 0.29, 0.70, 0.58, 0.71, 0.89, 0.51, 0.01, 0.29, 0.58,
            0.69, 0.57, 0.69, 0.89, 0.78, 0.33, 0.39, 0.68, 0.78, 0.67, 0.80, 0.91, 0.82, 0.46,
            0.00, 0.35, 0.88, 0.83, 0.88, 0.95, 0.58, 0.01, 0.00, 0.26, 0.93, 0.92, 0.94, 0.97,
            0.46, 0.00, 0.00, 0.46, 0.64, 0.86, 0.89, 0.67, 0.62, 0.01, 0.00, 0.19, 0.07, 0.38,
            0.52, 0.09, 0.22, 0.01, 0.00, 0.00, 0.00, 0.20, 0.34, 0.00, 0.00, 0.00,
        ],
    ),
];

/// Fixture-derived soft `[0.0, 1.0]` prototypes averaged across Google Minesweeper digits
/// (`google_1.webp`, `n = 209` glyphs total).
pub const GOOGLE_SOFT_TEMPLATES: [(Cell, [f32; T_LEN]); 5] = [
    // Cell::Number(1) (n=84)
    (
        Cell::Number(1),
        [
            0.28, 0.62, 0.83, 0.93, 0.98, 1.00, 0.90, 0.45, 0.49, 0.81, 0.81, 0.77, 0.94, 1.00,
            0.90, 0.46, 0.21, 0.29, 0.21, 0.28, 0.78, 0.97, 0.90, 0.46, 0.01, 0.01, 0.00, 0.08,
            0.70, 0.95, 0.90, 0.46, 0.00, 0.00, 0.00, 0.07, 0.70, 0.96, 0.90, 0.46, 0.00, 0.00,
            0.00, 0.07, 0.70, 0.96, 0.90, 0.46, 0.00, 0.00, 0.00, 0.07, 0.70, 0.96, 0.90, 0.46,
            0.00, 0.00, 0.00, 0.07, 0.70, 0.96, 0.90, 0.45, 0.00, 0.00, 0.00, 0.07, 0.70, 0.96,
            0.90, 0.45, 0.00, 0.00, 0.00, 0.07, 0.70, 0.96, 0.90, 0.46, 0.00, 0.00, 0.00, 0.08,
            0.69, 0.93, 0.87, 0.43, 0.00, 0.00, 0.00, 0.03, 0.42, 0.58, 0.54, 0.23,
        ],
    ),
    // Cell::Number(2) (n=65)
    (
        Cell::Number(2),
        [
            0.45, 0.95, 0.92, 0.72, 0.79, 0.96, 0.80, 0.15, 0.72, 0.98, 0.55, 0.13, 0.28, 0.82,
            0.93, 0.35, 0.68, 0.81, 0.27, 0.00, 0.09, 0.71, 0.95, 0.41, 0.09, 0.11, 0.02, 0.00,
            0.21, 0.82, 0.89, 0.28, 0.00, 0.00, 0.00, 0.05, 0.53, 0.96, 0.70, 0.08, 0.00, 0.00,
            0.01, 0.31, 0.89, 0.90, 0.31, 0.01, 0.00, 0.01, 0.26, 0.80, 0.94, 0.51, 0.04, 0.00,
            0.00, 0.16, 0.72, 0.95, 0.63, 0.10, 0.00, 0.00, 0.09, 0.58, 0.96, 0.79, 0.21, 0.00,
            0.00, 0.00, 0.45, 0.94, 0.99, 0.74, 0.45, 0.41, 0.41, 0.27, 0.70, 0.97, 0.98, 0.96,
            0.94, 0.93, 0.93, 0.65, 0.43, 0.61, 0.61, 0.62, 0.62, 0.62, 0.62, 0.41,
        ],
    ),
    // Cell::Number(3) (n=46)
    (
        Cell::Number(3),
        [
            0.35, 0.87, 0.93, 0.72, 0.71, 0.95, 0.88, 0.30, 0.61, 0.91, 0.64, 0.14, 0.16, 0.69,
            0.96, 0.56, 0.19, 0.28, 0.14, 0.00, 0.05, 0.60, 0.96, 0.61, 0.00, 0.00, 0.08, 0.24,
            0.45, 0.87, 0.88, 0.36, 0.00, 0.00, 0.38, 0.90, 0.96, 0.99, 0.68, 0.10, 0.00, 0.00,
            0.30, 0.74, 0.86, 0.99, 0.78, 0.22, 0.01, 0.01, 0.03, 0.11, 0.25, 0.71, 0.97, 0.66,
            0.33, 0.42, 0.18, 0.00, 0.00, 0.44, 0.98, 0.85, 0.67, 0.91, 0.52, 0.03, 0.04, 0.51,
            0.98, 0.74, 0.56, 0.95, 0.84, 0.43, 0.41, 0.84, 0.93, 0.45, 0.14, 0.65, 0.95, 0.94,
            0.93, 0.90, 0.56, 0.10, 0.00, 0.15, 0.47, 0.60, 0.55, 0.35, 0.07, 0.00,
        ],
    ),
    // Cell::Number(4) (n=12)
    (
        Cell::Number(4),
        [
            0.00, 0.00, 0.00, 0.33, 0.96, 0.98, 0.45, 0.00, 0.00, 0.00, 0.09, 0.67, 0.99, 0.98,
            0.45, 0.00, 0.00, 0.00, 0.36, 0.92, 0.97, 0.98, 0.45, 0.00, 0.00, 0.03, 0.71, 0.92,
            0.75, 0.98, 0.45, 0.00, 0.00, 0.21, 0.92, 0.69, 0.51, 0.98, 0.45, 0.00, 0.04, 0.57,
            0.89, 0.33, 0.46, 0.98, 0.45, 0.00, 0.30, 0.89, 0.79, 0.32, 0.60, 0.98, 0.60, 0.11,
            0.55, 0.99, 0.94, 0.83, 0.92, 0.99, 0.90, 0.54, 0.46, 0.79, 0.79, 0.80, 0.91, 0.99,
            0.90, 0.53, 0.05, 0.11, 0.11, 0.12, 0.56, 0.98, 0.57, 0.07, 0.00, 0.00, 0.00, 0.00,
            0.43, 0.96, 0.45, 0.00, 0.00, 0.00, 0.00, 0.00, 0.26, 0.63, 0.27, 0.00,
        ],
    ),
    // Cell::Number(5) (n=2)
    (
        Cell::Number(5),
        [
            0.15, 0.83, 0.98, 0.79, 0.70, 0.69, 0.65, 0.29, 0.19, 0.89, 0.87, 0.32, 0.12, 0.11,
            0.11, 0.03, 0.22, 0.90, 0.87, 0.29, 0.12, 0.08, 0.00, 0.00, 0.27, 0.90, 0.98, 0.81,
            0.76, 0.67, 0.28, 0.02, 0.29, 0.90, 0.96, 0.85, 0.89, 0.98, 0.75, 0.16, 0.12, 0.47,
            0.47, 0.31, 0.42, 0.81, 0.95, 0.44, 0.00, 0.01, 0.01, 0.00, 0.02, 0.51, 0.98, 0.59,
            0.11, 0.26, 0.09, 0.00, 0.00, 0.49, 0.98, 0.60, 0.42, 0.81, 0.48, 0.06, 0.10, 0.64,
            0.97, 0.53, 0.31, 0.90, 0.88, 0.52, 0.58, 0.91, 0.86, 0.28, 0.07, 0.52, 0.90, 0.90,
            0.91, 0.90, 0.53, 0.06, 0.00, 0.09, 0.43, 0.59, 0.55, 0.38, 0.10, 0.00,
        ],
    ),
];

/// Fixture-derived soft `[0.0, 1.0]` prototypes averaged across *Minesweeper - The Clean One*
/// golden fixtures (`clean_1.jpeg`, `clean_2.webp`, `clean_4.jpeg`, `clean_zoom_green.jpeg`,
/// `n = 746` glyphs total).
pub const CLEAN_ONE_SOFT_TEMPLATES: [(Cell, [f32; T_LEN]); 6] = [
    // Cell::Number(1) (n=225)
    (
        Cell::Number(1),
        [
            0.00, 0.00, 0.00, 0.09, 0.53, 0.86, 0.97, 0.84, 0.00, 0.06, 0.31, 0.61, 0.94, 0.97,
            0.98, 0.88, 0.46, 0.76, 0.93, 0.86, 0.50, 0.62, 0.98, 0.88, 0.88, 0.93, 0.69, 0.32,
            0.05, 0.48, 0.98, 0.88, 0.11, 0.11, 0.01, 0.00, 0.04, 0.48, 0.98, 0.89, 0.00, 0.00,
            0.00, 0.00, 0.04, 0.48, 0.98, 0.89, 0.00, 0.00, 0.00, 0.00, 0.04, 0.48, 0.98, 0.89,
            0.00, 0.00, 0.00, 0.00, 0.04, 0.48, 0.99, 0.89, 0.00, 0.00, 0.00, 0.00, 0.04, 0.48,
            0.99, 0.89, 0.00, 0.00, 0.00, 0.00, 0.04, 0.48, 0.99, 0.89, 0.00, 0.00, 0.00, 0.00,
            0.04, 0.48, 0.98, 0.89, 0.00, 0.00, 0.00, 0.00, 0.03, 0.42, 0.96, 0.84,
        ],
    ),
    // Cell::Number(2) (n=264)
    (
        Cell::Number(2),
        [
            0.00, 0.18, 0.66, 0.91, 0.93, 0.74, 0.26, 0.01, 0.07, 0.65, 0.89, 0.65, 0.62, 0.84,
            0.74, 0.13, 0.44, 0.91, 0.29, 0.00, 0.00, 0.18, 0.87, 0.49, 0.56, 0.74, 0.04, 0.00,
            0.00, 0.00, 0.80, 0.62, 0.01, 0.01, 0.00, 0.00, 0.00, 0.12, 0.86, 0.54, 0.00, 0.00,
            0.00, 0.00, 0.05, 0.52, 0.89, 0.33, 0.00, 0.00, 0.00, 0.07, 0.60, 0.93, 0.47, 0.02,
            0.00, 0.00, 0.01, 0.46, 0.92, 0.62, 0.09, 0.00, 0.00, 0.07, 0.62, 0.93, 0.46, 0.01,
            0.00, 0.00, 0.06, 0.51, 0.93, 0.61, 0.08, 0.00, 0.00, 0.00, 0.60, 0.96, 0.91, 0.61,
            0.56, 0.56, 0.56, 0.45, 0.76, 0.97, 0.97, 0.97, 0.97, 0.97, 0.97, 0.79,
        ],
    ),
    // Cell::Number(3) (n=170)
    (
        Cell::Number(3),
        [
            0.45, 0.97, 0.97, 0.97, 0.97, 0.97, 0.91, 0.40, 0.26, 0.56, 0.57, 0.57, 0.59, 0.88,
            0.86, 0.26, 0.00, 0.00, 0.00, 0.02, 0.57, 0.85, 0.33, 0.01, 0.00, 0.00, 0.02, 0.28,
            0.92, 0.56, 0.02, 0.00, 0.00, 0.00, 0.35, 0.93, 0.78, 0.27, 0.04, 0.00, 0.00, 0.00,
            0.56, 0.97, 0.94, 0.81, 0.46, 0.06, 0.00, 0.00, 0.12, 0.24, 0.28, 0.50, 0.88, 0.49,
            0.00, 0.00, 0.00, 0.00, 0.00, 0.07, 0.70, 0.74, 0.45, 0.24, 0.00, 0.00, 0.00, 0.03,
            0.59, 0.80, 0.79, 0.67, 0.07, 0.00, 0.00, 0.14, 0.78, 0.64, 0.34, 0.86, 0.77, 0.62,
            0.65, 0.82, 0.74, 0.18, 0.04, 0.38, 0.77, 0.91, 0.91, 0.73, 0.26, 0.00,
        ],
    ),
    // Cell::Number(4) (n=67)
    (
        Cell::Number(4),
        [
            0.00, 0.00, 0.00, 0.00, 0.39, 0.90, 0.35, 0.00, 0.00, 0.00, 0.00, 0.10, 0.76, 0.97,
            0.38, 0.00, 0.00, 0.00, 0.08, 0.59, 0.92, 0.94, 0.38, 0.00, 0.00, 0.00, 0.34, 0.90,
            0.67, 0.86, 0.38, 0.00, 0.00, 0.19, 0.82, 0.66, 0.22, 0.83, 0.38, 0.00, 0.04, 0.51,
            0.83, 0.27, 0.19, 0.83, 0.38, 0.00, 0.45, 0.85, 0.36, 0.00, 0.19, 0.83, 0.38, 0.00,
            0.79, 0.85, 0.43, 0.35, 0.47, 0.89, 0.59, 0.31, 0.83, 0.86, 0.85, 0.86, 0.87, 0.95,
            0.90, 0.77, 0.24, 0.25, 0.25, 0.26, 0.39, 0.86, 0.53, 0.22, 0.00, 0.00, 0.00, 0.00,
            0.19, 0.83, 0.37, 0.00, 0.00, 0.00, 0.00, 0.00, 0.15, 0.79, 0.35, 0.00,
        ],
    ),
    // Cell::Number(5) (n=19)
    (
        Cell::Number(5),
        [
            0.07, 0.83, 0.93, 0.93, 0.92, 0.93, 0.87, 0.25, 0.10, 0.91, 0.69, 0.52, 0.52, 0.52,
            0.48, 0.13, 0.16, 0.93, 0.34, 0.03, 0.03, 0.02, 0.01, 0.00, 0.23, 0.93, 0.31, 0.07,
            0.06, 0.05, 0.03, 0.00, 0.33, 0.94, 0.82, 0.88, 0.88, 0.71, 0.28, 0.02, 0.36, 0.92,
            0.74, 0.52, 0.53, 0.74, 0.76, 0.20, 0.10, 0.29, 0.10, 0.00, 0.00, 0.12, 0.78, 0.65,
            0.02, 0.01, 0.00, 0.00, 0.00, 0.01, 0.56, 0.83, 0.56, 0.40, 0.00, 0.00, 0.00, 0.02,
            0.59, 0.82, 0.70, 0.79, 0.16, 0.01, 0.01, 0.17, 0.81, 0.60, 0.21, 0.79, 0.83, 0.63,
            0.63, 0.82, 0.72, 0.14, 0.01, 0.27, 0.72, 0.91, 0.91, 0.70, 0.22, 0.00,
        ],
    ),
    // Cell::Number(6) (n=1)
    (
        Cell::Number(6),
        [
            0.00, 0.00, 0.00, 0.15, 0.94, 0.41, 0.00, 0.00, 0.00, 0.00, 0.02, 0.54, 0.77, 0.12,
            0.00, 0.00, 0.00, 0.00, 0.32, 0.91, 0.28, 0.00, 0.00, 0.00, 0.00, 0.13, 0.79, 0.84,
            0.19, 0.05, 0.00, 0.00, 0.03, 0.58, 0.95, 0.94, 0.90, 0.72, 0.33, 0.01, 0.34, 0.92,
            0.67, 0.36, 0.36, 0.69, 0.89, 0.32, 0.72, 0.72, 0.07, 0.00, 0.00, 0.09, 0.74, 0.72,
            0.89, 0.50, 0.00, 0.00, 0.00, 0.00, 0.50, 0.87, 0.85, 0.57, 0.00, 0.00, 0.00, 0.00,
            0.58, 0.82, 0.59, 0.87, 0.33, 0.02, 0.02, 0.34, 0.88, 0.56, 0.14, 0.70, 0.91, 0.72,
            0.72, 0.91, 0.69, 0.13, 0.00, 0.10, 0.50, 0.72, 0.73, 0.49, 0.10, 0.00,
        ],
    ),
];

/// Returns the horizontally mirrored copy of an `8x12` bitmap.
pub fn flip_h(sample: &[f32; T_LEN]) -> [f32; T_LEN] {
    let mut out = [0.0f32; T_LEN];
    for r in 0..TH {
        for c in 0..TW {
            out[r * TW + (TW - 1 - c)] = sample[r * TW + c];
        }
    }
    out
}

/// Extracts the tight bounding box of foreground pixels differing from `bg` inside
/// `(x, y, w, h)` and resamples it to a soft-weighted normalized `8x12` bitmap.
///
/// Uses continuous color-distance weighting (suppressing JPEG ringing/anti-aliasing halos
/// while keeping crisp strokes near `1.0`) and peels disconnected 1–2px outer bevel lines.
///
/// Returns `(bitmap, height_over_width_aspect)` or `None` if no foreground glyph exists.
pub fn extract_glyph_by_bg(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<([f32; T_LEN], f64)> {
    if w == 0 || h == 0 {
        return None;
    }
    let uw = w as usize;
    let uh = h as usize;
    let mut dists = Vec::with_capacity(uw * uh);
    let mut active_dists = Vec::new();
    for py in y..y + h {
        for px in x..x + w {
            let d = color_dist_sq(rgb.get_pixel(px, py).0, bg).sqrt();
            dists.push(d);
            if d >= min_dist {
                active_dists.push(d);
            }
        }
    }
    if active_dists.is_empty() {
        return None;
    }
    active_dists.sort_by(f64::total_cmp);
    let hi_idx = (active_dists.len() * 85) / 100;
    let hi_dist = active_dists[hi_idx.min(active_dists.len() - 1)].max(min_dist + 18.0);
    let noise_floor = min_dist * 0.85;
    let denom = (hi_dist - noise_floor).max(1.0);
    let bbox_thresh = min_dist.max(hi_dist * 0.35);

    // Strip disconnected 1–2px outer bevel lines (common on raised flags/tiles)
    // where an edge row/col is mostly active (>= 50%) while its neighbor is sparse (<= 32%).
    let mut rx0 = 0usize;
    let mut rx1 = uw;
    let mut ry0 = 0usize;
    let mut ry1 = uh;

    let row_active_frac = |ry: usize, c0: usize, c1: usize| -> f64 {
        let len = c1 - c0;
        if len == 0 {
            return 0.0;
        }
        let cnt = (c0..c1)
            .filter(|&cx| dists[ry * uw + cx] >= bbox_thresh)
            .count();
        cnt as f64 / len as f64
    };
    let col_active_frac = |cx: usize, r0: usize, r1: usize| -> f64 {
        let len = r1 - r0;
        if len == 0 {
            return 0.0;
        }
        let cnt = (r0..r1)
            .filter(|&ry| dists[ry * uw + cx] >= bbox_thresh)
            .count();
        cnt as f64 / len as f64
    };

    for _ in 0..2 {
        if ry1 - ry0 < 10 {
            break;
        }
        if row_active_frac(ry0, rx0, rx1) >= 0.50 && row_active_frac(ry0 + 1, rx0, rx1) <= 0.32 {
            ry0 += 1;
        } else {
            break;
        }
    }
    for _ in 0..2 {
        if ry1 - ry0 < 10 {
            break;
        }
        if row_active_frac(ry1 - 1, rx0, rx1) >= 0.50 && row_active_frac(ry1 - 2, rx0, rx1) <= 0.32
        {
            ry1 -= 1;
        } else {
            break;
        }
    }
    for _ in 0..2 {
        if rx1 - rx0 < 10 {
            break;
        }
        if col_active_frac(rx0, ry0, ry1) >= 0.50 && col_active_frac(rx0 + 1, ry0, ry1) <= 0.32 {
            rx0 += 1;
        } else {
            break;
        }
    }
    for _ in 0..2 {
        if rx1 - rx0 < 10 {
            break;
        }
        if col_active_frac(rx1 - 1, ry0, ry1) >= 0.50 && col_active_frac(rx1 - 2, ry0, ry1) <= 0.32
        {
            rx1 -= 1;
        } else {
            break;
        }
    }

    let mut x0 = usize::MAX;
    let mut y0 = usize::MAX;
    let mut x1 = 0usize;
    let mut y1 = 0usize;
    for ry in ry0..ry1 {
        for rx in rx0..rx1 {
            if dists[ry * uw + rx] >= bbox_thresh {
                x0 = x0.min(rx);
                y0 = y0.min(ry);
                x1 = x1.max(rx);
                y1 = y1.max(ry);
            }
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let cw = (x1 - x0 + 1) as f64;
    let ch = (y1 - y0 + 1) as f64;
    let mut out = [0.0f32; T_LEN];

    for ty in 0..TH {
        let sy0 = y0 as f64 + (ty as f64 / TH as f64) * ch;
        let sy1 = y0 as f64 + ((ty + 1) as f64 / TH as f64) * ch;
        let py0 = sy0.floor() as usize;
        let py1 = (sy1.ceil() as usize).min(y1 + 1);
        for tx in 0..TW {
            let sx0 = x0 as f64 + (tx as f64 / TW as f64) * cw;
            let sx1 = x0 as f64 + ((tx + 1) as f64 / TW as f64) * cw;
            let px0 = sx0.floor() as usize;
            let px1 = (sx1.ceil() as usize).min(x1 + 1);
            let mut sum = 0.0f32;
            let mut cnt = 0.0f32;
            for py in py0..py1 {
                for px in px0..px1 {
                    let d = dists[py * uw + px];
                    let weight = if d <= noise_floor {
                        0.0
                    } else {
                        ((d - noise_floor) / denom).clamp(0.0, 1.0) as f32
                    };
                    sum += weight;
                    cnt += 1.0;
                }
            }
            out[ty * TW + tx] = if cnt > 0.0 { sum / cnt } else { 0.0 };
        }
    }

    Some((out, ch / cw))
}

fn region_sum(sample: &[f32; T_LEN], r0: usize, r1: usize, c0: usize, c1: usize) -> f32 {
    let mut sum = 0.0f32;
    for r in r0..r1 {
        for c in c0..c1 {
            sum += sample[r * TW + c];
        }
    }
    sum
}

/// Result of matching a glyph against templates: `(winner, best_score, margin, all_scores)`.
pub type GlyphMatch = (Cell, f32, f32, Vec<(Cell, f32)>);

/// Scores `sample` against a bank of multi-prototype templates, keeping the best (max) NCC
/// score per distinct [`Cell`] class and checking horizontal mirrors where enabled.
pub fn match_prototypes_with_scores(
    sample: &[f32; T_LEN],
    aspect: f64,
    prototypes: &[Prototype],
) -> Option<GlyphMatch> {
    // Very narrow glyphs are unambiguously `1` across every Minesweeper font.
    if aspect >= 2.0 {
        return Some((Cell::Number(1), 1.0, 1.0, vec![(Cell::Number(1), 1.0)]));
    }

    let mirrored = flip_h(sample);
    let mut all_scores: Vec<(Cell, f32)> = Vec::with_capacity(10);
    for proto in prototypes {
        let mut score = ncc_shift_tolerant(sample, &proto.bitmap);
        if proto.allow_flip_h {
            score = score.max(ncc_shift_tolerant(&mirrored, &proto.bitmap));
        }
        if let Some(entry) = all_scores.iter_mut().find(|(c, _)| *c == proto.cell) {
            if score > entry.1 {
                entry.1 = score;
            }
        } else {
            all_scores.push((proto.cell, score));
        }
    }
    all_scores.sort_by(|a, b| b.1.total_cmp(&a.1));

    let &(best_cell, best_score) = all_scores.first()?;
    if best_cell == Cell::Unknown {
        return None;
    }
    let second = all_scores.get(1).map_or(f32::NEG_INFINITY, |&(_, s)| s);

    let mut winner = best_cell;
    // Structural tie-breaker for `3` vs `8`: `8` fills both left middle vertical strokes
    // (rows 3..5 and 7..9, cols 0..2), while `3` is open there.
    if matches!(winner, Cell::Number(3) | Cell::Number(8)) {
        let ul = region_sum(sample, 3, 5, 0, 2);
        let bl = region_sum(sample, 7, 9, 0, 2);
        if ul >= 2.0 && bl >= 2.0 {
            winner = Cell::Number(8);
        }
    }

    // Structural tie-breaker for `3` vs `5`: `5` fills the upper-left stroke while `3` is open.
    if matches!(winner, Cell::Number(3) | Cell::Number(5)) {
        let ul = region_sum(sample, 2, 5, 0, 2);
        let ur = region_sum(sample, 2, 5, 6, 8);
        winner = if ul > ur + 0.3 {
            Cell::Number(5)
        } else {
            Cell::Number(3)
        };
    }

    // Structural tie-breaker for `5` vs `6`: `6` fills the lower-left vertical gap (rows 7..9)
    // above the bottom bar, while `5` is open there.
    if matches!(winner, Cell::Number(5) | Cell::Number(6)) {
        let bl = region_sum(sample, 7, 9, 0, 2);
        winner = if bl >= 2.5 {
            Cell::Number(6)
        } else {
            Cell::Number(5)
        };
    }

    // Structural tie-breaker for `6` vs `8`: `8` fills the upper-right vertical gap (rows 3..5)
    // while `6` is open there.
    if matches!(winner, Cell::Number(6) | Cell::Number(8)) {
        let ur = region_sum(sample, 3, 5, 6, 8);
        winner = if ur >= 2.2 {
            Cell::Number(8)
        } else {
            Cell::Number(6)
        };
    }

    Some((winner, best_score, best_score - second.max(0.0), all_scores))
}

/// Scores `sample` against every template in `templates`, returning
/// `(best_cell, best_score, margin_over_second, all_scores_sorted_desc)`.
///
/// Applies structural tie-breakers (`3`/`5`, `5`/`6`, `6`/`8`) to `best_cell`.
pub fn match_templates_with_scores(
    sample: &[f32; T_LEN],
    aspect: f64,
    templates: &[(Cell, [f32; T_LEN])],
) -> Option<GlyphMatch> {
    let protos: Vec<Prototype> = templates
        .iter()
        .map(|&(cell, bitmap)| Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        })
        .collect();
    match_prototypes_with_scores(sample, aspect, &protos)
}

/// Scores `sample` against `templates`, returning `(best_cell, best_score, margin_over_second)`.
pub fn match_templates(
    sample: &[f32; T_LEN],
    aspect: f64,
    templates: &[(Cell, [f32; T_LEN])],
) -> Option<(Cell, f32, f32)> {
    match_templates_with_scores(sample, aspect, templates).map(|(c, s, m, _)| (c, s, m))
}

/// Classifies a classic/block-font cell by shape alone, returning `(cell, best_score, margin)`.
pub fn classify_classic_shape(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<(Cell, f32, f32)> {
    classify_classic_shape_with_scores(rgb, x, y, w, h, bg, min_dist).map(|(c, s, m, _)| (c, s, m))
}

/// Returns the best horizontally-mirrorable flag NCC score against [`CLASSIC_FLAG_TEMPLATES`].
pub fn classic_flag_shape_score(sample: &[f32; T_LEN]) -> f32 {
    let mirrored = flip_h(sample);
    CLASSIC_FLAG_TEMPLATES
        .iter()
        .map(|p| {
            ncc_shift_tolerant(sample, &p.bitmap).max(ncc_shift_tolerant(&mirrored, &p.bitmap))
        })
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Classifies a classic/block-font cell (digits + mine) using fixture-derived soft templates,
/// classic bitmap templates, and sans-serif prototypes (taking max NCC per distinct class).
///
/// Returns `(match_result, sample_bitmap, aspect)` so callers can optionally score the
/// same extracted glyph against [`classic_flag_shape_score`].
pub fn classify_classic_shape_multi(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<(GlyphMatch, [f32; T_LEN], f64)> {
    let (sample, aspect) = extract_glyph_by_bg(rgb, x, y, w, h, bg, min_dist)?;
    let mut protos = Vec::with_capacity(
        CLASSIC_SOFT_TEMPLATES.len() + CLASSIC_TEMPLATES.len() + SANS_TEMPLATES.len(),
    );
    for &(cell, bitmap) in &CLASSIC_SOFT_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    for &(cell, bitmap) in &CLASSIC_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    for &(cell, bitmap) in &SANS_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    let matched = match_prototypes_with_scores(&sample, aspect, &protos)?;
    Some((matched, sample, aspect))
}

/// Classifies a classic/block-font cell by shape alone and returns all template NCC scores.
pub fn classify_classic_shape_with_scores(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<GlyphMatch> {
    let (sample, aspect) = extract_glyph_by_bg(rgb, x, y, w, h, bg, min_dist)?;
    match_templates_with_scores(&sample, aspect, &CLASSIC_TEMPLATES)
}

/// Classifies a clean sans-serif digit cell by shape alone, returning `(cell, best_score, margin)`.
pub fn classify_sans_shape(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<(Cell, f32, f32)> {
    classify_sans_shape_with_scores(rgb, x, y, w, h, bg, min_dist).map(|(c, s, m, _)| (c, s, m))
}

/// Matches a pre-extracted *The Clean One* `8x12` sample against fixture-derived soft
/// prototypes plus [`SANS_TEMPLATES`] using shift-tolerant NCC.
pub fn match_clean_one_sample(sample: &[f32; T_LEN], aspect: f64) -> Option<GlyphMatch> {
    let mut protos = Vec::with_capacity(CLEAN_ONE_SOFT_TEMPLATES.len() + SANS_TEMPLATES.len());
    for &(cell, bitmap) in &CLEAN_ONE_SOFT_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    for &(cell, bitmap) in &SANS_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    match_prototypes_with_scores(sample, aspect, &protos)
}

/// Classifies a clean sans-serif digit cell by shape alone and returns all template NCC scores.
pub fn classify_sans_shape_with_scores(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> Option<GlyphMatch> {
    let (sample, aspect) = extract_glyph_by_bg(rgb, x, y, w, h, bg, min_dist)?;
    let mut protos = Vec::with_capacity(GOOGLE_SOFT_TEMPLATES.len() + SANS_TEMPLATES.len());
    for &(cell, bitmap) in &GOOGLE_SOFT_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    for &(cell, bitmap) in &SANS_TEMPLATES {
        protos.push(Prototype {
            cell,
            bitmap,
            allow_flip_h: false,
        });
    }
    match_prototypes_with_scores(&sample, aspect, &protos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn render_template_image(tmpl: &[f32; T_LEN], fg: [u8; 3], bg: [u8; 3]) -> RgbImage {
        let scale = 3u32;
        RgbImage::from_fn(TW as u32 * scale, TH as u32 * scale, |x, y| {
            let tx = (x / scale) as usize;
            let ty = (y / scale) as usize;
            if tmpl[ty * TW + tx] > 0.5 {
                Rgb(fg)
            } else {
                Rgb(bg)
            }
        })
    }

    #[test]
    fn classic_shape_matcher_recognizes_all_digits_regardless_of_color() {
        // Test every digit 1..=8 in completely monochrome orange on dark bg
        // (proving zero dependency on classic blue/green/red/navy/yellow RGB rules).
        let fg = [230, 120, 40];
        let bg = [30, 30, 35];
        for &(expected, ref tmpl) in &CLASSIC_TEMPLATES {
            if expected == Cell::Mine {
                continue;
            }
            let img = render_template_image(tmpl, fg, bg);
            let (cell, score, _) =
                classify_classic_shape(&img, 0, 0, img.width(), img.height(), bg, 35.0)
                    .expect("classify glyph");
            assert_eq!(cell, expected, "mismatch for {expected:?} (score {score})");
            assert!(score >= 0.7, "low score {score} for {expected:?}");
        }
    }

    #[test]
    fn ncc_is_1_for_identical_and_negative_for_inverted() {
        let tmpl = CLASSIC_TEMPLATES[2].1;
        let inv = tmpl.map(|v| 1.0 - v);
        assert!((ncc(&tmpl, &tmpl) - 1.0).abs() < 1e-4);
        assert!(ncc(&tmpl, &inv) < -0.99);
    }

    #[test]
    fn ncc_shift_tolerant_handles_one_pixel_offset() {
        let tmpl = CLASSIC_SOFT_TEMPLATES[3].1; // `4`
        let shifted = shift_bitmap(&tmpl, 1, 0);
        let raw = ncc(&shifted, &tmpl);
        let tol = ncc_shift_tolerant(&shifted, &tmpl);
        assert!(
            tol > raw + 0.25 && tol >= 0.90,
            "expected shift-tolerant NCC to recover 1px offset: raw={raw:.3}, tol={tol:.3}"
        );
        // Exact match still beats a shifted copy because of the shift penalty.
        assert!(ncc_shift_tolerant(&tmpl, &tmpl) > tol);
    }

    #[test]
    fn classic_shape_matcher_handles_multiple_scales_and_padding() {
        for scale in [2u32, 3, 5] {
            let pad = 2u32;
            let fg = [210, 95, 110];
            let bg = [40, 42, 46];
            for &(expected, ref tmpl) in &CLASSIC_TEMPLATES {
                let w = TW as u32 * scale + pad * 2;
                let h = TH as u32 * scale + pad * 2;
                let img = RgbImage::from_fn(w, h, |x, y| {
                    if x < pad || x >= w - pad || y < pad || y >= h - pad {
                        return Rgb(bg);
                    }
                    let tx = ((x - pad) / scale) as usize;
                    let ty = ((y - pad) / scale) as usize;
                    if tmpl[ty * TW + tx] > 0.5 {
                        Rgb(fg)
                    } else {
                        Rgb(bg)
                    }
                });
                let (cell, score, _) =
                    classify_classic_shape(&img, 0, 0, w, h, bg, 35.0).expect("classify");
                assert_eq!(
                    cell, expected,
                    "scale {scale}: expected {expected:?}, got {cell:?} ({score:.2})"
                );
            }
        }
    }

    #[test]
    fn sans_shape_matcher_recognizes_all_digits_across_scales_and_colors() {
        let palettes = [
            ([245, 245, 245], [20, 24, 28]),   // monochrome dark mode (Clean One)
            ([40, 120, 220], [229, 194, 159]), // Google-style tan background
        ];
        for (fg, bg) in palettes {
            for scale in [2u32, 4] {
                for &(expected, ref tmpl) in &SANS_TEMPLATES {
                    let w = TW as u32 * scale;
                    let h = TH as u32 * scale;
                    let img = RgbImage::from_fn(w, h, |x, y| {
                        let tx = (x / scale) as usize;
                        let ty = (y / scale) as usize;
                        if tmpl[ty * TW + tx] > 0.5 {
                            Rgb(fg)
                        } else {
                            Rgb(bg)
                        }
                    });
                    let (cell, score, _) =
                        classify_sans_shape(&img, 0, 0, w, h, bg, 35.0).expect("classify");
                    assert_eq!(
                        cell, expected,
                        "scale {scale} fg={fg:?}: expected {expected:?}, got {cell:?} ({score:.2})"
                    );
                    assert!(score >= 0.7, "low score {score} for {expected:?}");
                }
            }
        }
    }

    #[test]
    fn bevel_line_stripping_and_mirrored_flag_matching() {
        let fg = [30, 30, 35];
        let bg = [195, 195, 195];
        let bevel = [255, 255, 255];
        for proto in &CLASSIC_FLAG_TEMPLATES {
            for mirrored in [false, true] {
                let bmp = if mirrored {
                    flip_h(&proto.bitmap)
                } else {
                    proto.bitmap
                };
                // Draw at 2x inside a 20x28 patch with a 1px white top bevel & dark right bevel.
                let w = 20u32;
                let h = 28u32;
                let img = RgbImage::from_fn(w, h, |x, y| {
                    if y == 0 {
                        return Rgb(bevel);
                    }
                    if x == w - 1 {
                        return Rgb([40, 40, 40]);
                    }
                    if (2..18).contains(&x) && (2..26).contains(&y) {
                        let tx = ((x - 2) / 2) as usize;
                        let ty = ((y - 2) / 2) as usize;
                        if bmp[ty * TW + tx] > 0.5 {
                            return Rgb(fg);
                        }
                    }
                    Rgb(bg)
                });
                let (extracted, _) = extract_glyph_by_bg(&img, 0, 0, w, h, bg, 35.0)
                    .expect("extract flag with bevel");
                let score = classic_flag_shape_score(&extracted);
                assert!(
                    score >= 0.80,
                    "expected high flag score with mirrored={mirrored}, got {score:.3}"
                );
            }
        }
    }
}
