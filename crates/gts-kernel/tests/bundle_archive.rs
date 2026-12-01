use flate2::Compression;
use flate2::write::GzEncoder;
use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, Verdict};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tar::{Builder, EntryType, Header};

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn delivered(root: &Path) -> App {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL explain setup", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Which setup?", "Local")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "new user", "reads guide", "starts locally")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    fs::write(root.join("GUIDE.md"), "# Setup\n").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.semantic_exempt(&review, vec!["FR-001".into()], "docs-only", "docs-owner")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["GUIDE.md".into()],
            global_acceptance: vec!["reviewed".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    app.deliver(&operator).unwrap();
    app
}

fn write_keys(root: &Path) -> (PathBuf, PathBuf) {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
    use pkcs8::LineEnding;

    let signing = SigningKey::from_bytes(&[42; 32]);
    let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let private_path = root.join("signing.pem");
    let public_path = root.join("verifying.pem");
    fs::write(&private_path, private.as_bytes()).unwrap();
    fs::write(&public_path, public.as_bytes()).unwrap();
    (private_path, public_path)
}

enum Entry {
    File(Vec<u8>),
    Symlink(String),
    Hardlink(String),
}

fn write_tar_gz(path: &Path, entries: Vec<(&str, Entry)>) {
    let file = File::create(path).unwrap();
    let encoder = GzEncoder::new(file, Compression::default());
    let mut tar = Builder::new(encoder);
    for (name, entry) in entries {
        let mut header = Header::new_gnu();
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        match entry {
            Entry::File(bytes) => {
                header.set_entry_type(EntryType::Regular);
                header.set_size(bytes.len() as u64);
                tar.append_data(&mut header, name, bytes.as_slice())
                    .unwrap();
            }
            Entry::Symlink(target) => {
                header.set_entry_type(EntryType::Symlink);
                header.set_size(0);
                header.set_link_name(target).unwrap();
                tar.append_data(&mut header, name, std::io::empty())
                    .unwrap();
            }
            Entry::Hardlink(target) => {
                header.set_entry_type(EntryType::Link);
                header.set_size(0);
                header.set_link_name(target).unwrap();
                tar.append_data(&mut header, name, std::io::empty())
                    .unwrap();
            }
        }
    }
    tar.finish().unwrap();
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn compressed_bundle_roundtrip_matches_directory_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let output = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&output).unwrap();
    let app = delivered(&root);
    let directory = output.join("proof");
    let archive = output.join("proof.tar.gz");
    let expected = app.export_bundle(&directory).unwrap();
    let actual = app.export_bundle_compressed(&archive).unwrap();
    assert!(actual.compressed);
    assert!(actual.archive_bytes.unwrap() > 0);
    assert_eq!(actual.merkle_root, expected.merkle_root);
    let verified = app.verify_bundle(&archive).unwrap();
    assert!(verified.ok, "{verified:?}");
    assert_eq!(verified.merkle_root, expected.merkle_root);
}

#[test]
fn compressed_bundle_export_is_byte_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let output = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&output).unwrap();
    let app = delivered(&root);
    let first = output.join("first.tar.gz");
    let second = output.join("second.tar.gz");
    app.export_bundle_compressed(&first).unwrap();
    app.export_bundle_compressed(&second).unwrap();
    assert_eq!(fs::read(first).unwrap(), fs::read(second).unwrap());
}

#[test]
fn signed_compressed_bundle_verifies_and_repacks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let external = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&external).unwrap();
    let app = delivered(&root);
    let (private, public) = write_keys(&external);
    let archive = external.join("proof.tar.gz");
    app.export_bundle_compressed(&archive).unwrap();
    let signed = app.sign_bundle(&archive, &private).unwrap();
    assert_eq!(signed.algorithm, "ed25519");
    assert_eq!(signed.path, archive.display().to_string());
    let verified = app
        .verify_bundle_with_public_key(&archive, Some(&public))
        .unwrap();
    assert!(verified.ok, "{verified:?}");
    assert_eq!(verified.signature_ok, Some(true));
    let missing = app.verify_bundle(&archive).unwrap();
    assert!(!missing.ok);
}

#[test]
fn compressed_bundle_rejects_unsafe_entries() {
    let dir = tempfile::tempdir().unwrap();
    let cases = vec![
        vec![
            ("duplicate", Entry::File(b"one".to_vec())),
            ("duplicate", Entry::File(b"two".to_vec())),
        ],
        vec![("link", Entry::Symlink("target".into()))],
        vec![("hard", Entry::Hardlink("target".into()))],
    ];
    for (index, entries) in cases.into_iter().enumerate() {
        let archive = dir.path().join(format!("unsafe-{index}.tar.gz"));
        write_tar_gz(&archive, entries);
        let app = App::open(dir.path());
        assert!(app.verify_bundle(&archive).is_err());
    }
}

#[test]
fn compressed_bundle_deduplicates_repeated_report_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let output = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&output).unwrap();
    let app = delivered(&root);
    app.review(
        &actor(ActorRole::Review, "review-1"),
        "N-001",
        Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();
    let archive = output.join("proof.tar.gz");
    app.export_bundle_compressed(&archive).unwrap();
    let verified = app.verify_bundle(&archive).unwrap();
    assert!(verified.ok, "{verified:?}");
}

#[test]
fn compressed_bundle_rejects_corruption_and_nonfinal_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let output = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&output).unwrap();
    let app = delivered(&root);
    let valid_path = output.join("valid.tar.gz");
    app.export_bundle_compressed(&valid_path).unwrap();
    let valid = fs::read(&valid_path).unwrap();

    let corrupt = output.join("corrupt.tar.gz");
    fs::write(&corrupt, b"not gzip").unwrap();
    assert!(app.verify_bundle(&corrupt).is_err());

    let truncated = output.join("truncated.tar.gz");
    fs::write(&truncated, &valid[..valid.len() - 4]).unwrap();
    assert!(app.verify_bundle(&truncated).is_err());

    let mut crc = valid.clone();
    let index = crc.len() - 8;
    crc[index] ^= 0xff;
    let crc_path = output.join("crc.tar.gz");
    fs::write(&crc_path, crc).unwrap();
    assert!(app.verify_bundle(&crc_path).is_err());

    let mut trailing = valid.clone();
    trailing.extend_from_slice(b"trailing garbage");
    let trailing_path = output.join("trailing.tar.gz");
    fs::write(&trailing_path, trailing).unwrap();
    assert!(app.verify_bundle(&trailing_path).is_err());

    let mut second = valid.clone();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(b"second member").unwrap();
    second.extend_from_slice(&encoder.finish().unwrap());
    let second_path = output.join("second-member.tar.gz");
    fs::write(&second_path, second).unwrap();
    assert!(app.verify_bundle(&second_path).is_err());

    let nonfinal = output.join("nonfinal.tar.gz");
    write_tar_gz(
        &nonfinal,
        vec![
            ("manifest.json", Entry::File(b"{}".to_vec())),
            ("late", Entry::File(b"late".to_vec())),
        ],
    );
    assert!(app.verify_bundle(&nonfinal).is_err());
}
