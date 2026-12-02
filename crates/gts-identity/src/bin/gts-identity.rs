use clap::{Parser, Subcommand};
use gts_identity::{
    ReviewClaim, WorkLease, WorkLeaseClaim, WorkLeaseUse, generate_keys, sign_review,
    sign_work_lease, sign_work_lease_use, signing_key_from_pem, verify_review, verify_work_lease,
    verify_work_lease_use,
};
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
    SignLease {
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        claim: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    UseLease {
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        lease: PathBuf,
        #[arg(long)]
        used_at: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    VerifyLease {
        lease: PathBuf,
        #[arg(long)]
        json: bool,
    },
    VerifyLeaseUse {
        lease: PathBuf,
        proof: PathBuf,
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
            let attestation: gts_identity::ReviewAttestation = read_json(&attestation)?;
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
        Command::SignLease { key, claim, out } => {
            let key_text = read_text(&key)?;
            let signing = signing_key_from_pem(&key_text).map_err(|error| error.to_string())?;
            let claim: WorkLeaseClaim = read_json(&claim)?;
            let lease = sign_work_lease(&signing, claim).map_err(|error| error.to_string())?;
            emit_json(lease, out)?;
        }
        Command::UseLease {
            key,
            lease,
            used_at,
            out,
        } => {
            let key_text = read_text(&key)?;
            let signing = signing_key_from_pem(&key_text).map_err(|error| error.to_string())?;
            let lease: WorkLease = read_json(&lease)?;
            let used_at = used_at.unwrap_or_else(now);
            let proof = sign_work_lease_use(&signing, &lease, &used_at)
                .map_err(|error| error.to_string())?;
            emit_json(proof, out)?;
        }
        Command::VerifyLease { lease, json } => {
            let lease: WorkLease = read_json(&lease)?;
            verify_work_lease(&lease).map_err(|error| error.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&lease.claim).map_err(|error| error.to_string())?
                );
            } else {
                println!("verified {}", lease.claim.lease_id);
            }
        }
        Command::VerifyLeaseUse { lease, proof, json } => {
            let lease: WorkLease = read_json(&lease)?;
            let proof: WorkLeaseUse = read_json(&proof)?;
            verify_work_lease_use(&lease, &proof).map_err(|error| error.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "lease_id": lease.claim.lease_id,
                        "node": proof.node,
                        "round": proof.round,
                        "used_at": proof.used_at,
                    }))
                    .map_err(|error| error.to_string())?
                );
            } else {
                println!("verified {}", lease.claim.lease_id);
            }
        }
    }
    Ok(())
}

fn now() -> String {
    let value = time::OffsetDateTime::now_utc();
    let value = value.replace_nanosecond(0).unwrap_or(value);
    value
        .format(&time::format_description::well_known::Rfc3339)
        .expect("RFC3339 timestamp")
}

fn read_text(path: &PathBuf) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &PathBuf) -> Result<T, String> {
    let text = read_text(path)?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn emit_json<T: serde::Serialize>(value: T, out: Option<PathBuf>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?;
    match out {
        Some(path) => write_new(&path, &bytes, false),
        None => {
            println!("{}", String::from_utf8_lossy(&bytes));
            Ok(())
        }
    }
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
