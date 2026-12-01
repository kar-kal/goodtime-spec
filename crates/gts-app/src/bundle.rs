//! Bundle export, signing, verification, and artifact retention.

use super::*;
use crate::bundle_archive;
use crate::diagnostics::failed_assessment;

fn parse_bundle_events(text: &str, run_id: &str) -> Result<EventLog, gts_store::StoreError> {
    match gts_store::parse_events(text, run_id) {
        Ok(events) => Ok(events),
        Err(primary) => {
            let schema = text
                .lines()
                .find(|line| !line.trim().is_empty())
                .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .and_then(|value| value.get("schema")?.as_str().map(str::to_string));
            if matches!(
                schema.as_deref(),
                Some(gts_model::EVENT_SCHEMA_V1 | gts_model::EVENT_SCHEMA_V2)
            ) {
                gts_store::parse_legacy_events(text, run_id).map_err(|_| primary)
            } else {
                Err(primary)
            }
        }
    }
}

impl App {
    pub fn export_bundle(&self, output: &Path) -> Result<BundleExportReport, AppError> {
        let dest = if output.is_absolute() {
            output.to_path_buf()
        } else {
            self.root.join(output)
        };
        if dest.exists() {
            let empty = dest
                .read_dir()
                .map_err(|error| AppError::Io(error.to_string()))?
                .next()
                .is_none();
            if !empty {
                return Err(reject(format!(
                    "bundle destination is not empty: {}",
                    dest.display()
                )));
            }
        }
        std::fs::create_dir_all(&dest).map_err(|error| AppError::Io(error.to_string()))?;
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let (run_path, events_path, _) = self.store.paths();
        let run_text =
            std::fs::read_to_string(&run_path).map_err(|error| AppError::Io(error.to_string()))?;
        let events_text = std::fs::read_to_string(&events_path)
            .map_err(|error| AppError::Io(error.to_string()))?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        for entry in &entries {
            let target = safe_join(&dest, &entry.path)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| AppError::Io(error.to_string()))?;
            }
            match &entry.source {
                bundle_archive::BundleEntrySource::Bytes(bytes) => {
                    std::fs::write(target, bytes)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                bundle_archive::BundleEntrySource::File(source) => {
                    let mut source = open_regular_file_nofollow(source)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    let mut target = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    std::io::copy(&mut source, &mut target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    target
                        .sync_all()
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                bundle_archive::BundleEntrySource::VerifiedFile(source, expected) => {
                    bundle_archive::copy_verified_file(source, expected, &target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
            }
        }
        Ok(BundleExportReport {
            path: dest.display().to_string(),
            files: manifest.files.len(),
            artifacts: manifest.artifacts.len(),
            merkle_root: manifest.merkle_root,
            compressed: false,
            archive_bytes: None,
        })
    }

    pub fn export_bundle_compressed(&self, output: &Path) -> Result<BundleExportReport, AppError> {
        let dest = if output.is_absolute() {
            output.to_path_buf()
        } else {
            self.root.join(output)
        };
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(reject(format!(
                "bundle destination already exists: {}",
                dest.display()
            )));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let (run_path, events_path, _) = self.store.paths();
        let run_text =
            std::fs::read_to_string(&run_path).map_err(|error| AppError::Io(error.to_string()))?;
        let events_text = std::fs::read_to_string(&events_path)
            .map_err(|error| AppError::Io(error.to_string()))?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        let archive_bytes =
            bundle_archive::write_archive(&dest, &entries, false).map_err(AppError::Io)?;
        Ok(BundleExportReport {
            path: dest.display().to_string(),
            files: manifest.files.len(),
            artifacts: manifest.artifacts.len(),
            merkle_root: manifest.merkle_root,
            compressed: true,
            archive_bytes: Some(archive_bytes),
        })
    }

    pub(super) fn bundle_entries(
        &self,
        snapshot: &Snapshot,
        tree: &gts_evidence::TreeSnapshot,
        run_text: &str,
        events_text: &str,
    ) -> Result<(Vec<bundle_archive::BundleEntry>, gts_proof::BundleManifest), AppError> {
        let mut entries = vec![
            bundle_archive::BundleEntry {
                path: "state/run.nexus".into(),
                source: bundle_archive::BundleEntrySource::Bytes(run_text.as_bytes().to_vec()),
            },
            bundle_archive::BundleEntry {
                path: "state/events.ndjson".into(),
                source: bundle_archive::BundleEntrySource::Bytes(events_text.as_bytes().to_vec()),
            },
        ];
        for rel in tree.files.keys() {
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::File(self.root.join(rel)),
            });
        }
        let store = ArtifactStore::new(&self.root);
        let hashes = event_artifact_hashes(&snapshot.events);
        for hash in &hashes {
            entries.push(bundle_archive::BundleEntry {
                path: format!("artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(
                    store.path(hash),
                    hash.clone(),
                ),
            });
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/.goodtime/artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(
                    store.path(hash),
                    hash.clone(),
                ),
            });
        }
        for (rel, hash) in event_report_paths(&snapshot.events) {
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(store.path(&hash), hash),
            });
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            let source = self.root.join(artifact);
            if source.is_file() && !tree.files.contains_key(artifact) {
                entries.push(bundle_archive::BundleEntry {
                    path: format!("workspace/{artifact}"),
                    source: bundle_archive::BundleEntrySource::File(source),
                });
            }
        }
        let mut unique = BTreeMap::new();
        for entry in entries {
            unique.insert(entry.path.clone(), entry);
        }
        let mut entries: Vec<_> = unique.into_values().collect();
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        let manifest = gts_proof::BundleManifest::new(
            &snapshot.graph.run.id,
            run_text,
            events_text,
            &snapshot.events,
            &tree.tree_sha256,
            tree.files.clone(),
            hashes.into_iter().collect(),
        );
        entries.push(bundle_archive::BundleEntry {
            path: "manifest.json".into(),
            source: bundle_archive::BundleEntrySource::Bytes(serde_json::to_vec_pretty(&manifest)?),
        });
        Ok((entries, manifest))
    }

    pub fn sign_file(
        &self,
        file: &Path,
        signing_key: &Path,
        signature: Option<&Path>,
    ) -> Result<FileSignatureReport, AppError> {
        let file = if file.is_absolute() {
            file.to_path_buf()
        } else {
            self.root.join(file)
        };
        let signing_key = if signing_key.is_absolute() {
            signing_key.to_path_buf()
        } else {
            self.root.join(signing_key)
        };
        let signature_path = signature.map_or_else(
            || PathBuf::from(format!("{}.sig.json", file.display())),
            |path| {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.root.join(path)
                }
            },
        );
        if bundle_signature_present(&signature_path) {
            return Err(reject("signature output already exists"));
        }
        let bytes = read_regular_file_nofollow(&file, MAX_BUNDLE_MANIFEST_BYTES)
            .map_err(|error| AppError::Io(format!("file: {error}")))?;
        let key_text = read_secret_text_nofollow(&signing_key, MAX_PEM_KEY_BYTES)
            .map_err(|error| AppError::Io(format!("signing key: {error}")))?;
        let key = gts_proof::signing_key_from_pem(&key_text).map_err(reject)?;
        let signature = gts_proof::FileSignature::sign(&key, &bytes);
        let signature_bytes = serde_json::to_vec_pretty(&signature)?;
        let parent = signature_path
            .parent()
            .ok_or_else(|| reject("signature path has no parent"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| AppError::Io(format!("signature tempfile: {error}")))?;
        std::io::Write::write_all(&mut temp, &signature_bytes)
            .map_err(|error| AppError::Io(format!("signature write: {error}")))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| AppError::Io(format!("signature sync: {error}")))?;
        match temp.persist_noclobber(&signature_path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(reject("signature output already exists"));
            }
            Err(error) => {
                return Err(AppError::Io(format!("signature persist: {}", error.error)));
            }
        }
        Ok(FileSignatureReport {
            path: signature_path.display().to_string(),
            algorithm: signature.algorithm,
            file_sha256: signature.file_sha256,
            public_key_sha256: signature.public_key_sha256,
        })
    }

    pub fn verify_file(
        &self,
        file: &Path,
        public_key: &Path,
        signature: Option<&Path>,
    ) -> Result<FileVerification, AppError> {
        let file = if file.is_absolute() {
            file.to_path_buf()
        } else {
            self.root.join(file)
        };
        let public_key = if public_key.is_absolute() {
            public_key.to_path_buf()
        } else {
            self.root.join(public_key)
        };
        let signature_path = signature.map_or_else(
            || PathBuf::from(format!("{}.sig.json", file.display())),
            |path| {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.root.join(path)
                }
            },
        );
        let mut problems = Vec::new();
        let bytes = match read_regular_file_nofollow(&file, MAX_BUNDLE_MANIFEST_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                problems.push(format!("file: {error}"));
                Vec::new()
            }
        };
        let key_bytes = match read_regular_file_nofollow(&public_key, MAX_PEM_KEY_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                problems.push(format!("public key: {error}"));
                Vec::new()
            }
        };
        let signature_bytes =
            match read_regular_file_nofollow(&signature_path, MAX_BUNDLE_SIGNATURE_BYTES) {
                Ok(bytes) => bytes,
                Err(error) => {
                    problems.push(format!("signature: {error}"));
                    Vec::new()
                }
            };
        if problems.is_empty() {
            let result: Result<(), String> = (|| {
                let key_text =
                    std::str::from_utf8(&key_bytes).map_err(|error| error.to_string())?;
                let key = gts_proof::verifying_key_from_pem(key_text)?;
                let key_sha256 = gts_proof::sha256_bytes(key.as_bytes());
                if is_public_key_revoked(&self.root, &key_sha256)? {
                    return Err(format!("public key is revoked ({key_sha256})"));
                }
                let signature: gts_proof::FileSignature = serde_json::from_slice(&signature_bytes)
                    .map_err(|error| format!("signature: {error}"))?;
                signature.verify_strict(&key, &bytes)
            })();
            if let Err(error) = result {
                problems.push(error);
            }
        }
        Ok(FileVerification {
            ok: problems.is_empty(),
            file_sha256: gts_proof::sha256_bytes(&bytes),
            problems,
        })
    }

    pub fn sign_bundle(
        &self,
        bundle: &Path,
        signing_key: &Path,
    ) -> Result<BundleSignatureReport, AppError> {
        let bundle = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        let signing_key = if signing_key.is_absolute() {
            signing_key.to_path_buf()
        } else {
            self.root.join(signing_key)
        };
        if bundle.is_file() {
            let temp = tempfile::tempdir()
                .map_err(|error| AppError::Io(format!("bundle extraction: {error}")))?;
            bundle_archive::extract_archive(&bundle, temp.path()).map_err(AppError::Io)?;
            let mut report = self.sign_bundle(temp.path(), &signing_key)?;
            let entries =
                bundle_archive::entries_from_directory(temp.path()).map_err(AppError::Io)?;
            bundle_archive::write_archive(&bundle, &entries, true).map_err(AppError::Io)?;
            report.path = bundle.display().to_string();
            return Ok(report);
        }
        let signature_path = bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE);
        if bundle_signature_present(&signature_path) {
            return Err(reject("bundle already signed"));
        }
        if key_inside_bundle(&bundle, &signing_key) {
            return Err(reject("signing key must be outside the bundle"));
        }
        let manifest_bytes =
            read_regular_file_nofollow(&bundle.join("manifest.json"), MAX_BUNDLE_MANIFEST_BYTES)
                .map_err(|error| AppError::Io(format!("manifest: {error}")))?;
        let verified = self.verify_bundle_internal(&bundle, None, Ok(manifest_bytes.clone()))?;
        if !verified.ok {
            let mut details = verified.problems.clone();
            details.extend(
                verified
                    .assessment
                    .failures
                    .iter()
                    .map(|failure| format!("{}: {}", failure.rule, failure.detail)),
            );
            if details.is_empty() {
                details.push("delivery assessment failed".into());
            }
            return Err(reject(format!(
                "cannot sign invalid bundle: {}",
                details.join("; ")
            )));
        }
        let manifest: gts_proof::BundleManifest =
            serde_json::from_slice(&manifest_bytes).map_err(AppError::Json)?;
        let key_text = read_secret_text_nofollow(&signing_key, MAX_PEM_KEY_BYTES)
            .map_err(|error| AppError::Io(format!("signing key: {error}")))?;
        if key_inside_bundle(&bundle, &signing_key) {
            return Err(reject("signing key must be outside the bundle"));
        }
        let key = gts_proof::signing_key_from_pem(&key_text).map_err(reject)?;
        let signature = gts_proof::BundleSignature::sign(&key, &manifest);
        let signature_bytes = serde_json::to_vec_pretty(&signature)?;
        let mut temp = tempfile::NamedTempFile::new_in(&bundle)
            .map_err(|error| AppError::Io(format!("signature tempfile: {error}")))?;
        std::io::Write::write_all(&mut temp, &signature_bytes)
            .map_err(|error| AppError::Io(format!("signature write: {error}")))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| AppError::Io(format!("signature sync: {error}")))?;
        match temp.persist_noclobber(&signature_path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(reject("bundle already signed"));
            }
            Err(error) => {
                return Err(AppError::Io(format!("signature persist: {}", error.error)));
            }
        }
        Ok(BundleSignatureReport {
            path: signature_path.display().to_string(),
            algorithm: signature.algorithm,
            manifest_sha256: signature.manifest_sha256,
            public_key_sha256: signature.public_key_sha256,
        })
    }

    pub fn verify_bundle(&self, bundle: &Path) -> Result<BundleVerification, AppError> {
        self.verify_bundle_with_public_key(bundle, None)
    }

    pub fn verify_bundle_with_public_key(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
    ) -> Result<BundleVerification, AppError> {
        let bundle_path = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        if bundle_path.is_file() {
            return self.verify_bundle_streamed(&bundle_path, public_key);
        }
        let manifest_bytes = read_regular_file_nofollow(
            &bundle_path.join("manifest.json"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .map_err(|error| format!("manifest: {error}"));
        self.verify_bundle_internal(bundle, public_key, manifest_bytes)
    }

    pub fn federate_bundle(
        &self,
        actor: &ActorIdentity,
        node: &str,
        bundle: &Path,
        public_key: &Path,
    ) -> Result<FederatedBundleReport, AppError> {
        let challenge = self.federate_bundle_challenge(actor, node, bundle, public_key)?;
        self.federate_bundle_with_capability(actor, node, bundle, public_key, &challenge.token)
    }

    pub fn federate_bundle_challenge(
        &self,
        actor: &ActorIdentity,
        node: &str,
        bundle: &Path,
        public_key: &Path,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::Federate)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let operation = format!("federate:{}:{}", bundle.display(), public_key.display());
        let scope = format!("node:{node}");
        let request = CapabilityRequest {
            kind: CapabilityKind::Federate,
            run: snapshot.graph.run.id.clone(),
            node: Some(node.into()),
            round: workflow.rounds.get(node).copied(),
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(node.into()),
            operation: operation.clone(),
            scope: scope.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!("federate signed bundle for {node}"),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn federate_bundle_with_capability(
        &self,
        actor: &ActorIdentity,
        node: &str,
        bundle: &Path,
        public_key: &Path,
        capability: &str,
    ) -> Result<FederatedBundleReport, AppError> {
        authorize(actor, Action::Federate)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let verification = self.verify_bundle_with_public_key(bundle, Some(public_key))?;
        if verification.signature_ok != Some(true) {
            return Err(reject(format!(
                "federated bundle must carry a valid Ed25519 signature: {}",
                verification.problems.join("; ")
            )));
        }
        if !verification.ok || !verification.delivery_ok {
            return Err(reject(format!(
                "federated bundle failed verification or delivery gate: {}",
                verification.problems.join("; ")
            )));
        }
        let subject_run_id = verification
            .run_id
            .clone()
            .ok_or_else(|| reject("federated bundle manifest missing run_id"))?;
        let bundle_path = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        let (bundle_sha256, sig_bytes) = if bundle_path.is_file() {
            let bytes = read_regular_file_nofollow(&bundle_path, 512 * 1024 * 1024)
                .map_err(AppError::Io)?;
            let temp = tempfile::tempdir()
                .map_err(|error| AppError::Io(format!("bundle extraction: {error}")))?;
            bundle_archive::extract_archive(&bundle_path, temp.path()).map_err(AppError::Io)?;
            let sig = read_regular_file_nofollow(
                &temp.path().join(gts_proof::BUNDLE_SIGNATURE_FILE),
                MAX_BUNDLE_SIGNATURE_BYTES,
            )
            .map_err(AppError::Io)?;
            (gts_proof::sha256_bytes(&bytes), sig)
        } else {
            let sig = read_regular_file_nofollow(
                &bundle_path.join(gts_proof::BUNDLE_SIGNATURE_FILE),
                MAX_BUNDLE_SIGNATURE_BYTES,
            )
            .map_err(AppError::Io)?;
            let parsed: gts_proof::BundleSignature = serde_json::from_slice(&sig)?;
            (parsed.manifest_sha256, sig)
        };
        let signature: gts_proof::BundleSignature = serde_json::from_slice(&sig_bytes)?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let operation = format!("federate:{}:{}", bundle.display(), public_key.display());
        let scope = format!("node:{node}");
        let reservation = self.reserve_capability(
            actor,
            Some(capability),
            CapabilityKind::Federate,
            Some(node),
            Some(round),
            Some(&tree.tree_sha256),
            Some(node),
            &operation,
            &scope,
        )?;
        let report = FederatedBundleReport {
            node: node.into(),
            round,
            subject_kind: EvidenceSubjectKind::FederatedBundle,
            subject_run_id: subject_run_id.clone(),
            bundle_sha256: bundle_sha256.clone(),
            manifest_sha256: signature.manifest_sha256.clone(),
            merkle_root: verification.merkle_root.clone(),
            public_key_sha256: signature.public_key_sha256.clone(),
            tree_sha256: tree.tree_sha256.clone(),
        };
        self.append(
            actor,
            EventBody::FederatedAttested {
                node: node.into(),
                round,
                subject_kind: EvidenceSubjectKind::FederatedBundle,
                subject_run_id,
                bundle_sha256,
                manifest_sha256: signature.manifest_sha256,
                merkle_root: verification.merkle_root,
                public_key_sha256: signature.public_key_sha256,
                tree_sha256: tree.tree_sha256,
            },
            true,
        )?;
        reservation.commit();
        Ok(report)
    }

    pub(super) fn verify_bundle_internal(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        manifest_bytes: Result<Vec<u8>, String>,
    ) -> Result<BundleVerification, AppError> {
        let bundle = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        let public_key = public_key.map(|path| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.root.join(path)
            }
        });
        let signature_path = bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE);
        let signature_present = bundle_signature_present(&signature_path);
        let mut signature_ok = if signature_present || public_key.is_some() {
            Some(false)
        } else {
            None
        };
        let mut problems = Vec::new();
        let manifest: gts_proof::BundleManifest = match manifest_bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        {
            Ok(manifest) => manifest,
            Err(error) => {
                let assessment = failed_assessment(error.clone());
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: None,
                    graph_sha256: None,
                    events_sha256: None,
                    artifacts: Vec::new(),
                    merkle_root: String::new(),
                    event_head: None,
                    problems: vec![error],
                    assessment,
                });
            }
        };
        if manifest.schema != gts_proof::SNAPSHOT_SCHEMA {
            problems.push("unsupported snapshot schema".into());
        }
        if manifest.projection_version != gts_proof::PROJECTION_VERSION {
            problems.push("unsupported projection version".into());
        }
        if signature_present {
            if let Some(public_key) = public_key.as_deref() {
                let result: Result<(), String> = (|| {
                    if key_inside_bundle(&bundle, public_key) {
                        return Err("public key must be outside the bundle".into());
                    }
                    let key_bytes = read_regular_file_nofollow(public_key, MAX_PEM_KEY_BYTES)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key_text = std::str::from_utf8(&key_bytes)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key = gts_proof::verifying_key_from_pem(key_text)?;
                    let key_sha256 = gts_proof::sha256_bytes(key.as_bytes());
                    if is_public_key_revoked(&self.root, &key_sha256)? {
                        return Err(format!("public key is revoked ({key_sha256})"));
                    }
                    let signature_bytes =
                        read_regular_file_nofollow(&signature_path, MAX_BUNDLE_SIGNATURE_BYTES)
                            .map_err(|error| format!("signature sidecar: {error}"))?;
                    let signature: gts_proof::BundleSignature =
                        serde_json::from_slice(&signature_bytes)
                            .map_err(|error| format!("signature sidecar: {error}"))?;
                    signature.verify_strict(&key, &manifest)
                })();
                match result {
                    Ok(()) => signature_ok = Some(true),
                    Err(error) => {
                        signature_ok = Some(false);
                        problems.push(format!("bundle signature invalid: {error}"));
                    }
                }
            } else {
                problems.push("bundle signature present but no trusted public key supplied".into());
            }
        } else if public_key.is_some() {
            problems.push("bundle is unsigned but a trusted public key was supplied".into());
        }
        let run_text = match read_regular_file_nofollow(
            &bundle.join("state/run.nexus"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .and_then(|bytes| String::from_utf8(bytes).map_err(|error| error.to_string()))
        {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("run.nexus unreadable: {error}"));
                String::new()
            }
        };
        let events_text = match read_regular_file_nofollow(
            &bundle.join("state/events.ndjson"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .and_then(|bytes| String::from_utf8(bytes).map_err(|error| error.to_string()))
        {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("events.ndjson unreadable: {error}"));
                String::new()
            }
        };
        if gts_proof::sha256_text(&run_text) != manifest.graph_sha256 {
            problems.push("run.nexus hash mismatch".into());
        }
        if gts_proof::sha256_text(&events_text) != manifest.events_sha256 {
            problems.push("events.ndjson hash mismatch".into());
        }
        let graph = match gts_nexus::parse(&run_text) {
            Ok(graph) => graph,
            Err(error) => {
                problems.push(format!("invalid run graph: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid run graph".into()),
                });
            }
        };
        if manifest.run_id != graph.run.id {
            problems.push("manifest run id does not match run graph".into());
        }
        let events = match parse_bundle_events(&events_text, &graph.run.id) {
            Ok(events) => events,
            Err(error) => {
                problems.push(format!("invalid event log: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid event log".into()),
                });
            }
        };
        if let Err(error) = events.validate(&graph.run.id) {
            problems.push(format!("event chain invalid: {error}"));
        }
        if gts_proof::event_head(&events) != manifest.event_head {
            problems.push("event head mismatch".into());
        }
        let workspace = bundle.join("workspace");
        let tree = match capture_tree_scoped(&workspace, &graph.scope) {
            Ok(tree) => tree,
            Err(error) => {
                problems.push(format!("tree reconstruction failed: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("tree reconstruction failed".into()),
                });
            }
        };
        if tree.files != manifest.files {
            problems.push("workspace file set mismatch".into());
        }
        if tree.tree_sha256 != manifest.tree_sha256 {
            problems.push("tree digest mismatch".into());
        }
        if gts_proof::merkle_root(&tree.files) != manifest.merkle_root {
            problems.push("Merkle root mismatch".into());
        }
        let artifact_store = ArtifactStore::new(&workspace);
        for hash in &manifest.artifacts {
            match artifact_store.get(hash) {
                Ok(Some(_)) => {}
                Ok(None) => problems.push(format!("missing artifact {hash}")),
                Err(error) => problems.push(format!("corrupt artifact {hash}: {error}")),
            }
        }
        let manifest_ok = problems.is_empty();
        let assessment = if manifest_ok {
            assess(&graph, &events, &workspace)?
        } else {
            failed_assessment("bundle manifest or artifact verification failed".into())
        };
        let delivery_ok = manifest_ok && assessment.ok;
        Ok(BundleVerification {
            ok: delivery_ok,
            manifest_ok,
            delivery_ok: assessment.ok,
            signature_ok,
            run_id: Some(manifest.run_id.clone()),
            graph_sha256: Some(manifest.graph_sha256.clone()),
            events_sha256: Some(manifest.events_sha256.clone()),
            artifacts: manifest.artifacts.clone(),
            merkle_root: manifest.merkle_root,
            event_head: manifest.event_head,
            problems,
            assessment,
        })
    }

    fn verify_bundle_streamed(
        &self,
        bundle_path: &Path,
        public_key: Option<&Path>,
    ) -> Result<BundleVerification, AppError> {
        let streamed = bundle_archive::stream_verify_archive(bundle_path).map_err(AppError::Io)?;
        let public_key = public_key.map(|path| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.root.join(path)
            }
        });
        let signature_present = streamed.signature_bytes.is_some();
        let mut signature_ok = if signature_present || public_key.is_some() {
            Some(false)
        } else {
            None
        };
        let mut problems = Vec::new();
        let manifest_bytes = streamed
            .manifest_bytes
            .ok_or_else(|| "manifest: missing manifest.json".to_string());
        let manifest: gts_proof::BundleManifest = match manifest_bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        {
            Ok(manifest) => manifest,
            Err(error) => {
                let assessment = failed_assessment(error.clone());
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: None,
                    graph_sha256: None,
                    events_sha256: None,
                    artifacts: Vec::new(),
                    merkle_root: String::new(),
                    event_head: None,
                    problems: vec![error],
                    assessment,
                });
            }
        };
        if manifest.schema != gts_proof::SNAPSHOT_SCHEMA {
            problems.push("unsupported snapshot schema".into());
        }
        if manifest.projection_version != gts_proof::PROJECTION_VERSION {
            problems.push("unsupported projection version".into());
        }
        if let Some(sig_bytes) = streamed.signature_bytes.as_deref() {
            if let Some(public_key) = public_key.as_deref() {
                let result: Result<(), String> = (|| {
                    if key_inside_bundle(bundle_path, public_key) {
                        return Err("public key must be outside the bundle".into());
                    }
                    let key_bytes = read_regular_file_nofollow(public_key, MAX_PEM_KEY_BYTES)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key_text = std::str::from_utf8(&key_bytes)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key = gts_proof::verifying_key_from_pem(key_text)?;
                    let key_sha256 = gts_proof::sha256_bytes(key.as_bytes());
                    if is_public_key_revoked(&self.root, &key_sha256)? {
                        return Err(format!("public key is revoked ({key_sha256})"));
                    }
                    let signature: gts_proof::BundleSignature =
                        serde_json::from_slice(sig_bytes)
                            .map_err(|error| format!("signature sidecar: {error}"))?;
                    signature.verify_strict(&key, &manifest)
                })();
                match result {
                    Ok(()) => signature_ok = Some(true),
                    Err(error) => {
                        signature_ok = Some(false);
                        problems.push(format!("bundle signature invalid: {error}"));
                    }
                }
            } else {
                problems.push("bundle signature present but no trusted public key supplied".into());
            }
        } else if public_key.is_some() {
            problems.push("bundle is unsigned but a trusted public key was supplied".into());
        }
        let run_text = match streamed
            .run_bytes
            .ok_or_else(|| "run.nexus missing".to_string())
            .and_then(|bytes| String::from_utf8(bytes).map_err(|err| err.to_string()))
        {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("run.nexus unreadable: {error}"));
                String::new()
            }
        };
        let events_text = match streamed
            .events_bytes
            .ok_or_else(|| "events.ndjson missing".to_string())
            .and_then(|bytes| String::from_utf8(bytes).map_err(|err| err.to_string()))
        {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("events.ndjson unreadable: {error}"));
                String::new()
            }
        };
        if gts_proof::sha256_text(&run_text) != manifest.graph_sha256 {
            problems.push("run.nexus hash mismatch".into());
        }
        if gts_proof::sha256_text(&events_text) != manifest.events_sha256 {
            problems.push("events.ndjson hash mismatch".into());
        }
        let graph = match gts_nexus::parse(&run_text) {
            Ok(graph) => graph,
            Err(error) => {
                problems.push(format!("invalid run graph: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid run graph".into()),
                });
            }
        };
        if manifest.run_id != graph.run.id {
            problems.push("manifest run id does not match run graph".into());
        }
        let events = match parse_bundle_events(&events_text, &graph.run.id) {
            Ok(events) => events,
            Err(error) => {
                problems.push(format!("invalid event log: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid event log".into()),
                });
            }
        };
        if let Err(error) = events.validate(&graph.run.id) {
            problems.push(format!("event chain invalid: {error}"));
        }
        if gts_proof::event_head(&events) != manifest.event_head {
            problems.push("event head mismatch".into());
        }
        let tree =
            match gts_evidence::tree_snapshot_from_files(streamed.workspace_hashes, &graph.scope) {
                Ok(tree) => tree,
                Err(error) => {
                    problems.push(format!("tree reconstruction failed: {error}"));
                    return Ok(BundleVerification {
                        ok: false,
                        manifest_ok: false,
                        delivery_ok: false,
                        signature_ok,
                        run_id: Some(manifest.run_id.clone()),
                        graph_sha256: Some(manifest.graph_sha256.clone()),
                        events_sha256: Some(manifest.events_sha256.clone()),
                        artifacts: manifest.artifacts.clone(),
                        merkle_root: manifest.merkle_root,
                        event_head: manifest.event_head,
                        problems,
                        assessment: failed_assessment("tree reconstruction failed".into()),
                    });
                }
            };
        if tree.files != manifest.files {
            problems.push("workspace file set mismatch".into());
        }
        if tree.tree_sha256 != manifest.tree_sha256 {
            problems.push("tree digest mismatch".into());
        }
        if gts_proof::merkle_root(&tree.files) != manifest.merkle_root {
            problems.push("Merkle root mismatch".into());
        }
        let artifact_temp = tempfile::tempdir()
            .map_err(|error| AppError::Io(format!("artifact staging: {error}")))?;
        for (rel, bytes) in &streamed.workspace_artifacts {
            let dest = artifact_temp.path().join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| AppError::Io(format!("artifact staging dir: {error}")))?;
            }
            std::fs::write(&dest, bytes)
                .map_err(|error| AppError::Io(format!("artifact staging write: {error}")))?;
        }
        for hash in &manifest.artifacts {
            match streamed.artifact_hashes.get(hash) {
                Some(actual) if actual == hash => {}
                Some(_) => problems.push(format!("corrupt artifact {hash}")),
                None => problems.push(format!("missing artifact {hash}")),
            }
            if let Some(ws_bytes) = streamed
                .workspace_artifacts
                .get(&format!(".goodtime/artifacts/sha256/{hash}"))
            {
                if gts_model::sha256_hex(ws_bytes) != *hash {
                    problems.push(format!("corrupt workspace artifact {hash}"));
                }
            }
        }
        let manifest_ok = problems.is_empty();
        let assessment = if manifest_ok {
            assess_with_tree(&graph, &events, artifact_temp.path(), tree)?
        } else {
            failed_assessment("bundle manifest or artifact verification failed".into())
        };
        let delivery_ok = manifest_ok && assessment.ok;
        Ok(BundleVerification {
            ok: delivery_ok,
            manifest_ok,
            delivery_ok: assessment.ok,
            signature_ok,
            run_id: Some(manifest.run_id.clone()),
            graph_sha256: Some(manifest.graph_sha256.clone()),
            events_sha256: Some(manifest.events_sha256.clone()),
            artifacts: manifest.artifacts.clone(),
            merkle_root: manifest.merkle_root,
            event_head: manifest.event_head,
            problems,
            assessment,
        })
    }

    pub fn artifact_retention_plan(
        &self,
        bundles: &[BundleTrust],
    ) -> Result<ArtifactRetentionPlan, AppError> {
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let archives = archive_bindings(&self.root)?;
        let references = references_from_archives(&snapshot.events, &archives);
        let current_run = snapshot.graph.run.id.clone();
        let mut eligible_runs = BTreeSet::new();
        let mut eligible_bindings = BTreeMap::new();
        for trust in bundles {
            let verified =
                self.verify_bundle_with_public_key(&trust.bundle, Some(&trust.public_key))?;
            if !verified.ok {
                return Err(reject(format!(
                    "bundle verification failed: {}",
                    verified.problems.join("; ")
                )));
            }
            let run_id = verified
                .run_id
                .ok_or_else(|| reject("bundle manifest has no run id"))?;
            if run_id == current_run {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let matching: Vec<_> = archives
                .iter()
                .filter(|binding| binding.run_id == run_id)
                .collect();
            if matching.is_empty() {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let bundle_artifacts: BTreeSet<_> = verified.artifacts.iter().cloned().collect();
            for binding in matching {
                if verified.graph_sha256.as_deref() != Some(binding.run_sha256.as_str())
                    || verified.events_sha256.as_deref() != Some(binding.events_sha256.as_str())
                {
                    return Err(reject(format!(
                        "bundle does not match archived state for {run_id}"
                    )));
                }
                if !binding
                    .artifacts
                    .iter()
                    .all(|hash| bundle_artifacts.contains(hash))
                {
                    return Err(reject(format!(
                        "bundle does not cover archived artifacts for {run_id}"
                    )));
                }
                eligible_bindings.insert(run_id.clone(), binding.clone());
            }
            eligible_runs.insert(run_id);
        }

        let inventory = ArtifactStore::new(&self.root).inventory()?;
        let mut all_references = BTreeSet::new();
        for hashes in references.values() {
            all_references.extend(hashes.iter().cloned());
        }
        let mut candidates: BTreeSet<String> = inventory
            .hashes
            .iter()
            .filter(|hash| !all_references.contains(*hash))
            .cloned()
            .collect();
        for (run, hashes) in &references {
            if run == &current_run {
                continue;
            }
            for hash in hashes {
                if !inventory.hashes.contains(hash) {
                    continue;
                }
                let all_referencing_runs_eligible = references
                    .iter()
                    .filter(|(_, run_hashes)| run_hashes.contains(hash))
                    .all(|(referencing_run, _)| eligible_runs.contains(referencing_run));
                if all_referencing_runs_eligible {
                    candidates.insert(hash.clone());
                }
            }
        }
        let retained_current = references
            .get(&current_run)
            .into_iter()
            .flatten()
            .filter(|hash| inventory.hashes.contains(*hash))
            .cloned()
            .collect();
        let retained_archived = references
            .iter()
            .filter(|(run, _)| *run != &current_run)
            .flat_map(|(_, hashes)| hashes.iter())
            .filter(|hash| inventory.hashes.contains(*hash) && !candidates.contains(*hash))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let store = ArtifactStore::new(&self.root);
        let candidate_bytes = candidates
            .iter()
            .map(|hash| {
                std::fs::metadata(store.path(hash))
                    .map(|metadata| metadata.len())
                    .map_err(|error| AppError::Io(format!("{hash}: {error}")))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .sum();
        Ok(ArtifactRetentionPlan {
            tree_sha256: tree.tree_sha256,
            eligible_runs: eligible_runs.into_iter().collect(),
            archive_bindings: eligible_bindings.into_values().collect(),
            candidates: candidates.into_iter().collect(),
            retained_current,
            retained_archived,
            invalid_entries: inventory.invalid_entries,
            candidate_bytes,
        })
    }

    pub fn artifact_gc_challenge(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let plan = self.artifact_retention_plan(bundles)?;
        let details = artifact_gc_details(&snapshot, &plan, reason);
        let request = CapabilityRequest {
            kind: CapabilityKind::ArtifactPrune,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(plan.tree_sha256.clone()),
            subject: Some(snapshot.graph.run.id.clone()),
            operation: "artifact-gc".into(),
            scope: details.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details,
            tree_sha256: plan.tree_sha256,
        })
    }

    pub fn artifact_gc_apply(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        let challenge = self.artifact_gc_challenge(actor, bundles, reason)?;
        self.artifact_gc_apply_with_capability(
            actor,
            &challenge.token,
            &challenge.details,
            bundles,
            reason,
        )
    }

    pub fn artifact_gc_apply_with_capability(
        &self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        if let Some(operation_id) = self.current_operation_id() {
            if let Some(event) = snapshot
                .events
                .events
                .iter()
                .find(|event| event.operation_id.as_deref() == Some(operation_id.as_str()))
            {
                return artifact_gc_replay_report(event, actor, reason);
            }
        }
        let plan = self.artifact_retention_plan(bundles)?;
        let expected = artifact_gc_details(&snapshot, &plan, reason);
        if details != expected {
            return Err(reject("artifact GC details do not match the current plan"));
        }
        let candidates: BTreeSet<String> = plan.candidates.iter().cloned().collect();
        let reservation = self.reserve_capability(
            actor,
            Some(token),
            CapabilityKind::ArtifactPrune,
            None,
            None,
            Some(&plan.tree_sha256),
            Some(&snapshot.graph.run.id),
            "artifact-gc",
            &expected,
        )?;
        let expected_state = snapshot.fingerprint()?;
        let receipt = self.store.commit_artifact_gc(
            gts_store::ArtifactGcRequest {
                graph: &snapshot.graph,
                expected: &expected_state,
                actor,
                operation_id: self.current_operation_id(),
                reason,
                candidates: &candidates,
            },
            |root, current| {
                let archives = archive_bindings(root).map_err(|error| error.to_string())?;
                for expected in &plan.archive_bindings {
                    let matching: Vec<_> = archives
                        .iter()
                        .filter(|binding| binding.run_id == expected.run_id)
                        .collect();
                    if matching.is_empty()
                        || matching.iter().any(|binding| {
                            binding.run_sha256 != expected.run_sha256
                                || binding.events_sha256 != expected.events_sha256
                                || binding.artifacts != expected.artifacts
                        })
                    {
                        return Err(format!("archive binding changed for {}", expected.run_id));
                    }
                }
                let references = references_from_archives(current, &archives);
                Ok(references
                    .into_iter()
                    .filter(|(run, _)| !plan.eligible_runs.contains(run))
                    .flat_map(|(_, hashes)| hashes)
                    .collect())
            },
        )?;
        reservation.commit();
        let event = receipt.event;
        let pruned = match &event.body {
            EventBody::ArtifactsPruned { hashes, .. } => hashes.clone(),
            _ => Vec::new(),
        };
        let trash_path = match &event.body {
            EventBody::ArtifactsPruned { trash_path, .. } => trash_path.clone(),
            _ => None,
        };
        Ok(ArtifactGcReport {
            pruned,
            reason: reason.into(),
            event_seq: event.seq,
            trash_path,
            cleanup_warning: receipt.cleanup_warning,
        })
    }
}

pub(super) fn artifact_gc_replay_report(
    event: &Event,
    actor: &ActorIdentity,
    reason: &str,
) -> Result<ArtifactGcReport, AppError> {
    let EventBody::ArtifactsPruned {
        hashes,
        reason: recorded,
        trash_path,
    } = &event.body
    else {
        return Err(reject("artifact GC operation payload mismatch"));
    };
    if &event.actor != actor || recorded != reason {
        return Err(reject("artifact GC operation payload mismatch"));
    }
    let cleanup_warning = trash_path
        .as_ref()
        .filter(|path| Path::new(path).exists())
        .map(|path| format!("trash retained: {path}"));
    Ok(ArtifactGcReport {
        pruned: hashes.clone(),
        reason: recorded.clone(),
        event_seq: event.seq,
        trash_path: trash_path.clone(),
        cleanup_warning,
    })
}

fn artifact_gc_details(snapshot: &Snapshot, plan: &ArtifactRetentionPlan, reason: &str) -> String {
    let candidates = serde_json::to_vec(&plan.candidates)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    let bindings = serde_json::to_vec(&plan.archive_bindings)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    format!(
        "artifact-gc:{}:{reason}:tree:{}:candidates:{candidates}:archives:{bindings}",
        snapshot.graph.run.id, plan.tree_sha256
    )
}

fn references_from_archives(
    current: &EventLog,
    archives: &[ArchiveBinding],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut references = BTreeMap::new();
    references.insert(current.run_id.clone(), event_artifact_hashes(current));
    for binding in archives {
        references
            .entry(binding.run_id.clone())
            .or_default()
            .extend(binding.artifacts.iter().cloned());
    }
    references
}

fn archive_bindings(root: &Path) -> Result<Vec<ArchiveBinding>, AppError> {
    let state = ensure_plain_directory_chain(root, &[".goodtime"])?;
    let archive_root = state.join("archive");
    let metadata = match std::fs::symlink_metadata(&archive_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AppError::Io(format!("archive root: {error}"))),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(reject("archive root is not a plain directory"));
    }
    let mut bindings = Vec::new();
    for entry in std::fs::read_dir(&archive_root)
        .map_err(|error| AppError::Io(format!("archive root: {error}")))?
    {
        let entry = entry.map_err(|error| AppError::Io(format!("archive entry: {error}")))?;
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|error| AppError::Io(format!("archive metadata: {error}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject("archive root contains a non-directory entry"));
        }
        let run_bytes =
            read_regular_file_nofollow(&entry.path().join("run.nexus"), MAX_BUNDLE_MANIFEST_BYTES)
                .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let event_bytes = read_regular_file_nofollow(
            &entry.path().join("events.ndjson"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        let run_text = std::str::from_utf8(&run_bytes)
            .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let events_text = std::str::from_utf8(&event_bytes)
            .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        let graph = gts_nexus::parse(run_text)?;
        let events = parse_bundle_events(events_text, &graph.run.id)?;
        events.validate(&graph.run.id)?;
        if project(&graph, &events)?.run_status != RunStatus::Delivered {
            return Err(reject(format!(
                "archive {} is not a complete delivered snapshot",
                graph.run.id
            )));
        }
        bindings.push(ArchiveBinding {
            run_id: graph.run.id.clone(),
            run_sha256: gts_proof::sha256_bytes(&run_bytes),
            events_sha256: gts_proof::sha256_bytes(&event_bytes),
            artifacts: event_artifact_hashes(&events).into_iter().collect(),
        });
    }
    bindings.sort_by(|left, right| {
        left.run_id
            .cmp(&right.run_id)
            .then_with(|| left.run_sha256.cmp(&right.run_sha256))
            .then_with(|| left.events_sha256.cmp(&right.events_sha256))
    });
    Ok(bindings)
}

pub(super) fn ensure_plain_directory_chain(
    root: &Path,
    components: &[&str],
) -> Result<PathBuf, AppError> {
    let mut current = root.to_path_buf();
    for component in components {
        current.push(component);
        let metadata = std::fs::symlink_metadata(&current)
            .map_err(|error| AppError::Io(format!("{}: {error}", current.display())))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject(format!(
                "{} is not a plain directory",
                current.display()
            )));
        }
    }
    Ok(current)
}

fn event_artifact_hashes(events: &EventLog) -> BTreeSet<String> {
    let mut hashes = BTreeSet::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review { report_sha256, .. } => {
                hashes.insert(report_sha256.clone());
            }
            EventBody::Semantic {
                report_sha256, run, ..
            } => {
                hashes.insert(report_sha256.clone());
                if let Some(run) = run {
                    hashes.insert(run.output_sha256.clone());
                }
            }
            EventBody::SnapshotAttested {
                snapshot_sha256, ..
            } => {
                hashes.insert(snapshot_sha256.clone());
            }
            _ => {}
        }
    }
    hashes
}

