mod batch;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use cqc_app::review::Changes;
use cqc_app::{DiscoveryControl, DiscoveryError, ProjectSnapshot};
use cqc_domain::{ChangedFile, LineHunk};

use crate::discovery::git::configured_filters;

use super::{checked, head, local_command, output, request_error};

type HunksByPath<'a> = BTreeMap<&'a str, Vec<LineHunk>>;

pub(in crate::review) fn changes(
    snapshot: &ProjectSnapshot,
    control: &DiscoveryControl,
) -> Result<Changes, DiscoveryError> {
    let root = &snapshot.root;
    let revision = head(root, control)?;
    let tracked = if let Some(head) = &revision {
        let paths = output(
            root,
            ["ls-tree", "-r", "-z", "--name-only", head, "--", "."],
            control,
        )?;
        paths.split_terminator('\0').map(str::to_owned).collect()
    } else {
        BTreeSet::new()
    };
    let filters = if tracked.is_empty() {
        Vec::new()
    } else {
        configured_filters(root, control)?
    };
    let query = DiffQuery {
        root,
        filters: &filters,
        control,
    };
    let tracked_selection: Vec<_> = snapshot
        .selected_files
        .iter()
        .filter(|path| tracked.contains(*path))
        .map(String::as_str)
        .collect();
    let mut hunks = match &revision {
        Some(head) => query.hunks_by_path(head, &tracked_selection)?,
        None => BTreeMap::new(),
    };
    let mut files = BTreeMap::new();
    for path in &snapshot.selected_files {
        control.check()?;
        let whole_file = !tracked.contains(path);
        let hunks = hunks.remove(path.as_str()).unwrap_or_default();
        files.insert(path.clone(), ChangedFile { whole_file, hunks });
    }
    Ok(Changes { revision, files })
}

struct DiffQuery<'a> {
    root: &'a Path,
    filters: &'a [String],
    control: &'a DiscoveryControl,
}

impl DiffQuery<'_> {
    fn hunks_by_path<'a>(
        &self,
        head: &str,
        paths: &[&'a str],
    ) -> Result<HunksByPath<'a>, DiscoveryError> {
        let mut hunks = BTreeMap::new();
        let batch = batch::Index::for_paths(self, head, paths)?;
        for paths in paths.chunks(batch::MAX_PATHS) {
            if let Some(index) = &batch
                && let Some(entries) = index.hunks(self, head, paths)?
            {
                hunks.extend(entries);
                continue;
            }
            for &path in paths {
                hunks.insert(path, self.single_file(head, path)?);
            }
        }
        Ok(hunks)
    }

    fn diff_command(&self) -> Command {
        let mut git = local_command(self.root);
        for filter in self.filters {
            git.args(["-c", filter]);
        }
        git.args([
            "--literal-pathspecs",
            "diff",
            "--relative",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--ignore-submodules=all",
            "--text",
            "--unified=0",
            "--inter-hunk-context=0",
            "--output-indicator-new=+",
            "--output-indicator-old=-",
            "--output-indicator-context= ",
        ]);
        git
    }

    fn single_file(&self, head: &str, path: &str) -> Result<Vec<LineHunk>, DiscoveryError> {
        let from = format!("{head}:./{path}");
        let patch = checked(
            self.root,
            self.diff_command().args([&from, "--", path]),
            self.control,
        )?;
        patch_hunks(&patch)
    }
}

fn patch_hunks(patch: &str) -> Result<Vec<LineHunk>, DiscoveryError> {
    patch
        .lines()
        .filter(|line| line.starts_with("@@ "))
        .map(parse_hunk)
        .collect()
}

fn parse_hunk(line: &str) -> Result<LineHunk, DiscoveryError> {
    let invalid = || request_error("Git scope unavailable: invalid diff hunk.");
    let (_, rest) = line.split_once(" +").ok_or_else(invalid)?;
    let (range, suffix) = rest.split_once(' ').ok_or_else(invalid)?;
    if !suffix.starts_with("@@") {
        return Err(invalid());
    }
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    Ok(LineHunk {
        start: start.parse().map_err(|_| invalid())?,
        count: count.parse().map_err(|_| invalid())?,
    })
}
