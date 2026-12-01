use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::process::Command;

use cqc_app::{DiscoveryControl, DiscoveryError};

use crate::process::execute;

pub(super) fn remove_ignored(
    root: &Path,
    files: &mut Vec<String>,
    control: &DiscoveryControl,
) -> Result<(), DiscoveryError> {
    if files.is_empty() {
        return Ok(());
    }
    let mut probe = command(root);
    probe.args(["rev-parse", "--show-toplevel"]);
    match execute(root, &mut probe, None, control) {
        Ok(probe) if !probe.status.success() => return Ok(()),
        Err(DiscoveryError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(());
        }
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    let mut ignore = command(root);
    ignore.args(["check-ignore", "-z", "--stdin"]);
    let input: Vec<_> = files
        .iter()
        .flat_map(|file| file.bytes().chain([0]))
        .collect();
    let output = execute(root, &mut ignore, Some(&input), control)?;
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(DiscoveryError::InvalidRequest(format!(
            "git check-ignore failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let ignored = paths(&output.stdout);
    files.retain(|file| !ignored.contains(file));
    Ok(())
}

pub(super) fn changed(
    root: &Path,
    base: Option<&str>,
    control: &DiscoveryControl,
) -> Result<HashSet<String>, DiscoveryError> {
    if base.is_some_and(|base| base.starts_with('-')) {
        return Err(DiscoveryError::InvalidRequest(
            "Git base cannot be an option.".to_owned(),
        ));
    }
    let filters = configured_filters(root, control)?;
    let mut changed = match base {
        Some(base) => diff(root, &filters, &[base, "--"], control)?,
        None => {
            let mut changed = diff(root, &filters, &["--"], control)?;
            changed.extend(diff(root, &filters, &["--cached", "--"], control)?);
            changed
        }
    };
    changed.extend(paths(&run(
        root,
        ["ls-files", "--others", "--exclude-standard", "-z", "--"],
        control,
    )?));
    Ok(changed)
}

pub(crate) fn command(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.args(["-c", "core.fsmonitor=false"]).current_dir(root);
    git
}

pub(crate) fn configured_filters(
    root: &Path,
    control: &DiscoveryControl,
) -> Result<Vec<String>, DiscoveryError> {
    let output = execute(
        root,
        command(root).args([
            "config",
            "--includes",
            "--null",
            "--name-only",
            "--get-regexp",
            r"^filter\..*\.(clean|process|required)$",
        ]),
        None,
        control,
    )?;
    match output.status.code() {
        Some(0) => disabled_filters(&output.stdout),
        Some(1) => Ok(Vec::new()),
        _ => Err(scope_error(&output.stderr)),
    }
}

fn disabled_filters(keys: &[u8]) -> Result<Vec<String>, DiscoveryError> {
    let keys = std::str::from_utf8(keys).map_err(|_| {
        DiscoveryError::InvalidRequest("Git filter keys must be valid Unicode.".to_owned())
    })?;
    Ok(keys
        .split('\0')
        .filter(|key| !key.is_empty())
        .map(|key| {
            let value = if key.ends_with(".required") {
                "false"
            } else {
                ""
            };
            format!("{key}={value}")
        })
        .collect())
}

fn diff(
    root: &Path,
    filters: &[String],
    scope: &[&str],
    control: &DiscoveryControl,
) -> Result<HashSet<String>, DiscoveryError> {
    let mut diff = command(root);
    for filter in filters {
        diff.args(["-c", filter]);
    }
    diff.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=all",
        "--relative",
        "--name-only",
        "-z",
        "--diff-filter=ACMRT",
    ]);
    let output = execute(root, diff.args(scope), None, control)?;
    if !output.status.success() {
        return Err(scope_error(&output.stderr));
    }
    Ok(paths(&output.stdout))
}

fn paths(output: &[u8]) -> HashSet<String> {
    String::from_utf8_lossy(output)
        .split('\0')
        .filter(|value| !value.is_empty())
        .map(|value| value.replace('\\', "/"))
        .collect()
}

fn run<'a>(
    root: &Path,
    args: impl IntoIterator<Item = &'a str>,
    control: &DiscoveryControl,
) -> Result<Vec<u8>, DiscoveryError> {
    let output = execute(root, command(root).args(args), None, control)?;
    if !output.status.success() {
        return Err(scope_error(&output.stderr));
    }
    Ok(output.stdout)
}

fn scope_error(stderr: &[u8]) -> DiscoveryError {
    DiscoveryError::InvalidRequest(format!(
        "Git scope unavailable: {}",
        String::from_utf8_lossy(stderr).trim()
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn neutralizes_clean_process_and_required_filter_keys() {
        let overrides = disabled_filters(
            b"filter.Example.clean\0filter.Example.process\0filter.Example.required\0",
        )
        .unwrap();
        assert_eq!(
            overrides,
            [
                "filter.Example.clean=",
                "filter.Example.process=",
                "filter.Example.required=false"
            ]
        );
    }

    #[test]
    fn cancel_closes_subprocess_pipes_even_when_descendants_hold_them_open() {
        let control = DiscoveryControl::with_timeout(Duration::from_millis(40));
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/sleep 30 & wait"]);
        assert!(matches!(
            execute(Path::new("."), &mut command, None, &control),
            Err(DiscoveryError::TimedOut)
        ));
    }
}
