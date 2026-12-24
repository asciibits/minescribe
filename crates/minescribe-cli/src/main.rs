use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "minescribe", version, about)]
struct Cli {
    /// Path to an image containing a Minesweeper board.
    input: PathBuf,

    /// Optional path to write the ASCII output to instead of stdout.
    #[arg(short, long)]
    output: Option<PathBuf>,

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
                eprintln!(
                    "detected grid: {}x{} (cell {:.2}x{:.2}px at {:.1},{:.1}, contrast {:.2}, style {:?})",
                    grid.cols,
                    grid.rows,
                    grid.cell_w,
                    grid.cell_h,
                    grid.x0,
                    grid.y0,
                    grid.line_contrast,
                    style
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

    let ascii = minescribe_core::transcribe_image_bytes(&bytes)?;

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
