//! Lightweight pure-Rust deskew / affine rectification for tilted photos of screens.
//!
//! Only invoked as a fallback when axis-aligned [`grid::find_grid_by_edges`](crate::detect::grid::find_grid_by_edges)
//! does not find a grid directly, so digital screenshots pay zero overhead.

use image::{Rgb, RgbImage};

/// Detected dominant vertical and horizontal grid line tilt angles (in radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiltAngles {
    /// Tilt of vertical grid lines relative to the image Y axis (radians).
    pub theta_v: f64,
    /// Tilt of horizontal grid lines relative to the image X axis (radians).
    pub theta_h: f64,
    /// Ratio of peak projection variance to zero-angle baseline (higher = stronger grid signal).
    pub confidence: f64,
}

#[inline]
fn luma_u8(p: [u8; 3]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

/// Downscales `rgb` to a grayscale luminance buffer with max dimension `max_dim`,
/// then applies a single `3x3` box blur to suppress LCD moire and JPEG noise.
fn smoothed_gray(rgb: &RgbImage, max_dim: u32) -> (Vec<f32>, usize, usize, f64) {
    let w = rgb.width();
    let h = rgb.height();
    let longest = w.max(h).max(1);
    let scale = if longest > max_dim {
        max_dim as f64 / longest as f64
    } else {
        1.0
    };
    let sw = ((w as f64 * scale).round() as usize).max(8);
    let sh = ((h as f64 * scale).round() as usize).max(8);

    let mut raw = vec![0.0f32; sw * sh];
    for sy in 0..sh {
        let iy = ((sy as f64 / scale).floor() as u32).min(h - 1);
        for sx in 0..sw {
            let ix = ((sx as f64 / scale).floor() as u32).min(w - 1);
            raw[sy * sw + sx] = luma_u8(rgb.get_pixel(ix, iy).0);
        }
    }

    let mut blur = raw.clone();
    for y in 1..sh.saturating_sub(1) {
        for x in 1..sw.saturating_sub(1) {
            let mut sum = 0.0f32;
            for dy in -1isize..=1 {
                let row = (y as isize + dy) as usize * sw;
                for dx in -1isize..=1 {
                    sum += raw[row + (x as isize + dx) as usize];
                }
            }
            blur[y * sw + x] = sum / 9.0;
        }
    }

    (blur, sw, sh, scale)
}

type EdgePoint = (f32, f32, f32);

/// Extracts sparse strong edge points `(x, y, weight)` separated into vertical (`|gx| > |gy|`)
/// and horizontal (`|gy| > |gx|`) edge families.
fn extract_edge_families(gray: &[f32], w: usize, h: usize) -> (Vec<EdgePoint>, Vec<EdgePoint>) {
    let mut vert = Vec::new();
    let mut horiz = Vec::new();
    let mut mags = Vec::with_capacity((w * h) / 4);

    for y in (1..h.saturating_sub(1)).step_by(2) {
        for x in (1..w.saturating_sub(1)).step_by(2) {
            let gx = -gray[(y - 1) * w + (x - 1)] + gray[(y - 1) * w + (x + 1)]
                - 2.0 * gray[y * w + (x - 1)]
                + 2.0 * gray[y * w + (x + 1)]
                - gray[(y + 1) * w + (x - 1)]
                + gray[(y + 1) * w + (x + 1)];
            let gy = -gray[(y - 1) * w + (x - 1)]
                - 2.0 * gray[(y - 1) * w + x]
                - gray[(y - 1) * w + (x + 1)]
                + gray[(y + 1) * w + (x - 1)]
                + 2.0 * gray[(y + 1) * w + x]
                + gray[(y + 1) * w + (x + 1)];
            let mag = (gx * gx + gy * gy).sqrt();
            if mag > 20.0 {
                mags.push(mag);
            }
        }
    }

    if mags.len() < 40 {
        return (vert, horiz);
    }

    mags.sort_by(f32::total_cmp);
    // Keep roughly the top ~25% of strong edges so uniform textures/moire don't drown grid lines.
    let thresh = mags[(mags.len() * 3) / 4].max(32.0);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let gx = -gray[(y - 1) * w + (x - 1)] + gray[(y - 1) * w + (x + 1)]
                - 2.0 * gray[y * w + (x - 1)]
                + 2.0 * gray[y * w + (x + 1)]
                - gray[(y + 1) * w + (x - 1)]
                + gray[(y + 1) * w + (x + 1)];
            let gy = -gray[(y - 1) * w + (x - 1)]
                - 2.0 * gray[(y - 1) * w + x]
                - gray[(y - 1) * w + (x + 1)]
                + gray[(y + 1) * w + (x - 1)]
                + 2.0 * gray[(y + 1) * w + x]
                + gray[(y + 1) * w + (x + 1)];
            let ax = gx.abs();
            let ay = gy.abs();
            let mag = (ax * ax + ay * ay).sqrt();
            if mag < thresh {
                continue;
            }
            // Clamp extreme weights so a single bright screen bezel doesn't dominate over cell lines.
            let weight = mag.min(thresh * 2.5);
            let px = x as f32 - cx;
            let py = y as f32 - cy;
            if ax > ay * 1.4 {
                vert.push((px, py, weight));
            } else if ay > ax * 1.4 {
                horiz.push((px, py, weight));
            }
        }
    }

    (vert, horiz)
}

