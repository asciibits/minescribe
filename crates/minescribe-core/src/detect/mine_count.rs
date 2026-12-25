use image::RgbImage;

use crate::detect::grid::Grid;
use crate::detect::style::BoardStyle;

#[inline]
fn luma(rgb: [u8; 3]) -> f64 {
    0.299 * rgb[0] as f64 + 0.587 * rgb[1] as f64 + 0.114 * rgb[2] as f64
}

#[inline]
fn sat(rgb: [u8; 3]) -> i32 {
    rgb[0].max(rgb[1]).max(rgb[2]) as i32 - rgb[0].min(rgb[1]).min(rgb[2]) as i32
}

#[inline]
fn is_red_on(p: [u8; 3]) -> bool {
    p[0] > 140 && p[0] as i32 > p[1] as i32 + 80 && p[0] as i32 > p[2] as i32 + 80
}

#[inline]
fn is_lcd_pixel(p: [u8; 3]) -> bool {
    luma(p) < 18.0 || is_red_any(p)
}

#[inline]
fn is_red_any(p: [u8; 3]) -> bool {
    p[0] > 48 && p[0] as i32 > p[1] as i32 + 28 && p[0] as i32 > p[2] as i32 + 28
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

impl Rect {
    fn w(self) -> u32 {
        self.x1.saturating_sub(self.x0) + 1
    }
    fn h(self) -> u32 {
        self.y1.saturating_sub(self.y0) + 1
    }
    fn cy(self) -> f64 {
        (self.y0 + self.y1) as f64 * 0.5
    }
}

/// Finds 8-connected components matching `pred` within `[bx0..bx1, by0..by1]`,
/// returning `(Rect, area)` sorted left-to-right.
fn find_components<F>(
    rgb: &RgbImage,
    bx0: u32,
    by0: u32,
    bx1: u32,
    by1: u32,
    min_area: usize,
    pred: F,
) -> Vec<(Rect, usize)>
where
    F: Fn([u8; 3]) -> bool,
{
    let bx1 = bx1.min(rgb.width());
    let by1 = by1.min(rgb.height());
    if bx1 <= bx0 || by1 <= by0 {
        return Vec::new();
    }
    let sw = (bx1 - bx0) as usize;
    let sh = (by1 - by0) as usize;
    let mut visited = vec![false; sw * sh];
    let mut stack = Vec::new();
    let mut out = Vec::new();

    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            if visited[idx] {
                continue;
            }
            if !pred(rgb.get_pixel(bx0 + lx as u32, by0 + ly as u32).0) {
                continue;
            }
            visited[idx] = true;
            stack.push((lx, ly));
            let (mut x0, mut x1, mut y0, mut y1, mut area) = (lx, lx, ly, ly, 0usize);

            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                x0 = x0.min(cx);
                x1 = x1.max(cx);
                y0 = y0.min(cy);
                y1 = y1.max(cy);

                for ny in cy.saturating_sub(1)..=(cy + 1).min(sh - 1) {
                    for nx in cx.saturating_sub(1)..=(cx + 1).min(sw - 1) {
                        let ni = ny * sw + nx;
                        if !visited[ni] && pred(rgb.get_pixel(bx0 + nx as u32, by0 + ny as u32).0) {
                            visited[ni] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            if area >= min_area {
                out.push((
                    Rect {
                        x0: bx0 + x0 as u32,
                        y0: by0 + y0 as u32,
                        x1: bx0 + x1 as u32,
                        y1: by0 + y1 as u32,
                    },
                    area,
                ));
            }
        }
    }

    out.sort_by_key(|(r, _)| r.x0);
    out
}

/// Standard 7-segment bitmasks in order `[a(top), b(tr), c(br), d(bot), e(bl), f(tl), g(mid)]`.
const SEG_PATTERNS: [(char, [bool; 7]); 11] = [
    ('0', [true, true, true, true, true, true, false]),
    ('1', [false, true, true, false, false, false, false]),
    ('2', [true, true, false, true, true, false, true]),
    ('3', [true, true, true, true, false, false, true]),
    ('4', [false, true, true, false, false, true, true]),
    ('5', [true, false, true, true, false, true, true]),
    ('6', [true, false, true, true, true, true, true]),
    ('7', [true, true, true, false, false, false, false]),
    ('8', [true, true, true, true, true, true, true]),
    ('9', [true, true, true, true, false, true, true]),
    ('-', [false, false, false, false, false, false, true]),
];

/// Finds the leftmost classic 3-digit red 7-segment LCD panel strictly above `grid`.
fn find_lcd_panel(rgb: &RgbImage, grid: &Grid) -> Option<Rect> {
    let w = rgb.width();
    let h = rgb.height();
    // Search all the way to the top of the image so letterboxed mobile screenshots
    // (e.g., `random_1.png`) still find their top toolbar LCD counter.
    let search_y0 = 0u32;
    let search_y1 = (grid.y0 + grid.cell_h * 0.1).round().clamp(0.0, h as f64) as u32;
    let search_x0 = (grid.x0 - grid.cell_w * 1.5).max(0.0) as u32;
    let search_x1 = (grid.x0 + grid.cols as f64 * grid.cell_w * 0.52)
        .round()
        .clamp(0.0, w as f64) as u32;

    if search_y1 <= search_y0 + 10 || search_x1 <= search_x0 + 20 {
        return None;
    }

    let comps = find_components(
        rgb,
        search_x0,
        search_y0,
        search_x1,
        search_y1,
        120,
        is_lcd_pixel,
    );
    for (rect, area) in comps {
        let rw = rect.w() as f64;
        let rh = rect.h() as f64;
        let aspect = rw / rh;
        if rh < 12.0 || rw < 24.0 || !(1.1..=3.2).contains(&aspect) {
            continue;
        }
        let mut red_on = 0usize;
        for y in rect.y0..=rect.y1 {
            for x in rect.x0..=rect.x1 {
                if is_red_on(rgb.get_pixel(x, y).0) {
                    red_on += 1;
                }
            }
        }
        if red_on as f64 / area.max(1) as f64 >= 0.04 {
            return Some(rect);
        }
    }

    None
}

/// Tightly crops `panel` to the bounding box of all red (ON or dim OFF) segment pixels,
/// first peeling any solid outer red frame border (e.g., mobile classic dark themes).
fn tighten_to_segments(rgb: &RgbImage, panel: Rect) -> Option<Rect> {
    let red_bbox = |bx0: u32, by0: u32, bx1: u32, by1: u32| -> Option<Rect> {
        let mut rx0 = u32::MAX;
        let mut ry0 = u32::MAX;
        let mut rx1 = 0u32;
        let mut ry1 = 0u32;
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                if is_red_any(rgb.get_pixel(x, y).0) {
                    rx0 = rx0.min(x);
                    ry0 = ry0.min(y);
                    rx1 = rx1.max(x);
                    ry1 = ry1.max(y);
                }
            }
        }
        (rx0 < rx1 && ry0 < ry1).then_some(Rect {
            x0: rx0,
            y0: ry0,
            x1: rx1,
            y1: ry1,
        })
    };

    let red_on_bbox = |bx0: u32, by0: u32, bx1: u32, by1: u32| -> Option<Rect> {
        let mut rx0 = u32::MAX;
        let mut ry0 = u32::MAX;
        let mut rx1 = 0u32;
        let mut ry1 = 0u32;
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                if is_red_on(rgb.get_pixel(x, y).0) {
                    rx0 = rx0.min(x);
                    ry0 = ry0.min(y);
                    rx1 = rx1.max(x);
                    ry1 = ry1.max(y);
                }
            }
        }
        (rx0 < rx1 && ry0 < ry1).then_some(Rect {
            x0: rx0,
            y0: ry0,
            x1: rx1,
            y1: ry1,
        })
    };

    // Check for a solid bright-red outer frame (ignoring dim chroma-subsampled bleed)
    // and peel it before tightening to the interior 7-segment digits.
    let on_box = red_on_bbox(panel.x0, panel.y0, panel.x1, panel.y1)?;
    let px0 = on_box.x0;
    let py0 = on_box.y0;
    let px1 = on_box.x1;
    let py1 = on_box.y1;

    let row_red_frac = |y: u32, x0: u32, x1: u32| -> f64 {
        let w = (x1 - x0 + 1) as f64;
        let cnt = (x0..=x1)
            .filter(|&x| is_red_any(rgb.get_pixel(x, y).0))
            .count();
        cnt as f64 / w
    };
    let col_red_frac = |x: u32, y0: u32, y1: u32| -> f64 {
        let h = (y1 - y0 + 1) as f64;
        let cnt = (y0..=y1)
            .filter(|&y| is_red_any(rgb.get_pixel(x, y).0))
            .count();
        cnt as f64 / h
    };

    // Only peel an outer red frame when all four perimeter edges are continuously red
    // AND enclose a dark padding moat before the digits (so tight all-round digits like
    // `008` or `888` are never mistaken for a frame border).
    let has_solid_red_frame = row_red_frac(py0, px0, px1) >= 0.96
        && row_red_frac(py1, px0, px1) >= 0.96
        && col_red_frac(px0, py0, py1) >= 0.96
        && col_red_frac(px1, py0, py1) >= 0.96;
    let rect = if has_solid_red_frame {
        let mut t = py0;
        let mut b = py1;
        let mut l = px0;
        let mut r = px1;
        while t < b && row_red_frac(t, l, r) >= 0.85 {
            t += 1;
        }
        while b > t && row_red_frac(b, l, r) >= 0.85 {
            b -= 1;
        }
        while l < r && col_red_frac(l, t, b) >= 0.85 {
            l += 1;
        }
        while r > l && col_red_frac(r, t, b) >= 0.85 {
            r -= 1;
        }
        let has_inner_moat = t < b
            && l < r
            && row_red_frac(t, l, r) < 0.30
            && row_red_frac(b, l, r) < 0.30
            && col_red_frac(l, t, b) < 0.30
            && col_red_frac(r, t, b) < 0.30;
        if has_inner_moat {
            // Advance past the dark padding moat (skipping isolated anti-aliased frame
            // bleed pixels) while keeping dim OFF segments so leading `1`s preserve width.
            while t < b && row_red_frac(t, l, r) < 0.05 {
                t += 1;
            }
            while b > t && row_red_frac(b, l, r) < 0.05 {
                b -= 1;
            }
            while l < r && col_red_frac(l, t, b) < 0.05 {
                l += 1;
            }
            while r > l && col_red_frac(r, t, b) < 0.05 {
                r -= 1;
            }
            red_bbox(l, t, r, b)?
        } else {
            red_bbox(panel.x0, panel.y0, panel.x1, panel.y1)?
        }
    } else {
        red_bbox(panel.x0, panel.y0, panel.x1, panel.y1)?
    };

    if rect.w() < 18 || rect.h() < 10 {
        return None;
    }
    Some(rect)
}

