//! Batch-evaluates a directory of Minesweeper screenshots using automatic sanity invariants.
//!
//! Usage:
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/corpus
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/fixtures
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/fixtures --confusion
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/corpus --confusion

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::RgbImage;
use minescribe_core::detect::{BoardStyle, classify, glyph, grid, style};
use minescribe_core::{Board, Cell, ConfidenceBoard, parse_image_bytes_with_confidence};

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];

fn collect_images(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_images(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && IMAGE_EXTS.contains(&ext.to_ascii_lowercase().as_str())
        {
            out.push(path);
        }
    }
}

fn is_mine_capable(cell: Cell) -> bool {
    matches!(
        cell,
        Cell::Hidden | Cell::Flagged | Cell::Mine | Cell::Unknown
    )
}

fn check_invariants(board: &Board) -> (usize, usize, usize) {
    let w = board.width();
    let h = board.height();
    let mut starved = 0usize;
    let mut overflagged = 0usize;
    let mut unknowns = 0usize;

    for r in 0..h {
        for c in 0..w {
            let Some(cell) = board.get(r, c) else {
                continue;
            };
            if cell == Cell::Unknown {
                unknowns += 1;
                continue;
            }
            let Cell::Number(n) = cell else {
                continue;
            };

            let mut capable = 0u8;
            let mut flags = 0u8;
            let r0 = r.saturating_sub(1);
            let r1 = (r + 1).min(h - 1);
            let c0 = c.saturating_sub(1);
            let c1 = (c + 1).min(w - 1);
            for nr in r0..=r1 {
                for nc in c0..=c1 {
                    if nr == r && nc == c {
                        continue;
                    }
                    if let Some(ncell) = board.get(nr, nc) {
                        if is_mine_capable(ncell) {
                            capable += 1;
                        }
                        if matches!(ncell, Cell::Flagged | Cell::Mine) {
                            flags += 1;
                        }
                    }
                }
            }
            if capable < n {
                starved += 1;
            }
            if flags > n {
                overflagged += 1;
            }
        }
    }

    (starved, overflagged, unknowns)
}

struct RowReport {
    name: String,
    severity: usize,
    line: String,
    style: Option<String>,
    ok: bool,
    clean: bool,
    has_mines: bool,
    has_invariants: bool,
}

fn cell_label(cell: Cell) -> char {
    match cell {
        Cell::Number(n @ 1..=8) => (b'0' + n) as char,
        Cell::Empty => '0',
        Cell::Hidden => '.',
        Cell::Flagged => 'f',
        Cell::Mine => '*',
        Cell::Unknown | Cell::Number(_) => '?',
    }
}

fn char_to_cell(ch: char) -> Cell {
    match ch {
        '1'..='8' => Cell::Number(ch as u8 - b'0'),
        '0' => Cell::Empty,
        '.' => Cell::Hidden,
        'f' => Cell::Flagged,
        '*' => Cell::Mine,
        _ => Cell::Unknown,
    }
}

fn load_golden_board(img_path: &Path) -> Option<Vec<Vec<Cell>>> {
    let txt_path = img_path.with_extension("txt");
    let text = fs::read_to_string(txt_path).ok()?;
    let rows: Vec<Vec<Cell>> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("mines:"))
        .map(|l| l.chars().map(char_to_cell).collect())
        .collect();
    if rows.is_empty() || rows[0].is_empty() {
        return None;
    }
    Some(rows)
}

