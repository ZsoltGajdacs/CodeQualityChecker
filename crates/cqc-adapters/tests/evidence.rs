use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use cqc_adapters::evidence::{
    CoverageEvidence, CoverageLookup, EvidenceRun, EvidenceStore, MethodCoverage,
};
use cqc_app::{DiscoveryControl, Language};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const ARCHIVE: &str = ".cqc/evidence-v1.zip";
const MANIFEST: &str = "csharp-references.json";

fn evidence(run: &str) -> CoverageEvidence {
    CoverageEvidence {
        source_fingerprint: "source".into(),
        configuration_fingerprint: "config".into(),
        successful: true,
        tool_versions: BTreeMap::from([("run".into(), run.into())]),
        methods: vec![
            MethodCoverage {
                method_id: "csharp:Demo.Run()".into(),
                covered_branches: 1,
                total_branches: 2,
                covered_lines: 1,
                total_lines: 1,
            },
            MethodCoverage {
                method_id: "java:Demo.run()".into(),
                covered_branches: 0,
                total_branches: 0,
                covered_lines: 2,
                total_lines: 3,
            },
        ],
    }
}

fn evidence_run(directory: &Path) -> EvidenceRun<'_> {
    EvidenceRun {
        directory,
        manifest_names: &[MANIFEST],
    }
}

fn publish(root: &Path, run: &str) {
    let scratch = tempdir().unwrap();
    fs::write(scratch.path().join(MANIFEST), run).unwrap();
    EvidenceStore::publish(
        root,
        evidence_run(scratch.path()),
        &evidence(run),
        &DiscoveryControl::default(),
    )
    .unwrap();
}

#[test]
fn readers_keep_one_run_while_replacement_uses_the_same_fingerprints() {
    let root = tempdir().unwrap();
    let control = DiscoveryControl::default();
    let mut diagnostics = Vec::new();
    publish(root.path(), "first");
    let first = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();
    let old_handle = File::open(root.path().join(ARCHIVE)).unwrap();
    publish(root.path(), "second");
    let second = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();

    for (view, run) in [(first, "first"), (second, "second")] {
        let coverage = view
            .read_coverage(CoverageLookup::default(), &control, &mut diagnostics)
            .unwrap()
            .unwrap();
        assert_eq!(coverage.tool_versions["run"], run);
        assert_eq!(
            fs::read_to_string(view.reference_directory().unwrap().join(MANIFEST)).unwrap(),
            run
        );
    }
    let mut old_zip = ZipArchive::new(old_handle).unwrap();
    let mut old_manifest = String::new();
    old_zip
        .by_name(MANIFEST)
        .unwrap()
        .read_to_string(&mut old_manifest)
        .unwrap();
    assert_eq!(old_manifest, "first");
    assert!(diagnostics.is_empty());
}

