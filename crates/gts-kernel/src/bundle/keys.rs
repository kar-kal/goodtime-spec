use crate::bundle_support::*;
use crate::*;

impl App {
    pub fn revoke_public_key(
        &self,
        actor: &ActorIdentity,
        public_key: &Path,
    ) -> Result<String, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        let key_path = if public_key.is_absolute() {
            public_key.to_path_buf()
        } else {
            self.root.join(public_key)
        };
        let key_bytes = read_regular_file_nofollow(&key_path, MAX_PEM_KEY_BYTES)
            .map_err(|err| AppError::Io(format!("public key: {err}")))?;
        let key_text =
            std::str::from_utf8(&key_bytes).map_err(|err| reject(format!("public key: {err}")))?;
        let key = gts_proof::verifying_key_from_pem(key_text).map_err(reject)?;
        let key_sha256 = gts_proof::sha256_bytes(key.as_bytes());
        let path = revoked_keys_path(&self.root);
        let mut state = if path.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|err| AppError::Io(format!("read revoked keys: {err}")))?;
            serde_json::from_str::<RevokedKeysFile>(&text)
                .map_err(|err| AppError::Io(format!("parse revoked keys: {err}")))?
        } else {
            RevokedKeysFile::default()
        };
        state.revoked_sha256.insert(key_sha256.clone());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| AppError::Io(format!("create state dir: {err}")))?;
        }
        let encoded = serde_json::to_vec_pretty(&state)
            .map_err(|err| AppError::Io(format!("encode revoked keys: {err}")))?;
        let tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(&self.root))
            .map_err(|err| AppError::Io(format!("temp revoked keys: {err}")))?;
        std::fs::write(tmp.path(), &encoded)
            .map_err(|err| AppError::Io(format!("write revoked keys: {err}")))?;
        tmp.as_file()
            .sync_all()
            .map_err(|err| AppError::Io(format!("sync revoked keys: {err}")))?;
        tmp.persist(&path)
            .map_err(|err| AppError::Io(format!("persist revoked keys: {}", err.error)))?;
        Ok(key_sha256)
    }
}
