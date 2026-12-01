use clap::{Parser, Subcommand};
use gts_identity::{ReviewClaim, generate_keys, sign_review, signing_key_from_pem, verify_review};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use zeroize::Zeroizing;

#[derive(Debug, Parser)]
#[command(name = "gts-identity", about = "goodtime-spec principal identity tool")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Keygen {
        #[arg(long)]
        private: PathBuf,
        #[arg(long)]
        public: PathBuf,
    },
    SignReview {
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        claim: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    VerifyReview {
        attestation: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Keygen { private, public } => {
            let keys = generate_keys().map_err(|error| error.to_string())?;
            write_new(&private, keys.private_pem.as_bytes(), true)?;
            write_new(&public, keys.public_pem.as_bytes(), false)?;
            println!("{}", public.display());
        }
        Command::SignReview { key, claim, out } => {
            let key_text = Zeroizing::new(
                fs::read_to_string(&key).map_err(|error| format!("{}: {error}", key.display()))?,
            );
            let signing = signing_key_from_pem(&key_text).map_err(|error| error.to_string())?;
            let claim_text = fs::read_to_string(&claim)
                .map_err(|error| format!("{}: {error}", claim.display()))?;
            let claim: ReviewClaim =
                serde_json::from_str(&claim_text).map_err(|error| format!("claim: {error}"))?;
            let attestation = sign_review(&signing, claim).map_err(|error| error.to_string())?;
            let bytes =
                serde_json::to_vec_pretty(&attestation).map_err(|error| error.to_string())?;
            match out {
                Some(path) => write_new(&path, &bytes, false)?,
                None => println!("{}", String::from_utf8_lossy(&bytes)),
            }
        }
        Command::VerifyReview { attestation, json } => {
            let text = fs::read_to_string(&attestation)
                .map_err(|error| format!("{}: {error}", attestation.display()))?;
            let attestation: gts_identity::ReviewAttestation =
                serde_json::from_str(&text).map_err(|error| format!("attestation: {error}"))?;
            verify_review(&attestation).map_err(|error| error.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&attestation.claim)
                        .map_err(|error| error.to_string())?
                );
            } else {
                println!("verified {}", attestation.claim.principal);
            }
        }
    }
    Ok(())
}

fn write_new(path: &PathBuf, bytes: &[u8], private: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    let mut file = options
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    let _ = private;
    Ok(())
}
