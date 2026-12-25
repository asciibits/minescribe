use image::RgbImage;

use crate::detect::grid::Grid;

/// Recognized visual family of a Minesweeper board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardStyle {
    /// Classic light gray beveled theme (`minesweeper.online` light, Windows classic, etc.).
    ClassicLight,
    /// Classic dark gray beveled theme (`minesweeper.online` dark, `asciibits` dark, etc.).
    ClassicDark,
    /// Google Minesweeper alternating green/tan checkerboard theme.
    Google,
    /// *Minesweeper - The Clean One* (borderless merged blobs, monochrome digits).
    CleanOne,
}

impl BoardStyle {
    /// Returns a stable lowercase identifier for this board style.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClassicLight => "classic-light",
            Self::ClassicDark => "classic-dark",
            Self::Google => "google",
            Self::CleanOne => "clean-one",
        }
    }
}

impl std::fmt::Display for BoardStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Classifies the visual style of a board given a detected edge-based [`Grid`].
pub fn classify_grid_style(rgb: &RgbImage, grid: &Grid) -> BoardStyle {
    let mut sum_luma = 0.0f64;
    let mut sum_green_tan = 0usize;
    let mut count = 0usize;

    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let (x, y, w, h) = grid.cell_rect(row, col, 0.12);
            if w == 0 || h == 0 {
                continue;
            }
            // Sample near corner of the interior to avoid digits in the center.
            let p = rgb.get_pixel(x, y);
            let [r, g, b] = p.0;
            let luma = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
            sum_luma += luma;

            let is_google_green = g as i32 > r as i32 + 12 && g as i32 > b as i32 + 45;
            let is_google_blue = b as i32 > g as i32 + 40 && g as i32 > r as i32 + 20 && b > 140;
            let is_google_tan = r as i32 > g as i32 + 10
                && g as i32 > b as i32 + 10
                && r > 170
                && g > 140
                && b > 100;
            if is_google_green || is_google_blue || is_google_tan {
                sum_green_tan += 1;
            }
            count += 1;
        }
    }

    if count == 0 {
        return BoardStyle::ClassicLight;
    }

    if sum_green_tan as f64 / count as f64 > 0.65 {
        return BoardStyle::Google;
    }

    let mean_luma = sum_luma / count as f64;
    if mean_luma < 120.0 {
        BoardStyle::ClassicDark
    } else {
        BoardStyle::ClassicLight
    }
}