pub(super) fn event_report_paths(events: &EventLog) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review {
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            EventBody::Semantic {
                kind: SemanticKind::Mutation,
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            _ => {}
        }
    }
    out
}

const MAX_BUNDLE_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BUNDLE_SIGNATURE_BYTES: u64 = 64 * 1024;
const MAX_PEM_KEY_BYTES: u64 = 1024 * 1024;

pub(super) fn read_regular_file_nofollow(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file = open_regular_file_nofollow(path)?;
    if file.metadata().map_err(|error| error.to_string())?.len() > max_bytes {
        return Err("file exceeds size limit".into());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err("file exceeds size limit".into());
    }
    Ok(bytes)
}

pub(super) fn read_secret_text_nofollow(
    path: &Path,
    max_bytes: u64,
) -> Result<Zeroizing<String>, String> {
    let bytes = Zeroizing::new(read_regular_file_nofollow(path, max_bytes)?);
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| format!("invalid UTF-8: {error}"))?
        .to_string();
    Ok(Zeroizing::new(text))
}

pub(crate) fn open_regular_file_nofollow(path: &Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("path is not a regular file".into());
        }
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("path is not a regular file".into());
    }
    Ok(file)
}

fn bundle_signature_present(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

fn key_inside_bundle(bundle: &Path, key: &Path) -> bool {
    match (std::fs::canonicalize(bundle), std::fs::canonicalize(key)) {
        (Ok(bundle), Ok(key)) => key.starts_with(bundle),
        _ => false,
    }
}

const REVOKED_KEYS_FILE: &str = "revoked_keys.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RevokedKeysFile {
    revoked_sha256: BTreeSet<String>,
}

