use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use super::*;

// Exercise the real child process and channel lifecycle with a small deterministic protocol peer.
const SESSION: &str = r#"
printf '{"protocol":1}\n'
while IFS= read -r request; do
    case "$request" in
        '"hang"') : > busy; sleep 30 ;;
        '"bad"') printf 'not JSON\n' ;;
        '"fallback"') printf '{"oneShot":true}\n' ;;
        *) printf '{"facts":{"schemaVersion":"2","process":%s,"types":[],"methods":[],"executables":[],"dependencies":[],"contexts":[],"syntaxGaps":[],"diagnostics":[]}}\n' "$$" ;;
    esac
done
"#;

fn package() -> TempDir {
    let package = tempfile::tempdir().unwrap();
    let node = package.path().join("node-runtime/bin");
    let scripts = package.path().join("typescript-worker");
    let dependencies = scripts.join("node_modules/typescript/lib");
    fs::create_dir_all(&node).unwrap();
    fs::create_dir_all(&dependencies).unwrap();
    let node = node.join("node");
    fs::write(&node, "#!/bin/sh\nexec /bin/sh \"$1\"\n").unwrap();
    fs::set_permissions(node, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dependencies.join("typescript.js"), "").unwrap();
    fs::write(scripts.join("session.mjs"), SESSION).unwrap();
    package
}

fn request(
    session: &TypeScriptSession,
    package: &TempDir,
    input: &str,
    control: &DiscoveryControl,
) -> JobResult {
    let request = Request {
        snapshot: &json!(input),
        source_only: true,
        files: 0,
    };
    session.analyze(package.path(), request, control)
}

fn pid(session: &TypeScriptSession, package: &TempDir) -> u64 {
    request(session, package, "facts", &DiscoveryControl::default())
        .unwrap()
        .unwrap()["process"]
        .as_u64()
        .unwrap()
}

#[test]
fn idle_session_is_reaped_and_next_request_starts_a_new_process() {
    let package = package();
    let idle_timeout = Duration::from_secs(1);
    let supervisor = Supervisor::start(package.path().to_owned(), idle_timeout).unwrap();
    let session = TypeScriptSession {
        supervisor: Mutex::new(Some(supervisor)),
    };
    let initial = pid(&session, &package);
    assert_eq!(pid(&session, &package), initial);
    thread::sleep(idle_timeout + Duration::from_millis(100));
    assert_ne!(pid(&session, &package), initial);
}

#[test]
fn a_busy_session_falls_back_and_cancellation_restarts_the_worker() {
    let package = package();
    let session = TypeScriptSession::default();
    let initial = pid(&session, &package);
    let control = DiscoveryControl::with_timeout(Duration::from_secs(5));
    thread::scope(|scope| {
        let pending = scope.spawn(|| request(&session, &package, "hang", &control));
        let deadline = Instant::now() + Duration::from_secs(1);
        while !package.path().join("busy").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            request(&session, &package, "facts", &DiscoveryControl::default())
                .unwrap()
                .is_none()
        );
        control.cancel();
        assert!(matches!(
            pending.join().unwrap(),
            Err(DiscoveryError::Cancelled)
        ));
    });
    assert_ne!(pid(&session, &package), initial);
}

#[test]
fn timeout_and_protocol_failures_discard_the_process() {
    let package = package();
    let session = TypeScriptSession::default();
    let initial = pid(&session, &package);
    let expired = DiscoveryControl::with_timeout(Duration::from_millis(100));
    assert!(matches!(
        request(&session, &package, "hang", &expired),
        Err(DiscoveryError::TimedOut)
    ));
    let after_timeout = pid(&session, &package);
    assert_ne!(after_timeout, initial);

    let control = DiscoveryControl::default();
    assert!(
        request(&session, &package, "fallback", &control)
            .unwrap()
            .is_none()
    );
    assert_eq!(pid(&session, &package), after_timeout);
    let broken = request(&session, &package, "bad", &control)
        .unwrap()
        .unwrap();
    assert_eq!(
        broken["diagnostics"][0]["code"],
        "typescript.worker_protocol"
    );
    assert_ne!(pid(&session, &package), after_timeout);
}

#[test]
fn missing_or_incompatible_session_entrypoints_fall_back() {
    let package = package();
    let session = TypeScriptSession::default();
    let entry = package.path().join("typescript-worker/session.mjs");
    let control = DiscoveryControl::with_timeout(Duration::from_secs(5));

    fs::remove_file(&entry).unwrap();
    assert!(
        request(&session, &package, "facts", &control)
            .unwrap()
            .is_none()
    );
    fs::write(&entry, "printf '{\"protocol\":0}\\n'; sleep 30").unwrap();
    assert!(
        request(&session, &package, "facts", &control)
            .unwrap()
            .is_none()
    );
    fs::write(&entry, SESSION).unwrap();
    assert!(pid(&session, &package) > 0);
}
