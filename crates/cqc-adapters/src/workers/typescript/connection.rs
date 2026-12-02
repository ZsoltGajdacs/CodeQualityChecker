use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use cqc_app::{DiscoveryControl, DiscoveryError};

use crate::process::{kill_and_reap, spawn_group};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROL_INTERVAL: Duration = Duration::from_millis(5);
const GREETING: &[u8] = b"{\"protocol\":1}\n";

pub(super) struct Connection {
    child: Option<Child>,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    package: PathBuf,
}

impl Connection {
    pub(super) fn start(
        command: &mut Command,
        root: &Path,
        control: &DiscoveryControl,
    ) -> Result<Self, DiscoveryError> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = spawn_group(command).map_err(|error| DiscoveryError::io(root, error))?;
        let mut connection = Self {
            input: child.stdin.take().expect("session input is piped"),
            output: BufReader::new(child.stdout.take().expect("session output is piped")),
            child: Some(child),
            package: root.to_owned(),
        };
        let greeting = connection.frame(None, control, Some(Instant::now() + STARTUP_TIMEOUT))?;
        if greeting != GREETING {
            return Err(DiscoveryError::InvalidRequest(
                "Unsupported TypeScript worker session.".into(),
            ));
        }
        Ok(connection)
    }

    pub(super) fn exchange(
        &mut self,
        request: &[u8],
        control: &DiscoveryControl,
    ) -> Result<Vec<u8>, DiscoveryError> {
        self.frame(Some(request), control, None)
    }

    pub(super) fn has_exited(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        match child.try_wait() {
            Ok(None) => false,
            Ok(Some(_)) => {
                self.child = None;
                true
            }
            Err(_) => true,
        }
    }

    fn frame(
        &mut self,
        request: Option<&[u8]>,
        control: &DiscoveryControl,
        deadline: Option<Instant>,
    ) -> Result<Vec<u8>, DiscoveryError> {
        let Self {
            child,
            input,
            output,
            package,
        } = self;
        thread::scope(|scope| {
            let (response, frames) = mpsc::channel();
            scope.spawn(move || {
                let _ = response.send(exchange(input, output, request));
            });
            let result = receive(package, frames, control, deadline);
            if result.is_err() {
                close(child);
            }
            result
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        close(&mut self.child);
    }
}

fn exchange(
    input: &mut impl Write,
    output: &mut impl BufRead,
    request: Option<&[u8]>,
) -> io::Result<Vec<u8>> {
    if let Some(request) = request {
        input.write_all(request)?;
        input.write_all(b"\n")?;
    }
    let mut frame = Vec::new();
    output.read_until(b'\n', &mut frame)?;
    if frame.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "TypeScript worker closed the session",
        ));
    }
    Ok(frame)
}

fn receive(
    root: &Path,
    frames: Receiver<io::Result<Vec<u8>>>,
    control: &DiscoveryControl,
    deadline: Option<Instant>,
) -> Result<Vec<u8>, DiscoveryError> {
    loop {
        control.check()?;
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(DiscoveryError::InvalidRequest(
                "TypeScript worker session startup timed out.".into(),
            ));
        }
        match frames.recv_timeout(CONTROL_INTERVAL) {
            Ok(frame) => return frame.map_err(|error| DiscoveryError::io(root, error)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(DiscoveryError::InvalidRequest(
                    "TypeScript worker session disconnected.".into(),
                ));
            }
        }
    }
}

fn close(child: &mut Option<Child>) {
    if let Some(mut child) = child.take() {
        kill_and_reap(&mut child);
    }
}
