use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use cqc_app::{DiscoveryControl, DiscoveryError};

pub(crate) fn execute(
    root: &Path,
    command: &mut Command,
    input: Option<&[u8]>,
    control: &DiscoveryControl,
) -> Result<Output, DiscoveryError> {
    control.check()?;
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_group(command).map_err(|error| DiscoveryError::io(root, error))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("child stdout is piped");
    let stderr = child.stderr.take().expect("child stderr is piped");
    thread::scope(|scope| {
        let send = stdin
            .zip(input)
            .map(|(stdin, input)| scope.spawn(move || stdin_write(stdin, input)));
        let output = scope.spawn(move || read_pipe(stdout));
        let error = scope.spawn(move || read_pipe(stderr));
        let pipes_closed = || {
            output.is_finished()
                && error.is_finished()
                && send.as_ref().is_none_or(|send| send.is_finished())
        };
        let status = wait(root, &mut child, control, pipes_closed);
        if status.is_err() {
            kill_and_reap(&mut child);
        }
        let status = status?;
        if let Some(send) = send {
            let result = send.join().expect("write subprocess input");
            if status.success() {
                result.map_err(|error| DiscoveryError::io(root, error))?;
            }
        }
        let stdout = output
            .join()
            .expect("read child stdout")
            .map_err(|error| DiscoveryError::io(root, error))?;
        let stderr = error
            .join()
            .expect("read child stderr")
            .map_err(|error| DiscoveryError::io(root, error))?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}

fn stdin_write(mut pipe: impl Write, input: &[u8]) -> io::Result<()> {
    pipe.write_all(input)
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

pub(crate) fn spawn_group(command: &mut Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()
}

pub(crate) fn kill_and_reap(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process_group};
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}
