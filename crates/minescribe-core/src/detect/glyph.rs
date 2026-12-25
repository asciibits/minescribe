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

/// Extracts the tight bounding box of foreground pixels differing from `bg` inside
/// `(x, y, w, h)` and resamples it to a normalized `8x12` bitmap.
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
    let md2 = min_dist * min_dist;
    let mut x0 = u32::MAX;
    let mut y0 = u32::MAX;
    let mut x1 = 0u32;
    let mut y1 = 0u32;
    for py in y..y + h {
        for px in x..x + w {
            if color_dist_sq(rgb.get_pixel(px, py).0, bg) >= md2 {
                x0 = x0.min(px);
                y0 = y0.min(py);
                x1 = x1.max(px);
                y1 = y1.max(py);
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
        let py0 = sy0.floor() as u32;
        let py1 = (sy1.ceil() as u32).min(y1 + 1);
        for tx in 0..TW {
            let sx0 = x0 as f64 + (tx as f64 / TW as f64) * cw;
            let sx1 = x0 as f64 + ((tx + 1) as f64 / TW as f64) * cw;
            let px0 = sx0.floor() as u32;
            let px1 = (sx1.ceil() as u32).min(x1 + 1);
            let mut sum = 0.0f32;
            let mut cnt = 0.0f32;
            for py in py0..py1 {
                for px in px0..px1 {
                    if color_dist_sq(rgb.get_pixel(px, py).0, bg) >= md2 {
                        sum += 1.0;
                    }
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

/// Scores `sample` against every template in `templates`, returning
/// `(best_cell, best_score, margin_over_second, all_scores_sorted_desc)`.
///
/// Applies structural tie-breakers (`3`/`5`, `5`/`6`, `6`/`8`) to `best_cell`.
pub fn match_templates_with_scores(
    sample: &[f32; T_LEN],
    aspect: f64,
    templates: &[(Cell, [f32; T_LEN])],
) -> Option<GlyphMatch> {
    // Very narrow glyphs are unambiguously `1` across every Minesweeper font.
    if aspect >= 2.0 {
        return Some((Cell::Number(1), 1.0, 1.0, vec![(Cell::Number(1), 1.0)]));
    }

    let mut all_scores: Vec<(Cell, f32)> = templates
        .iter()
        .map(|&(cell, ref tmpl)| (cell, ncc(sample, tmpl)))
        .collect();
    all_scores.sort_by(|a, b| b.1.total_cmp(&a.1));

    let &(best_cell, best_score) = all_scores.first()?;
    if best_cell == Cell::Unknown {
        return None;
    }
    let second = all_scores.get(1).map_or(f32::NEG_INFINITY, |&(_, s)| s);

    let mut winner = best_cell;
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
    match_templates_with_scores(&sample, aspect, &SANS_TEMPLATES)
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
}
