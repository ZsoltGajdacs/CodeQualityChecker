use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use cqc_app::{DiscoveryControl, DiscoveryError};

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
    let output = execute(root, &mut ignore, Some(files), control)?;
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

fn command(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.args(["-c", "core.fsmonitor=false"]).current_dir(root);
    git
}

fn configured_filters(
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

fn execute(
    root: &Path,
    command: &mut Command,
    input: Option<&[String]>,
    control: &DiscoveryControl,
) -> Result<Output, DiscoveryError> {
    control.check()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| DiscoveryError::io(root, error))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("Git stdout is piped");
    let stderr = child.stderr.take().expect("Git stderr is piped");
    thread::scope(|scope| {
        let send = stdin
            .zip(input)
            .map(|(stdin, input)| scope.spawn(move || write_paths(stdin, input)));
        let output = scope.spawn(move || read_pipe(stdout));
        let error = scope.spawn(move || read_pipe(stderr));
        let pipes_closed = || {
            output.is_finished()
                && error.is_finished()
                && send.as_ref().is_none_or(|send| send.is_finished())
        };
        let status = wait(root, &mut child, control, pipes_closed);
        if status.is_err() {
            stop(&mut child);
        }
        let status = status?;
        if let Some(send) = send {
            let result = send.join().expect("write Git paths");
            if status.success() {
                result.map_err(|error| DiscoveryError::io(root, error))?;
            }
        }
        let stdout = output
            .join()
            .expect("read Git stdout")
            .map_err(|error| DiscoveryError::io(root, error))?;
        let stderr = error
            .join()
            .expect("read Git stderr")
            .map_err(|error| DiscoveryError::io(root, error))?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}

fn write_paths(mut pipe: impl Write, input: &[String]) -> io::Result<()> {
    for path in input {
        pipe.write_all(path.as_bytes())?;
        pipe.write_all(b"\0")?;
    }
    Ok(())
}

fn read_pipe(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn wait(
    root: &Path,
    child: &mut Child,
    control: &DiscoveryControl,
    pipes_closed: impl Fn() -> bool,
) -> Result<std::process::ExitStatus, DiscoveryError> {
    loop {
        control.check()?;
        if pipes_closed()
            && let Some(status) = child
                .try_wait()
                .map_err(|error| DiscoveryError::io(root, error))?
        {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process_group};
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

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
