use image::RgbImage;

/// Detected axis-aligned square grid of Minesweeper cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// X coordinate of the left edge of column 0.
    pub x0: f64,
    /// Y coordinate of the top edge of row 0.
    pub y0: f64,
    /// Width of one cell in pixels (sub-pixel).
    pub cell_w: f64,
    /// Height of one cell in pixels (sub-pixel).
    pub cell_h: f64,
    /// Number of columns.
    pub cols: usize,
    /// Number of rows.
    pub rows: usize,
    /// Ratio of grid-line edge energy to mid-cell edge energy (higher = stronger grid).
    pub line_contrast: f64,
}

impl Grid {
    pub fn col_x(&self, col: usize) -> f64 {
        self.x0 + col as f64 * self.cell_w
    }

    pub fn row_y(&self, row: usize) -> f64 {
        self.y0 + row as f64 * self.cell_h
    }

    /// Returns `(x, y, width, height)` for the interior of cell `(row, col)`,
    /// trimmed inward by `margin_frac` of the cell size on each side.
    pub fn cell_rect(&self, row: usize, col: usize, margin_frac: f64) -> (u32, u32, u32, u32) {
        let left = self.col_x(col) + self.cell_w * margin_frac;
        let top = self.row_y(row) + self.cell_h * margin_frac;
        let right = self.col_x(col + 1) - self.cell_w * margin_frac;
        let bottom = self.row_y(row + 1) - self.cell_h * margin_frac;
        let x = left.round().max(0.0) as u32;
        let y = top.round().max(0.0) as u32;
        let r = right.round().max(x as f64) as u32;
        let b = bottom.round().max(y as f64) as u32;
        (x, y, r.saturating_sub(x), b.saturating_sub(y))
    }
}

/// Computes clamped RGB Manhattan gradient energy projected onto columns (vertical edges)
/// and rows (horizontal edges), restricted to the rectangle `[x_min..x_max, y_min..y_max]`.
fn edge_profiles(
    rgb: &RgbImage,
    x_min: u32,
    x_max: u32,
    y_min: u32,
    y_max: u32,
) -> (Vec<f64>, Vec<f64>) {
    let w = rgb.width() as usize;
    let h = rgb.height() as usize;
    let mut col_energy = vec![0.0f64; w];
    let mut row_energy = vec![0.0f64; h];
    let x0 = x_min.max(1).min(rgb.width());
    let x1 = x_max.min(rgb.width());
    let y0 = y_min.max(1).min(rgb.height());
    let y1 = y_max.min(rgb.height());

    let raw = rgb.as_raw();
    let row_stride = w * 3;
    // Clamp per-pixel color jump so subtle checkerboard steps vote nearly as strongly
    // as harsh black/white UI borders.
    const CLAMP: i32 = 40;

    for (y, row_e) in row_energy
        .iter_mut()
        .enumerate()
        .take(y1 as usize)
        .skip(y0 as usize)
    {
        let row_off = y * row_stride;
        let prev_row_off = (y - 1) * row_stride;
        for (x, col_e) in col_energy
            .iter_mut()
            .enumerate()
            .take(x1 as usize)
            .skip(x0 as usize)
        {
            let idx = row_off + x * 3;
            let left_idx = idx - 3;
            let up_idx = prev_row_off + x * 3;

            let dx = (raw[idx] as i32 - raw[left_idx] as i32).abs()
                + (raw[idx + 1] as i32 - raw[left_idx + 1] as i32).abs()
                + (raw[idx + 2] as i32 - raw[left_idx + 2] as i32).abs();
            let dy = (raw[idx] as i32 - raw[up_idx] as i32).abs()
                + (raw[idx + 1] as i32 - raw[up_idx + 1] as i32).abs()
                + (raw[idx + 2] as i32 - raw[up_idx + 2] as i32).abs();

            *col_e += dx.min(CLAMP) as f64;
            *row_e += dy.min(CLAMP) as f64;
        }
    }

    (col_energy, row_energy)
}

