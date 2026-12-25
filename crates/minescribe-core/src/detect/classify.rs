use image::RgbImage;

use crate::board::{Board, Cell, CellEstimate};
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
    if w < 6 || h < 6 || x0 + w > rgb.width() || y0 + h > rgb.height() {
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
/// Measures the interior left-vs-right bevel contrast just inside the outer grid line,
/// averaged over two rows near the vertical midpoint (staying clear of the corner bevels
/// and centered digits). On classic light/dark raised tiles the left inner edge is brightly
/// highlighted while the right inner edge is darkly shadowed; flat revealed tiles have ~0
/// contrast even when neighboring tiles bleed onto the outer border line.
fn is_raised_bevel(rgb: &RgbImage, grid: &Grid, row: usize, col: usize, thresh: f64) -> bool {
    let (x0, y0, w, h) = grid.cell_rect(row, col, 0.06);
    if w >= 6 && h >= 6 && x0 + w <= rgb.width() && y0 + h <= rgb.height() {
        let mid_y = y0 + h / 2;
        let in_l = luma(rgb.get_pixel(x0 + 1, mid_y).0);
        let in_r = luma(rgb.get_pixel(x0 + w - 2, mid_y).0);
        let lr_inner = in_l - in_r;
        // Guard against random horizontal noise by also checking the top-half/bottom-half
        // inner side edges stay non-negative (or match cleanly).
        if lr_inner >= thresh * 1.4 {
            let y1 = y0 + h / 3;
            let y2 = y0 + (h * 2) / 3;
            let l1 = luma(rgb.get_pixel(x0 + 1, y1).0);
            let r1 = luma(rgb.get_pixel(x0 + w - 2, y1).0);
            let l2 = luma(rgb.get_pixel(x0 + 1, y2).0);
            let r2 = luma(rgb.get_pixel(x0 + w - 2, y2).0);
            if (l1 - r1) >= thresh * 0.8 && (l2 - r2) >= thresh * 0.8 {
                return true;
            }
        }
        return false;
    }

    let (tb, lr) = bevel_components(rgb, grid, row, col);
    tb.min(lr) >= thresh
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

    // Low-saturation numbers: 7 and 8.
    // Classic light mode uses black `7` and medium-gray `8`.
    // Dark mode (`minesweeper.online` `skin_hdd` and `asciibits`) uses `#999` (`lum ~153`) for `7`,
    // while `8` is brighter (`~214`) on MSO dark and darker (`~114`) on `asciibits` dark.
    if sat < 30 {
        if dark_mode {
            if lum < 60.0 || (138.0..=172.0).contains(&lum) {
                return Cell::Number(7);
            }
            return Cell::Number(8);
        }
        if lum < 90.0 {
            return Cell::Number(7);
        }
        return Cell::Number(8);
    }

    // Golden yellow / amber -> 5 (used by minesweeper.online dark theme `skin_hdd`).
    if dark_mode && ri > bi + 60 && gi > bi + 40 && (ri - gi).abs() < 80 {
        return Cell::Number(5);
    }

    // Cyan / Teal -> 6. In dark mode `6` has nearly equal green and blue (e.g., [102, 204, 204]),
    // whereas cyan-blue `1` (including on blue hint highlights: [140, 231, 255]) has b > g + 18.
    let teal_tol = if dark_mode { 18 } else { 30 };
    if gi > ri + 30 && bi > ri + 30 && (gi - bi).abs() < teal_tol {
        return Cell::Number(6);
    }

    // Green -> 2.
    if gi > ri + 25 && gi > bi + 25 {
        return Cell::Number(2);
    }

    // Red / Maroon -> 3 (bright) vs 5 (dark).
    // Note: real dark themes like `minesweeper.online` (`#cc6677` at r=204) and `asciibits`
    // use yellow/olive for `5`, so `180` cleanly keeps muted coral `3` as `3` while still
    // catching dark maroon `5` (< 180) if a theme uses it.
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
    // JPEG chroma subsampling can pull bright-blue `1` down to ~170..200 while classic
    // navy `4` sits around ~80..128, so `155` sits cleanly in the gap.
    if bi > ri + 25 && bi > gi + 10 {
        if !dark_mode && bi < 155 && ri < 60 && gi < 60 {
            return Cell::Number(4);
        }
        return Cell::Number(1);
    }

    Cell::Unknown
}

/// Checks whether a glyph's upper half and lower half have strongly distinct foreground colors
/// (e.g., any colored flag pennant over a dark pole/base, independent of flag hue or JPEG bleed).
fn has_two_tone_vertical_split(
    rgb: &RgbImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
    min_dist: f64,
) -> bool {
    if w < 4 || h < 6 {
        return false;
    }
    let md2 = min_dist * min_dist;
    let mid = y + h / 2;
    let mut top = [0.0f64; 3];
    let mut top_n = 0usize;
    let mut bot = [0.0f64; 3];
    let mut bot_n = 0usize;
    for py in y..y + h {
        for px in x..x + w {
            let p = rgb.get_pixel(px, py).0;
            if color_dist_sq(p, bg) >= md2 {
                if py < mid {
                    top[0] += p[0] as f64;
                    top[1] += p[1] as f64;
                    top[2] += p[2] as f64;
                    top_n += 1;
                } else {
                    bot[0] += p[0] as f64;
                    bot[1] += p[1] as f64;
                    bot[2] += p[2] as f64;
                    bot_n += 1;
                }
            }
        }
    }
    if top_n < 4 || bot_n < 4 {
        return false;
    }
    let t = [
        top[0] / top_n as f64,
        top[1] / top_n as f64,
        top[2] / top_n as f64,
    ];
    let b = [
        bot[0] / bot_n as f64,
        bot[1] / bot_n as f64,
        bot[2] / bot_n as f64,
    ];
    let dr = t[0] - b[0];
    let dg = t[1] - b[1];
    let db = t[2] - b[2];
    dr * dr + dg * dg + db * db >= 65.0 * 65.0
}

const SHAPE_CONFIDENT_NCC: f32 = 0.74;
const COLOR_TIEBREAK_SAT_MIN: i32 = 55;
const COLOR_TIEBREAK_BONUS: f32 = 0.18;
const MINE_SAT_PENALTY: f32 = 0.12;

/// Fuses shape NCC scores with a calibrated chromatic prior when (and only when)
/// shape confidence is below [`SHAPE_CONFIDENT_NCC`] and the glyph is strongly saturated.
///
/// High-confidence shapes (`>= 0.74`) and low-saturation/monochrome glyphs (`sat < 55`)
/// are decided by shape alone; moderate/low-confidence chromatic glyphs get a boost for
/// the color-consistent class and a penalty against achromatic `Cell::Mine`.
fn fuse_shape_and_color(
    shape_cell: Cell,
    best_score: f32,
    all_scores: &[(Cell, f32)],
    fg_mean: [u8; 3],
    color_cell: Cell,
) -> (Cell, Vec<(Cell, f32)>) {
    let sat = fg_mean[0].max(fg_mean[1]).max(fg_mean[2]) as i32
        - fg_mean[0].min(fg_mean[1]).min(fg_mean[2]) as i32;
    if best_score >= SHAPE_CONFIDENT_NCC
        || sat < COLOR_TIEBREAK_SAT_MIN
        || color_cell == Cell::Unknown
    {
        return (shape_cell, all_scores.to_vec());
    }

    let mut fused: Vec<(Cell, f32)> = all_scores
        .iter()
        .map(|&(cell, score)| {
            let mut adj = score;
            if cell == color_cell {
                adj += COLOR_TIEBREAK_BONUS;
            } else if cell == Cell::Mine {
                adj -= MINE_SAT_PENALTY;
            }
            (cell, adj.clamp(-1.0, 1.0))
        })
        .collect();
    fused.sort_by(|a, b| b.1.total_cmp(&a.1));
    let winner = fused.first().map_or(shape_cell, |&(c, _)| c);
    (winner, fused)
}

/// Classifies a Google Minesweeper digit from foreground RGB mean as a secondary prior.
fn classify_google_number_by_color(fg_mean: [u8; 3]) -> Cell {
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

/// Temperature used to convert raw NCC similarity scores into heuristic probabilities.
const SHAPE_SOFTMAX_TEMP: f32 = 0.14;
const SHAPE_MIN_PROB: f32 = 0.03;
const SHAPE_MAX_CANDIDATES: usize = 4;

fn classify_classic_cell(
    rgb: &RgbImage,
    grid: &Grid,
    row: usize,
    col: usize,
    dark_mode: bool,
) -> CellEstimate {
    let (x, y, w, h) = grid.cell_rect(row, col, 0.18);
    if w == 0 || h == 0 {
        return CellEstimate::certain(Cell::Unknown);
    }

    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let is_raised = is_raised_bevel(rgb, grid, row, col, bevel_thresh);

    if is_raised {
        let (fx, fy, fw, fh) = grid.cell_rect(row, col, 0.22);
        let (rx, ry, rw, rh) = if fw >= 4 && fh >= 4 {
            (fx, fy, fw, fh)
        } else {
            (x, y, w, h)
        };
        let bg = cell_bg_color(rgb, rx, ry, rw, rh);
        let (frac, _, red_count, dark_count) = foreground_stats(rgb, rx, ry, rw, rh, bg, 35.0);
        let total = (rw * rh) as f64;
        let has_flag_color =
            red_count as f64 / total > 0.015 || (dark_count as f64 / total > 0.03 && frac > 0.04);
        if frac > 0.03 && has_flag_color {
            let p = (0.78 + (frac as f32 * 0.8).min(0.20)).min(0.98);
            return CellEstimate::single(Cell::Flagged, p);
        }
        let p = (0.98 - (frac as f32 * 2.0).min(0.18)).max(0.80);
        return CellEstimate::single(Cell::Hidden, p);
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
    let (frac, fg_mean, red_count, dark_count) = foreground_stats(rgb, x, y, w, h, bg, min_dist);
    if frac < 0.025 {
        // Flat bright neutral tiles on dark-mode boards without classic 3D bevels
        // (e.g. rounded-tile themes) are hidden cells, not opened empty cells.
        if dark_mode && luma(bg) > 120.0 {
            let p = (0.95 - (frac as f32 * 4.0).min(0.15)).max(0.80);
            return CellEstimate::single(Cell::Hidden, p);
        }
        let p = (0.99 - (frac as f32 * 4.0).min(0.12)).max(0.87);
        return CellEstimate::single(Cell::Empty, p);
    }

    // High-contrast monochrome flag on a bright raised tile in dark mode (e.g. when a thick
    // bevel pushes the white inner edge past `is_raised_bevel`'s `0.06` sample).
    let dark_frac = dark_count as f64 / (w * h) as f64;
    if dark_mode && luma(bg) > 120.0 && (0.05..0.45).contains(&dark_frac) && frac >= 0.06 {
        return CellEstimate::single(Cell::Flagged, 0.90);
    }

    // Exploded mine: cell background itself is strongly red with dark foreground pixels.
    let is_red_bg =
        bg[0] as i32 > bg[1] as i32 + 60 && bg[0] as i32 > bg[2] as i32 + 60 && bg[0] > 140;
    if is_red_bg && frac > 0.12 {
        return CellEstimate::single(Cell::Mine, 0.96);
    }

    let color_cell = classify_classic_number(fg_mean, dark_mode);

    // Shape-first classification: match the normalized soft 8x12 foreground glyph against
    // classic + sans digit prototypes before falling back to color rules (handles arbitrary
    // themes, muted coral `3`, hint-tinted backgrounds, JPEG blur, and dark-mode inversions).
    // Also check horizontally-mirrorable flag silhouettes when the glyph is two-tone (colored
    // head over dark pole/base) or sits on a bright dark-mode tile, so classic flags missed by
    // `is_raised_bevel` never collapse into `5`/`7`, while uniform-color `1`s stay `1`.
    // When shape confidence is below `SHAPE_CONFIDENT_NCC`, use strongly saturated color
    // as a calibrated tie-breaker rather than throwing shape away at a hard threshold.
    if let Some(((shape_cell, score, margin, all_scores), sample, aspect)) =
        crate::detect::glyph::classify_classic_shape_multi(rgb, bx, by, bw, bh, bg, min_dist)
    {
        if aspect < 1.65 {
            let flag_score = crate::detect::glyph::classic_flag_shape_score(&sample);
            let two_tone = has_two_tone_vertical_split(rgb, x, y, w, h, bg, min_dist);
            let bright_mono_tile = dark_mode && luma(bg) > 120.0;
            if (two_tone && flag_score >= 0.45)
                || (bright_mono_tile && flag_score >= 0.55 && flag_score > score)
            {
                let p = (0.72 + (flag_score * 0.25).clamp(0.0, 0.24)).min(0.96);
                return CellEstimate::single(Cell::Flagged, p);
            }
        }
        let (fused_cell, fused_scores) =
            fuse_shape_and_color(shape_cell, score, &all_scores, fg_mean, color_cell);
        let fused_top = fused_scores.first().map_or(score, |&(_, s)| s);
        let fused_second = fused_scores.get(1).map_or(0.0, |&(_, s)| s.max(0.0));
        let fused_margin = (fused_top - fused_second).max(margin);
        if fused_top >= 0.72 || (fused_top >= 0.58 && fused_margin >= 0.08) {
            return CellEstimate::from_scores(
                fused_cell,
                &fused_scores,
                SHAPE_SOFTMAX_TEMP,
                SHAPE_MIN_PROB,
                SHAPE_MAX_CANDIDATES,
            );
        }
    }

    let cell = color_cell;

    // Disambiguate unexploded mine (`*`) vs `7` using central fill ratio:
    // a mine's solid round body fills ~70-95% of the cell center, while a `7` stroke
    // leaves most of the center empty (~20-40%).
    if cell == Cell::Number(7) {
        let (cx, cy, cw, ch) = grid.cell_rect(row, col, 0.32);
        if cw > 0 && ch > 0 {
            let mut dark_center = 0usize;
            let mut bright_glint = 0usize;
            let bg_l = luma(bg);
            for py in cy..cy + ch {
                for px in cx..cx + cw {
                    let pl = luma(rgb.get_pixel(px, py).0);
                    if pl < 45.0 && pl < bg_l - 25.0 {
                        dark_center += 1;
                    } else if pl > 200.0 {
                        bright_glint += 1;
                    }
                }
            }
            let center_total = (cw * ch) as f64;
            let fill = (dark_center + bright_glint) as f64 / center_total;
            if fill >= 0.58 {
                let p = (0.72 + ((fill as f32 - 0.58) * 0.7).min(0.24)).min(0.96);
                return CellEstimate::single(Cell::Mine, p);
            }
        }
    }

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
            return CellEstimate::single(Cell::Flagged, 0.80);
        }
    }
    let fallback_p = if cell == Cell::Unknown { 1.0 } else { 0.65 };
    CellEstimate::single(cell, fallback_p)
}

fn classify_google_cell(rgb: &RgbImage, grid: &Grid, row: usize, col: usize) -> CellEstimate {
    let (x, y, w, h) = grid.cell_rect(row, col, 0.14);
    if w == 0 || h == 0 {
        return CellEstimate::certain(Cell::Unknown);
    }
    let bg = cell_bg_color(rgb, x, y, w, h);
    let [r, g, b] = bg;
    let is_green = g as i32 > r as i32 + 12 && g as i32 > b as i32 + 45 && g > 140;
    let is_blue = b as i32 > g as i32 + 40 && g as i32 > r as i32 + 20 && b > 140;
    let is_tan =
        r as i32 > g as i32 + 10 && g as i32 > b as i32 + 10 && r > 170 && g > 140 && b > 100;

    if is_green || is_blue {
        let (_, _, red_count, _) = foreground_stats(rgb, x, y, w, h, bg, 45.0);
        let total = (w * h) as f64;
        if red_count as f64 / total > 0.035 {
            return CellEstimate::single(Cell::Flagged, 0.94);
        }
        return CellEstimate::single(Cell::Hidden, 0.98);
    }

    if !is_tan {
        return CellEstimate::certain(Cell::Unknown);
    }

    let (frac, fg_mean, _, _) = foreground_stats(rgb, x, y, w, h, bg, 42.0);
    if frac < 0.025 {
        return CellEstimate::single(Cell::Empty, 0.98);
    }

    let color_cell = classify_google_number_by_color(fg_mean);

    // Shape-first match against clean sans-serif templates with calibrated color tie-breaking
    // when shape confidence is moderate/low.
    if let Some((shape_cell, score, margin, all_scores)) =
        crate::detect::glyph::classify_sans_shape_with_scores(rgb, x, y, w, h, bg, 42.0)
    {
        let (fused_cell, fused_scores) =
            fuse_shape_and_color(shape_cell, score, &all_scores, fg_mean, color_cell);
        let fused_top = fused_scores.first().map_or(score, |&(_, s)| s);
        let fused_second = fused_scores.get(1).map_or(0.0, |&(_, s)| s.max(0.0));
        let fused_margin = (fused_top - fused_second).max(margin);
        if fused_top >= 0.72 || (fused_top >= 0.58 && fused_margin >= 0.08) {
            return CellEstimate::from_scores(
                fused_cell,
                &fused_scores,
                SHAPE_SOFTMAX_TEMP,
                SHAPE_MIN_PROB,
                SHAPE_MAX_CANDIDATES,
            );
        }
    }

    let fallback_p = if color_cell == Cell::Unknown {
        1.0
    } else {
        0.65
    };
    CellEstimate::single(color_cell, fallback_p)
}

/// Returns true if a grid row appears to be real board tiles rather than header/UI chrome
/// (e.g., the 7-segment timer row or replay slider row on `minesweeper.online` mobile).
fn is_valid_classic_row(rgb: &RgbImage, grid: &Grid, row: usize, dark_mode: bool) -> bool {
    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let mut normal_bg_cells = 0usize;
    let mut weird_cells = 0usize;

    for col in 0..grid.cols {
        if is_raised_bevel(rgb, grid, row, col, bevel_thresh) {
            normal_bg_cells += 1;
            continue;
        }
        let (x, y, w, h) = grid.cell_rect(row, col, 0.10);
        if w == 0 || h == 0 {
            continue;
        }
        let bg = cell_bg_color(rgb, x, y, w, h);
        let lum = luma(bg);
        let sat = bg[0].max(bg[1]).max(bg[2]) as i32 - bg[0].min(bg[1]).min(bg[2]) as i32;
        let expected_lum = if dark_mode {
            (18.0..=200.0).contains(&lum)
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
    max_color_dist: f64,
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
        if color_dist_sq(bg, board_revealed_bg) < max_color_dist * max_color_dist {
            matching_bg += 1;
        }
    }
    raised <= 1 && total > 0 && (matching_bg as f64 / total as f64) < 0.25
}

/// Checks if a row is part of the top window chrome (7-segment counter/timer box and frame
/// border) rather than board tiles. Header rows contain almost exclusively bright-red/black
/// 7-segment display cells or solid frame strips with zero real raised tiles inside.
fn is_header_or_frame_row(rgb: &RgbImage, grid: &Grid, row: usize, dark_mode: bool) -> bool {
    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
    let mut seven_seg_cells = 0usize;
    let mut raised = 0usize;
    for col in 0..grid.cols {
        if is_raised_bevel(rgb, grid, row, col, bevel_thresh) {
            raised += 1;
        }
        let (x, y, w, h) = grid.cell_rect(row, col, 0.12);
        if w == 0 || h == 0 {
            continue;
        }
        let mut near_black = 0usize;
        let mut bright_red = 0usize;
        for py in y..y + h {
            for px in x..x + w {
                let p = rgb.get_pixel(px, py).0;
                if luma(p) < 42.0 {
                    near_black += 1;
                } else if p[0] > 180 && p[1] < 40 && p[2] < 40 {
                    bright_red += 1;
                }
            }
        }
        let total = (w * h) as f64;
        if near_black as f64 / total > 0.18 && bright_red as f64 / total > 0.12 {
            seven_seg_cells += 1;
        }
    }
    seven_seg_cells >= 2 || (raised == 0 && seven_seg_cells >= 1)
}

/// Returns true if the majority of interior column boundaries in `row` show a vertical
/// grid-line edge (distinguishing real empty revealed rows from header spacer strips).
fn has_vertical_grid_lines(
    rgb: &RgbImage,
    grid: &Grid,
    row: usize,
    col_start: usize,
    col_end: usize,
) -> bool {
    if col_end <= col_start + 2 {
        return true;
    }
    let y0 = (grid.row_y(row) + grid.cell_h * 0.25)
        .round()
        .clamp(0.0, rgb.height() as f64) as u32;
    let y1 = (grid.row_y(row + 1) - grid.cell_h * 0.25)
        .round()
        .clamp(y0 as f64, rgb.height() as f64) as u32;
    if y1 <= y0 {
        return true;
    }
    let mut with_edge = 0usize;
    let mut total = 0usize;
    for col in (col_start + 1)..col_end {
        let cx = grid.col_x(col).round() as i32;
        let x_lo = (cx - 2).max(1) as u32;
        let x_hi = (cx + 2).min(rgb.width() as i32 - 1) as u32;
        let mut best_dx = 0.0f64;
        for x in x_lo..=x_hi {
            let mut sum = 0.0f64;
            for y in y0..y1 {
                let p = rgb.get_pixel(x, y).0;
                let l = rgb.get_pixel(x - 1, y).0;
                sum += ((p[0] as i32 - l[0] as i32).abs()
                    + (p[1] as i32 - l[1] as i32).abs()
                    + (p[2] as i32 - l[2] as i32).abs()) as f64;
            }
            best_dx = best_dx.max(sum / (y1 - y0) as f64);
        }
        if best_dx >= 12.0 {
            with_edge += 1;
        }
        total += 1;
    }
    total > 0 && with_edge * 2 >= total
}

/// Checks if a column is actually an outer vertical window frame/bevel rather than board tiles.
fn is_frame_col(rgb: &RgbImage, grid: &Grid, col: usize, row_start: usize, row_end: usize) -> bool {
    let mut uniform_white_or_edge = 0usize;
    let mut total = 0usize;
    for row in row_start..row_end {
        let (x, y, w, h) = grid.cell_rect(row, col, 0.10);
        if w < 4 || h < 4 {
            continue;
        }
        total += 1;
        // On an outer window border column, the left edge of the cell is bright white webpage
        // margin or outer frame (luma > 240) all the way down the column.
        let mut bright_left = 0usize;
        for py in y..y + h {
            if luma(rgb.get_pixel(x, py).0) > 240.0 {
                bright_left += 1;
            }
        }
        if bright_left as f64 / h as f64 > 0.75 {
            uniform_white_or_edge += 1;
        }
    }
    total > 0 && uniform_white_or_edge as f64 / total as f64 >= 0.75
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

/// Classifies all cells of a detected grid according to `style`, returning the board,
/// final trimmed grid, and row-major per-cell confidence estimates.
pub fn classify_grid_board_with_confidence(
    rgb: &RgbImage,
    grid: &Grid,
    style: BoardStyle,
) -> Result<(Board, Grid, Vec<CellEstimate>), MineScribeError> {
    let (row_start, row_end, col_start, col_end) = match style {
        BoardStyle::ClassicLight | BoardStyle::ClassicDark => {
            let dark_mode = style == BoardStyle::ClassicDark;
            let revealed_bg = global_revealed_bg(rgb, grid, dark_mode);
            let mut r0 = 0usize;
            let mut r1 = grid.rows;
            while r0 < r1
                && (!is_valid_classic_row(rgb, grid, r0, dark_mode)
                    || is_ui_strip_row(rgb, grid, r0, revealed_bg, dark_mode, 12.0)
                    || is_header_or_frame_row(rgb, grid, r0, dark_mode))
            {
                r0 += 1;
            }
            // Allow moderate vertical dark-mode shading gradients at the bottom edge
            // (e.g. [45,45,45] -> [25,25,25]) while keeping the tighter threshold at the
            // top header edge where toolbar spacers sit close to revealed_bg.
            while r1 > r0
                && (!is_valid_classic_row(rgb, grid, r1 - 1, dark_mode)
                    || is_ui_strip_row(rgb, grid, r1 - 1, revealed_bg, dark_mode, 26.0))
            {
                r1 -= 1;
            }
            // Trim outer frame spacer row directly beneath a header (e.g. mso_light_all.png).
            let mut c0 = 0usize;
            let mut c1 = grid.cols;
            while c0 < c1 && is_frame_col(rgb, grid, c0, r0, r1) {
                c0 += 1;
            }
            while c1 > c0 && is_frame_col(rgb, grid, c1 - 1, r0, r1) {
                c1 -= 1;
            }
            // If we trimmed a header row above `r0`, also drop a flat separator row at `r0`
            // whose cells match neither real revealed tiles nor raised bevels.
            while r0 < r1 {
                let mut raised = 0usize;
                let mut dark_edge = 0usize;
                let mut content = 0usize;
                for col in c0..c1 {
                    let bevel_thresh = if dark_mode { 16.0 } else { 22.0 };
                    if is_raised_bevel(rgb, grid, r0, col, bevel_thresh) {
                        raised += 1;
                    }
                    let (x, y, w, h) = grid.cell_rect(r0, col, 0.18);
                    if w == 0 || h == 0 {
                        continue;
                    }
                    let bg = cell_bg_color(rgb, x, y, w, h);
                    let (frac, _, _, _) = foreground_stats(rgb, x, y, w, h, bg, 35.0);
                    if frac >= 0.025 {
                        content += 1;
                    }
                    if luma(bg) < 120.0 && !dark_mode {
                        dark_edge += 1;
                    }
                }
                if r0 > 0
                    && raised == 0
                    && ((content == 0 && dark_edge == 0)
                        || (content <= 3 && !has_vertical_grid_lines(rgb, grid, r0, c0, c1)))
                {
                    // Blank or smiley-bottom separator strip right beneath a header.
                    r0 += 1;
                } else {
                    break;
                }
            }
            (r0, r1, c0, c1)
        }
        _ => (0, grid.rows, 0, grid.cols),
    };

    let trimmed_rows = row_end.saturating_sub(row_start);
    let trimmed_cols = col_end.saturating_sub(col_start);
    if trimmed_rows == 0 || trimmed_cols == 0 {
        return Err(MineScribeError::BoardNotFound);
    }

    let trimmed_grid = Grid {
        x0: grid.col_x(col_start),
        y0: grid.row_y(row_start),
        cols: trimmed_cols,
        rows: trimmed_rows,
        ..*grid
    };

    // If outer header/frame rows or columns were trimmed and the aspect ratio drifted,
    // re-fit the grid strictly inside the trimmed board bounds so outer borders cannot
    // skew the OLS cell pitch.
    let (sample_grid, r_off, c_off, r_lim, c_lim) =
        if (row_start > 0 || row_end < grid.rows || col_start > 0 || col_end < grid.cols)
            && (grid.cell_w - grid.cell_h).abs() > 0.4
        {
            let pad_x = (grid.cell_w * 0.12).round() as u32;
            let pad_y = (grid.cell_h * 0.12).round() as u32;
            let x0 = (trimmed_grid.x0.max(0.0) as u32).saturating_sub(pad_x);
            let x1 = (trimmed_grid.col_x(trimmed_grid.cols).round() as u32).saturating_add(pad_x);
            let y0 = (trimmed_grid.y0.max(0.0) as u32).saturating_sub(pad_y);
            let y1 = (trimmed_grid.row_y(trimmed_grid.rows).round() as u32).saturating_add(pad_y);
            if let Some(refit) =
                crate::detect::grid::refit_grid_in_bounds(rgb, &trimmed_grid, x0, x1, y0, y1)
                && refit.cols == trimmed_cols
                && refit.rows == trimmed_rows
                && refit.line_contrast >= 1.35
                && (refit.x0 - trimmed_grid.x0).abs() <= grid.cell_w * 0.35
                && (refit.y0 - trimmed_grid.y0).abs() <= grid.cell_h * 0.35
            {
                (refit, 0, 0, refit.rows, refit.cols)
            } else {
                (*grid, row_start, col_start, row_end, col_end)
            }
        } else {
            (*grid, row_start, col_start, row_end, col_end)
        };

    let mut estimates = Vec::with_capacity((r_lim - r_off) * (c_lim - c_off));
    for row in r_off..r_lim {
        for col in c_off..c_lim {
            let estimate = match style {
                BoardStyle::ClassicLight => {
                    classify_classic_cell(rgb, &sample_grid, row, col, false)
                }
                BoardStyle::ClassicDark => classify_classic_cell(rgb, &sample_grid, row, col, true),
                BoardStyle::Google => classify_google_cell(rgb, &sample_grid, row, col),
                BoardStyle::CleanOne => CellEstimate::certain(Cell::Unknown),
            };
            estimates.push(estimate);
        }
    }

    let w = c_lim - c_off;
    let mut h = r_lim - r_off;
    let mut final_start = 0usize;
    // Drop a leading/trailing frame-bevel or replay-slider strip that classified mostly as `8`
    // or low-confidence color-fallback `7`/`8` (physically implausible on a real Minesweeper
    // row, where flat gray UI chrome bars lack real digits, flags, and hidden tiles).
    if matches!(style, BoardStyle::ClassicLight | BoardStyle::ClassicDark) && w >= 6 {
        let is_ui_fallback_row = |row_slice: &[CellEstimate]| {
            let eights = row_slice
                .iter()
                .filter(|e| e.cell == Cell::Number(8))
                .count();
            let fallback_78 = row_slice
                .iter()
                .filter(|e| {
                    matches!(e.cell, Cell::Number(7 | 8))
                        && e.candidates.len() == 1
                        && e.top_probability() <= 0.66
                })
                .count();
            eights * 4 >= w * 3 || fallback_78 * 4 >= w * 3
        };
        while final_start < h
            && is_ui_fallback_row(&estimates[final_start * w..(final_start + 1) * w])
        {
            final_start += 1;
        }
        while h > final_start && is_ui_fallback_row(&estimates[(h - 1) * w..h * w]) {
            h -= 1;
        }
    }

    let mut final_rows = h.saturating_sub(final_start);
    if style == BoardStyle::Google && w >= 4 {
        let is_header_unknown_row = |row_slice: &[CellEstimate]| {
            let unknowns = row_slice.iter().filter(|e| e.cell == Cell::Unknown).count();
            unknowns * 2 >= w
        };
        while final_start < h
            && is_header_unknown_row(&estimates[final_start * w..(final_start + 1) * w])
        {
            final_start += 1;
        }
        while h > final_start && is_header_unknown_row(&estimates[(h - 1) * w..h * w]) {
            h -= 1;
        }
        final_rows = h.saturating_sub(final_start);
    }
    if final_rows < 4 || w < 4 {
        return Err(MineScribeError::BoardNotFound);
    }
    let final_estimates = estimates[final_start * w..h * w].to_vec();
    // Reject obvious non-board grids (e.g., modal dialogs, multi-panel memes) where
    // the majority of "digits" are low-confidence color-fallback `7`/`8` cells.
    if matches!(style, BoardStyle::ClassicLight | BoardStyle::ClassicDark) {
        let digits = final_estimates
            .iter()
            .filter(|e| matches!(e.cell, Cell::Number(_)))
            .count();
        let fallback_78 = final_estimates
            .iter()
            .filter(|e| {
                matches!(e.cell, Cell::Number(7 | 8))
                    && e.candidates.len() == 1
                    && e.top_probability() <= 0.66
            })
            .count();
        if digits >= 12 && fallback_78 * 2 >= digits {
            return Err(MineScribeError::BoardNotFound);
        }
    }
    let final_cells: Vec<Cell> = final_estimates.iter().map(|e| e.cell).collect();
    let final_grid = Grid {
        y0: sample_grid.row_y(r_off + final_start),
        cols: w,
        rows: final_rows,
        ..sample_grid
    };
    let board = Board::new(w, final_rows, final_cells)?;
    Ok((board, final_grid, final_estimates))
}

/// Classifies all cells of a detected grid according to `style`.
pub fn classify_grid_board(
    rgb: &RgbImage,
    grid: &Grid,
    style: BoardStyle,
) -> Result<(Board, Grid), MineScribeError> {
    let (board, final_grid, _) = classify_grid_board_with_confidence(rgb, grid, style)?;
    Ok((board, final_grid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn classifies_classic_light_digits_1_through_8() {
        assert_eq!(classify_classic_number([0, 0, 250], false), Cell::Number(1));
        assert_eq!(
            classify_classic_number([16, 12, 175], false),
            Cell::Number(1)
        );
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
        // Slightly dimmer coral `3` (e.g., `large_mso_dark.png` `#cc6677`).
        assert_eq!(
            classify_classic_number([204, 102, 119], true),
            Cell::Number(3)
        );
        assert_eq!(
            classify_classic_number([160, 110, 210], true),
            Cell::Number(4)
        );
        assert_eq!(
            classify_classic_number([150, 55, 55], true),
            Cell::Number(5)
        );
        // minesweeper.online dark theme (`skin_hdd`) uses golden-yellow / olive 5.
        assert_eq!(
            classify_classic_number([225, 185, 50], true),
            Cell::Number(5)
        );
        assert_eq!(
            classify_classic_number([170, 153, 0], true),
            Cell::Number(5)
        );
        assert_eq!(
            classify_classic_number([0, 175, 175], true),
            Cell::Number(6)
        );
        assert_eq!(classify_classic_number([18, 20, 22], true), Cell::Number(7));
        assert_eq!(
            classify_classic_number([153, 153, 153], true),
            Cell::Number(7)
        );
        // `asciibits` dark mode renders `8` darker (~114) than `7` (~153).
        assert_eq!(
            classify_classic_number([107, 115, 124], true),
            Cell::Number(8)
        );
        assert_eq!(
            classify_classic_number([210, 215, 220], true),
            Cell::Number(8)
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

    #[test]
    fn fuse_shape_and_color_breaks_low_confidence_ties_only() {
        // Blurry red `3` where shape weakly favored `1` (0.605 vs 0.443) -> color breaks tie.
        let scores = [(Cell::Number(1), 0.605), (Cell::Number(3), 0.443)];
        let (winner, _) = fuse_shape_and_color(
            Cell::Number(1),
            0.605,
            &scores,
            [220, 40, 40],
            Cell::Number(3),
        );
        assert_eq!(winner, Cell::Number(3));

        // Blurry teal `6` where shape weakly favored achromatic `Mine` -> `6` wins.
        let mine_scores = [(Cell::Mine, 0.596), (Cell::Number(6), 0.430)];
        let (winner, _) = fuse_shape_and_color(
            Cell::Mine,
            0.596,
            &mine_scores,
            [40, 195, 195],
            Cell::Number(6),
        );
        assert_eq!(winner, Cell::Number(6));

        // High-confidence shape (>= 0.74) is untouched even if color disagrees.
        let crisp_scores = [(Cell::Number(3), 0.85), (Cell::Number(5), 0.50)];
        let (winner, _) = fuse_shape_and_color(
            Cell::Number(3),
            0.85,
            &crisp_scores,
            [160, 40, 40],
            Cell::Number(5),
        );
        assert_eq!(winner, Cell::Number(3));

        // Monochrome / low-saturation glyphs ignore color tie-breaking completely.
        let (winner, _) = fuse_shape_and_color(
            Cell::Number(1),
            0.605,
            &scores,
            [180, 180, 180],
            Cell::Number(3),
        );
        assert_eq!(winner, Cell::Number(1));
    }
}