/// Measures the fraction of bright-red ON pixels in a normalized sub-box of `slot`.
fn segment_on_ratio(rgb: &RgbImage, slot: Rect, fx0: f64, fx1: f64, fy0: f64, fy1: f64) -> f64 {
    let w = slot.w() as f64;
    let h = slot.h() as f64;
    let x0 = (slot.x0 as f64 + fx0 * w).floor().max(slot.x0 as f64) as u32;
    let x1 = (slot.x0 as f64 + fx1 * w).ceil().min((slot.x1 + 1) as f64) as u32;
    let y0 = (slot.y0 as f64 + fy0 * h).floor().max(slot.y0 as f64) as u32;
    let y1 = (slot.y0 as f64 + fy1 * h).ceil().min((slot.y1 + 1) as f64) as u32;
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let mut on = 0usize;
    let mut total = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            if is_red_on(rgb.get_pixel(x, y).0) {
                on += 1;
            }
            total += 1;
        }
    }
    on as f64 / total as f64
}

fn decode_7seg_digit(rgb: &RgbImage, slot: Rect, allow_minus: bool) -> Option<char> {
    let ratios = [
        segment_on_ratio(rgb, slot, 0.20, 0.80, 0.00, 0.20), // a (top)
        segment_on_ratio(rgb, slot, 0.66, 1.00, 0.12, 0.46), // b (top-right)
        segment_on_ratio(rgb, slot, 0.66, 1.00, 0.54, 0.88), // c (bottom-right)
        segment_on_ratio(rgb, slot, 0.20, 0.80, 0.80, 1.00), // d (bottom)
        segment_on_ratio(rgb, slot, 0.00, 0.34, 0.54, 0.88), // e (bottom-left)
        segment_on_ratio(rgb, slot, 0.00, 0.34, 0.12, 0.46), // f (top-left)
        segment_on_ratio(rgb, slot, 0.20, 0.80, 0.40, 0.60), // g (middle)
    ];

    let max_r = ratios.iter().copied().fold(0.0f64, f64::max);
    if max_r < 0.20 {
        return None;
    }
    let on_thresh = (max_r * 0.42).max(0.18);
    let mask = ratios.map(|r| r >= on_thresh);

    let mut best_ch = None;
    let mut best_dist = usize::MAX;
    for &(ch, pat) in &SEG_PATTERNS {
        if ch == '-' && !allow_minus {
            continue;
        }
        let dist = mask.iter().zip(pat.iter()).filter(|(a, b)| a != b).count();
        if dist < best_dist {
            best_dist = dist;
            best_ch = Some(ch);
        }
    }

    if best_dist == 0 { best_ch } else { None }
}