/// Computes normalized autocorrelation of `profile` over candidate lags `min_p..=max_p`.
fn autocorrelation(profile: &[f64], min_p: usize, max_p: usize) -> Vec<f64> {
    let n = profile.len();
    let mut ac = vec![0.0f64; max_p + 1];
    if n <= min_p {
        return ac;
    }

    // Subtract mean so constant baselines don't inflate autocorrelation.
    let mean = profile.iter().sum::<f64>() / n as f64;
    let centered: Vec<f64> = profile.iter().map(|&v| (v - mean).max(0.0)).collect();

    for p in min_p..=max_p.min(n - 1) {
        let count = n - p;
        let mut sum = 0.0f64;
        for i in 0..count {
            sum += centered[i] * centered[i + p];
        }
        ac[p] = sum / count as f64;
    }
    ac
}

/// Picks candidate cell periods where both X and Y autocorrelations peak strongly,
/// preferring the fundamental period over harmonics (`2*p`, `3*p`, ...).
fn find_candidate_periods(col_energy: &[f64], row_energy: &[f64]) -> Vec<usize> {
    let min_dim = col_energy.len().min(row_energy.len());
    let min_p = 14usize;
    let max_p = (min_dim / 5).clamp(min_p + 1, 180);

    let ac_x = autocorrelation(col_energy, min_p, max_p);
    let ac_y = autocorrelation(row_energy, min_p, max_p);

    let mut joint = vec![0.0f64; max_p + 1];
    let mut max_joint = 0.0f64;
    for p in min_p..=max_p {
        // Allow slight aspect-ratio variation (+/- 2px) when combining X and Y.
        let lo = p.saturating_sub(2).max(min_p);
        let hi = (p + 2).min(max_p);
        let best_y = (lo..=hi).map(|q| ac_y[q]).fold(0.0f64, f64::max);
        joint[p] = (ac_x[p] * best_y).sqrt();
        if joint[p] > max_joint {
            max_joint = joint[p];
        }
    }

    if max_joint <= 0.0 {
        return Vec::new();
    }

    let mut peaks: Vec<(usize, f64)> = Vec::new();
    for p in (min_p + 1)..max_p {
        if joint[p] >= joint[p - 1] && joint[p] >= joint[p + 1] && joint[p] > max_joint * 0.25 {
            peaks.push((p, joint[p]));
        }
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));

    // Prefer the fundamental period over sub-harmonic divisors (e.g., P/3 or P/4).
    // Only test divisors if their autocorrelation peak is genuinely comparable to the main peak.
    let mut candidates: Vec<usize> = Vec::new();
    for &(p, p_val) in peaks.iter().take(6) {
        if !candidates.iter().any(|&c| c.abs_diff(p) <= 2) {
            candidates.push(p);
        }
        for div in 2..=3 {
            let cand = (p as f64 / div as f64).round() as usize;
            if cand >= min_p
                && cand <= max_p
                && joint[cand] > p_val * 0.55
                && !candidates.iter().any(|&c| c.abs_diff(cand) <= 2)
            {
                candidates.push(cand);
            }
        }
    }
    candidates.sort_unstable();
    candidates
}

fn max_near(profile: &[f64], center: f64, radius: isize) -> (usize, f64) {
    if profile.is_empty() {
        return (0, 0.0);
    }
    let c = center.round() as isize;
    let max_idx = (profile.len() - 1) as isize;
    let lo = (c - radius).clamp(0, max_idx) as usize;
    let hi = (c + radius).clamp(lo as isize, max_idx) as usize;
    let mut best_i = lo;
    let mut best_v = -1.0f64;
    for (i, &v) in profile[lo..=hi].iter().enumerate() {
        if v > best_v {
            best_v = v;
            best_i = lo + i;
        }
    }
    (best_i, best_v)
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 0 {
        (values[mid - 1] + values[mid]) * 0.5
    } else {
        values[mid]
    }
}

