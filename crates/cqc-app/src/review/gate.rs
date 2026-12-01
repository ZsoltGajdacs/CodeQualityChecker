use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::{DiscoveryControl, DiscoveryError};

struct Gates {
    busy: Mutex<BTreeSet<PathBuf>>,
    changed: Condvar,
}

pub(super) struct Lease {
    key: PathBuf,
    gates: &'static Gates,
}

pub(super) fn acquire(key: PathBuf, control: &DiscoveryControl) -> Result<Lease, DiscoveryError> {
    static GATES: OnceLock<Gates> = OnceLock::new();
    let gates = GATES.get_or_init(|| Gates {
        busy: Mutex::default(),
        changed: Condvar::new(),
    });
    let mut busy = gates
        .busy
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    loop {
        control.check()?;
        if !busy.contains(&key) {
            busy.insert(key.clone());
            return Ok(Lease { key, gates });
        }
        let (next, _) = gates
            .changed
            .wait_timeout(busy, Duration::from_millis(10))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        busy = next;
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut busy = self
            .gates
            .busy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        busy.remove(&self.key);
        self.gates.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_review_respects_deadline_and_can_retry() {
        let key = PathBuf::from("gate-test-project");
        let control = DiscoveryControl::default();
        let lease = acquire(key.clone(), &control).unwrap();
        let deadline = DiscoveryControl::with_timeout(Duration::from_millis(10));
        assert!(matches!(
            acquire(key.clone(), &deadline),
            Err(DiscoveryError::TimedOut)
        ));
        drop(lease);
        assert!(acquire(key, &control).is_ok());
    }
}