/// Decodes one grouped digit from a split-corner stencil LCD font (e.g., `asciibits`).
fn decode_stencil_digit(rgb: &RgbImage, slot: Rect) -> Option<char> {
    // Narrow single-stroke glyph -> `1`.
    if slot.h() as f64 / slot.w().max(1) as f64 >= 2.6 {
        return Some('1');
    }

    let a = segment_on_ratio(rgb, slot, 0.15, 0.45, 0.00, 0.20)
        .max(segment_on_ratio(rgb, slot, 0.55, 0.85, 0.00, 0.20));
    let d = segment_on_ratio(rgb, slot, 0.15, 0.45, 0.80, 1.00)
        .max(segment_on_ratio(rgb, slot, 0.55, 0.85, 0.80, 1.00));
    // Sample strictly in the center column for `g` so thick side strokes on `0` don't trigger it.
    let g = segment_on_ratio(rgb, slot, 0.36, 0.64, 0.40, 0.60);
    let f = segment_on_ratio(rgb, slot, 0.00, 0.34, 0.14, 0.44);
    let b = segment_on_ratio(rgb, slot, 0.66, 1.00, 0.14, 0.44);
    // Sample `e` in the lower-left vertical gap (y 0.65..0.82) so `asciibits` stencil `9`
    // stays OFF between its upper-left curve (~0.62) and bottom tail (~0.84).
    let e = segment_on_ratio(rgb, slot, 0.00, 0.30, 0.65, 0.82);
    let c = segment_on_ratio(rgb, slot, 0.66, 1.00, 0.56, 0.86);

    // On `asciibits` stencil `9`, the lower-left curve has a clean horizontal break at y ~0.65
    // while `0`, `6`, and `8` are solid red down the left edge.
    let e_gap = segment_on_ratio(rgb, slot, 0.00, 0.34, 0.63, 0.68);
    let e_solid = e >= 0.30 && e_gap >= 0.30;

    let on = |v: f64| v >= 0.30;
    let mask = [on(a), on(b), on(c), on(d), e_solid, on(f), on(g)];
    if mask == [true, true, true, false, false, true, true]
        || mask == [true, true, true, true, false, true, true]
    {
        return Some('9');
    }

    SEG_PATTERNS
        .iter()
        .find(|&&(ch, pat)| ch != '-' && pat == mask)
        .map(|&(ch, _)| ch)
}

