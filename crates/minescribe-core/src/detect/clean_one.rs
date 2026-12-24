use image::RgbImage;

use crate::board::{Board, Cell};
use crate::detect::grid::Grid;
use crate::error::MineScribeError;

#[inline]
fn luma(rgb: [u8; 3]) -> f64 {
    0.299 * rgb[0] as f64 + 0.587 * rgb[1] as f64 + 0.114 * rgb[2] as f64
}

#[inline]
fn sat(rgb: [u8; 3]) -> i32 {
    rgb[0].max(rgb[1]).max(rgb[2]) as i32 - rgb[0].min(rgb[1]).min(rgb[2]) as i32
}

#[derive(Debug, Clone, Copy)]
struct Component {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    area: usize,
}

impl Component {
    fn w(&self) -> u32 {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> u32 {
        self.y1 - self.y0 + 1
    }
    fn cx(&self) -> f64 {
        (self.x0 + self.x1) as f64 * 0.5
    }
    fn cy(&self) -> f64 {
        (self.y0 + self.y1) as f64 * 0.5
    }
}

/// Estimates the dominant dark background color of a *The Clean One* screenshot.
pub fn estimate_dark_bg(rgb: &RgbImage) -> [u8; 3] {
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    // Stride-sample for speed on large mobile screenshots.
    let step = ((rgb.width().min(rgb.height())) / 120).max(2) as usize;
    for y in (0..rgb.height()).step_by(step) {
        for x in (0..rgb.width()).step_by(step) {
            let p = rgb.get_pixel(x, y).0;
            if luma(p) < 48.0 {
                rs.push(p[0]);
                gs.push(p[1]);
                bs.push(p[2]);
            }
        }
    }
    if rs.is_empty() {
        return [12, 14, 16];
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    [rs[mid], gs[mid], bs[mid]]
}

/// Returns true if the image looks like *Minesweeper - The Clean One*:
/// predominantly very dark background with many small bright monochrome digits.
pub fn looks_like_clean_one(rgb: &RgbImage) -> bool {
    let w = rgb.width();
    let h = rgb.height();
    let step = (w.min(h) / 100).max(2) as usize;
    let mut dark = 0usize;
    let mut bright_mono = 0usize;
    let mut total = 0usize;
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let p = rgb.get_pixel(x, y).0;
            let l = luma(p);
            total += 1;
            if l < 42.0 {
                dark += 1;
            } else if l > 150.0 && sat(p) < 35 {
                bright_mono += 1;
            }
        }
    }
    if total == 0 {
        return false;
    }
    let dark_frac = dark as f64 / total as f64;
    let bright_frac = bright_mono as f64 / total as f64;
    dark_frac > 0.35 && bright_frac > 0.002 && bright_frac < 0.08
}