#[test]
fn failed_or_cancelled_publication_leaves_the_previous_bundle_and_no_staging_files() {
    let root = tempdir().unwrap();
    let scratch = tempdir().unwrap();
    let archive = root.path().join(ARCHIVE);
    publish(root.path(), "first");
    let before = fs::read(&archive).unwrap();
    let control = DiscoveryControl::default();
    assert!(
        EvidenceStore::publish(
            root.path(),
            evidence_run(scratch.path()),
            &evidence("missing"),
            &control
        )
        .is_err()
    );
    fs::write(scratch.path().join(MANIFEST), "cancelled").unwrap();
    control.cancel();
    assert!(
        EvidenceStore::publish(
            root.path(),
            evidence_run(scratch.path()),
            &evidence("cancelled"),
            &control
        )
        .unwrap_err()
        .is_interruption()
    );
    assert_eq!(before, fs::read(&archive).unwrap());
    let remaining: Vec<_> = fs::read_dir(archive.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(remaining, [archive]);
    publish(root.path(), "retry");
}

#[test]
fn invalid_bundle_shadows_legacy_but_explicit_coverage_still_takes_precedence() {
    let root = tempdir().unwrap();
    let control = DiscoveryControl::default();
    let mut diagnostics = Vec::new();
    let cqc = root.path().join(".cqc");
    fs::create_dir(&cqc).unwrap();
    let legacy = cqc.join("coverage.json");
    fs::write(&legacy, r#"{"schemaVersion":"2","sourceFingerprint":"source","configurationFingerprint":"config","successful":true,"toolVersions":{},"methods":[]}"#).unwrap();
    let old = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();
    assert!(old.reference_directory().is_none());
    assert!(
        old.read_coverage(CoverageLookup::default(), &control, &mut diagnostics)
            .unwrap()
            .is_some()
    );
    let mut archive = ZipWriter::new(File::create(root.path().join(ARCHIVE)).unwrap());
    archive
        .start_file(MANIFEST, SimpleFileOptions::default())
        .unwrap();
    archive.write_all(b"incomplete run").unwrap();
    archive.finish().unwrap();

    let invalid = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();
    assert_eq!(diagnostics[0].code, "evidence_invalid");
    assert!(
        invalid
            .reference_directory()
            .unwrap()
            .read_dir()
            .unwrap()
            .next()
            .is_none()
    );
    assert!(
        invalid
            .read_coverage(CoverageLookup::default(), &control, &mut diagnostics)
            .unwrap()
            .is_none()
    );
    assert!(
        invalid
            .read_coverage(
                CoverageLookup {
                    explicit_path: Some(Path::new(".cqc/coverage.json")),
                    ..CoverageLookup::default()
                },
                &control,
                &mut diagnostics
            )
            .unwrap()
            .is_some()
    );
    assert!(legacy.is_file());
}

#[test]
fn stale_identity_filters_only_that_language_and_preserves_wire_counters() {
    let root = tempdir().unwrap();
    publish(root.path(), "first");
    let control = DiscoveryControl::default();
    let mut diagnostics = Vec::new();
    let view = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();
    let coverage = view
        .read_coverage(
            CoverageLookup {
                identity_versions: &[(Language::CSharp, "2")],
                ..CoverageLookup::default()
            },
            &control,
            &mut diagnostics,
        )
        .unwrap()
        .unwrap();
    assert_eq!(coverage.methods, [evidence("first").methods.pop().unwrap()]);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "coverage.identity_stale");
    assert_eq!(diagnostics[0].language, Some(Language::CSharp));
}

#[test]
fn rejects_old_schema_bad_counters_and_duplicate_method_identities() {
    let mut stale: serde_json::Value =
        serde_json::from_slice(&evidence("first").to_json().unwrap()).unwrap();
    stale["schemaVersion"] = serde_json::json!("1");
    let error = CoverageEvidence::from_json(&serde_json::to_vec(&stale).unwrap()).unwrap_err();
    assert!(error.to_string().contains("schema must be 2"));

    let mut invalid = evidence("first");
    invalid.methods[0].covered_branches = 3;
    assert!(
        invalid
            .to_json()
            .unwrap_err()
            .to_string()
            .contains("Invalid coverage counters")
    );
    let mut duplicates = evidence("first");
    duplicates.methods.push(duplicates.methods[0].clone());
    assert!(
        duplicates
            .to_json()
            .unwrap_err()
            .to_string()
            .contains("duplicate method identities")
    );
}

#[test]
fn rejects_nested_and_case_duplicate_archive_names() {
    for names in [
        vec!["directory/references.json"],
        vec![MANIFEST, "CSHARP-REFERENCES.JSON"],
    ] {
        let root = tempdir().unwrap();
        let archive = root.path().join(ARCHIVE);
        fs::create_dir(archive.parent().unwrap()).unwrap();
        let mut writer = ZipWriter::new(File::create(archive).unwrap());
        for name in names.into_iter().chain(["coverage.json"]) {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"{}").unwrap();
        }
        writer.finish().unwrap();
        let mut diagnostics = Vec::new();
        let snapshot =
            EvidenceStore::open(root.path(), &DiscoveryControl::default(), &mut diagnostics)
                .unwrap();
        assert_eq!(diagnostics.len(), 1);
        assert!(diagnostics[0].message.contains("distinct simple filenames"));
        assert!(
            snapshot
                .reference_directory()
                .unwrap()
                .read_dir()
                .unwrap()
                .next()
                .is_none()
        );
    }
}

#[test]
fn defaults_are_created_atomically_and_existing_overrides_are_retained() {
    let root = tempdir().unwrap();
    let config = root.path().join(".cqc/config.json");
    let control = DiscoveryControl::default();
    EvidenceStore::ensure_config_defaults(root.path(), &control).unwrap();
    let initial: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert_eq!(initial["hotspots"]["editCommits"]["upper"], 30);
    fs::write(&config, b"{\"hotspots\":{\"editCommits\":{\"upper\":45}}}").unwrap();
    EvidenceStore::ensure_config_defaults(root.path(), &control).unwrap();
    let retained: serde_json::Value = serde_json::from_slice(&fs::read(config).unwrap()).unwrap();
    assert_eq!(retained["hotspots"]["editCommits"]["upper"], 45);
}

#[test]
fn reads_legacy_explicit_coverage_with_utf16_and_case_insensitive_keys() {
    let root = tempdir().unwrap();
    let document = r#"{"SchemaVersion":"2","SourceFingerprint":"source","CONFIGURATIONFINGERPRINT":"config","Successful":true,"ToolVersions":{},"Methods":[{"MethodId":"java:Demo.run()","CoveredLines":"1","TotalLines":2}]}"#;
    let utf16 = [0xff, 0xfe]
        .into_iter()
        .chain(document.encode_utf16().flat_map(u16::to_le_bytes))
        .collect::<Vec<_>>();
    fs::write(root.path().join("override.json"), utf16).unwrap();
    let control = DiscoveryControl::default();
    let mut diagnostics = Vec::new();
    let snapshot = EvidenceStore::open(root.path(), &control, &mut diagnostics).unwrap();
    let coverage = snapshot
        .read_coverage(
            CoverageLookup {
                explicit_path: Some(Path::new("override.json")),
                ..CoverageLookup::default()
            },
            &control,
            &mut diagnostics,
        )
        .unwrap()
        .unwrap();
    assert!(coverage.matches("source", "config"));
    assert!(!coverage.matches("changed", "config"));
    assert_eq!(coverage.methods[0].covered_lines, 1);
    assert_eq!(coverage.methods[0].total_lines, 2);
    assert!(diagnostics.is_empty());
}