/// Fits `(origin, step, count)` for a 1D edge profile given an approximate period `period`.
/// Returns `(origin, step, num_cells, line_to_mid_contrast)`.
fn fit_axis(profile: &[f64], period: f64) -> Option<(f64, f64, usize, f64)> {
    let n = profile.len();
    if n < 20 || period < 10.0 {
        return None;
    }

    // 1. Coarse phase search with integer-step comb.
    let p_int = period.round() as usize;
    let mut best_phase = 0usize;
    let mut best_score = -1.0f64;
    for phase in 0..p_int {
        let mut score = 0.0f64;
        let mut x = phase as f64;
        while x < n as f64 {
            let (_, v) = max_near(profile, x, 2);
            score += v;
            x += period;
        }
        if score > best_score {
            best_score = score;
            best_phase = phase;
        }
    }

    // 2. Collect per-line peaks along the comb.
    let mut line_pos = Vec::new();
    let mut line_val = Vec::new();
    let mut k = 0usize;
    loop {
        let expected = best_phase as f64 + k as f64 * period;
        if expected >= n as f64 {
            break;
        }
        let (pos, val) = max_near(profile, expected, (period * 0.14).round().max(2.0) as isize);
        line_pos.push(pos as f64);
        line_val.push(val);
        k += 1;
    }

    if line_val.len() < 7 {
        return None;
    }

    // Threshold relative to upper quartile of comb peaks so short letterboxed boards
    // and UI-heavy screenshots still separate grid lines from empty background.
    let mut sorted_vals = line_val.clone();
    sorted_vals.sort_by(f64::total_cmp);
    let ref_val = sorted_vals[(sorted_vals.len() * 3) / 4].max(1e-6);
    let threshold = ref_val * 0.35;

    // 3. Find the longest contiguous run of strong grid lines (allowing 1 weak gap? No,
    //    real classic/Google grids have continuous lines; allow 0 gaps first).
    let mut best_run = (0usize, 0usize); // [start, end)
    let mut cur_start = 0usize;
    let mut in_run = false;
    for (i, &v) in line_val.iter().enumerate() {
        if v >= threshold {
            if !in_run {
                cur_start = i;
                in_run = true;
            }
            if i + 1 - cur_start > best_run.1 - best_run.0 {
                best_run = (cur_start, i + 1);
            }
        } else {
            in_run = false;
        }
    }

    let run_len = best_run.1 - best_run.0;
    if run_len < 7 {
        return None;
    }

    // 4. Ordinary least-squares regression over the run for sub-pixel origin & step.
    let mut sum_i = 0.0f64;
    let mut sum_p = 0.0f64;
    let mut sum_ii = 0.0f64;
    let mut sum_ip = 0.0f64;
    for (j, &pos) in line_pos[best_run.0..best_run.1].iter().enumerate() {
        let i = j as f64;
        sum_i += i;
        sum_p += pos;
        sum_ii += i * i;
        sum_ip += i * pos;
    }
    let m = run_len as f64;
    let denom = m * sum_ii - sum_i * sum_i;
    if denom.abs() < 1e-6 {
        return None;
    }
    let step = (m * sum_ip - sum_i * sum_p) / denom;
    let origin = (sum_p - step * sum_i) / m;
    if (step - period).abs() > period * 0.2 {
        return None;
    }

    // 5. Re-snap strictly along the fitted line, and extend outward at both ends
    //    if adjacent boundaries meet the threshold.
    let mut start_k = 0isize;
    let mut end_k = (run_len - 1) as isize;
    let radius = (step * 0.14).round().max(2.0) as isize;
    while origin + (start_k - 1) as f64 * step >= 0.0 {
        let (_, v) = max_near(profile, origin + (start_k - 1) as f64 * step, radius);
        if v >= threshold {
            start_k -= 1;
        } else {
            break;
        }
    }
    while origin + (end_k + 1) as f64 * step < n as f64 + radius as f64 {
        let (_, v) = max_near(profile, origin + (end_k + 1) as f64 * step, radius);
        if v >= threshold {
            end_k += 1;
        } else {
            break;
        }
    }

    // Final regression with extended range.
    let mut f_sum_i = 0.0f64;
    let mut f_sum_p = 0.0f64;
    let mut f_sum_ii = 0.0f64;
    let mut f_sum_ip = 0.0f64;

    let count = (end_k - start_k + 1) as usize;
    for j in 0..count {
        let expected = origin + (start_k + j as isize) as f64 * step;
        let (pos, _) = max_near(profile, expected, radius);
        let i = j as f64;
        f_sum_i += i;
        f_sum_p += pos as f64;
        f_sum_ii += i * i;
        f_sum_ip += i * pos as f64;
    }

    let f_denom = count as f64 * f_sum_ii - f_sum_i * f_sum_i;
    if f_denom.abs() < 1e-6 {
        return None;
    }
    let final_step = (count as f64 * f_sum_ip - f_sum_i * f_sum_p) / f_denom;
    let final_origin = (f_sum_p - final_step * f_sum_i) / count as f64;

    // Measure contrast tightly around the fitted straight lines using the 25th percentile
    // of line energies so neither a drifted wrong period (misses lines) nor a sub-harmonic
    // (hits weak digit edges on odd steps) can match a true periodic grid.
    let measure_radius = (final_step * 0.05).round().clamp(1.0, 3.0) as isize;
    let mut line_energies = Vec::with_capacity(count);
    let mut mid_energies = Vec::with_capacity(count.saturating_sub(1) * 3);
    for j in 0..count {
        let fitted = final_origin + j as f64 * final_step;
        let (_, val) = max_near(profile, fitted, measure_radius);
        line_energies.push(val);

        if j + 1 < count {
            for frac in [0.25, 0.50, 0.75] {
                let sample = fitted + final_step * frac;
                let si = sample.round().clamp(0.0, (n - 1) as f64) as usize;
                mid_energies.push(profile[si]);
            }
        }
    }

    line_energies.sort_by(f64::total_cmp);
    let p25_line = line_energies[line_energies.len() / 4];
    let med_mid = median(&mut mid_energies).max(1.0);
    let contrast = p25_line / med_mid;

    Some((final_origin, final_step, count - 1, contrast))
}