/// Finds 8-connected components of bright monochrome pixels (candidate digits).
fn find_glyph_components(rgb: &RgbImage, bg_luma: f64) -> Vec<Component> {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let thresh = (bg_luma + 95.0).min(185.0);
    let mut mask = vec![false; w * h];
    let raw = rgb.as_raw();

    for i in 0..(w * h) {
        let p = [raw[i * 3], raw[i * 3 + 1], raw[i * 3 + 2]];
        if luma(p) >= thresh && sat(p) < 42 {
            mask[i] = true;
        }
    }

    let mut visited = vec![false; w * h];
    let mut stack = Vec::new();
    let mut comps = Vec::new();

    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if !mask[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            stack.push((x, y));
            let mut x0 = x;
            let mut x1 = x;
            let mut y0 = y;
            let mut y1 = y;
            let mut area = 0usize;

            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                x0 = x0.min(cx);
                x1 = x1.max(cx);
                y0 = y0.min(cy);
                y1 = y1.max(cy);

                let ny_lo = cy.saturating_sub(1);
                let ny_hi = (cy + 1).min(h - 1);
                let nx_lo = cx.saturating_sub(1);
                let nx_hi = (cx + 1).min(w - 1);
                for ny in ny_lo..=ny_hi {
                    for nx in nx_lo..=nx_hi {
                        let ni = ny * w + nx;
                        if mask[ni] && !visited[ni] {
                            visited[ni] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            let cw = x1 - x0 + 1;
            let ch = y1 - y0 + 1;
            if area >= 12 && (10..=90).contains(&ch) && (4..=70).contains(&cw) {
                let aspect = ch as f64 / cw as f64;
                if (1.05..=4.5).contains(&aspect) {
                    comps.push(Component {
                        x0: x0 as u32,
                        y0: y0 as u32,
                        x1: x1 as u32,
                        y1: y1 as u32,
                        area,
                    });
                }
            }
        }
    }

    comps
}

/// Filters components to the dominant digit height cluster.
fn filter_digit_components(comps: &[Component]) -> Vec<Component> {
    if comps.len() < 10 {
        return Vec::new();
    }
    let mut heights: Vec<u32> = comps.iter().map(|c| c.h()).collect();
    heights.sort_unstable();
    let med_h = heights[heights.len() / 2] as f64;

    comps
        .iter()
        .copied()
        .filter(|c| {
            let h = c.h() as f64;
            h >= med_h * 0.78 && h <= med_h * 1.22 && c.area >= (med_h * 1.8) as usize
        })
        .collect()
}

/// Finds the modal positive spacing between aligned centroids.
fn modal_spacing(diffs: &[f64], min_d: f64, max_d: f64) -> Option<f64> {
    let mut vals: Vec<f64> = diffs
        .iter()
        .copied()
        .filter(|&d| d >= min_d && d <= max_d)
        .collect();
    if vals.len() < 5 {
        return None;
    }
    vals.sort_by(f64::total_cmp);

    // Sliding window of width 3px to find the densest spacing peak (the true cell pitch,
    // which is smaller than 2*P, 3*P gaps).
    let mut best_count = 0usize;
    let mut best_center = vals[0];
    let mut j = 0usize;
    for i in 0..vals.len() {
        while j < vals.len() && vals[j] - vals[i] <= 3.0 {
            j += 1;
        }
        let cnt = j - i;
        // Prefer the smallest spacing that has strong support (>= 40% of the peak? Better:
        // keep the true peak count).
        if cnt > best_count {
            best_count = cnt;
            best_center = vals[i..j].iter().sum::<f64>() / cnt as f64;
        }
    }

    // Refine: average all diffs within +/- 2.5px of `best_center`.
    let near: Vec<f64> = vals
        .into_iter()
        .filter(|&v| (v - best_center).abs() <= 2.5)
        .collect();
    if near.is_empty() {
        None
    } else {
        Some(near.iter().sum::<f64>() / near.len() as f64)
    }
}

/// Computes the circular mean phase (in `[0, period)`) for a set of center coordinates.
fn circular_phase(coords: &[f64], period: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut sx = 0.0f64;
    let mut sy = 0.0f64;
    for &c in coords {
        let ang = tau * (c.rem_euclid(period)) / period;
        sx += ang.cos();
        sy += ang.sin();
    }
    let mut ang = sy.atan2(sx);
    if ang < 0.0 {
        ang += tau;
    }
    ang * period / tau
}

/// Refines `(center_0, step)` with ordinary least-squares regression against integer grid indices.
fn ols_lattice(coords: &[f64], approx_center: f64, approx_step: f64) -> (f64, f64) {
    let mut sum_k = 0.0f64;
    let mut sum_c = 0.0f64;
    let mut sum_kk = 0.0f64;
    let mut sum_kc = 0.0f64;
    let mut n = 0.0f64;

    for &c in coords {
        let k = ((c - approx_center) / approx_step).round();
        let residual = (c - (approx_center + k * approx_step)).abs();
        if residual <= approx_step * 0.22 {
            sum_k += k;
            sum_c += c;
            sum_kk += k * k;
            sum_kc += k * c;
            n += 1.0;
        }
    }

    let denom = n * sum_kk - sum_k * sum_k;
    if n < 6.0 || denom.abs() < 1e-6 {
        return (approx_center, approx_step);
    }
    let step = (n * sum_kc - sum_k * sum_c) / denom;
    let origin = (sum_c - step * sum_k) / n;
    (origin, step)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileKind {
    EmptyBg,
    HiddenColor,
    FlagGray,
    Other,
}

fn classify_pixel_vs_bg(p: [u8; 3], bg: [u8; 3]) -> TileKind {
    let d = ((p[0] as f64 - bg[0] as f64).powi(2)
        + (p[1] as f64 - bg[1] as f64).powi(2)
        + (p[2] as f64 - bg[2] as f64).powi(2))
    .sqrt();
    if d < 24.0 {
        return TileKind::EmptyBg;
    }
    let s = sat(p);
    let l = luma(p);
    // Grey/slate flagged tiles are low-to-moderate saturation (allowing slate-tinted themes
    // like `clean_4.jpeg`) and brighter than dark muted header bars (like [27, 58, 27], lum 45).
    if s < 32 && (58.0..=170.0).contains(&l) {
        return TileKind::FlagGray;
    }
    // Large colorful hidden regions (orange, cyan, green, etc.) are noticeably brighter and
    // more saturated than muted dark header bars (e.g. `clean_zoom_green.jpeg`'s [27, 58, 27]).
    if s >= 45 && l >= 60.0 {
        return TileKind::HiddenColor;
    }
    TileKind::Other
}

/// Checks if a cell slot `(x0, y0, w, h)` contains board content (digit, flag grey, or hidden blob).
fn slot_has_board_content(
    rgb: &RgbImage,
    x0: f64,
    y0: f64,
    cw: f64,
    ch: f64,
    bg: [u8; 3],
    digits: &[Component],
) -> bool {
    let cx = x0 + cw * 0.5;
    let cy = y0 + ch * 0.5;
    if digits
        .iter()
        .any(|d| (d.cx() - cx).abs() < cw * 0.4 && (d.cy() - cy).abs() < ch * 0.4)
    {
        return true;
    }

    let ix = (x0 + cw * 0.25).round().max(0.0) as u32;
    let iy = (y0 + ch * 0.25).round().max(0.0) as u32;
    let rx = (x0 + cw * 0.75).round().min(rgb.width() as f64) as u32;
    let ry = (y0 + ch * 0.75).round().min(rgb.height() as f64) as u32;
    if rx <= ix || ry <= iy {
        return false;
    }

    let mut non_bg = 0usize;
    let mut total = 0usize;
    for py in (iy..ry).step_by(2) {
        for px in (ix..rx).step_by(2) {
            let k = classify_pixel_vs_bg(rgb.get_pixel(px, py).0, bg);
            if matches!(k, TileKind::FlagGray | TileKind::HiddenColor) {
                non_bg += 1;
            }
            total += 1;
        }
    }
    total > 0 && non_bg as f64 / total as f64 >= 0.5
}

/// Locates the grid for *Minesweeper - The Clean One* by fitting a periodic lattice
/// to its monochrome digit centroids, then expanding outward across adjacent blobs/flags.
pub fn find_clean_one_grid(rgb: &RgbImage) -> Option<Grid> {
    let bg = estimate_dark_bg(rgb);
    let raw_comps = find_glyph_components(rgb, luma(bg));
    let digits = filter_digit_components(&raw_comps);
    if digits.len() < 15 {
        return None;
    }

    // Keep digits inside the main vertical cluster (ignore top status bar / header text).
    let med_h = {
        let mut hs: Vec<u32> = digits.iter().map(|d| d.h()).collect();
        hs.sort_unstable();
        hs[hs.len() / 2] as f64
    };

    // Collect horizontal & vertical neighbor distances.
    let mut dx_vals = Vec::new();
    let mut dy_vals = Vec::new();
    for i in 0..digits.len() {
        let a = digits[i];
        let mut best_dx = f64::INFINITY;
        let mut best_dy = f64::INFINITY;
        for (j, &b) in digits.iter().enumerate() {
            if i == j {
                continue;
            }
            let dx = b.cx() - a.cx();
            let dy = b.cy() - a.cy();
            if dy.abs() < med_h * 0.45 && dx > med_h * 1.1 && dx < best_dx {
                best_dx = dx;
            }
            if dx.abs() < med_h * 0.45 && dy > med_h * 1.1 && dy < best_dy {
                best_dy = dy;
            }
        }
        if best_dx.is_finite() {
            dx_vals.push(best_dx);
        }
        if best_dy.is_finite() {
            dy_vals.push(best_dy);
        }
    }

    let approx_w = modal_spacing(&dx_vals, med_h * 1.3, med_h * 4.0)?;
    let approx_h = modal_spacing(&dy_vals, med_h * 1.3, med_h * 4.0)?;
    if (approx_w / approx_h).max(approx_h / approx_w) > 1.2 {
        return None;
    }

    let xs: Vec<f64> = digits.iter().map(|d| d.cx()).collect();
    let ys: Vec<f64> = digits.iter().map(|d| d.cy()).collect();

    let cx0 = circular_phase(&xs, approx_w);
    let cy0 = circular_phase(&ys, approx_h);
    let (cx_fit, cw) = ols_lattice(&xs, cx0, approx_w);
    let (cy_fit, ch) = ols_lattice(&ys, cy0, approx_h);

    // Filter digits that truly lie on the fitted lattice (drops clock, palette, nav icons).
    let board_digits: Vec<Component> = digits
        .into_iter()
        .filter(|d| {
            let kx = ((d.cx() - cx_fit) / cw).round();
            let ky = ((d.cy() - cy_fit) / ch).round();
            let rx = (d.cx() - (cx_fit + kx * cw)).abs();
            let ry = (d.cy() - (cy_fit + ky * ch)).abs();
            rx <= cw * 0.25 && ry <= ch * 0.25
        })
        .collect();

    if board_digits.len() < 12 {
        return None;
    }

    // Re-fit lattice strictly on inlier board digits.
    let in_xs: Vec<f64> = board_digits.iter().map(|d| d.cx()).collect();
    let in_ys: Vec<f64> = board_digits.iter().map(|d| d.cy()).collect();
    let (cx_fit, cw) = ols_lattice(&in_xs, cx_fit, cw);
    let (cy_fit, ch) = ols_lattice(&in_ys, cy_fit, ch);

    // Convert cell centers to cell top-left edges.
    let origin_x = cx_fit - cw * 0.5;
    let origin_y = cy_fit - ch * 0.5;

    // Keep only the largest contiguous cluster of digit rows (gap <= 2 rows) so distant
    // timer text like "24M 35S" above the board is excluded.
    let mut row_indices: Vec<i32> = board_digits
        .iter()
        .map(|d| ((d.cy() - cy_fit) / ch).round() as i32)
        .collect();
    row_indices.sort_unstable();
    row_indices.dedup();
    let mut best_span = (row_indices[0], row_indices[0]);
    let mut span_start = row_indices[0];
    let mut prev_r = row_indices[0];
    for &r in &row_indices[1..] {
        if r - prev_r > 2 {
            span_start = r;
        }
        if r - span_start > best_span.1 - best_span.0 {
            best_span = (span_start, r);
        }
        prev_r = r;
    }
    let board_digits: Vec<Component> = board_digits
        .into_iter()
        .filter(|d| {
            let r = ((d.cy() - cy_fit) / ch).round() as i32;
            r >= best_span.0 && r <= best_span.1
        })
        .collect();

    let mut min_c = i32::MAX;
    let mut max_c = i32::MIN;
    let mut min_r = i32::MAX;
    let mut max_r = i32::MIN;
    for d in &board_digits {
        let c = ((d.cx() - cx_fit) / cw).round() as i32;
        let r = ((d.cy() - cy_fit) / ch).round() as i32;
        min_c = min_c.min(c);
        max_c = max_c.max(c);
        min_r = min_r.min(r);
        max_r = max_r.max(r);
    }

    // Expand outward along any adjacent row/col that contains board content (blobs/flags/digits).
    let w = rgb.width() as f64;
    let h = rgb.height() as f64;
    let has_col = |c: i32, r0: i32, r1: i32| -> bool {
        let x0 = origin_x + c as f64 * cw;
        if x0 < -cw * 0.2 || x0 + cw > w + cw * 0.2 {
            return false;
        }
        (r0..=r1).any(|r| {
            slot_has_board_content(rgb, x0, origin_y + r as f64 * ch, cw, ch, bg, &board_digits)
        })
    };
    let has_row = |r: i32, c0: i32, c1: i32| -> bool {
        let y0 = origin_y + r as f64 * ch;
        if y0 < -ch * 0.2 || y0 + ch > h + ch * 0.2 {
            return false;
        }
        (c0..=c1).any(|c| {
            slot_has_board_content(rgb, origin_x + c as f64 * cw, y0, cw, ch, bg, &board_digits)
        })
    };

    while has_col(min_c - 1, min_r, max_r) {
        min_c -= 1;
    }
    while has_col(max_c + 1, min_r, max_r) {
        max_c += 1;
    }
    while has_row(min_r - 1, min_c, max_c) {
        min_r -= 1;
    }
    while has_row(max_r + 1, min_c, max_c) {
        max_r += 1;
    }

    // Re-check left/right once more after vertical expansion (in case a wide blob sat at top/bottom).
    while has_col(min_c - 1, min_r, max_r) {
        min_c -= 1;
    }
    while has_col(max_c + 1, min_r, max_r) {
        max_c += 1;
    }

    let cols = (max_c - min_c + 1) as usize;
    let rows = (max_r - min_r + 1) as usize;
    if cols < 6 || rows < 6 {
        return None;
    }

    Some(Grid {
        x0: origin_x + min_c as f64 * cw,
        y0: origin_y + min_r as f64 * ch,
        cell_w: cw,
        cell_h: ch,
        cols,
        rows,
        line_contrast: 0.0,
    })
}

/// Resamples a digit bounding box into a normalized `8x12` binary grid (`[f32; 96]`).
fn sample_glyph_8x12(rgb: &RgbImage, comp: &Component, thresh: f64) -> [f32; 96] {
    const TW: usize = 8;
    const TH: usize = 12;
    let mut out = [0.0f32; TW * TH];
    let cw = comp.w() as f64;
    let ch = comp.h() as f64;

    for ty in 0..TH {
        let y0 = comp.y0 as f64 + (ty as f64 / TH as f64) * ch;
        let y1 = comp.y0 as f64 + ((ty + 1) as f64 / TH as f64) * ch;
        for tx in 0..TW {
            let x0 = comp.x0 as f64 + (tx as f64 / TW as f64) * cw;
            let x1 = comp.x0 as f64 + ((tx + 1) as f64 / TW as f64) * cw;
            let mut sum = 0.0f32;
            let mut cnt = 0.0f32;
            let py0 = y0.floor() as u32;
            let py1 = (y1.ceil() as u32).min(comp.y1 + 1);
            let px0 = x0.floor() as u32;
            let px1 = (x1.ceil() as u32).min(comp.x1 + 1);
            for py in py0..py1 {
                for px in px0..px1 {
                    let p = rgb.get_pixel(px, py).0;
                    if luma(p) >= thresh && sat(p) < 42 {
                        sum += 1.0;
                    }
                    cnt += 1.0;
                }
            }
            out[ty * TW + tx] = if cnt > 0.0 { sum / cnt } else { 0.0 };
        }
    }
    out
}

/// Renders an `8x12` template string (`'#'` = 1.0, `'.'` = 0.0) into `[f32; 96]`.
const fn parse_template(rows: [&str; 12]) -> [f32; 96] {
    let mut out = [0.0f32; 96];
    let mut r = 0;
    while r < 12 {
        let bytes = rows[r].as_bytes();
        let mut c = 0;
        while c < 8 {
            out[r * 8 + c] = if bytes[c] == b'#' { 1.0 } else { 0.0 };
            c += 1;
        }
        r += 1;
    }
    out
}

// Clean sans-serif digit prototypes for *Minesweeper - The Clean One*.
const TEMPLATES: [(u8, [f32; 96]); 8] = [
    (
        1,
        parse_template([
            "....####", ".#######", "#####.##", "#....###", ".....###", ".....###", ".....###",
            ".....###", ".....###", ".....###", ".....###", ".....###",
        ]),
    ),
    (
        2,
        parse_template([
            ".######.", "########", "##....##", "......##", ".....###", "....###.", "...###..",
            "..###...", ".###....", "###.....", "########", "########",
        ]),
    ),
    (
        3,
        parse_template([
            ".######.", "########", "##....##", "......##", ".....###", "..#####.", "..#####.",
            "......##", "......##", "##....##", "########", ".######.",
        ]),
    ),
    (
        4,
        parse_template([
            ".....##.", "....###.", "...####.", "..#####.", ".###.##.", "###..##.", "##...##.",
            "########", "########", ".....##.", ".....##.", ".....##.",
        ]),
    ),
    (
        5,
        parse_template([
            "#######.", "#######.", "##......", "##......", "######..", "#######.", ".....###",
            "......##", "......##", "##...###", "#######.", ".#####..",
        ]),
    ),
    (
        6,
        parse_template([
            "..#####.", ".######.", "###.....", "##......", "##.###..", "#######.", "###..###",
            "##....##", "##....##", "###..###", ".######.", "..####..",
        ]),
    ),
    (
        7,
        parse_template([
            "########", "########", "......##", ".....##.", ".....##.", "....##..", "....##..",
            "...##...", "...##...", "..##....", "..##....", "..##....",
        ]),
    ),
    (
        8,
        parse_template([
            ".######.", "########", "##....##", "##....##", ".######.", ".######.", "##....##",
            "##....##", "##....##", "##....##", "########", ".######.",
        ]),
    ),
];

fn classify_glyph(rgb: &RgbImage, comp: &Component, thresh: f64) -> Cell {
    let aspect = comp.h() as f64 / comp.w() as f64;
    if aspect >= 2.2 {
        return Cell::Number(1);
    }

    let sample = sample_glyph_8x12(rgb, comp, thresh);
    let mut best_digit = 0u8;
    let mut best_score = f32::NEG_INFINITY;

    let s_mean: f32 = sample.iter().sum::<f32>() / 96.0;
    let s_norm: f32 = sample
        .iter()
        .map(|&v| (v - s_mean) * (v - s_mean))
        .sum::<f32>()
        .sqrt();
    if s_norm < 1e-4 {
        return Cell::Unknown;
    }

    for &(digit, ref tmpl) in &TEMPLATES {
        let t_mean: f32 = tmpl.iter().sum::<f32>() / 96.0;
        let mut dot = 0.0f32;
        let mut t_norm_sq = 0.0f32;
        for i in 0..96 {
            let ds = sample[i] - s_mean;
            let dt = tmpl[i] - t_mean;
            dot += ds * dt;
            t_norm_sq += dt * dt;
        }
        let ncc = dot / (s_norm * t_norm_sq.sqrt().max(1e-4));
        if ncc > best_score {
            best_score = ncc;
            best_digit = digit;
        }
    }

    if best_score < 0.35 || !(1..=8).contains(&best_digit) {
        return Cell::Unknown;
    }

    // Disambiguate `3` vs `5` using the upper-left vs upper-right vertical stroke.
    // A `5` has a strong stroke on the upper-left; a `3` is open on the upper-left
    // and has its stroke on the upper-right.
    if best_digit == 3 || best_digit == 5 {
        let mut ul = 0.0f32;
        let mut ur = 0.0f32;
        for r in 2..5 {
            for c in 0..2 {
                ul += sample[r * 8 + c];
            }
            for c in 6..8 {
                ur += sample[r * 8 + c];
            }
        }
        return if ul > ur + 0.3 {
            Cell::Number(5)
        } else {
            Cell::Number(3)
        };
    }

    Cell::Number(best_digit)
}

/// Classifies all cells of a *Minesweeper - The Clean One* board.
///
/// Per project convention:
/// - Large colorful regions (orange, cyan, green, etc.) -> `Cell::Hidden` (`#`)
/// - Neutral grey/slate regions (with or without flag icons) -> `Cell::Flagged` (`F`)
/// - Near-black background with no glyph -> `Cell::Empty` (`.`)
/// - Near-black background with monochrome digit -> `Cell::Number(1..=8)`
pub fn classify_clean_one_board(rgb: &RgbImage, grid: &Grid) -> Result<Board, MineScribeError> {
    let bg = estimate_dark_bg(rgb);
    let thresh = (luma(bg) + 95.0).min(185.0);
    let all_comps = find_glyph_components(rgb, luma(bg));
    let digits = filter_digit_components(&all_comps);

    let mut cells = Vec::with_capacity(grid.rows * grid.cols);
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let cx = grid.col_x(col) + grid.cell_w * 0.5;
            let cy = grid.row_y(row) + grid.cell_h * 0.5;

            // Check if a clean digit glyph sits at this cell's center.
            if let Some(comp) = digits.iter().find(|d| {
                (d.cx() - cx).abs() < grid.cell_w * 0.35 && (d.cy() - cy).abs() < grid.cell_h * 0.35
            }) {
                cells.push(classify_glyph(rgb, comp, thresh));
                continue;
            }

            let (x, y, w, h) = grid.cell_rect(row, col, 0.22);
            if w == 0 || h == 0 {
                cells.push(Cell::Unknown);
                continue;
            }
            let mut empty_n = 0usize;
            let mut hidden_n = 0usize;
            let mut flag_n = 0usize;
            let mut other_n = 0usize;
            for py in y..y + h {
                for px in x..x + w {
                    match classify_pixel_vs_bg(rgb.get_pixel(px, py).0, bg) {
                        TileKind::EmptyBg => empty_n += 1,
                        TileKind::HiddenColor => hidden_n += 1,
                        TileKind::FlagGray => flag_n += 1,
                        TileKind::Other => other_n += 1,
                    }
                }
            }
            let total = (empty_n + hidden_n + flag_n + other_n) as f64;
            if total == 0.0 {
                cells.push(Cell::Unknown);
            } else if hidden_n as f64 / total >= 0.45 {
                cells.push(Cell::Hidden);
            } else if flag_n as f64 / total >= 0.35 {
                cells.push(Cell::Flagged);
            } else if empty_n as f64 / total >= 0.70 {
                cells.push(Cell::Empty);
            } else {
                // Likely an overlapping UI button (e.g., floating controls in `clean_1.jpeg`).
                cells.push(Cell::Unknown);
            }
        }
    }

    // Trim leading/trailing rows that contain no digits or hidden tiles and only sparse
    // grey fragments (e.g., Android navigation bar buttons below the board in `clean_1.jpeg`).
    let mut row_start = 0usize;
    let mut row_end = grid.rows;
    let is_sparse_chrome_row = |row: usize| -> bool {
        let mut flags = 0usize;
        let mut hidden = 0usize;
        let mut unknowns = 0usize;
        for col in 0..grid.cols {
            match cells[row * grid.cols + col] {
                Cell::Number(_) => return false,
                Cell::Hidden => hidden += 1,
                Cell::Flagged => flags += 1,
                Cell::Unknown => unknowns += 1,
                Cell::Empty | Cell::Mine => {}
            }
        }
        (hidden == 0 && flags <= 3) || (hidden <= 1 && flags == 0 && unknowns >= 2)
    };
    while row_start < row_end && is_sparse_chrome_row(row_start) {
        row_start += 1;
    }
    while row_end > row_start && is_sparse_chrome_row(row_end - 1) {
        row_end -= 1;
    }

    let trimmed_rows = row_end.saturating_sub(row_start);
    let trimmed_cells = cells[row_start * grid.cols..row_end * grid.cols].to_vec();
    Board::new(grid.cols, trimmed_rows, trimmed_cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn circular_phase_handles_wraparound() {
        let period = 50.0;
        let coords = [49.0, 99.0, 151.0, 200.0, 250.0];
        let phase = circular_phase(&coords, period);
        // Should sit near 0 / 50 rather than averaging linearly to ~25.
        assert!(phase < 2.0 || phase > 48.0, "unexpected phase: {phase}");
    }

    #[test]
    fn ols_lattice_recovers_origin_and_step() {
        let coords: Vec<f64> = (0..10).map(|i| 12.5 + i as f64 * 48.2).collect();
        let (origin, step) = ols_lattice(&coords, 13.0, 48.0);
        assert!((origin - 12.5).abs() < 1e-3);
        assert!((step - 48.2).abs() < 1e-3);
    }

    #[test]
    fn classify_pixel_vs_bg_separates_empty_flag_and_hidden() {
        let bg = [12, 16, 14];
        assert_eq!(classify_pixel_vs_bg([14, 18, 15], bg), TileKind::EmptyBg);
        // Grey/slate flagged tile (with or without icon).
        assert_eq!(classify_pixel_vs_bg([82, 86, 84], bg), TileKind::FlagGray);
        // Colorful hidden regions (orange, cyan, green).
        assert_eq!(
            classify_pixel_vs_bg([210, 128, 52], bg),
            TileKind::HiddenColor
        );
        assert_eq!(
            classify_pixel_vs_bg([74, 174, 214], bg),
            TileKind::HiddenColor
        );
        assert_eq!(
            classify_pixel_vs_bg([56, 168, 66], bg),
            TileKind::HiddenColor
        );
    }

    #[test]
    fn classify_glyph_disambiguates_3_and_5() {
        let render = |digit_idx: usize| -> (RgbImage, Component) {
            let (_, tmpl) = TEMPLATES[digit_idx];
            let scale = 3u32;
            let w = 8 * scale;
            let h = 12 * scale;
            let img = RgbImage::from_fn(w, h, |x, y| {
                let tx = (x / scale) as usize;
                let ty = (y / scale) as usize;
                if tmpl[ty * 8 + tx] > 0.5 {
                    Rgb([240, 240, 240])
                } else {
                    Rgb([12, 12, 12])
                }
            });
            let comp = Component {
                x0: 0,
                y0: 0,
                x1: w - 1,
                y1: h - 1,
                area: (w * h) as usize,
            };
            (img, comp)
        };

        let (img3, comp3) = render(2);
        let (img5, comp5) = render(4);
        assert_eq!(classify_glyph(&img3, &comp3, 100.0), Cell::Number(3));
        assert_eq!(classify_glyph(&img5, &comp5, 100.0), Cell::Number(5));
    }

    #[test]
    fn returns_none_for_solid_and_tiny_images() {
        let solid = RgbImage::from_pixel(200, 200, Rgb([12, 12, 12]));
        assert!(!looks_like_clean_one(&solid));
        assert!(find_clean_one_grid(&solid).is_none());

        let tiny = RgbImage::from_pixel(10, 10, Rgb([12, 12, 12]));
        assert!(find_clean_one_grid(&tiny).is_none());
    }
}