/// Parses a split-corner stencil red LCD counter (used by `asciibits.github.io/minesweeper/`)
/// by merging nearby red halves of each digit across small intra-digit stencil gaps.
fn parse_stencil_lcd_count(rgb: &RgbImage, panel: Rect) -> Option<i32> {
    let raw = find_components(
        rgb,
        panel.x0,
        panel.y0,
        panel.x1 + 1,
        panel.y1 + 1,
        30,
        is_red_on,
    );
    let comps: Vec<Rect> = raw
        .into_iter()
        .map(|(r, _)| r)
        .filter(|r| r.h() as f64 >= panel.h() as f64 * 0.40)
        .collect();
    if comps.is_empty() {
        return None;
    }

    let max_gap = (panel.h() as f64 * 0.13).round().max(3.0) as u32;
    let mut groups: Vec<Rect> = Vec::new();
    for r in comps {
        if let Some(last) = groups.last_mut()
            && r.x0 <= last.x1.saturating_add(max_gap)
        {
            last.x0 = last.x0.min(r.x0);
            last.y0 = last.y0.min(r.y0);
            last.x1 = last.x1.max(r.x1);
            last.y1 = last.y1.max(r.y1);
            continue;
        }
        groups.push(r);
    }

    if groups.len() != 3 {
        return None;
    }

    let mut s = String::with_capacity(3);
    for slot in groups {
        s.push(decode_stencil_digit(rgb, slot)?);
    }
    s.parse::<i32>().ok()
}

/// Parses a classic 3-digit red 7-segment mine counter positioned above `grid`.
fn parse_classic_mine_count(rgb: &RgbImage, grid: &Grid) -> Option<i32> {
    let panel = find_lcd_panel(rgb, grid)?;
    let seg_box = tighten_to_segments(rgb, panel)?;
    let total_w = seg_box.w() as f64;
    let slot_w = total_w / 3.0;

    let mut s = String::with_capacity(3);
    let mut exact = true;
    for i in 0..3 {
        let sx0 = (seg_box.x0 as f64 + i as f64 * slot_w).round() as u32;
        let sx1 = ((seg_box.x0 as f64 + (i + 1) as f64 * slot_w).round() as u32)
            .saturating_sub(1)
            .min(seg_box.x1);
        let slot = Rect {
            x0: sx0,
            y0: seg_box.y0,
            x1: sx1,
            y1: seg_box.y1,
        };
        if let Some(ch) = decode_7seg_digit(rgb, slot, i == 0) {
            s.push(ch);
        } else {
            exact = false;
            break;
        }
    }

    if exact && let Ok(v) = s.parse::<i32>() {
        return Some(v);
    }

    parse_stencil_lcd_count(rgb, panel)
}