/// Re-fits a previously detected [`Grid`]'s origin and cell spacing strictly inside the
/// trimmed sub-rectangle `[x_min..x_max, y_min..y_max]` so outer header/frame borders
/// cannot skew the OLS regression slope.
pub(crate) fn refit_grid_in_bounds(
    rgb: &RgbImage,
    grid: &Grid,
    x_min: u32,
    x_max: u32,
    y_min: u32,
    y_max: u32,
) -> Option<Grid> {
    let w = rgb.width();
    let h = rgb.height();
    let rx0 = x_min.min(w);
    let rx1 = x_max.min(w);
    let ry0 = y_min.min(h);
    let ry1 = y_max.min(h);
    if rx1 <= rx0 + 20 || ry1 <= ry0 + 20 {
        return None;
    }

    let (col_e, row_e) = edge_profiles(rgb, rx0, rx1, ry0, ry1);
    let approx = (grid.cell_w + grid.cell_h) * 0.5;
    let (x0, cw, cols, cx) = fit_axis(&col_e[rx0 as usize..rx1 as usize], approx)?;
    let (y0, ch, rows, cy) = fit_axis(&row_e[ry0 as usize..ry1 as usize], approx)?;

    let aspect = (cw / ch).max(ch / cw);
    if aspect > 1.15 || cols < 6 || rows < 6 {
        return None;
    }

    Some(Grid {
        x0: x0 + rx0 as f64,
        y0: y0 + ry0 as f64,
        cell_w: cw,
        cell_h: ch,
        cols,
        rows,
        line_contrast: cx.min(cy),
    })
}

