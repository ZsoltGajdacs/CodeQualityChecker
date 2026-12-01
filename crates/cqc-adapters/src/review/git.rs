use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use cqc_app::review::{Changes, History, HotspotWindow};
use cqc_app::{DiscoveryControl, DiscoveryError, ProjectSnapshot};
use cqc_domain::{ChangedFile, Diagnostic, HotspotEdits, LineHunk};
use time::OffsetDateTime;

use crate::discovery::git::{command, configured_filters};
use crate::process::execute;

pub(super) fn changes(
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
    let mut files = BTreeMap::new();
    for path in &snapshot.selected_files {
        control.check()?;
        let whole_file = !tracked.contains(path);
        let hunks = if let Some(head) = revision.as_deref().filter(|_| !whole_file) {
            query.hunks(head, path)?
        } else {
            Vec::new()
        };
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
    fn hunks(&self, head: &str, path: &str) -> Result<Vec<LineHunk>, DiscoveryError> {
        let mut git = local_command(self.root);
        for filter in self.filters {
            git.args(["-c", filter]);
        }
        let from = format!("{head}:./{path}");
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
            &from,
            "--",
            path,
        ]);
        let patch = checked(self.root, &mut git, self.control)?;
        patch
            .lines()
            .filter(|line| line.starts_with("@@ "))
            .map(parse_hunk)
            .collect()
    }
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

pub(super) fn history(
    snapshot: &ProjectSnapshot,
    changes: Option<&Changes>,
    control: &DiscoveryControl,
) -> Result<History, DiscoveryError> {
    let mut history = History::default();
    match read_history(snapshot, changes, &mut history, control) {
        Ok(()) => Ok(history),
        Err(error @ (DiscoveryError::Cancelled | DiscoveryError::TimedOut)) => Err(error),
        Err(error) => {
            add_failure(
                &mut history,
                format!("Unable to read local Git history for hotspot scoring. {error}"),
            );
            Ok(history)
        }
    }
}

fn read_history(
    snapshot: &ProjectSnapshot,
    changes: Option<&Changes>,
    history: &mut History,
    control: &DiscoveryControl,
) -> Result<(), DiscoveryError> {
    let head = match changes {
        Some(changes) => changes.revision.clone(),
        None => head(&snapshot.root, control)?,
    };
    let Some(head) = head else {
        add_failure(history, "The Git repository has no HEAD commit.".into());
        return Ok(());
    };
    let root = output(&snapshot.root, ["rev-parse", "--show-toplevel"], control)?;
    let root = Path::new(root.trim_end_matches(['\r', '\n']));
    let date = output(
        root,
        ["show", "-s", "--no-show-signature", "--format=%ct", &head],
        control,
    )?;
    let latest = timestamp(date.trim())?;
    let from = latest
        .replace_year(latest.year() - 1)
        .or_else(|_| latest.replace_day(28)?.replace_year(latest.year() - 1))
        .map_err(|error| request_error(&error.to_string()))?;
    history.window = Some(HotspotWindow {
        head: head.clone(),
        from_utc: dotnet_date(from)?,
        through_utc: dotnet_date(latest)?,
    });
    if output(root, ["rev-parse", "--is-shallow-repository"], control)?.trim() == "true" {
        add_failure(
            history,
            "Hotspot scoring requires a complete local Git history. The repository is shallow."
                .into(),
        );
        return Ok(());
    }
    let query = EditQuery {
        root,
        head: &head,
        period: from.unix_timestamp()..=latest.unix_timestamp(),
        control,
    };
    history.edits = query.read(snapshot)?;
    Ok(())
}

struct EditQuery<'a> {
    root: &'a Path,
    head: &'a str,
    period: std::ops::RangeInclusive<i64>,
    control: &'a DiscoveryControl,
}

impl EditQuery<'_> {
    fn read(&self, snapshot: &ProjectSnapshot) -> Result<HotspotEdits, DiscoveryError> {
        let tree = output(
            self.root,
            ["ls-tree", "-r", "-z", "--name-only", self.head],
            self.control,
        )?;
        let prefix = output(&snapshot.root, ["rev-parse", "--show-prefix"], self.control)?;
        let mut index = HistoryIndex::new(
            &snapshot.files,
            prefix.trim_end_matches(['\r', '\n']),
            &tree,
        );
        if !index.active.is_empty() {
            let text = self.logs()?;
            index.scan(&text, self.period.clone(), self.control)?;
        }
        Ok(index.edits)
    }

    fn logs(&self) -> Result<String, DiscoveryError> {
        let before = self.before_range()?;
        let mut args = vec![
            "log",
            "--first-parent",
            "--diff-merges=first-parent",
            "--root",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-relative",
            "--no-show-signature",
            "--find-renames=50%",
            "-l0",
            "--format=%x00%H%x00%ct",
            "--name-status",
            "-z",
            self.head,
        ];
        args.extend(before.as_deref());
        args.push("--");
        output(self.root, args, self.control)
    }

    fn before_range(&self) -> Result<Option<String>, DiscoveryError> {
        let since = format!("--since-as-filter=@{}", self.period.start());
        let metadata = output(
            self.root,
            [
                "log",
                "--first-parent",
                "--no-show-signature",
                "--format=%ct %P",
                &since,
                self.head,
                "--",
            ],
            self.control,
        )?;
        let mut before = None;
        for line in metadata.lines() {
            let mut fields = line.split_whitespace();
            let Some(date) = fields.next() else { continue };
            if timestamp(date)?.unix_timestamp() <= *self.period.end() {
                before = fields.next().map(|parent| format!("^{parent}"));
            }
        }
        Ok(before)
    }
}

