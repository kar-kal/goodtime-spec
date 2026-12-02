use clap::Parser;
use gts_verify::verify_bundle;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "gts-verify",
    about = "Standalone goodtime-spec bundle verifier"
)]
struct Cli {
    bundle: PathBuf,
    #[arg(long)]
    public_key: Option<PathBuf>,
    #[arg(long)]
    authority_key: Option<PathBuf>,
    #[arg(long)]
    checkpoint: Option<PathBuf>,
    #[arg(long = "witness")]
    witnesses: Vec<PathBuf>,
    #[arg(long = "witness-threshold", default_value_t = 0)]
    witness_threshold: usize,
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result =
        match (cli.authority_key.as_deref(), cli.checkpoint.as_deref()) {
            (Some(authority), Some(checkpoint)) => gts_verify::Verifier::new(&cli.root)
                .verify_trusted_with_checkpoint(
                    &cli.bundle,
                    cli.public_key.as_deref(),
                    authority,
                    checkpoint,
                ),
            (Some(authority), None) => gts_verify::Verifier::new(&cli.root).verify_trusted(
                &cli.bundle,
                cli.public_key.as_deref(),
                authority,
            ),
            (None, Some(checkpoint)) => gts_verify::Verifier::new(&cli.root)
                .verify_with_checkpoint(&cli.bundle, cli.public_key.as_deref(), checkpoint),
            (None, None) => verify_bundle(&cli.root, &cli.bundle, cli.public_key.as_deref()),
        };
    match result {
        Ok(report) => {
            let text = if cli.json {
                serde_json::to_string_pretty(&report)
            } else {
                serde_json::to_string(&report)
            };
            match text {
                Ok(text) => {
                    println!("{text}");
                    if report.ok {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(error) => {
                    eprintln!("FAIL: {error}");
                    ExitCode::from(2)
                }
            }
        }
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::from(1)
        }
    }
}