/// Attempts to locate an axis-aligned Minesweeper grid using periodic edge energy.
///
/// Works for classic beveled boards (light and dark), `minesweeper.online`,
/// `asciibits.github.io/minesweeper/`, and Google Minesweeper's checkerboard grid.
pub fn find_grid_by_edges(rgb: &RgbImage) -> Option<Grid> {
    let w = rgb.width();
    let h = rgb.height();
    let (col_energy, row_energy) = edge_profiles(rgb, 0, w, 0, h);
    let candidates = find_candidate_periods(&col_energy, &row_energy);

    let mut best: Option<(f64, Grid)> = None;

    for cand in candidates {
        let Some((x0, cell_w, cols, cx)) = fit_axis(&col_energy, cand as f64) else {
            continue;
        };
        let Some((y0, cell_h, rows, cy)) = fit_axis(&row_energy, cand as f64) else {
            continue;
        };

        // Cross-axis refinement pass: recompute energy strictly inside the detected
        // board band to eliminate header chrome, cookie banners, and letterboxing.
        let rx0 = x0.max(0.0) as u32;
        let rx1 = (x0 + cols as f64 * cell_w).round().min(w as f64) as u32;
        let ry0 = y0.max(0.0) as u32;
        let ry1 = (y0 + rows as f64 * cell_h).round().min(h as f64) as u32;

        let (ref_col, _) = edge_profiles(rgb, 0, w, ry0, ry1);
        let (_, ref_row) = edge_profiles(rgb, rx0, rx1, 0, h);

        let (x0, cell_w, cols, cx) = fit_axis(&ref_col, cell_w).unwrap_or((x0, cell_w, cols, cx));
        let (y0, cell_h, rows, cy) = fit_axis(&ref_row, cell_h).unwrap_or((y0, cell_h, rows, cy));

        // Minesweeper cells should be square (allow modest aspect tolerance for scaling).
        let aspect = (cell_w / cell_h).max(cell_h / cell_w);
        if aspect > 1.15 || cols < 6 || rows < 6 {
            continue;
        }

        let contrast = cx.min(cy);
        // Reject weak/incidental periodicity (e.g., The Clean One's blob-heavy boards).
        if contrast < 1.35 {
            continue;
        }

        // Favor grids that cover large pixel area with strong line-to-mid contrast
        // (using area instead of cell count prevents P/2 or P/3 sub-harmonics from winning).
        let area = (cols as f64 * cell_w) * (rows as f64 * cell_h);
        let score = area * contrast.min(10.0);
        let grid = Grid {
            x0,
            y0,
            cell_w,
            cell_h,
            cols,
            rows,
            line_contrast: contrast,
        };

        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, grid));
        }
    }

    let mut best_grid = best.map(|(_, g)| g)?;

    // Harmonic subdivision check: if the winning grid locked onto a multiple (e.g., 2*P or 3*P)
    // of the real cell size, the interior dividing lines will also show strong edge energy.
    loop {
        let rx0 = best_grid.x0.max(0.0) as u32;
        let rx1 = (best_grid.x0 + best_grid.cols as f64 * best_grid.cell_w)
            .round()
            .min(w as f64) as u32;
        let ry0 = best_grid.y0.max(0.0) as u32;
        let ry1 = (best_grid.y0 + best_grid.rows as f64 * best_grid.cell_h)
            .round()
            .min(h as f64) as u32;
        let (ref_col, _) = edge_profiles(rgb, 0, w, ry0, ry1);
        let (_, ref_row) = edge_profiles(rgb, rx0, rx1, 0, h);

        let mut subdivided = false;
        for div in [2usize, 3, 4] {
            if best_grid.cell_w / (div as f64) < 14.0 || best_grid.cell_h / (div as f64) < 14.0 {
                continue;
            }
            let x_ratio = subdivision_ratio(
                &ref_col,
                best_grid.x0,
                best_grid.cell_w,
                best_grid.cols,
                div,
            );
            let y_ratio = subdivision_ratio(
                &ref_row,
                best_grid.y0,
                best_grid.cell_h,
                best_grid.rows,
                div,
            );
            let x_ok = x_ratio >= 0.65;
            let y_ok = y_ratio >= 0.65;
            if x_ok && y_ok {
                let sub_w = best_grid.cell_w / div as f64;
                let sub_h = best_grid.cell_h / div as f64;
                if let (Some((nx0, nw, ncols, cx)), Some((ny0, nh, nrows, cy))) =
                    (fit_axis(&ref_col, sub_w), fit_axis(&ref_row, sub_h))
                {
                    let aspect = (nw / nh).max(nh / nw);
                    let new_contrast = cx.min(cy);
                    let old_area = (best_grid.cols as f64 * best_grid.cell_w)
                        * (best_grid.rows as f64 * best_grid.cell_h);
                    let new_area = (ncols as f64 * nw) * (nrows as f64 * nh);
                    // Real harmonic subdivisions preserve the full board area; reject fake
                    // subdivisions driven by digit strokes inside a small interior patch.
                    // When both axes strongly confirm the interior lines (`>= 0.75`), allow
                    // lower p25 line-to-mid contrast caused by dense digits inside small cells.
                    let strong_both = x_ratio >= 0.75 && y_ratio >= 0.75;
                    let contrast_ok = new_contrast >= if strong_both { 1.1 } else { 1.5 };
                    let area_ok = new_area >= old_area * if strong_both { 0.55 } else { 0.75 };
                    if aspect <= 1.15 && ncols >= 6 && nrows >= 6 && contrast_ok && area_ok {
                        best_grid = Grid {
                            x0: nx0,
                            y0: ny0,
                            cell_w: nw,
                            cell_h: nh,
                            cols: ncols,
                            rows: nrows,
                            line_contrast: new_contrast,
                        };
                        subdivided = true;
                        break;
                    }
                }
            }
        }
        if !subdivided {
            break;
        }
    }

    Some(best_grid)
}

