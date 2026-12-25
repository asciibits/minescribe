use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use minescribe_core::{AsciiOptions, render_board_with_options};

#[derive(Debug, Parser)]
#[command(name = "minescribe", version, about)]
struct Cli {
    /// Path to an image containing a Minesweeper board.
    input: PathBuf,

    /// Optional path to write the ASCII output to instead of stdout.
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Insert a single space between adjacent cells in each row.
    #[arg(long)]
    spaced: bool,

    /// Wrap the ASCII board in a `+---+` border.
    #[arg(long)]
    bordered: bool,

    /// Print detected metadata (dimensions, style, mine count) to stderr.
    #[arg(long)]
    info: bool,

    /// Output JSON with per-cell candidate confidence distributions instead of ASCII.
    #[arg(long)]
    json: bool,

    /// Optional directory to write intermediate debug visualization images into.
    #[arg(long)]
    debug_dir: Option<PathBuf>,
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fs::read(&cli.input)?;

    if let Some(debug_dir) = &cli.debug_dir {
        fs::create_dir_all(debug_dir)?;
        let image = minescribe_core::image::load_from_memory(&bytes)?;
        let debug = minescribe_core::detect::analyze_image(&image);
        match (&debug.grid, &debug.style) {
            (Some(grid), Some(style)) => {
                let mines = debug
                    .mine_count
                    .map_or_else(|| "none".to_owned(), |n| n.to_string());
                eprintln!(
                    "detected grid: {}x{} (cell {:.2}x{:.2}px at {:.1},{:.1}, contrast {:.2}, style {}, mines {})",
                    grid.cols,
                    grid.rows,
                    grid.cell_w,
                    grid.cell_h,
                    grid.x0,
                    grid.y0,
                    grid.line_contrast,
                    style,
                    mines
                );
                let overlay = minescribe_core::detect::render_grid_overlay(&image, grid);
                let stem = cli
                    .input
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("input");
                let out_path = debug_dir.join(format!("{stem}_grid.png"));
                overlay.save(&out_path)?;
                eprintln!("wrote debug overlay: {}", out_path.display());
            }
            _ => {
                eprintln!("no edge-based grid detected");
            }
        }
        return Ok(());
    }

    if cli.json {
        let result = minescribe_core::parse_image_bytes_with_confidence(&bytes)?;
        if cli.info {
            let mines = result
                .mine_count
                .map_or_else(|| "none".to_owned(), |n| n.to_string());
            eprintln!(
                "board: {}x{}, style: {}, mines: {}",
                result.board.width(),
                result.board.height(),
                result.style,
                mines
            );
        }
        let json = result.to_json();
        if let Some(output_path) = cli.output {
            fs::write(output_path, json)?;
        } else {
            println!("{json}");
        }
        return Ok(());
    }

    let parsed = minescribe_core::parse_image_bytes(&bytes)?;
    if cli.info {
        let mines = parsed
            .mine_count
            .map_or_else(|| "none".to_owned(), |n| n.to_string());
        eprintln!(
            "board: {}x{}, style: {}, mines: {}",
            parsed.board.width(),
            parsed.board.height(),
            parsed.style,
            mines
        );
    }

    let options = AsciiOptions {
        spaced: cli.spaced,
        bordered: cli.bordered,
        ..AsciiOptions::default()
    };
    let body = render_board_with_options(&parsed.board, &options);
    let ascii = match parsed.mine_count {
        Some(n) => format!("mines: {n}\n{body}"),
        None => body,
    };

    if let Some(output_path) = cli.output {
        fs::write(output_path, ascii)?;
    } else {
        println!("{ascii}");
    }

    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
