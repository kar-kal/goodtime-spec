//! Multi-run authority composition over isolated run roots and a shared key.

use gts_kernel::App;
use gts_model::{Profile, RunKind};
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

const AUTHORITY_PRIVATE: &str = "authority.pk8.pem";
const AUTHORITY_PUBLIC: &str = "authority.spki.pem";
const RUNS_DIR: &str = "runs";

#[derive(Debug, thiserror::Error)]
pub enum AuthorityError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    App(#[from] gts_kernel::AppError),
    #[error(transparent)]
    Identity(#[from] gts_identity::IdentityError),
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthorityRun {
    pub name: String,
    pub slug: String,
    pub root: PathBuf,
}

pub struct MultiRunAuthority {
    base: PathBuf,
    private_key: PathBuf,
    public_key: PathBuf,
}

impl MultiRunAuthority {
    pub fn open(base: impl Into<PathBuf>) -> Result<Self, AuthorityError> {
        let base = base.into();
        std::fs::create_dir_all(base.join(RUNS_DIR))
            .map_err(|error| AuthorityError::Io(format!("authority root: {error}")))?;
        let base = base
            .canonicalize()
            .map_err(|error| AuthorityError::Io(format!("authority root: {error}")))?;
        let private_key = base.join(AUTHORITY_PRIVATE);
        let public_key = base.join(AUTHORITY_PUBLIC);
        match (private_key.is_file(), public_key.is_file()) {
            (true, true) | (false, false) => {}
            _ => {
                return Err(AuthorityError::Invalid(
                    "authority key pair is incomplete".into(),
                ));
            }
        }
        if !private_key.exists() {
            let keys = gts_identity::generate_keys()?;
            write_new(&private_key, keys.private_pem.as_bytes(), 0o600)?;
            write_new(&public_key, keys.public_pem.as_bytes(), 0o644)?;
        }
        Ok(Self {
            base,
            private_key,
            public_key,
        })
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn private_key_path(&self) -> &Path {
        &self.private_key
    }

    pub fn public_key_path(&self) -> &Path {
        &self.public_key
    }

    pub fn authority_public_key(&self) -> Result<String, AuthorityError> {
        std::fs::read_to_string(&self.public_key)
            .map_err(|error| AuthorityError::Io(format!("authority key: {error}")))
    }

    pub fn create_run(
        &self,
        name: &str,
        kind: RunKind,
        profile: Profile,
    ) -> Result<AuthorityRun, AuthorityError> {
        let slug = slug(name)?;
        let root = self.base.join(RUNS_DIR).join(&slug);
        std::fs::create_dir(&root).map_err(|error| {
            AuthorityError::Invalid(format!("run {slug} cannot be created: {error}"))
        })?;
        let run_root = root.clone();
        let result = (|| {
            let app = self.open_at(&root)?;
            app.init(name, kind, profile)?;
            Ok(AuthorityRun {
                name: name.into(),
                slug,
                root: run_root,
            })
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&root);
        }
        result
    }

    pub fn open_run(&self, slug: &str) -> Result<App, AuthorityError> {
        validate_slug(slug)?;
        let root = self.base.join(RUNS_DIR).join(slug);
        let metadata = std::fs::symlink_metadata(&root)
            .map_err(|error| AuthorityError::Invalid(format!("run {slug}: {error}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(AuthorityError::Invalid(format!(
                "run {slug} is not a plain directory"
            )));
        }
        self.open_at(&root)
    }

    pub fn list_runs(&self) -> Result<Vec<AuthorityRun>, AuthorityError> {
        let mut runs = Vec::new();
        for entry in std::fs::read_dir(self.base.join(RUNS_DIR))
            .map_err(|error| AuthorityError::Io(format!("runs: {error}")))?
        {
            let entry = entry.map_err(|error| AuthorityError::Io(format!("runs: {error}")))?;
            let metadata = entry
                .metadata()
                .map_err(|error| AuthorityError::Io(format!("runs: {error}")))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                continue;
            }
            let slug = entry.file_name().to_string_lossy().into_owned();
            if validate_slug(&slug).is_err() {
                continue;
            }
            let app = self.open_at(&entry.path())?;
            let snapshot = app.snapshot()?;
            runs.push(AuthorityRun {
                name: snapshot.graph.run.name,
                slug,
                root: entry.path(),
            });
        }
        runs.sort_by(|left, right| left.slug.cmp(&right.slug));
        Ok(runs)
    }

    fn open_at(&self, root: &Path) -> Result<App, AuthorityError> {
        Ok(App::open_with_durable_grants(root)?
            .with_authority_paths(self.private_key.clone(), self.public_key.clone()))
    }
}

fn validate_slug(slug: &str) -> Result<(), AuthorityError> {
    if slug.is_empty()
        || slug == "."
        || slug == ".."
        || slug.contains('/')
        || slug.contains('\\')
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(AuthorityError::Invalid(format!("invalid run slug: {slug}")));
    }
    Ok(())
}

fn slug(name: &str) -> Result<String, AuthorityError> {
    let mut slug = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if dash && !slug.is_empty() {
                slug.push('-');
            }
            dash = false;
            slug.push(ch.to_ascii_lowercase());
        } else {
            dash = true;
        }
    }
    if slug.is_empty() {
        return Err(AuthorityError::Invalid(
            "run name must contain a letter or digit".into(),
        ));
    }
    Ok(slug)
}

fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<(), AuthorityError> {
    #[cfg(not(unix))]
    let _ = mode;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options
        .open(path)
        .map_err(|error| AuthorityError::Io(format!("{}: {error}", path.display())))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| AuthorityError::Io(format!("{}: {error}", path.display())))?;
    Ok(())
}