fn classify_white_digit(rgb: &RgbImage, rect: Rect) -> Option<char> {
    use crate::detect::glyph::{
        SANS_NINE_TEMPLATE, SANS_TEMPLATES, SANS_ZERO_TEMPLATE, T_LEN, TH, TW, ncc,
    };

    if rect.h() as f64 / rect.w().max(1) as f64 >= 2.0 {
        return Some('1');
    }

    let mut sample = [0.0f32; T_LEN];
    let cw = rect.w() as f64;
    let ch = rect.h() as f64;

    for ty in 0..TH {
        let y0 = rect.y0 as f64 + (ty as f64 / TH as f64) * ch;
        let y1 = rect.y0 as f64 + ((ty + 1) as f64 / TH as f64) * ch;
        for tx in 0..TW {
            let x0 = rect.x0 as f64 + (tx as f64 / TW as f64) * cw;
            let x1 = rect.x0 as f64 + ((tx + 1) as f64 / TW as f64) * cw;
            let mut sum = 0.0f32;
            let mut cnt = 0.0f32;
            let py0 = y0.floor() as u32;
            let py1 = (y1.ceil() as u32).min(rect.y1 + 1);
            let px0 = x0.floor() as u32;
            let px1 = (x1.ceil() as u32).min(rect.x1 + 1);
            for py in py0..py1 {
                for px in px0..px1 {
                    let p = rgb.get_pixel(px, py).0;
                    if luma(p) > 180.0 && sat(p) < 40 {
                        sum += 1.0;
                    }
                    cnt += 1.0;
                }
            }
            sample[ty * TW + tx] = if cnt > 0.0 { sum / cnt } else { 0.0 };
        }
    }

    let mut best_ch = '0';
    let mut best_score = ncc(&sample, &SANS_ZERO_TEMPLATE);

    let nine_score = ncc(&sample, &SANS_NINE_TEMPLATE);
    if nine_score > best_score {
        best_score = nine_score;
        best_ch = '9';
    }

    for &(cell, ref tmpl) in &SANS_TEMPLATES {
        let score = ncc(&sample, tmpl);
        if score > best_score {
            best_score = score;
            if let crate::board::Cell::Number(d) = cell {
                best_ch = (b'0' + d) as char;
            }
        }
    }

    if best_score < 0.35 {
        return None;
    }
    if best_ch == '3' || best_ch == '5' {
        let mut ul = 0.0f32;
        let mut ur = 0.0f32;
        for r in 2..5 {
            for c in 0..2 {
                ul += sample[r * TW + c];
            }
            for c in 6..8 {
                ur += sample[r * TW + c];
            }
        }
        return Some(if ul > ur + 0.3 { '5' } else { '3' });
    }
    Some(best_ch)
}

/// Parses a sequence of white digits positioned to the right of a header icon `icon`.
fn read_digits_right_of_icon(
    rgb: &RgbImage,
    icon: Rect,
    max_x: u32,
    min_h_frac: f64,
    max_h_frac: f64,
) -> Option<i32> {
    let icon_h = icon.h() as f64;
    let bx0 = icon.x1.saturating_add(4);
    let bx1 = max_x.min(rgb.width());
    let by0 = (icon.y0 as f64 - icon_h * 0.25).max(0.0) as u32;
    let by1 = (icon.y1 as f64 + icon_h * 0.25).min(rgb.height() as f64) as u32;

    let comps = find_components(rgb, bx0, by0, bx1, by1, 40, |p| {
        luma(p) > 180.0 && sat(p) < 40
    });
    let mut digits = String::new();
    let mut prev_x1: Option<u32> = None;
    for (r, _) in comps {
        let rh = r.h() as f64;
        if rh < icon_h * min_h_frac || rh > icon_h * max_h_frac {
            continue;
        }
        if (r.cy() - icon.cy()).abs() > icon_h * 0.35 {
            continue;
        }
        if let Some(px1) = prev_x1 {
            // Stop before the next header icon/timer (e.g., Google's stopwatch icon).
            if r.x0.saturating_sub(px1) > (icon_h * 0.6) as u32 {
                break;
            }
        } else if r.x0.saturating_sub(icon.x1) > (icon_h * 0.9) as u32 {
            // Too far from the icon to be its counter.
            break;
        }
        digits.push(classify_white_digit(rgb, r)?);
        prev_x1 = Some(r.x1);
    }

    if digits.is_empty() || digits.len() > 4 {
        None
    } else {
        digits.parse::<i32>().ok()
    }
}

