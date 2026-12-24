use image::RgbImage;

use crate::board::{Board, Cell};
use crate::detect::grid::Grid;
use crate::detect::style::BoardStyle;
use crate::error::MineScribeError;

#[inline]
fn luma(rgb: [u8; 3]) -> f64 {
    0.299 * rgb[0] as f64 + 0.587 * rgb[1] as f64 + 0.114 * rgb[2] as f64
}

#[inline]
fn color_dist_sq(a: [u8; 3], b: [u8; 3]) -> f64 {
    let dr = a[0] as f64 - b[0] as f64;
    let dg = a[1] as f64 - b[1] as f64;
    let db = a[2] as f64 - b[2] as f64;
    dr * dr + dg * dg + db * db
}

/// Computes the median RGB color over the given slice of pixels (channel-wise).
fn median_rgb(pixels: &mut [[u8; 3]]) -> [u8; 3] {
    if pixels.is_empty() {
        return [0, 0, 0];
    }
    let mid = pixels.len() / 2;
    let mut r: Vec<u8> = pixels.iter().map(|p| p[0]).collect();
    let mut g: Vec<u8> = pixels.iter().map(|p| p[1]).collect();
    let mut b: Vec<u8> = pixels.iter().map(|p| p[2]).collect();
    r.sort_unstable();
    g.sort_unstable();
    b.sort_unstable();
    [r[mid], g[mid], b[mid]]
}

/// Estimates the background RGB color of a cell from its interior border ring.
fn cell_bg_color(rgb: &RgbImage, x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
    let mut border = Vec::with_capacity(((w + h) * 2) as usize);
    for px in x..x + w {
        border.push(rgb.get_pixel(px, y).0);
        if h > 1 {
            border.push(rgb.get_pixel(px, y + h - 1).0);
        }
    }
    for py in (y + 1)..(y + h).saturating_sub(1) {
        border.push(rgb.get_pixel(x, py).0);
        if w > 1 {
            border.push(rgb.get_pixel(x + w - 1, py).0);
        }
    }
    median_rgb(&mut border)
}

/// Measures the classic 3D raised-bevel signature of a cell as `(top - bottom, left - right)`.
fn bevel_components(rgb: &RgbImage, grid: &Grid, row: usize, col: usize) -> (f64, f64) {
    let (x0, y0, w, h) = grid.cell_rect(row, col, 0.06);
    if w < 6 || h < 6 {
        return (0.0, 0.0);
    }
    let strip = (w.min(h) as f64 * 0.11).round().max(1.0) as u32;
    let x_lo = x0 + w / 5;
    let x_hi = x0 + (w * 4) / 5;
    let y_lo = y0 + h / 5;
    let y_hi = y0 + (h * 4) / 5;

    let mut top = 0.0f64;
    let mut bot = 0.0f64;
    let mut h_n = 0usize;
    for dy in 0..strip {
        for px in x_lo..x_hi {
            top += luma(rgb.get_pixel(px, y0 + dy).0);
            bot += luma(rgb.get_pixel(px, y0 + h - 1 - dy).0);
            h_n += 1;
        }
    }

    let mut left = 0.0f64;
    let mut right = 0.0f64;
    let mut v_n = 0usize;
    for dx in 0..strip {
        for py in y_lo..y_hi {
            left += luma(rgb.get_pixel(x0 + dx, py).0);
            right += luma(rgb.get_pixel(x0 + w - 1 - dx, py).0);
            v_n += 1;
        }
    }

    if h_n == 0 || v_n == 0 {
        return (0.0, 0.0);
    }
    ((top - bot) / h_n as f64, (left - right) / v_n as f64)
}

/// Returns the conservative bevel score `min(top - bottom, left - right)`.
#[cfg(test)]
fn bevel_score(rgb: &RgbImage, grid: &Grid, row: usize, col: usize) -> f64 {
    let (tb, lr) = bevel_components(rgb, grid, row, col);
    tb.min(lr)
}