/// Measures the ratio of median edge energy at interior `1/div` subdivision lines
/// relative to median edge energy at the main grid lines.
fn subdivision_ratio(profile: &[f64], origin: f64, step: f64, count: usize, div: usize) -> f64 {
    let radius = (step / div as f64 * 0.16).round().max(2.0) as isize;
    let mut main_vals = Vec::with_capacity(count + 1);
    let mut sub_vals = Vec::with_capacity(count * (div - 1));

    for k in 0..=count {
        let pos = origin + k as f64 * step;
        let (_, v) = max_near(profile, pos, radius);
        main_vals.push(v);
        if k < count {
            for j in 1..div {
                let sub_pos = pos + (j as f64 / div as f64) * step;
                let (_, sv) = max_near(profile, sub_pos, radius);
                sub_vals.push(sv);
            }
        }
    }

    sub_vals.sort_by(f64::total_cmp);
    let med_main = median(&mut main_vals).max(1e-6);
    let p25_sub = sub_vals[sub_vals.len() / 4];
    p25_sub / med_main
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn cell_rect_applies_margin_and_clamps() {
        let grid = Grid {
            x0: -2.0,
            y0: 10.0,
            cell_w: 20.0,
            cell_h: 20.0,
            cols: 8,
            rows: 8,
            line_contrast: 5.0,
        };
        assert_eq!(grid.cell_rect(0, 0, 0.0), (0, 10, 18, 20));
        assert_eq!(grid.cell_rect(1, 2, 0.1), (40, 32, 16, 16));
    }

    #[test]
    fn finds_synthetic_checkerboard_grid() {
        let cell = 24u32;
        let cols = 10u32;
        let rows = 8u32;
        let pad = 20u32;
        let img = RgbImage::from_fn(cols * cell + pad * 2, rows * cell + pad * 2, |x, y| {
            if x < pad || x >= pad + cols * cell || y < pad || y >= pad + rows * cell {
                return Rgb([40, 80, 30]);
            }
            let c = (x - pad) / cell;
            let r = (y - pad) / cell;
            if (r + c) % 2 == 0 {
                Rgb([170, 215, 81])
            } else {
                Rgb([148, 195, 65])
            }
        });

        let grid = find_grid_by_edges(&img).expect("detect checkerboard grid");
        assert_eq!((grid.cols, grid.rows), (cols as usize, rows as usize));
        assert!((grid.cell_w - cell as f64).abs() < 0.5);
        assert!((grid.cell_h - cell as f64).abs() < 0.5);
        assert!((grid.x0 - pad as f64).abs() < 1.5);
        assert!((grid.y0 - pad as f64).abs() < 1.5);
    }

    #[test]
    fn finds_fundamental_period_on_synthetic_beveled_grid() {
        let cell = 20u32;
        let cols = 12u32;
        let rows = 10u32;
        let pad = 16u32;
        let img = RgbImage::from_fn(cols * cell + pad * 2, rows * cell + pad * 2, |x, y| {
            if x < pad || x >= pad + cols * cell || y < pad || y >= pad + rows * cell {
                return Rgb([100, 100, 100]);
            }
            let lx = (x - pad) % cell;
            let ly = (y - pad) % cell;
            if lx == 0 || ly == 0 {
                Rgb([60, 60, 60])
            } else if lx == 1 || ly == 1 {
                Rgb([245, 245, 245])
            } else if lx == cell - 1 || ly == cell - 1 {
                Rgb([110, 110, 110])
            } else {
                Rgb([192, 192, 192])
            }
        });

        let grid = find_grid_by_edges(&img).expect("detect beveled grid");
        assert_eq!((grid.cols, grid.rows), (cols as usize, rows as usize));
        assert!((grid.cell_w - cell as f64).abs() < 0.5);
        assert!((grid.cell_h - cell as f64).abs() < 0.5);
    }

    #[test]
    fn returns_none_for_solid_and_tiny_images() {
        let solid = RgbImage::from_pixel(200, 200, Rgb([128, 128, 128]));
        assert!(find_grid_by_edges(&solid).is_none());

        let tiny = RgbImage::from_pixel(10, 10, Rgb([0, 0, 0]));
        assert!(find_grid_by_edges(&tiny).is_none());
    }

    #[test]
    fn max_near_clamps_out_of_bounds_center() {
        let profile = [1.0, 5.0, 2.0, 4.0];
        assert_eq!(max_near(&profile, 100.0, 5), (3, 4.0));
        assert_eq!(max_near(&profile, -100.0, 5), (0, 1.0));
        assert_eq!(max_near(&[], 0.0, 2), (0, 0.0));
    }

    #[test]
    fn finds_grid_with_centered_digits_without_drift_or_subharmonic() {
        // Synthetic dark-mode board with strong centered vertical & horizontal strokes
        // inside every cell (guards against random_dark_1 drift and half-cell sub-harmonics).
        let cell = 44u32;
        let cols = 10u32;
        let rows = 12u32;
        let pad = 22u32;
        let img = RgbImage::from_fn(cols * cell + pad * 2, rows * cell + pad * 2, |x, y| {
            if x < pad || x >= pad + cols * cell || y < pad || y >= pad + rows * cell {
                return Rgb([26, 28, 30]);
            }
            let lx = (x - pad) % cell;
            let ly = (y - pad) % cell;
            if lx == 0 || ly == 0 || lx == cell - 1 || ly == cell - 1 {
                Rgb([96, 98, 104])
            } else if (lx >= cell / 2 - 2 && lx <= cell / 2 + 2 && ly > 9 && ly < cell - 9)
                || (ly >= cell / 2 - 2 && ly <= cell / 2 + 2 && lx > 11 && lx < cell - 11)
            {
                Rgb([130, 190, 255])
            } else {
                Rgb([46, 48, 52])
            }
        });

        let grid = find_grid_by_edges(&img).expect("detect dark grid with digits");
        assert_eq!((grid.cols, grid.rows), (cols as usize, rows as usize));
        assert!((grid.cell_w - cell as f64).abs() < 0.75);
        assert!((grid.cell_h - cell as f64).abs() < 0.75);
    }

    #[test]
    fn finds_full_bleed_grid_touching_all_image_edges() {
        let cell = 30u32;
        let cols = 12u32;
        let rows = 10u32;
        let img = RgbImage::from_fn(cols * cell, rows * cell, |x, y| {
            let lx = x % cell;
            let ly = y % cell;
            if lx == 0 || ly == 0 || lx == cell - 1 || ly == cell - 1 {
                Rgb([70, 74, 80])
            } else if lx == 1 || ly == 1 {
                Rgb([155, 160, 168])
            } else {
                Rgb([52, 54, 58])
            }
        });

        let grid = find_grid_by_edges(&img).expect("detect full-bleed grid");
        assert_eq!((grid.cols, grid.rows), (cols as usize, rows as usize));
        assert!((grid.cell_w - cell as f64).abs() < 0.75);
        assert!((grid.cell_h - cell as f64).abs() < 0.75);
    }
}