/// Parses the Google Minesweeper mine counter (white digits right of the red flag icon).
fn parse_google_mine_count(rgb: &RgbImage, grid: &Grid) -> Option<i32> {
    let y_lim = (grid.y0.round() as u32).min(rgb.height());
    if y_lim < 30 {
        return None;
    }
    let mut raw_flags = find_components(rgb, 0, 0, rgb.width(), y_lim, 120, |p| {
        p[0] > 180 && p[0] as i32 > p[1] as i32 + 80 && p[0] as i32 > p[2] as i32 + 80
    });
    // Sort top-to-bottom so each flag triangle precedes its detached lower pole/base.
    raw_flags.sort_by_key(|(r, _)| r.y0);
    // Merge smaller red bases/poles directly beneath a flag triangle (e.g. Google blue theme
    // where an orange pole splits the bright-red triangle from its red base).
    let mut flags: Vec<(Rect, usize)> = Vec::with_capacity(raw_flags.len());
    for (r, area) in raw_flags {
        if let Some((parent, p_area)) = flags.iter_mut().find(|(p, _)| {
            let h_overlap = r.x0 <= p.x1.saturating_add(12) && r.x1.saturating_add(12) >= p.x0;
            let below = r.y0 >= p.y0 && r.y0 <= p.y1.saturating_add((p.h() as f64 * 1.3) as u32);
            h_overlap && below
        }) {
            parent.x0 = parent.x0.min(r.x0);
            parent.y0 = parent.y0.min(r.y0);
            parent.x1 = parent.x1.max(r.x1);
            parent.y1 = parent.y1.max(r.y1);
            *p_area += area;
        } else {
            flags.push((r, area));
        }
    }
    for (icon, _) in flags {
        let aspect = icon.w() as f64 / icon.h().max(1) as f64;
        if !(0.6..=1.4).contains(&aspect) || icon.h() < 24 {
            continue;
        }
        // Skip hollow red stopwatch icons (white clock face in the center) so themes
        // that place the timer left of the flag counter (e.g. Google blue theme) still
        // read the flag counter instead of the timer.
        let cx0 = icon.x0 + icon.w() / 4;
        let cx1 = icon.x1.saturating_sub(icon.w() / 4).max(cx0);
        let cy0 = icon.y0 + icon.h() / 4;
        let cy1 = icon.y1.saturating_sub(icon.h() / 4).max(cy0);
        let mut white_center = 0usize;
        let mut center_total = 0usize;
        for y in cy0..=cy1 {
            for x in cx0..=cx1 {
                let p = rgb.get_pixel(x, y).0;
                if luma(p) > 200.0 && sat(p) < 40 {
                    white_center += 1;
                }
                center_total += 1;
            }
        }
        if center_total > 0 && white_center as f64 / center_total as f64 > 0.20 {
            continue;
        }
        let max_x = icon.x1.saturating_add(icon.w() * 3);
        if let Some(count) = read_digits_right_of_icon(rgb, icon, max_x, 0.25, 1.8) {
            return Some(count);
        }
    }
    None
}

/// Parses *The Clean One*'s mine counter (white digits right of the centered white mine icon).
fn parse_clean_one_mine_count(rgb: &RgbImage, grid: &Grid) -> Option<i32> {
    let h = rgb.height();
    let w = rgb.width();
    let y0 = (h as f64 * 0.03) as u32;
    let y1 = (grid.y0.max(0.0) as u32).min((h as f64 * 0.14) as u32);
    let x0 = (w as f64 * 0.30) as u32;
    let x1 = (w as f64 * 0.70) as u32;
    if y1 <= y0 + 20 || x1 <= x0 + 40 {
        return None;
    }

    let comps = find_components(rgb, x0, y0, x1, y1, 500, |p| luma(p) > 180.0 && sat(p) < 40);
    // The mine icon is the large nearly-square white symbol near the horizontal center.
    for (icon, _) in comps {
        let aspect = icon.w() as f64 / icon.h().max(1) as f64;
        if (0.8..=1.25).contains(&aspect) && icon.h() >= 30 {
            let max_x = icon.x1.saturating_add(icon.w() * 4);
            if let Some(count) = read_digits_right_of_icon(rgb, icon, max_x, 0.38, 0.78) {
                return Some(count);
            }
        }
    }
    None
}