fn add_failure(history: &mut History, message: String) {
    history.diagnostic = Some(Diagnostic {
        code: "hotspots.history_unavailable".into(),
        message,
        ..Diagnostic::default()
    });
}

struct HistoryIndex {
    active: BTreeMap<String, String>,
    edits: HotspotEdits,
}

impl HistoryIndex {
    fn new(paths: &[String], prefix: &str, tree: &str) -> Self {
        let tracked: BTreeSet<_> = tree.split_terminator('\0').collect();
        let mut index = Self {
            active: BTreeMap::new(),
            edits: BTreeMap::new(),
        };
        for path in paths {
            let at_head = format!("{prefix}{path}");
            if tracked.contains(at_head.as_str()) {
                index.active.insert(at_head, path.clone());
                index.edits.insert(path.clone(), BTreeSet::new());
            }
        }
        index
    }

    fn scan(
        &mut self,
        log: &str,
        window: std::ops::RangeInclusive<i64>,
        control: &DiscoveryControl,
    ) -> Result<(), DiscoveryError> {
        let mut fields = log.split_terminator('\0').peekable();
        while !self.active.is_empty() {
            control.check()?;
            if fields.next_if_eq(&"").is_none() {
                if fields.peek().is_none() {
                    break;
                }
                return Err(request_error("Invalid commit header from git log."));
            }
            let commit = git_field(&mut fields)?;
            let seconds = timestamp(git_field(&mut fields)?)?.unix_timestamp();
            self.scan_changes(&mut fields, window.contains(&seconds).then_some(commit))?;
        }
        Ok(())
    }

    fn scan_changes<'a>(
        &mut self,
        fields: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
        commit: Option<&str>,
    ) -> Result<(), DiscoveryError> {
        let mut renames = Vec::new();
        while let Some(status) = fields.next_if(|item| !item.is_empty()) {
            let status = status.trim_start_matches('\n');
            let path = git_field(fields)?;
            if !status.starts_with('R') {
                self.path_status(status, path, commit)?;
                continue;
            }
            let destination = git_field(fields)?;
            if let Some(identity) = self.rename(status, destination, commit) {
                renames.push((path.to_owned(), identity));
            }
        }
        self.apply_renames(renames)
    }

    fn apply_renames(&mut self, renames: Vec<(String, String)>) -> Result<(), DiscoveryError> {
        for (old_path, identity) in renames {
            if self.active.insert(old_path, identity).is_some() {
                return Err(request_error("Unexpected duplicate path from git log."));
            }
        }
        Ok(())
    }

    fn rename(&mut self, status: &str, destination: &str, commit: Option<&str>) -> Option<String> {
        let identity = self.active.remove(destination)?;
        if status != "R100" {
            append_edit(&mut self.edits, &identity, commit);
        }
        Some(identity)
    }

    fn path_status(
        &mut self,
        status: &str,
        path: &str,
        commit: Option<&str>,
    ) -> Result<(), DiscoveryError> {
        match status {
            "A" => {
                self.active.remove(path);
            }
            "M" | "T" => {
                if let Some(identity) = self.active.get(path) {
                    append_edit(&mut self.edits, identity, commit);
                }
            }
            "D" => {}
            _ => return Err(request_error("Unexpected path status from git log.")),
        }
        Ok(())
    }
}

fn append_edit(edits: &mut HotspotEdits, identity: &str, commit: Option<&str>) {
    if let Some(commit) = commit {
        edits
            .entry(identity.to_owned())
            .or_default()
            .insert(commit.to_owned());
    }
}

fn git_field<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Result<&'a str, DiscoveryError> {
    fields
        .next()
        .filter(|field| !field.is_empty())
        .ok_or_else(|| request_error("Missing field from git log."))
}

fn timestamp(value: &str) -> Result<OffsetDateTime, DiscoveryError> {
    let seconds = value
        .parse::<i64>()
        .map_err(|error| request_error(&error.to_string()))?;
    OffsetDateTime::from_unix_timestamp(seconds).map_err(|error| request_error(&error.to_string()))
}

fn dotnet_date(value: OffsetDateTime) -> Result<String, DiscoveryError> {
    let formatted = value
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| request_error(&error.to_string()))?;
    Ok(formatted
        .strip_suffix('Z')
        .map_or_else(|| formatted.clone(), |utc| format!("{utc}+00:00")))
}

fn head(root: &Path, control: &DiscoveryControl) -> Result<Option<String>, DiscoveryError> {
    let mut git = local_command(root);
    git.args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]);
    let result = execute(root, &mut git, None, control)?;
    if result.status.code() == Some(1) {
        return Ok(None);
    }
    success(result).map(|value| Some(value.trim().to_owned()))
}

fn local_command(root: &Path) -> Command {
    let mut git = command(root);
    git.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    git
}

fn output<'a>(
    root: &Path,
    args: impl IntoIterator<Item = &'a str>,
    control: &DiscoveryControl,
) -> Result<String, DiscoveryError> {
    checked(root, local_command(root).args(args), control)
}

fn checked(
    root: &Path,
    git: &mut Command,
    control: &DiscoveryControl,
) -> Result<String, DiscoveryError> {
    success(execute(root, git, None, control)?)
}

fn success(result: std::process::Output) -> Result<String, DiscoveryError> {
    if result.status.success() {
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    } else {
        Err(request_error(&format!(
            "Git scope unavailable: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )))
    }
}

fn request_error(message: &str) -> DiscoveryError {
    DiscoveryError::InvalidRequest(message.to_owned())
}