fn cell_bg(rgb: &RgbImage, x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    for px in x..x + w {
        for &py in &[y, y + h - 1] {
            let p = rgb.get_pixel(px, py).0;
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    for py in y + 1..y + h - 1 {
        for &px in &[x, x + w - 1] {
            let p = rgb.get_pixel(px, py).0;
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let m = rs.len() / 2;
    [rs[m], gs[m], bs[m]]
}

fn pct(sorted: &[f32], num: usize, den: usize) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (sorted.len() * num) / den;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Default)]
struct ConfusionStats {
    // Pipeline-level ground-truth stats (when sibling .txt exists).
    gt_total: usize,
    gt_exact: usize,
    gt_by_class: BTreeMap<char, (usize, usize)>, // class -> (total, correct)
    gt_confusion: BTreeMap<(char, char), usize>, // (expected, predicted) -> count

    // Raw shape-only stats (classic + google digits/mines with sibling .txt).
    shape_scores_by_class: BTreeMap<char, Vec<f32>>,
    shape_confusion: BTreeMap<(char, char), usize>, // (expected, raw_shape_pred) -> count
    shape_total: usize,
    shape_exact: usize,

    // Unsupervised corpus-wide stats (works with or without .txt).
    pred_probs_by_class: BTreeMap<char, Vec<f32>>,
    pred_shape_by_class: BTreeMap<char, (usize, usize)>, // class -> (total, shape_used)
    style_cells: BTreeMap<String, (usize, usize, usize)>, // style -> (total, low_conf, unk)
}

impl ConfusionStats {
    fn record_unsupervised(&mut self, cb: &ConfidenceBoard) {
        let style_entry = self.style_cells.entry(cb.style.to_string()).or_default();
        for est in &cb.estimates {
            let label = cell_label(est.cell);
            let top_p = est.top_probability();
            style_entry.0 += 1;
            if top_p < 0.80 {
                style_entry.1 += 1;
            }
            if est.cell == Cell::Unknown {
                style_entry.2 += 1;
            }
            self.pred_probs_by_class
                .entry(label)
                .or_default()
                .push(top_p);
            let used_shape = matches!(est.cell, Cell::Number(_) | Cell::Mine)
                && (est.candidates.len() > 1 || top_p > 0.66);
            let sc = self.pred_shape_by_class.entry(label).or_default();
            sc.0 += 1;
            if used_shape {
                sc.1 += 1;
            }
        }
    }

    fn record_golden(&mut self, img_path: &Path, bytes: &[u8], cb: &ConfidenceBoard) {
        let Some(golden) = load_golden_board(img_path) else {
            return;
        };
        let gh = golden.len();
        let gw = golden[0].len();
        if cb.board.height() != gh || cb.board.width() != gw {
            return;
        }
        for (r, grow) in golden.iter().enumerate() {
            for (c, &expected) in grow.iter().enumerate() {
                let Some(pred) = cb.board.get(r, c) else {
                    continue;
                };
                let el = cell_label(expected);
                let pl = cell_label(pred);
                self.gt_total += 1;
                let entry = self.gt_by_class.entry(el).or_default();
                entry.0 += 1;
                if pred == expected {
                    self.gt_exact += 1;
                    entry.1 += 1;
                } else {
                    *self.gt_confusion.entry((el, pl)).or_insert(0) += 1;
                }
            }
        }

        // Also gather raw shape-only NCC scores & confusion on classic/google boards.
        let Ok(dyn_img) = minescribe_core::image::load_from_memory(bytes) else {
            return;
        };
        let rgb = dyn_img.to_rgb8();
        let Some(g) = grid::find_grid_by_edges(&rgb) else {
            return;
        };
        let st = style::classify_grid_style(&rgb, &g);
        if !matches!(
            st,
            BoardStyle::ClassicLight | BoardStyle::ClassicDark | BoardStyle::Google
        ) {
            return;
        }
        let Ok((_, fg, _)) = classify::classify_grid_board_with_confidence(&rgb, &g, st) else {
            return;
        };
        if fg.rows != gh || fg.cols != gw {
            return;
        }
        let (inset, min_dist) = match st {
            BoardStyle::ClassicLight => (0.10, 42.0),
            BoardStyle::ClassicDark => (0.10, 35.0),
            BoardStyle::Google => (0.14, 42.0),
            BoardStyle::CleanOne => return,
        };
        for (r, grow) in golden.iter().enumerate() {
            for (c, &expected) in grow.iter().enumerate() {
                if !matches!(expected, Cell::Number(_) | Cell::Mine) {
                    continue;
                }
                let (x, y, w, h) = fg.cell_rect(r, c, inset);
                if w < 4 || h < 4 {
                    continue;
                }
                let bg = cell_bg(&rgb, x, y, w, h);
                let matched = match st {
                    BoardStyle::ClassicLight | BoardStyle::ClassicDark => {
                        glyph::classify_classic_shape_multi(&rgb, x, y, w, h, bg, min_dist)
                            .map(|(m, _, _)| m)
                    }
                    BoardStyle::Google => {
                        glyph::classify_sans_shape_with_scores(&rgb, x, y, w, h, bg, min_dist)
                    }
                    BoardStyle::CleanOne => None,
                };
                if let Some((pred, score, _, _)) = matched {
                    let el = cell_label(expected);
                    let pl = cell_label(pred);
                    self.shape_scores_by_class
                        .entry(el)
                        .or_default()
                        .push(score);
                    self.shape_total += 1;
                    if pred == expected {
                        self.shape_exact += 1;
                    } else {
                        *self.shape_confusion.entry((el, pl)).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    fn print_report(&mut self) {
        println!();
        println!("=== Shape & Confidence Coverage (All Parsed Boards) ===");
        println!("style           cells    low(<0.80)   unknown");
        for (style_name, (total, low, unk)) in &self.style_cells {
            println!(
                "{style_name:<14} {total:>6}   {low:>5} ({:>4.1}%)   {unk:>5}",
                100.0 * *low as f64 / (*total).max(1) as f64
            );
        }
        println!();
        println!("class   count   shape_used    p10    p50    p90");
        for (&label, probs) in &mut self.pred_probs_by_class {
            probs.sort_by(f32::total_cmp);
            let &(tot, used) = self.pred_shape_by_class.get(&label).unwrap_or(&(0, 0));
            let shape_col = if matches!(label, '1'..='8' | '*') {
                format!("{:>5.1}%", 100.0 * used as f64 / tot.max(1) as f64)
            } else {
                "   n/a".to_owned()
            };
            println!(
                "  {label}    {tot:>6}       {shape_col}  {:>5.3}  {:>5.3}  {:>5.3}",
                pct(probs, 10, 100),
                pct(probs, 50, 100),
                pct(probs, 90, 100),
            );
        }

        if self.gt_total > 0 {
            println!();
            println!(
                "=== Ground-Truth Accuracy ({}/{} = {:.2}%) ===",
                self.gt_exact,
                self.gt_total,
                100.0 * self.gt_exact as f64 / self.gt_total as f64
            );
            println!("class   total   exact   accuracy");
            for (&label, &(tot, ok)) in &self.gt_by_class {
                println!(
                    "  {label}    {tot:>6}  {ok:>6}     {:>5.2}%",
                    100.0 * ok as f64 / tot.max(1) as f64
                );
            }
            if !self.gt_confusion.is_empty() {
                println!("pipeline confusion pairs (expected -> predicted: count):");
                let mut pairs: Vec<_> = self.gt_confusion.iter().collect();
                pairs.sort_by(|a, b| b.1.cmp(a.1));
                for ((exp, pred), cnt) in pairs {
                    println!("  {exp} -> {pred}: {cnt}");
                }
            }
        }

        if self.shape_total > 0 {
            println!();
            println!(
                "=== Raw Shape-Only NCC ({}/{} = {:.2}% exact before color/fallback) ===",
                self.shape_exact,
                self.shape_total,
                100.0 * self.shape_exact as f64 / self.shape_total as f64
            );
            println!("class   count     p10    p25    p50    p75    p90");
            let mut all_scores = Vec::new();
            for (&label, scores) in &mut self.shape_scores_by_class {
                scores.sort_by(f32::total_cmp);
                all_scores.extend_from_slice(scores);
                println!(
                    "  {label}    {:>6}   {:>5.3}  {:>5.3}  {:>5.3}  {:>5.3}  {:>5.3}",
                    scores.len(),
                    pct(scores, 10, 100),
                    pct(scores, 25, 100),
                    pct(scores, 50, 100),
                    pct(scores, 75, 100),
                    pct(scores, 90, 100),
                );
            }
            all_scores.sort_by(f32::total_cmp);
            println!(
                " ALL   {:>6}   {:>5.3}  {:>5.3}  {:>5.3}  {:>5.3}  {:>5.3}",
                all_scores.len(),
                pct(&all_scores, 10, 100),
                pct(&all_scores, 25, 100),
                pct(&all_scores, 50, 100),
                pct(&all_scores, 75, 100),
                pct(&all_scores, 90, 100),
            );
            if !self.shape_confusion.is_empty() {
                println!("raw shape confusion pairs (expected -> predicted: count):");
                let mut pairs: Vec<_> = self.shape_confusion.iter().collect();
                pairs.sort_by(|a, b| b.1.cmp(a.1));
                for ((exp, pred), cnt) in pairs.into_iter().take(20) {
                    println!("  {exp} -> {pred}: {cnt}");
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let show_confusion = args.iter().any(|a| a == "--confusion");
    let target = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map_or("tests/corpus", String::as_str);
    let root = Path::new(target);
    let mut files = Vec::new();
    collect_images(root, &mut files);
    files.sort();

    if files.is_empty() {
        eprintln!("no images found in {}", root.display());
        return;
    }

    let mut reports = Vec::with_capacity(files.len());
    let mut by_style: BTreeMap<String, usize> = BTreeMap::new();
    let mut confusion = ConfusionStats::default();

    for path in &files {
        let name = path
            .strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string();
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(err) => {
                reports.push(RowReport {
                    name: name.clone(),
                    severity: usize::MAX,
                    line: format!("FAIL  {name:<36} read error: {err}"),
                    style: None,
                    ok: false,
                    clean: false,
                    has_mines: false,
                    has_invariants: false,
                });
                continue;
            }
        };

        match parse_image_bytes_with_confidence(&bytes) {
            Ok(cb) => {
                if show_confusion {
                    confusion.record_unsupervised(&cb);
                    confusion.record_golden(path, &bytes, &cb);
                }
                let (starved, overflagged, unknowns) = check_invariants(&cb.board);
                let low_conf = cb
                    .estimates
                    .iter()
                    .filter(|e| e.top_probability() < 0.80)
                    .count();
                let has_invariants = starved > 0 || overflagged > 0;
                let clean = !has_invariants && unknowns == 0;
                let style_str = cb.style.to_string();
                *by_style.entry(style_str.clone()).or_insert(0) += 1;

                let mines_str = match cb.mine_count {
                    Some(n) => format!("{n:>4}"),
                    None => "none".to_owned(),
                };
                let status = if clean { "OK  " } else { "WARN" };
                let severity = starved * 100 + overflagged * 100 + unknowns * 10 + low_conf;

                let line = format!(
                    "{status}  {name:<36} {:>2}x{:<2}  {style_str:<13}  mines={mines_str}  starved={starved}  over={overflagged}  unk={unknowns}  low={low_conf}",
                    cb.board.width(),
                    cb.board.height()
                );

                reports.push(RowReport {
                    name,
                    severity,
                    line,
                    style: Some(style_str),
                    ok: true,
                    clean,
                    has_mines: cb.mine_count.is_some(),
                    has_invariants,
                });
            }
            Err(err) => {
                reports.push(RowReport {
                    name: name.clone(),
                    severity: usize::MAX - 1,
                    line: format!("FAIL  {name:<36} {err}"),
                    style: None,
                    ok: false,
                    clean: false,
                    has_mines: false,
                    has_invariants: false,
                });
            }
        }
    }

    // Sort worst-first so clusters of issues float to the top.
    reports.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.name.cmp(&b.name))
    });

    for r in &reports {
        println!("{}", r.line);
    }

    let total = reports.len();
    let parsed = reports.iter().filter(|r| r.ok).count();
    let failed = total - parsed;
    let clean = reports.iter().filter(|r| r.clean).count();
    let inv = reports.iter().filter(|r| r.has_invariants).count();
    let with_mines = reports.iter().filter(|r| r.has_mines).count();

    println!();
    println!(
        "summary: {total} images | {parsed} parsed | {failed} failed | {clean} clean | {inv} invariant warnings | {with_mines} with mine_count"
    );
    if !by_style.is_empty() {
        let styles: Vec<String> = by_style
            .iter()
            .filter(|(k, _)| !k.is_empty())
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        println!("styles:  {}", styles.join(", "));
    }
    if show_confusion {
        confusion.print_report();
    }
    let _ = reports.iter().filter(|r| r.style.is_some()).count();
}
