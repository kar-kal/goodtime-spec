use crate::bundle_support::*;
use crate::*;
use gts_verify::archive as bundle_archive;

impl App {
    pub fn export_bundle(&self, output: &Path) -> Result<BundleExportReport, AppError> {
        let dest = if output.is_absolute() {
            output.to_path_buf()
        } else {
            self.root.join(output)
        };
        let snapshot = self.snapshot()?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let run_text = self.store.read_run()?;
        let events_text = self.store.read_events()?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        self.bundle_destination.write_directory(&dest, &entries)?;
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
        let snapshot = self.snapshot()?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let run_text = self.store.read_run()?;
        let events_text = self.store.read_events()?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        let archive_bytes = self.bundle_destination.write_archive(&dest, &entries)?;
        Ok(BundleExportReport {
            path: dest.display().to_string(),
            files: manifest.files.len(),
            artifacts: manifest.artifacts.len(),
            merkle_root: manifest.merkle_root,
            compressed: true,
            archive_bytes: Some(archive_bytes),
        })
    }

    fn bundle_entries(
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
        for (rel, hash) in &tree.files {
            let (reader, size) = self.workspace.open(&self.root, rel)?;
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::VerifiedReader(
                    bundle_archive::EntryReader::new(reader, size),
                    hash.clone(),
                ),
            });
        }
        let hashes = event_artifact_hashes(&snapshot.events);
        for hash in &hashes {
            let (reader, size) = self.artifacts.open(hash)?;
            entries.push(bundle_archive::BundleEntry {
                path: format!("artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedReader(
                    bundle_archive::EntryReader::new(reader, size),
                    hash.clone(),
                ),
            });
            let (reader, size) = self.artifacts.open(hash)?;
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/.goodtime/artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedReader(
                    bundle_archive::EntryReader::new(reader, size),
                    hash.clone(),
                ),
            });
        }
        for (rel, hash) in event_report_paths(&snapshot.events) {
            let (reader, size) = self.artifacts.open(&hash)?;
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::VerifiedReader(
                    bundle_archive::EntryReader::new(reader, size),
                    hash,
                ),
            });
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if self.workspace.is_file(&self.root, artifact) && !tree.files.contains_key(artifact) {
                let (reader, size) = self.workspace.open(&self.root, artifact)?;
                entries.push(bundle_archive::BundleEntry {
                    path: format!("workspace/{artifact}"),
                    source: bundle_archive::BundleEntrySource::Reader(
                        bundle_archive::EntryReader::new(reader, size),
                    ),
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
        let verified = gts_verify::Verifier::new(&self.root).verify_with_manifest(
            &bundle,
            None,
            &manifest_bytes,
        )?;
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
        Ok(gts_verify::verify_bundle(&self.root, bundle, public_key)?)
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
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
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
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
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
}