/// Scores a candidate angle `theta` by projecting edge points along the perpendicular axis
/// and computing the sum of squared bin weights (sharply maximized when lines align with bins).
fn projection_score(
    points: &[(f32, f32, f32)],
    theta: f64,
    is_vertical: bool,
    bins: &mut [f32],
) -> f64 {
    bins.fill(0.0);
    let n = bins.len() as isize;
    let half = n / 2;
    let cos_t = theta.cos() as f32;
    let sin_t = theta.sin() as f32;

    for &(px, py, w) in points {
        // For vertical lines tilted by `theta`: x' = px * cos(theta) - py * sin(theta).
        // For horizontal lines tilted by `theta`: y' = px * sin(theta) + py * cos(theta).
        let coord = if is_vertical {
            px * cos_t - py * sin_t
        } else {
            py * cos_t + px * sin_t
        };
        let shifted = coord + half as f32;
        let b = shifted.floor() as isize;
        let frac = shifted - b as f32;
        if b >= 0 && b + 1 < n {
            bins[b as usize] += w * (1.0 - frac);
            bins[(b + 1) as usize] += w * frac;
        }
    }

    bins.iter().map(|&v| (v as f64) * (v as f64)).sum()
}

fn find_best_angle(
    points: &[(f32, f32, f32)],
    is_vertical: bool,
    diag: usize,
) -> Option<(f64, f64)> {
    if points.len() < 80 {
        return None;
    }
    let mut bins = vec![0.0f32; diag + 4];
    let zero_score = projection_score(points, 0.0, is_vertical, &mut bins).max(1e-6);

    // Coarse search: -15 deg to +15 deg in 0.5 deg steps.
    let mut best_deg = 0.0f64;
    let mut best_score = zero_score;
    for step in -30..=30 {
        let deg = step as f64 * 0.5;
        let s = projection_score(points, deg.to_radians(), is_vertical, &mut bins);
        if s > best_score {
            best_score = s;
            best_deg = deg;
        }
    }

    // Fine search: +/- 0.8 deg around coarse peak in 0.1 deg steps.
    let mut fine_deg = best_deg;
    for step in -8..=8 {
        let deg = best_deg + step as f64 * 0.1;
        let s = projection_score(points, deg.to_radians(), is_vertical, &mut bins);
        if s > best_score {
            best_score = s;
            fine_deg = deg;
        }
    }

    Some((fine_deg.to_radians(), best_score / zero_score))
}

/// Estimates dominant vertical and horizontal grid tilt angles from a photo/tilted screenshot.
pub fn estimate_tilt_angles(rgb: &RgbImage) -> Option<TiltAngles> {
    let (gray, sw, sh, _) = smoothed_gray(rgb, 560);
    let (vert, horiz) = extract_edge_families(&gray, sw, sh);
    let diag = ((sw * sw + sh * sh) as f64).sqrt().ceil() as usize;

    let (tv, cv) = find_best_angle(&vert, true, diag)?;
    let (th, ch) = find_best_angle(&horiz, false, diag)?;

    // Both `find_best_angle` projections use the same sign convention (`+theta` matches
    // CCW-rotated vertical lines `x' = px*cos - py*sin` and horizontal lines
    // `y' = py*cos + px*sin`).
    let norm_v = tv;
    let norm_h = th;
    Some(TiltAngles {
        theta_v: norm_v,
        theta_h: norm_h,
        confidence: cv.min(ch),
    })
}

