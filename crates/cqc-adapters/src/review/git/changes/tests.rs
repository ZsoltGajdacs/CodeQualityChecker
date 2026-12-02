use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

use super::*;

struct Repository {
    directory: TempDir,
}

impl Repository {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let repository = Self { directory };
        repository.git(&["init", "--quiet"]);
        repository.git(&["config", "core.autocrlf", "false"]);
        let attributes = repository.root().join(".git/no-global-attributes");
        fs::write(&attributes, "").unwrap();
        repository.git(&[
            "config",
            "core.attributesFile",
            attributes.to_str().unwrap(),
        ]);
        repository
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn git(&self, arguments: &[&str]) {
        let output = Command::new("git")
            .current_dir(self.root())
            .args([
                "-c",
                "user.name=CQC Tests",
                "-c",
                "user.email=tests@example.invalid",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn commit_all(&self) {
        self.git(&["add", "--force", "."]);
        self.git(&[
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "Baseline",
        ]);
    }
}

fn expected_hunks<'a>(
    query: &DiffQuery<'_>,
    revision: &str,
    paths: &[&'a str],
) -> BTreeMap<&'a str, Vec<LineHunk>> {
    paths
        .iter()
        .map(|&path| (path, query.single_file(revision, path).unwrap()))
        .collect()
}

fn assert_hunks(actual: &BTreeMap<&str, Vec<LineHunk>>, expected: &BTreeMap<&str, Vec<LineHunk>>) {
    for (&path, hunks) in expected {
        assert_eq!(
            actual.get(path).map(Vec::as_slice).unwrap_or_default(),
            hunks,
            "hunks for {path:?}",
        );
    }
    assert!(actual.keys().all(|path| expected.contains_key(path)));
}

fn mixed_changes(repository: &Repository, root: &Path) -> Vec<String> {
    let odd_name = if cfg!(unix) {
        "日本語\nmodule.ts"
    } else {
        "日本語-module.ts"
    };
    let extensions = ["cs", "java", "tsx"];
    let mut names: Vec<_> = (0..35)
        .map(|index| format!("source{index}.{}", extensions[index % extensions.len()]))
        .collect();
    names.extend([odd_name, "recreated.java", "reverted.cs", "old.ts"].map(str::to_owned));
    let before = "first\nsecond\nthird\nfourth\n";
    for path in &names {
        fs::write(root.join(path), before).unwrap();
    }
    repository.commit_all();

    names.retain(|path| path != "old.ts");
    for (index, path) in names.iter().enumerate() {
        let after = match index % 3 {
            0 => "first\nthird\nfourth\n",
            1 => "first\nrevision\nsecond\nthird\nfourth\n",
            _ => "first\nsecond\nthird\nrevision\n",
        };
        fs::write(root.join(path), after).unwrap();
    }
    repository.git(&["rm", "--force", "--", "nested project/recreated.java"]);
    fs::write(
        root.join("recreated.java"),
        "first\nsecond\nthird\nreborn\n",
    )
    .unwrap();
    repository.git(&["add", "--", "nested project/reverted.cs"]);
    fs::write(root.join("reverted.cs"), before).unwrap();
    repository.git(&["mv", "nested project/old.ts", "nested project/renamed.ts"]);
    fs::write(root.join("untracked.cs"), "new\n").unwrap();
    names
}

#[test]
fn batches_nested_mixed_sources_and_preserves_index() {
    let repository = Repository::new();
    let root = repository.root().join("nested project");
    fs::create_dir(&root).unwrap();
    let names = mixed_changes(&repository, &root);
    let paths: Vec<_> = names.iter().map(String::as_str).collect();
    let original_index = fs::read(repository.root().join(".git/index")).unwrap();
    let control = DiscoveryControl::default();
    let revision = head(&root, &control).unwrap().unwrap();
    let query = DiffQuery {
        root: &root,
        filters: &[],
        control: &control,
    };

    let index = batch::Index::for_paths(&query, &revision, &paths)
        .unwrap()
        .unwrap();
    for chunk in paths.chunks(batch::MAX_PATHS) {
        let fast = index
            .hunks(&query, &revision, chunk)
            .unwrap()
            .expect("eligible batch");
        assert_hunks(&fast, &expected_hunks(&query, &revision, chunk));
    }
    let expected = expected_hunks(&query, &revision, &paths);
    assert!(!expected["recreated.java"].is_empty());
    assert!(expected["reverted.cs"].is_empty());
    assert_hunks(&query.hunks_by_path(&revision, &paths).unwrap(), &expected);

    let selected_files = paths
        .iter()
        .copied()
        .chain(["renamed.ts", "untracked.cs"])
        .map(str::to_owned)
        .collect();
    let snapshot = ProjectSnapshot {
        quality_config: Default::default(),
        configuration_fingerprint: String::new(),
        root,
        files: Vec::new(),
        selected_files,
        modules: Vec::new(),
        source_fingerprint: String::new(),
        diagnostics: Vec::new(),
        prerequisites: Vec::new(),
    };
    let result = changes(&snapshot, &control).unwrap();
    for (path, hunks) in expected {
        assert!(!result.files[path].whole_file);
        assert_eq!(result.files[path].hunks, hunks, "{path:?}");
    }
    for path in ["renamed.ts", "untracked.cs"] {
        assert_eq!(
            result.files[path],
            ChangedFile {
                whole_file: true,
                hunks: Vec::new()
            }
        );
    }
    assert_eq!(
        fs::read(repository.root().join(".git/index")).unwrap(),
        original_index
    );
}

#[test]
fn falls_back_for_paths_affected_by_git_attributes_or_line_ending_conversion() {
    let repository = Repository::new();
    let names: Vec<_> = (0..8).map(|index| format!("source{index}.cs")).collect();
    let paths: Vec<_> = names.iter().map(String::as_str).collect();
    for path in &paths {
        fs::write(repository.root().join(path), "first\nsecond\n").unwrap();
    }
    repository.commit_all();
    let root = repository.root();
    let control = DiscoveryControl::default();
    let revision = head(root, &control).unwrap().unwrap();
    let query = DiffQuery {
        root,
        filters: &[],
        control: &control,
    };
    fs::write(root.join(".gitattributes"), "source0.cs text eol=crlf\n").unwrap();
    fs::write(root.join(paths[0]), "first\r\nrevision\r\n").unwrap();
    let index = batch::Index::for_paths(&query, &revision, &paths)
        .unwrap()
        .unwrap();
    assert!(index.hunks(&query, &revision, &paths).unwrap().is_none());
    assert_hunks(
        &query.hunks_by_path(&revision, &paths).unwrap(),
        &expected_hunks(&query, &revision, &paths),
    );

    repository.git(&["add", "--", ".gitattributes"]);
    fs::remove_file(root.join(".gitattributes")).unwrap();
    assert!(index.hunks(&query, &revision, &paths).unwrap().is_none());

    repository.git(&["rm", "--cached", "--", ".gitattributes"]);
    repository.git(&["config", "core.autocrlf", "input"]);
    let index = batch::Index::for_paths(&query, &revision, &paths)
        .unwrap()
        .unwrap();
    assert!(index.hunks(&query, &revision, &paths).unwrap().is_none());
    assert_hunks(
        &query.hunks_by_path(&revision, &paths).unwrap(),
        &expected_hunks(&query, &revision, &paths),
    );
}

#[cfg(unix)]
#[test]
fn does_not_run_the_repositories_post_index_change_hook() {
    use std::os::unix::fs::PermissionsExt;

    let repository = Repository::new();
    let root = repository.root();
    let names: Vec<_> = (0..8).map(|index| format!("source{index}.cs")).collect();
    let paths: Vec<_> = names.iter().map(String::as_str).collect();
    for path in &paths {
        fs::write(root.join(path), "before\n").unwrap();
    }
    repository.commit_all();
    let hook_directory = root.join(".git/test-hooks");
    fs::create_dir(&hook_directory).unwrap();
    let hook = hook_directory.join("post-index-change");
    fs::write(&hook, "#!/bin/sh\n: > .git/index-hook-ran\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    repository.git(&["config", "core.hooksPath", ".git/test-hooks"]);

    for path in &paths {
        fs::write(root.join(path), "after\n").unwrap();
    }
    let control = DiscoveryControl::default();
    let revision = head(root, &control).unwrap().unwrap();
    let query = DiffQuery {
        root,
        filters: &[],
        control: &control,
    };
    let index = batch::Index::for_paths(&query, &revision, &paths)
        .unwrap()
        .unwrap();
    assert!(index.hunks(&query, &revision, &paths).unwrap().is_some());
    let marker = root.join(".git/index-hook-ran");
    assert!(!marker.exists(), "batching executed a repository hook");

    repository.git(&["read-tree", &revision]);
    assert!(
        marker.exists(),
        "the test hook should run for an ordinary read-tree"
    );
}