/// Returns true if the cell shows a classic 3D raised bevel.
///
/// Primarily requires both `top - bottom` and `left - right` to clear `thresh`.
/// Also handles 1px sub-pixel drift where one full axis is strongly beveled (`>= 55`)
/// and the other is still positive (`>= 4`), or the bottom row where the outer white
/// window frame can invert `top - bottom` while `left - right` stays strong.
fn is_raised_bevel(rgb: &RgbImage, grid: &Grid, row: usize, col: usize, thresh: f64) -> bool {
    let (tb, lr) = bevel_components(rgb, grid, row, col);
    if tb.min(lr) >= thresh {
        return true;
    }
    if tb >= 55.0 && lr >= 4.0 {
        return true;
    }
    if lr >= 55.0 && (tb >= 4.0 || (row + 1 == grid.rows && tb >= -35.0)) {
        return true;
    }
    false
}

/// Collects pixels strongly differing from `bg`, returning `(fraction, mean_top_half_rgb)`.
fn foreground_stats(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> (f64, [u8; 3], usize, usize) {
    let total = (w * h) as usize;
    if total == 0 {
        return (0.0, [0, 0, 0], 0, 0);
    }
    let min_dist_sq = min_dist * min_dist;
    let mut fg: Vec<(f64, [u8; 3])> = Vec::new();
    let mut red_count = 0usize;
    let mut dark_count = 0usize;
    let bg_l = luma(bg);

    for py in y..y + h {
        for px in x..x + w {
            let p = rgb.get_pixel(px, py).0;
            let d2 = color_dist_sq(p, bg);
            if d2 >= min_dist_sq {
                fg.push((d2, p));
                if p[0] as i32 > p[1] as i32 + 45 && p[0] as i32 > p[2] as i32 + 45 && p[0] > 120 {
                    red_count += 1;
                }
                if luma(p) < bg_l - 45.0 {
                    dark_count += 1;
                }
            }
        }
    }

    if fg.is_empty() {
        return (0.0, [0, 0, 0], 0, 0);
    }

    let frac = fg.len() as f64 / total as f64;
    // Average the strongest 50% of foreground pixels to reduce anti-aliasing bleed.
    fg.sort_by(|a, b| b.0.total_cmp(&a.0));
    let keep = (fg.len() / 2).max(1);
    let mut sr = 0.0f64;
    let mut sg = 0.0f64;
    let mut sb = 0.0f64;
    for &(_, p) in &fg[..keep] {
        sr += p[0] as f64;
        sg += p[1] as f64;
        sb += p[2] as f64;
    }
    let mean = [
        (sr / keep as f64).round() as u8,
        (sg / keep as f64).round() as u8,
        (sb / keep as f64).round() as u8,
    ];
    (frac, mean, red_count, dark_count)
}

fn classify_classic_number(fg: [u8; 3], dark_mode: bool) -> Cell {
    let [r, g, b] = fg;
    let ri = r as i32;
    let gi = g as i32;
    let bi = b as i32;
    let lum = luma(fg);
    let max_c = r.max(g).max(b) as i32;
    let min_c = r.min(g).min(b) as i32;
    let sat = max_c - min_c;

    // Low-saturation numbers: 7 (black/very dark) and 8 (gray).
    if sat < 30 {
        if lum < 90.0 {
            return Cell::Number(7);
        }
        return Cell::Number(8);
    }

    // Cyan / Teal -> 6 (green and blue nearly equal; sky-blue `1` in dark mode has b > g + 30).
    if gi > ri + 30 && bi > ri + 30 && (gi - bi).abs() < 30 {
        return Cell::Number(6);
    }

    // Green -> 2.
    if gi > ri + 25 && gi > bi + 25 {
        return Cell::Number(2);
    }

    // Red / Maroon -> 3 (bright) vs 5 (dark).
    if ri > gi + 35 && ri > bi + 35 {
        if ri >= 180 {
            return Cell::Number(3);
        }
        return Cell::Number(5);
    }

    // Purple / Lavender -> 4 (common in dark themes like minesweeper.online dark).
    if ri > gi + 15 && bi > gi + 25 {
        return Cell::Number(4);
    }

    // Blue / Navy -> 1 (bright/cyan-blue) vs 4 (dark navy in classic light).
    if bi > ri + 25 && bi > gi + 10 {
        if !dark_mode && bi < 185 && ri < 60 && gi < 60 {
            return Cell::Number(4);
        }
        return Cell::Number(1);
    }

    Cell::Unknown
}

fn classify_classic_cell(
    rgb: &RgbImage,
    grid: &Grid,
    row: usize,
    col: usize,
    dark_mode: bool,
) -> Cell {
    let (x, y, w, h) = grid.cell_rect(row, col, 0.18);
    if w == 0 || h == 0 {
        return Cell::Unknown;
    }

    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let is_raised = is_raised_bevel(rgb, grid, row, col, bevel_thresh);

    if is_raised {
        let bg = cell_bg_color(rgb, x, y, w, h);
        let (frac, _, red_count, dark_count) = foreground_stats(rgb, x, y, w, h, bg, 35.0);
        let total = (w * h) as f64;
        let has_flag_color =
            red_count as f64 / total > 0.015 || (dark_count as f64 / total > 0.03 && frac > 0.04);
        if frac > 0.03 && has_flag_color {
            return Cell::Flagged;
        }
        return Cell::Hidden;
    }

    // Flat revealed cell (empty or number).
    // Sample background from the outer 0.10 inset (guaranteed clear of centered digits)
    // and measure foreground inside 0.16 inset (guaranteed clear of grid borders).
    let (bx, by, bw, bh) = grid.cell_rect(row, col, 0.10);
    let bg = if bw >= 4 && bh >= 4 {
        cell_bg_color(rgb, bx, by, bw, bh)
    } else {
        cell_bg_color(rgb, x, y, w, h)
    };
    let min_dist = if dark_mode { 35.0 } else { 42.0 };
    let (frac, fg_mean, red_count, _) = foreground_stats(rgb, x, y, w, h, bg, min_dist);
    if frac < 0.025 {
        return Cell::Empty;
    }

    let cell = classify_classic_number(fg_mean, dark_mode);
    // On small classic tiles where sub-pixel drift can weaken the bevel score, a flag's
    // bright-red triangle + black pole averages to maroon (resembling `5`). A real `5`
    // has neither bright-red nor pure-black pixels.
    if cell == Cell::Number(5) && !dark_mode && red_count > 0 {
        let mut bright_red = 0usize;
        let mut near_black = 0usize;
        for py in y..y + h {
            for px in x..x + w {
                let p = rgb.get_pixel(px, py).0;
                if p[0] > 190 && p[1] < 60 && p[2] < 60 {
                    bright_red += 1;
                } else if luma(p) < 35.0 {
                    near_black += 1;
                }
            }
        }
        let total = (w * h) as f64;
        if bright_red as f64 / total >= 0.02 && near_black as f64 / total >= 0.03 {
            return Cell::Flagged;
        }
    }
    cell
}

fn classify_google_cell(rgb: &RgbImage, grid: &Grid, row: usize, col: usize) -> Cell {
    let (x, y, w, h) = grid.cell_rect(row, col, 0.14);
    if w == 0 || h == 0 {
        return Cell::Unknown;
    }
    let bg = cell_bg_color(rgb, x, y, w, h);
    let [r, g, b] = bg;
    let is_green = g as i32 > r as i32 + 12 && g as i32 > b as i32 + 45;
    let is_tan =
        r as i32 > g as i32 + 10 && g as i32 > b as i32 + 10 && r > 170 && g > 140 && b > 100;

    if is_green {
        let (_, _, red_count, _) = foreground_stats(rgb, x, y, w, h, bg, 45.0);
        let total = (w * h) as f64;
        if red_count as f64 / total > 0.035 {
            return Cell::Flagged;
        }
        return Cell::Hidden;
    }

    if !is_tan {
        return Cell::Unknown;
    }

    let (frac, fg_mean, _, _) = foreground_stats(rgb, x, y, w, h, bg, 42.0);
    if frac < 0.025 {
        return Cell::Empty;
    }

    let [fr, fg, fb] = fg_mean;
    let ri = fr as i32;
    let gi = fg as i32;
    let bi = fb as i32;

    if ri > gi + 15 && gi > bi + 35 {
        Cell::Number(5)
    } else if ri > gi + 40 && ri > bi + 40 {
        Cell::Number(3)
    } else if ri > gi + 15 && bi > gi + 15 {
        Cell::Number(4)
    } else if gi > ri + 12 && gi > bi + 15 {
        Cell::Number(2)
    } else if bi > ri + 25 && bi > gi + 10 {
        Cell::Number(1)
    } else if gi > ri + 20 && bi > ri + 20 {
        Cell::Number(6)
    } else if luma(fg_mean) < 90.0 {
        Cell::Number(7)
    } else if (ri - gi).abs() < 25 && (gi - bi).abs() < 25 {
        Cell::Number(8)
    } else {
        Cell::Unknown
    }
}

/// Returns true if a grid row appears to be real board tiles rather than header/UI chrome
/// (e.g., the 7-segment timer row or replay slider row on `minesweeper.online` mobile).
fn is_valid_classic_row(rgb: &RgbImage, grid: &Grid, row: usize, dark_mode: bool) -> bool {
    let mut normal_bg_cells = 0usize;
    let mut weird_cells = 0usize;

    for col in 0..grid.cols {
        let (x, y, w, h) = grid.cell_rect(row, col, 0.18);
        if w == 0 || h == 0 {
            continue;
        }
        let bg = cell_bg_color(rgb, x, y, w, h);
        let lum = luma(bg);
        let sat = bg[0].max(bg[1]).max(bg[2]) as i32 - bg[0].min(bg[1]).min(bg[2]) as i32;
        let expected_lum = if dark_mode {
            (25.0..=145.0).contains(&lum)
        } else {
            (130.0..=235.0).contains(&lum)
        };
        if sat < 35 && expected_lum {
            normal_bg_cells += 1;
        } else {
            weird_cells += 1;
        }
    }

    let total = normal_bg_cells + weird_cells;
    total > 0 && normal_bg_cells as f64 / total as f64 >= 0.75
}

/// Checks if a row has almost no 3D raised bevels and its tile backgrounds do not match
/// the board's dominant revealed background color (e.g., header or replay slider strips).
fn is_ui_strip_row(
    rgb: &RgbImage,
    grid: &Grid,
    row: usize,
    board_revealed_bg: [u8; 3],
    dark_mode: bool,
) -> bool {
    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let mut raised = 0usize;
    let mut matching_bg = 0usize;
    let mut total = 0usize;
    for col in 0..grid.cols {
        let (tb, lr) = bevel_components(rgb, grid, row, col);
        if tb.min(lr) >= bevel_thresh {
            raised += 1;
        }
        let (x, y, w, h) = grid.cell_rect(row, col, 0.10);
        if w == 0 || h == 0 {
            continue;
        }
        total += 1;
        let bg = cell_bg_color(rgb, x, y, w, h);
        if color_dist_sq(bg, board_revealed_bg) < 12.0 * 12.0 {
            matching_bg += 1;
        }
    }
    raised <= 1 && total > 0 && (matching_bg as f64 / total as f64) < 0.5
}

/// Estimates the dominant flat revealed cell background color across the grid.
fn global_revealed_bg(rgb: &RgbImage, grid: &Grid, dark_mode: bool) -> [u8; 3] {
    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let mut samples = Vec::new();
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            if !is_raised_bevel(rgb, grid, row, col, bevel_thresh) {
                let (x, y, w, h) = grid.cell_rect(row, col, 0.10);
                if w >= 4 && h >= 4 {
                    samples.push(cell_bg_color(rgb, x, y, w, h));
                }
            }
        }
    }
    median_rgb(&mut samples)
}