/// Attempts to parse the remaining mine counter displayed in the board UI.
///
/// Supports:
/// - Classic red 7-segment LCD counters (`minesweeper.online`, classic Windows, etc.)
/// - Split-corner stencil red LCD counters (`asciibits.github.io/minesweeper/`)
/// - Google Minesweeper header counter (white digits right of the red flag icon)
/// - *Minesweeper - The Clean One* header counter (white digits right of the mine icon)
///
/// Returns `None` when no counter is visible or it cannot be read confidently.
pub fn detect_mine_count(rgb: &RgbImage, grid: &Grid, style: BoardStyle) -> Option<i32> {
    match style {
        BoardStyle::ClassicLight | BoardStyle::ClassicDark => parse_classic_mine_count(rgb, grid),
        BoardStyle::Google => parse_google_mine_count(rgb, grid),
        BoardStyle::CleanOne => parse_clean_one_mine_count(rgb, grid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn decodes_synthetic_7seg_digits_0_through_9_and_minus() {
        let bg = Rgb([10, 0, 0]);
        let on = Rgb([255, 0, 0]);
        let w = 24u32;
        let h = 40u32;
        let draw_seg = |img: &mut RgbImage, seg: usize| {
            let (fx0, fx1, fy0, fy1) = match seg {
                0 => (0.25, 0.75, 0.02, 0.14),
                1 => (0.76, 0.96, 0.14, 0.44),
                2 => (0.76, 0.96, 0.56, 0.86),
                3 => (0.25, 0.75, 0.86, 0.98),
                4 => (0.04, 0.24, 0.56, 0.86),
                5 => (0.04, 0.24, 0.14, 0.44),
                _ => (0.25, 0.75, 0.44, 0.56),
            };
            let x0 = (fx0 * w as f64) as u32;
            let x1 = (fx1 * w as f64) as u32;
            let y0 = (fy0 * h as f64) as u32;
            let y1 = (fy1 * h as f64) as u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, on);
                }
            }
        };

        for &(expected, pat) in &SEG_PATTERNS {
            let mut img = RgbImage::from_pixel(w, h, bg);
            for (seg, &is_on) in pat.iter().enumerate() {
                if is_on {
                    draw_seg(&mut img, seg);
                }
            }
            let slot = Rect {
                x0: 0,
                y0: 0,
                x1: w - 1,
                y1: h - 1,
            };
            assert_eq!(decode_7seg_digit(&img, slot, true), Some(expected));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_7seg_panel(
        text: &str,
        digit_w: u32,
        digit_h: u32,
        gap: u32,
        pad: u32,
        stroke: u32,
        bg: Rgb<u8>,
        on: Rgb<u8>,
        off: Option<Rgb<u8>>,
        red_frame: Option<u32>,
    ) -> RgbImage {
        let chars: Vec<char> = text.chars().collect();
        let frame = red_frame.unwrap_or(0);
        let inner_w = chars.len() as u32 * digit_w + (chars.len() as u32 - 1) * gap + pad * 2;
        let inner_h = digit_h + pad * 2;
        let total_w = inner_w + frame * 2;
        let total_h = inner_h + frame * 2;
        let canvas_w = total_w + 80;
        let canvas_h = total_h + 100;
        let ox = 10u32;
        let oy = 10u32;

        let mut img = RgbImage::from_pixel(canvas_w, canvas_h, Rgb([192, 192, 192]));
        for y in oy..oy + total_h {
            for x in ox..ox + total_w {
                let in_frame = x < ox + frame
                    || x >= ox + total_w - frame
                    || y < oy + frame
                    || y >= oy + total_h - frame;
                img.put_pixel(x, y, if in_frame { on } else { bg });
            }
        }

        let draw_rect = |img: &mut RgbImage, x0: u32, y0: u32, x1: u32, y1: u32, c: Rgb<u8>| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };

        for (idx, ch) in chars.into_iter().enumerate() {
            let pat = SEG_PATTERNS
                .iter()
                .find(|&&(c, _)| c == ch)
                .expect("valid 7seg char")
                .1;
            let dx = ox + frame + pad + idx as u32 * (digit_w + gap);
            let dy = oy + frame + pad;
            let mid_y = dy + (digit_h - stroke) / 2;

            let segs = [
                (dx + stroke, dy, dx + digit_w - stroke, dy + stroke), // a
                (dx + digit_w - stroke, dy + stroke, dx + digit_w, mid_y), // b
                (
                    dx + digit_w - stroke,
                    mid_y + stroke,
                    dx + digit_w,
                    dy + digit_h - stroke,
                ), // c
                (
                    dx + stroke,
                    dy + digit_h - stroke,
                    dx + digit_w - stroke,
                    dy + digit_h,
                ), // d
                (dx, mid_y + stroke, dx + stroke, dy + digit_h - stroke), // e
                (dx, dy + stroke, dx + stroke, mid_y),                 // f
                (dx + stroke, mid_y, dx + digit_w - stroke, mid_y + stroke), // g
            ];

            for (seg_idx, &(x0, y0, x1, y1)) in segs.iter().enumerate() {
                if pat[seg_idx] {
                    draw_rect(&mut img, x0, y0, x1, y1, on);
                } else if let Some(off_color) = off {
                    draw_rect(&mut img, x0, y0, x1, y1, off_color);
                }
            }
        }
        img
    }

    fn dummy_grid_below(y0: f64, width: u32) -> Grid {
        Grid {
            x0: 10.0,
            y0,
            cell_w: 20.0,
            cell_h: 20.0,
            cols: ((width.saturating_sub(20)) / 20).max(8) as usize,
            rows: 8,
            line_contrast: 4.0,
        }
    }

    #[test]
    fn decodes_all_000_through_999_unframed_with_dim_off_segments() {
        let bg = Rgb([0, 0, 0]);
        let on = Rgb([255, 16, 16]);
        let off = Rgb([96, 12, 12]);
        for n in 0..=999 {
            let text = format!("{n:03}");
            let img = render_7seg_panel(&text, 16, 28, 3, 2, 3, bg, on, Some(off), None);
            let grid = dummy_grid_below(50.0, img.width());
            assert_eq!(
                parse_classic_mine_count(&img, &grid),
                Some(n),
                "failed to decode unframed {text}"
            );
        }
    }

    #[test]
    fn decodes_tight_unframed_008_and_888_without_frame_peeling() {
        // Thick strokes, 1px gaps, bright red + dim off segments (matches mso_light_full.webp).
        let bg = Rgb([5, 0, 0]);
        let on = Rgb([235, 18, 24]);
        let off = Rgb([95, 15, 15]);
        for (n, text) in [(8, "008"), (88, "088"), (888, "888"), (0, "000")] {
            let img = render_7seg_panel(text, 16, 28, 1, 1, 4, bg, on, Some(off), None);
            let grid = dummy_grid_below(48.0, img.width());
            assert_eq!(
                parse_classic_mine_count(&img, &grid),
                Some(n),
                "tight unframed {text} must not be peeled as a red frame"
            );
        }
    }

    #[test]
    fn decodes_framed_red_border_counters_with_dark_gray_bg() {
        // Solid red outer frame enclosing a dark gray moat (matches random_dark_1 / random_dark_2).
        let bg = Rgb([34, 34, 34]);
        let on = Rgb([240, 20, 20]);
        let off = Rgb([72, 22, 22]);
        for n in [0, 1, 3, 8, 10, 18, 42, 99, 123, 456, 789, 888, 999] {
            let text = format!("{n:03}");
            let img = render_7seg_panel(&text, 18, 32, 4, 6, 3, bg, on, Some(off), Some(3));
            let grid = dummy_grid_below(70.0, img.width());
            assert_eq!(
                parse_classic_mine_count(&img, &grid),
                Some(n),
                "failed to decode framed {text}"
            );
        }
    }

    #[test]
    fn decodes_negative_7seg_counters() {
        let bg = Rgb([0, 0, 0]);
        let on = Rgb([255, 0, 0]);
        let off = Rgb([85, 8, 8]);
        for n in [1, 5, 9, 10, 42, 99] {
            let text = format!("-{n:02}");
            let img = render_7seg_panel(&text, 16, 28, 3, 2, 3, bg, on, Some(off), None);
            let grid = dummy_grid_below(50.0, img.width());
            assert_eq!(
                parse_classic_mine_count(&img, &grid),
                Some(-n),
                "failed to decode negative {text}"
            );
        }
    }

    #[test]
    fn classifies_white_sans_header_digits_0_through_9() {
        use crate::detect::glyph::{
            SANS_NINE_TEMPLATE, SANS_TEMPLATES, SANS_ZERO_TEMPLATE, T_LEN, TH, TW,
        };
        let render = |tmpl: &[f32; T_LEN]| -> RgbImage {
            let scale = 3u32;
            RgbImage::from_fn(TW as u32 * scale, TH as u32 * scale, |x, y| {
                let tx = (x / scale) as usize;
                let ty = (y / scale) as usize;
                if tmpl[ty * TW + tx] > 0.5 {
                    Rgb([245, 245, 245])
                } else {
                    Rgb([20, 20, 20])
                }
            })
        };

        let mut cases: Vec<(char, &[f32; T_LEN])> = vec![('0', &SANS_ZERO_TEMPLATE)];
        for (idx, (_, tmpl)) in SANS_TEMPLATES.iter().enumerate() {
            cases.push(((b'1' + idx as u8) as char, tmpl));
        }
        cases.push(('9', &SANS_NINE_TEMPLATE));

        for (expected, tmpl) in cases {
            let img = render(tmpl);
            let rect = Rect {
                x0: 0,
                y0: 0,
                x1: img.width() - 1,
                y1: img.height() - 1,
            };
            assert_eq!(
                classify_white_digit(&img, rect),
                Some(expected),
                "white header digit mismatch for {expected}"
            );
        }
    }
}
