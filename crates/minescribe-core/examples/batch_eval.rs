//! Batch-evaluates a directory of Minesweeper screenshots using automatic sanity invariants.
//!
//! Usage:
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/corpus
//!   cargo run --release -p minescribe-core --example batch_eval -- tests/fixtures

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use minescribe_core::{Board, Cell, parse_image_bytes_with_confidence};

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

fn main() {
    let target = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "tests/corpus".to_owned());
    let root = Path::new(&target);
    let mut files = Vec::new();
    collect_images(root, &mut files);
    files.sort();

    if files.is_empty() {
        eprintln!("no images found in {}", root.display());
        return;
    }

    let mut reports = Vec::with_capacity(files.len());
    let mut by_style: BTreeMap<String, usize> = BTreeMap::new();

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
    let _ = reports.iter().filter(|r| r.style.is_some()).count();
}
