mod connection;
#[cfg(all(test, unix))]
mod tests;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cqc_app::{DiscoveryControl, DiscoveryError};
use serde::Deserialize;
use serde_json::Value;

use super::{command, facts};
use connection::Connection;

const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct TypeScriptSession {
    supervisor: Mutex<Option<Supervisor>>,
}

pub(super) struct Request<'a> {
    pub snapshot: &'a Value,
    pub source_only: bool,
    pub files: usize,
}

impl TypeScriptSession {
    pub(super) fn analyze(
        &self,
        package: &Path,
        request: Request<'_>,
        control: &DiscoveryControl,
    ) -> Result<Option<Value>, DiscoveryError> {
        control.check()?;
        let Ok(mut slot) = self.supervisor.try_lock() else {
            return Ok(None);
        };
        if slot.is_none() {
            *slot = Supervisor::start(package.to_owned(), IDLE_TIMEOUT).ok();
        }
        let Some(supervisor) = slot.as_ref() else {
            return Ok(None);
        };
        let (response, results) = mpsc::channel();
        let job = Job {
            input: serde_json::to_vec(request.snapshot).expect("serialize a snapshot JSON value"),
            files: request.files,
            source_only: request.source_only,
            control: control.clone(),
            response,
        };
        if let Some(result) = supervisor.run(job, results) {
            return result;
        }
        *slot = None;
        control.check()?;
        Ok(None)
    }
}

type JobResult = Result<Option<Value>, DiscoveryError>;

struct Job {
    input: Vec<u8>,
    files: usize,
    source_only: bool,
    control: DiscoveryControl,
    response: Sender<JobResult>,
}

struct Supervisor {
    requests: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Supervisor {
    fn start(package: PathBuf, idle_timeout: Duration) -> io::Result<Self> {
        let (requests, jobs) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("cqc-typescript-session".into())
            .spawn(move || supervise(&package, jobs, idle_timeout))?;
        Ok(Self {
            requests: Some(requests),
            thread: Some(thread),
        })
    }

    fn run(&self, job: Job, results: Receiver<JobResult>) -> Option<JobResult> {
        self.requests.as_ref()?.send(job).ok()?;
        results.recv().ok()
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        drop(self.requests.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn supervise(package: &Path, jobs: Receiver<Job>, idle_timeout: Duration) {
    let mut worker = None;
    loop {
        let job = if worker.is_some() {
            match jobs.recv_timeout(idle_timeout) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    worker = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            let Ok(job) = jobs.recv() else { break };
            job
        };

        let result = collect(package, &mut worker, &job);
        let _ = job.response.send(result);
    }
}

fn collect(package: &Path, worker: &mut Option<Connection>, job: &Job) -> JobResult {
    job.control.check()?;
    if worker.as_mut().is_some_and(Connection::has_exited) {
        *worker = None;
    }
    if worker.is_none() {
        let Ok(mut command) = command::typescript_session(package) else {
            return Ok(None);
        };
        command.current_dir(package);
        *worker = Connection::start(&mut command, package, &job.control).ok();
    }
    job.control.check()?;
    let Some(connection) = worker.as_mut() else {
        return Ok(None);
    };

    match receive_reply(connection, job) {
        Ok(facts) => Ok(facts),
        Err(error) => {
            *worker = None;
            match error {
                SessionFailure::Process(error) => Err(error),
                SessionFailure::Protocol => Ok(Some(facts::typescript_protocol_failure())),
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Reply {
    Facts(Value),
    Error(String),
    OneShot(bool),
}

enum SessionFailure {
    Process(DiscoveryError),
    Protocol,
}

fn receive_reply(connection: &mut Connection, job: &Job) -> Result<Option<Value>, SessionFailure> {
    let frame = connection
        .exchange(&job.input, &job.control)
        .map_err(SessionFailure::Process)?;
    match serde_json::from_slice::<Reply>(&frame) {
        Ok(Reply::Facts(facts)) if facts::valid_typescript_facts(&facts, job.files) => {
            Ok(Some(facts::typescript_facts(facts, job.source_only)))
        }
        Ok(Reply::OneShot(true)) => Ok(None),
        Ok(Reply::Error(message)) => Err(SessionFailure::Process(DiscoveryError::InvalidRequest(
            format!("TypeScript worker exited with code 1. {}", message.trim()),
        ))),
        _ => Err(SessionFailure::Protocol),
    }
}
