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
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fs::read(&cli.input)?;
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