/// Classifies all cells of a detected grid according to `style`.
pub fn classify_grid_board(
    rgb: &RgbImage,
    grid: &Grid,
    style: BoardStyle,
) -> Result<(Board, Grid), MineScribeError> {
    let (row_start, row_end) = match style {
        BoardStyle::ClassicLight | BoardStyle::ClassicDark => {
            let dark_mode = style == BoardStyle::ClassicDark;
            let revealed_bg = global_revealed_bg(rgb, grid, dark_mode);
            let mut r0 = 0usize;
            let mut r1 = grid.rows;
            while r0 < r1
                && (!is_valid_classic_row(rgb, grid, r0, dark_mode)
                    || is_ui_strip_row(rgb, grid, r0, revealed_bg, dark_mode))
            {
                r0 += 1;
            }
            while r1 > r0
                && (!is_valid_classic_row(rgb, grid, r1 - 1, dark_mode)
                    || is_ui_strip_row(rgb, grid, r1 - 1, revealed_bg, dark_mode))
            {
                r1 -= 1;
            }
            (r0, r1)
        }
        _ => (0, grid.rows),
    };

    let trimmed_rows = row_end.saturating_sub(row_start);
    if trimmed_rows == 0 {
        return Err(MineScribeError::BoardNotFound);
    }

    let trimmed_grid = Grid {
        y0: grid.row_y(row_start),
        rows: trimmed_rows,
        ..*grid
    };

    let mut cells = Vec::with_capacity(trimmed_grid.rows * trimmed_grid.cols);
    for row in row_start..row_end {
        for col in 0..grid.cols {
            let cell = match style {
                BoardStyle::ClassicLight => classify_classic_cell(rgb, grid, row, col, false),
                BoardStyle::ClassicDark => classify_classic_cell(rgb, grid, row, col, true),
                BoardStyle::Google => classify_google_cell(rgb, grid, row, col),
                BoardStyle::CleanOne => Cell::Unknown,
            };
            cells.push(cell);
        }
    }

    let board = Board::new(trimmed_grid.cols, trimmed_grid.rows, cells)?;
    Ok((board, trimmed_grid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn classifies_classic_light_digits_1_through_8() {
        assert_eq!(classify_classic_number([0, 0, 250], false), Cell::Number(1));
        assert_eq!(classify_classic_number([0, 130, 0], false), Cell::Number(2));
        assert_eq!(classify_classic_number([240, 0, 0], false), Cell::Number(3));
        assert_eq!(classify_classic_number([0, 0, 128], false), Cell::Number(4));
        assert_eq!(classify_classic_number([130, 0, 0], false), Cell::Number(5));
        assert_eq!(
            classify_classic_number([0, 140, 140], false),
            Cell::Number(6)
        );
        assert_eq!(
            classify_classic_number([20, 20, 20], false),
            Cell::Number(7)
        );
        assert_eq!(
            classify_classic_number([128, 128, 128], false),
            Cell::Number(8)
        );
    }

    #[test]
    fn classifies_classic_dark_sky_blue_1_and_purple_4() {
        assert_eq!(
            classify_classic_number([123, 197, 255], true),
            Cell::Number(1)
        );
        assert_eq!(
            classify_classic_number([102, 193, 102], true),
            Cell::Number(2)
        );
        assert_eq!(
            classify_classic_number([254, 118, 135], true),
            Cell::Number(3)
        );
        assert_eq!(
            classify_classic_number([160, 110, 210], true),
            Cell::Number(4)
        );
        assert_eq!(
            classify_classic_number([0, 175, 175], true),
            Cell::Number(6)
        );
    }

    #[test]
    fn bevel_score_rejects_horizontal_divider_strip() {
        let cell = 40u32;
        let grid = Grid {
            x0: 0.0,
            y0: 0.0,
            cell_w: cell as f64,
            cell_h: cell as f64,
            cols: 2,
            rows: 1,
            line_contrast: 5.0,
        };

        // Cell (0, 0): true 3D raised bevel on all 4 edges.
        // Cell (0, 1): horizontal divider only (bright top, dark bottom, flat left/right).
        let img = RgbImage::from_fn(cell * 2, cell, |x, y| {
            if x < cell {
                if y < 6 || x < 6 {
                    Rgb([220, 220, 220])
                } else if y >= cell - 6 || x >= cell - 6 {
                    Rgb([60, 60, 60])
                } else {
                    Rgb([150, 150, 150])
                }
            } else if y < 6 {
                Rgb([220, 220, 220])
            } else if y >= cell - 6 {
                Rgb([60, 60, 60])
            } else {
                Rgb([150, 150, 150])
            }
        });

        assert!(bevel_score(&img, &grid, 0, 0) > 100.0);
        assert!(bevel_score(&img, &grid, 0, 1).abs() < 1e-6);
    }
}
