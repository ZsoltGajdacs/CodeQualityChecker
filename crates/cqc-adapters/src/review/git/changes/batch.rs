use std::collections::BTreeSet;
use std::process::Command;

use cqc_app::DiscoveryError;
use tempfile::TempDir;

use crate::process::execute;

use super::{DiffQuery, HunksByPath, local_command, patch_hunks};

const MIN_PATHS: usize = 8;
pub(super) const MAX_PATHS: usize = 32;

pub(super) struct Index {
    directory: TempDir,
    converts_line_endings: bool,
}

impl Index {
    pub(super) fn for_paths(
        query: &DiffQuery<'_>,
        head: &str,
        paths: &[&str],
    ) -> Result<Option<Self>, DiscoveryError> {
        if paths.len() < MIN_PATHS {
            return Ok(None);
        }
        let mut config = local_command(query.root);
        config.args(["config", "--get", "core.autocrlf"]);
        let converts_line_endings = match execute(query.root, &mut config, None, query.control) {
            Ok(output) if output.status.code() == Some(1) => false,
            Ok(output) if output.status.success() => {
                !output.stdout.eq_ignore_ascii_case(b"false\n")
            }
            _ => {
                query.control.check()?;
                return Ok(None);
            }
        };
        let Ok(directory) = tempfile::tempdir() else {
            return Ok(None);
        };
        let index = Self {
            directory,
            converts_line_endings,
        };
        let mut read_tree = local_command(query.root);
        index.configure(&mut read_tree);
        let mut hooks_path = std::ffi::OsString::from("core.hooksPath=");
        hooks_path.push(index.directory.path());
        read_tree.arg("-c").arg(hooks_path).args([
            "-c",
            "core.sparseCheckout=false",
            "-c",
            "index.sparse=false",
            "read-tree",
            head,
        ]);
        let created = execute(query.root, &mut read_tree, None, query.control)
            .is_ok_and(|output| output.status.success());
        query.control.check()?;
        Ok(created.then_some(index))
    }

    pub(super) fn hunks<'a>(
        &self,
        query: &DiffQuery<'_>,
        head: &str,
        paths: &[&'a str],
    ) -> Result<Option<HunksByPath<'a>>, DiscoveryError> {
        if !self.plain_paths(query, paths)? {
            return Ok(None);
        }
        let mut diff = query.diff_command();
        self.configure(&mut diff);
        diff.args(["--raw", "-z", "--patch", head, "--"])
            .args(paths);
        let result = execute(query.root, &mut diff, None, query.control);
        query.control.check()?;
        let Ok(result) = result else {
            return Ok(None);
        };
        Ok(result
            .status
            .success()
            .then(|| decode(&result.stdout, paths))
            .flatten())
    }

    fn plain_paths(&self, query: &DiffQuery<'_>, paths: &[&str]) -> Result<bool, DiscoveryError> {
        let input: Vec<_> = paths
            .iter()
            .flat_map(|path| path.bytes().chain([0]))
            .collect();
        let mut attributes = local_command(query.root);
        attributes.args(["check-attr", "--all", "-z", "--stdin"]);
        // A missing working-tree attributes file may be read from either index.
        if !plain_attributes(query, &mut attributes, &input)? {
            return Ok(false);
        }
        self.configure(&mut attributes);
        if !plain_attributes(query, &mut attributes, &input)? {
            return Ok(false);
        }
        if self.converts_line_endings {
            return self.normalized_line_endings(query, paths);
        }
        Ok(true)
    }

    fn normalized_line_endings(
        &self,
        query: &DiffQuery<'_>,
        paths: &[&str],
    ) -> Result<bool, DiscoveryError> {
        let mut git = local_command(query.root);
        self.configure(&mut git);
        git.args(["--literal-pathspecs", "ls-files", "--eol", "-z", "--"])
            .args(paths);
        let result = execute(query.root, &mut git, None, query.control);
        query.control.check()?;
        Ok(result.is_ok_and(|output| {
            output.status.success() && plain_line_endings(&output.stdout, paths)
        }))
    }

    fn configure(&self, command: &mut Command) {
        command
            .env("GIT_INDEX_FILE", self.directory.path().join("index"))
            .env("GIT_OPTIONAL_LOCKS", "0");
    }
}

fn plain_attributes(
    query: &DiffQuery<'_>,
    attributes: &mut Command,
    input: &[u8],
) -> Result<bool, DiscoveryError> {
    let output = execute(query.root, attributes, Some(input), query.control);
    query.control.check()?;
    Ok(output.is_ok_and(|output| {
        output.status.success()
            && !output
                .stdout
                .split(|byte| *byte == 0)
                .skip(1)
                .step_by(3)
                .any(|key| {
                    matches!(
                        key,
                        b"text"
                            | b"eol"
                            | b"working-tree-encoding"
                            | b"ident"
                            | b"diff"
                            | b"filter"
                            | b"crlf"
                    )
                })
    }))
}

fn plain_line_endings(output: &[u8], paths: &[&str]) -> bool {
    let Ok(output) = std::str::from_utf8(output) else {
        return false;
    };
    let mut expected = paths.iter().copied().collect::<BTreeSet<_>>();
    for record in output.split_terminator('\0') {
        let Some((info, path)) = record.split_once('\t') else {
            return false;
        };
        let line_endings = info.split_ascii_whitespace().nth(1);
        if !matches!(line_endings, Some("w/lf" | "w/none")) || !expected.remove(path) {
            return false;
        }
    }
    expected.is_empty()
}

fn decode<'a>(output: &[u8], paths: &[&'a str]) -> Option<HunksByPath<'a>> {
    if output.is_empty() {
        return Some(HunksByPath::new());
    }
    let split = output.windows(2).position(|bytes| bytes == b"\0\0")?;
    let records = std::str::from_utf8(&output[..split]).ok()?;
    let patch = String::from_utf8_lossy(&output[split + 2..]);
    let names = raw_paths(records, paths)?;
    // Git writes raw entries and patch sections in the same order. Only a
    // section header starts with this prefix. Hunk content has its own prefix.
    let sections: Vec<_> = patch
        .strip_prefix("diff --git ")?
        .split("\ndiff --git ")
        .collect();
    if names.len() != sections.len() {
        return None;
    }
    names
        .into_iter()
        .zip(sections)
        .map(|(path, section)| Some((path, patch_hunks(section).ok()?)))
        .collect()
}

fn raw_paths<'a>(records: &str, paths: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut expected: BTreeSet<_> = paths.iter().copied().collect();
    let mut fields = records.split('\0');
    let mut names = Vec::new();
    while let Some(record) = fields.next() {
        if !record.starts_with(':') || !record.ends_with(" M") {
            return None;
        }
        // Raw records carry literal names, including newlines and tabs.
        names.push(expected.take(fields.next()?)?);
    }
    Some(names)
}