fn revoked_keys_path(root: &Path) -> PathBuf {
    root.join(gts_store::STATE_DIR).join(REVOKED_KEYS_FILE)
}

fn is_public_key_revoked(root: &Path, key_sha256: &str) -> Result<bool, String> {
    let path = revoked_keys_path(root);
    if !path.exists() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(&path).map_err(|err| format!("revoked keys: {err}"))?;
    let parsed: RevokedKeysFile =
        serde_json::from_str(&text).map_err(|err| format!("revoked keys: {err}"))?;
    Ok(parsed.revoked_sha256.contains(key_sha256))
}

impl App {
    pub fn cleanup_artifact_trash(
        &self,
        actor: &ActorIdentity,
    ) -> Result<TrashCleanupReport, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        let _ = self.store.load()?;
        let mut removed = Vec::new();
        for rel in list_artifact_trash(&self.root) {
            let abs = self.root.join(&rel);
            let metadata = std::fs::symlink_metadata(&abs)
                .map_err(|err| AppError::Io(format!("trash metadata {rel}: {err}")))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(reject(format!("{rel} is not a plain trash directory")));
            }
            std::fs::remove_dir_all(&abs)
                .map_err(|err| AppError::Io(format!("remove trash {rel}: {err}")))?;
            removed.push(rel);
        }
        Ok(TrashCleanupReport { removed })
    }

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