#[inline]
fn sample_bilinear(rgb: &RgbImage, x: f64, y: f64, bg: Rgb<u8>) -> Rgb<u8> {
    let w = rgb.width() as f64;
    let h = rgb.height() as f64;
    if x < 0.0 || y < 0.0 || x > w - 1.0 || y > h - 1.0 {
        return bg;
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(rgb.width() - 1);
    let y1 = (y0 + 1).min(rgb.height() - 1);
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;

    let p00 = rgb.get_pixel(x0, y0).0;
    let p10 = rgb.get_pixel(x1, y0).0;
    let p01 = rgb.get_pixel(x0, y1).0;
    let p11 = rgb.get_pixel(x1, y1).0;

    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
        let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
        out[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgb(out)
}

/// Applies an inverse affine warp that maps tilted vertical lines (`theta_v`) to vertical
/// and tilted horizontal lines (`theta_h`) to horizontal, suppressing mild camera tilt/shear.
pub fn warp_affine_deskew(rgb: &RgbImage, theta_v: f64, theta_h: f64) -> RgbImage {
    let w = rgb.width();
    let h = rgb.height();
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.5;

    // Forward basis vectors in source image space:
    // Moving 1 px along output +X follows horizontal lines (tilted by `theta_h`).
    // Moving 1 px along output +Y follows vertical lines (tilted by `theta_v`).
    let ux = theta_h.cos();
    let uy = -theta_h.sin();
    let vx = theta_v.sin();
    let vy = theta_v.cos();

    let bg = *rgb.get_pixel(0, 0);
    RgbImage::from_fn(w, h, |x, y| {
        let dx = x as f64 - cx;
        let dy = y as f64 - cy;
        let sx = cx + dx * ux + dy * vx;
        let sy = cy + dx * uy + dy * vy;
        sample_bilinear(rgb, sx, sy, bg)
    })
}

/// Applies a mild `3x3` smoothing pass to suppress LCD subpixel moire on photos.
pub fn mild_despeckle(rgb: &RgbImage) -> RgbImage {
    let w = rgb.width();
    let h = rgb.height();
    if w < 3 || h < 3 {
        return rgb.clone();
    }
    let raw = rgb.as_raw();
    let stride = w as usize * 3;
    let mut out = RgbImage::new(w, h);
    let dst = out.as_mut();
    dst.copy_from_slice(raw);

    // Weighted [1 2 1; 2 4 2; 1 2 1] / 16 Gaussian-like kernel keeps edges crisp while
    // attenuating high-frequency moire.
    for y in 1..(h as usize - 1) {
        for x in 1..(w as usize - 1) {
            let mut sum = [0u32; 3];
            for (dy, wy) in [(-1isize, 1u32), (0, 2), (1, 1)] {
                let row = (y as isize + dy) as usize * stride;
                for (dx, wx) in [(-1isize, 1u32), (0, 2), (1, 1)] {
                    let off = row + (x as isize + dx) as usize * 3;
                    let wt = wx * wy;
                    sum[0] += raw[off] as u32 * wt;
                    sum[1] += raw[off + 1] as u32 * wt;
                    sum[2] += raw[off + 2] as u32 * wt;
                }
            }
            let off = y * stride + x * 3;
            dst[off] = (sum[0] / 16) as u8;
            dst[off + 1] = (sum[1] / 16) as u8;
            dst[off + 2] = (sum[2] / 16) as u8;
        }
    }
    out
}

/// Fits a 1D linear slope field `slope(pos) = a * pos + b` across strips along the perpendicular
/// axis using our existing projection-variance angle finder.
///
/// For vertical edges (`is_vertical = true`), `pos` is centered X and `slope = dx/dy = tan(theta_v)`.
/// For horizontal edges (`is_vertical = false`), `pos` is centered Y and `slope = dy/dx = -tan(theta_h)`.
fn fit_slope_field(
    points: &[EdgePoint],
    is_vertical: bool,
    span: f32,
    diag: usize,
) -> Option<(f64, f64, usize)> {
    const STRIPS: usize = 6;
    if points.len() < 240 || span < 40.0 {
        return None;
    }
    let half = span * 0.5;
    let strip_w = span / STRIPS as f32;
    let mut samples: Vec<(f64, f64, f64)> = Vec::new(); // (pos, slope, weight)

    for s in 0..STRIPS {
        let lo = -half + s as f32 * strip_w;
        let hi = lo + strip_w;
        let sub: Vec<EdgePoint> = points
            .iter()
            .copied()
            .filter(|&(px, py, _)| {
                let p = if is_vertical { px } else { py };
                p >= lo && p < hi
            })
            .collect();
        if sub.len() < 60 {
            continue;
        }
        let Some((theta, ratio)) = find_best_angle(&sub, is_vertical, diag) else {
            continue;
        };
        // Only trust strips whose projection peak actually beat the 0-angle baseline (or near 0).
        if ratio < 1.0 && theta.abs() > 0.01 {
            continue;
        }
        let mean_pos = sub
            .iter()
            .map(|&(px, py, _)| if is_vertical { px } else { py } as f64)
            .sum::<f64>()
            / sub.len() as f64;
        let slope = if is_vertical {
            theta.tan()
        } else {
            -theta.tan()
        };
        let weight = ratio.clamp(0.5, 4.0);
        samples.push((mean_pos, slope, weight));
    }

    if samples.len() < 3 {
        return None;
    }

    // Weighted OLS line fit across strips.
    let mut sw = 0.0;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for &(pos, slope, w) in &samples {
        sw += w;
        sx += w * pos;
        sy += w * slope;
        sxx += w * pos * pos;
        sxy += w * pos * slope;
    }
    let denom = sw * sxx - sx * sx;
    if denom.abs() < 1e-6 {
        return None;
    }
    let a = (sw * sxy - sx * sy) / denom;
    let b = (sy - a * sx) / sw;

    // One robust refit pass dropping any outlier strip whose slope deviates by > 0.05 (~3 deg).
    let inliers: Vec<(f64, f64, f64)> = samples
        .into_iter()
        .filter(|&(pos, slope, _)| (slope - (a * pos + b)).abs() <= 0.05)
        .collect();
    if inliers.len() >= 3 {
        let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for &(pos, slope, w) in &inliers {
            sw += w;
            sx += w * pos;
            sy += w * slope;
            sxx += w * pos * pos;
            sxy += w * pos * slope;
        }
        let denom = sw * sxx - sx * sx;
        if denom.abs() >= 1e-6 {
            let a2 = (sw * sxy - sx * sy) / denom;
            let b2 = (sy - a2 * sx) / sw;
            return Some((a2, b2, inliers.len()));
        }
    }

    Some((a, b, 3))
}

/// Solves an `8x8` linear system `A x = b` via Gaussian elimination with partial pivoting.
fn solve_8x8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for (row, r_vals) in a.iter().enumerate().skip(col + 1) {
            if r_vals[col].abs() > best {
                best = r_vals[col].abs();
                pivot = row;
            }
        }
        if best < 1e-12 {
            return None;
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let diag = a[col][col];
        for row in (col + 1)..8 {
            let factor = a[row][col] / diag;
            a[row][col] = 0.0;
            for k in (col + 1)..8 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }

    let mut x = [0.0f64; 8];
    for row in (0..8).rev() {
        let mut sum = b[row];
        for k in (row + 1)..8 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

/// Computes the 3x3 homography mapping destination points `dst[i]` to source points `src[i]`.
fn compute_homography(dst: [(f64, f64); 4], src: [(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 8]; 8];
    let mut b = [0.0f64; 8];
    for i in 0..4 {
        let (dx, dy) = dst[i];
        let (sx, sy) = src[i];
        let r0 = i * 2;
        let r1 = r0 + 1;
        a[r0] = [dx, dy, 1.0, 0.0, 0.0, 0.0, -dx * sx, -dy * sx];
        b[r0] = sx;
        a[r1] = [0.0, 0.0, 0.0, dx, dy, 1.0, -dx * sy, -dy * sy];
        b[r1] = sy;
    }
    let h = solve_8x8(a, b)?;
    Some([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

/// Intersects vertical line `x = x0 + mv * (y - cy)` and horizontal line `y = y0 + mh * (x - cx)`.
fn intersect_vh(x0: f64, mv: f64, y0: f64, mh: f64, cx: f64, cy: f64) -> Option<(f64, f64)> {
    // Solve:
    //   dx = (x0 - cx) + mv * dy
    //   dy = (y0 - cy) + mh * dx
    // => dx * (1 - mv * mh) = (x0 - cx) + mv * (y0 - cy)
    let denom = 1.0 - mv * mh;
    if denom.abs() < 1e-6 {
        return None;
    }
    let dx0 = x0 - cx;
    let dy0 = y0 - cy;
    let dx = (dx0 + mv * dy0) / denom;
    let dy = dy0 + mh * dx;
    Some((cx + dx, cy + dy))
}

/// Attempts full 3x3 homography perspective rectification using strip-based slope fields
/// (handles trapezoid keystone even when the board is cropped on all four sides).
fn warp_homography_keystone(rgb: &RgbImage) -> Option<(RgbImage, TiltAngles)> {
    let (gray, sw, sh, scale) = smoothed_gray(rgb, 560);
    let (vert, horiz) = extract_edge_families(&gray, sw, sh);
    let diag = ((sw * sw + sh * sh) as f64).sqrt().ceil() as usize;

    let (av, bv, _) = fit_slope_field(&vert, true, sw as f32, diag)?;
    let (ah, bh, _) = fit_slope_field(&horiz, false, sh as f32, diag)?;

    // Convert slope-field gradients from downscaled coords to full working image coords.
    let av_full = av * scale;
    let ah_full = ah * scale;
    let w = rgb.width() as f64;
    let h = rgb.height() as f64;
    let cx = w * 0.5;
    let cy = h * 0.5;

    // Require meaningful keystone convergence or tilt before warping.
    let edge_v_deg = ((av_full * (w * 0.35)).abs() + bv.abs())
        .atan()
        .to_degrees();
    let edge_h_deg = ((ah_full * (h * 0.35)).abs() + bh.abs())
        .atan()
        .to_degrees();
    if edge_v_deg < 0.5 && edge_h_deg < 0.5 {
        return None;
    }

    // Build 4 reference lines spanning the inner 60% of the image.
    let x_l = w * 0.20;
    let x_r = w * 0.80;
    let y_t = h * 0.20;
    let y_b = h * 0.80;

    let mv_l = av_full * (x_l - cx) + bv;
    let mv_r = av_full * (x_r - cx) + bv;
    let mh_t = ah_full * (y_t - cy) + bh;
    let mh_b = ah_full * (y_b - cy) + bh;

    let tl = intersect_vh(x_l, mv_l, y_t, mh_t, cx, cy)?;
    let tr = intersect_vh(x_r, mv_r, y_t, mh_t, cx, cy)?;
    let br = intersect_vh(x_r, mv_r, y_b, mh_b, cx, cy)?;
    let bl = intersect_vh(x_l, mv_l, y_b, mh_b, cx, cy)?;

    let dst = [(x_l, y_t), (x_r, y_t), (x_r, y_b), (x_l, y_b)];
    let src = [tl, tr, br, bl];
    let hom = compute_homography(dst, src)?;

    let bg = *rgb.get_pixel(0, 0);
    let warped = RgbImage::from_fn(rgb.width(), rgb.height(), |x, y| {
        let xf = x as f64;
        let yf = y as f64;
        let denom = hom[6] * xf + hom[7] * yf + hom[8];
        if denom.abs() < 1e-6 {
            return bg;
        }
        let sx = (hom[0] * xf + hom[1] * yf + hom[2]) / denom;
        let sy = (hom[3] * xf + hom[4] * yf + hom[5]) / denom;
        sample_bilinear(rgb, sx, sy, bg)
    });

    let angles = TiltAngles {
        theta_v: bv.atan(),
        theta_h: (-bh).atan(),
        confidence: edge_v_deg.max(edge_h_deg),
    };
    Some((mild_despeckle(&warped), angles))
}

/// Attempts to normalize/deskew a tilted or oversized camera photo of a Minesweeper board.
///
/// Downscales oversized images (`longest > 1600 px`) to suppress LCD moire and bring very
/// large phone-photo cells into [`grid::find_grid_by_edges`](crate::detect::grid::find_grid_by_edges)'s
/// period range, then tries strip-based 3x3 homography rectification (for perspective
/// keystone) and falls back to simple affine tilt correction.
pub fn deskew_photo(rgb: &RgbImage) -> Option<(RgbImage, TiltAngles)> {
    const MAX_PHOTO_DIM: u32 = 1600;
    let longest = rgb.width().max(rgb.height());
    let was_downscaled = longest > MAX_PHOTO_DIM;
    let working = if was_downscaled {
        let scale = MAX_PHOTO_DIM as f64 / longest as f64;
        let nw = (rgb.width() as f64 * scale).round().max(1.0) as u32;
        let nh = (rgb.height() as f64 * scale).round().max(1.0) as u32;
        image::imageops::resize(rgb, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        rgb.clone()
    };

    if let Some(res) = warp_homography_keystone(&working) {
        return Some(res);
    }

    let angles = estimate_tilt_angles(&working).unwrap_or(TiltAngles {
        theta_v: 0.0,
        theta_h: 0.0,
        confidence: 1.0,
    });
    let max_deg = angles.theta_v.abs().max(angles.theta_h.abs()).to_degrees();
    let axes_consistent = (angles.theta_v - angles.theta_h).abs().to_degrees() <= 12.0;

    if max_deg >= 0.35 && axes_consistent {
        let warped = warp_affine_deskew(&working, angles.theta_v, angles.theta_h);
        return Some((mild_despeckle(&warped), angles));
    }

    if was_downscaled {
        return Some((mild_despeckle(&working), angles));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::grid::find_grid_by_edges;

    fn synthetic_beveled_board(cell: u32, cols: u32, rows: u32, pad: u32) -> RgbImage {
        RgbImage::from_fn(cols * cell + pad * 2, rows * cell + pad * 2, |x, y| {
            if x < pad || x >= pad + cols * cell || y < pad || y >= pad + rows * cell {
                return Rgb([100, 100, 100]);
            }
            let lx = (x - pad) % cell;
            let ly = (y - pad) % cell;
            if lx == 0 || ly == 0 {
                Rgb([60, 60, 60])
            } else if lx == 1 || ly == 1 {
                Rgb([240, 240, 240])
            } else if lx == cell - 1 || ly == cell - 1 {
                Rgb([110, 110, 110])
            } else {
                Rgb([192, 192, 192])
            }
        })
    }

    #[test]
    fn deskews_rotated_synthetic_board() {
        let board = synthetic_beveled_board(28, 12, 9, 40);
        for deg in [4.5f64, -6.0] {
            let rad = deg.to_radians();
            // Rotate the synthetic board by `deg` so axis-aligned detection fails.
            let tilted = warp_affine_deskew(&board, -rad, -rad);
            let (deskewed, _) = deskew_photo(&tilted).expect("estimate tilt");
            let grid = find_grid_by_edges(&deskewed).expect("detect deskewed grid");
            assert_eq!((grid.cols, grid.rows), (12, 9));
        }
    }

    #[test]
    fn rectifies_synthetic_perspective_keystone_board() {
        let board = synthetic_beveled_board(32, 14, 10, 60);
        let w = board.width() as f64;
        let h = board.height() as f64;
        // Apply genuine trapezoid perspective keystone (top narrower than bottom + slight tilt).
        let src = [
            (w * 0.16, h * 0.10),
            (w * 0.84, h * 0.14),
            (w * 0.94, h * 0.92),
            (w * 0.06, h * 0.88),
        ];
        let dst = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        let hom = compute_homography(dst, src).expect("homography");
        let bg = Rgb([100, 100, 100]);
        let keystoned = RgbImage::from_fn(board.width(), board.height(), |x, y| {
            let xf = x as f64;
            let yf = y as f64;
            let d = hom[6] * xf + hom[7] * yf + hom[8];
            let sx = (hom[0] * xf + hom[1] * yf + hom[2]) / d;
            let sy = (hom[3] * xf + hom[4] * yf + hom[5]) / d;
            sample_bilinear(&board, sx, sy, bg)
        });
        let (rectified, _) = deskew_photo(&keystoned).expect("rectify keystone");
        let grid = find_grid_by_edges(&rectified).expect("detect rectified grid");
        // Keep canvas equal to input size, so the outer trapezoid edges clip ~1 col on each side.
        assert!(
            grid.cols >= 12 && grid.rows == 10,
            "got {}x{}",
            grid.cols,
            grid.rows
        );
    }
}
